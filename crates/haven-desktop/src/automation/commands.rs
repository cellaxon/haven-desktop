//! 점검 명령 처리. 한 줄에 명령 하나(`{"id":1,"cmd":"click","args":{..}}`)를 받아 한 줄로
//! 답한다(`{"id":1,"ok":true,"text":..,"image":..}` 또는 `{"id":1,"ok":false,"error":..}`).
//!
//! 요소는 GPUI Kit의 관찰 기록(`.test_support()`를 붙였거나 컴포넌트가 스스로 등록한 요소)과
//! 그려진 글자 기록에서 찾는다. 클릭·휠은 찾은 요소의 가운데(또는 받은 좌표)에 실제 창과 같은
//! 입력 이벤트를 보낸다. 찾지 못하거나 여럿이면 패닉하지 않고 오류로 답한다.

use std::io::Write as _;
use std::time::Duration;

use gpui_kit::base::test_support::{self as observation, ElementSnapshot};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::*;
use serde_json::{json, Value};

use crate::settings::{apply_theme, AppSettings, AppTheme, ThemeChoice};
use crate::shell::{Shell, ShellState};
use crate::workspace::Page;

/// 첫 화면(백엔드 확인)을 기다리는 시간.
const READY_TIMEOUT: Duration = Duration::from_secs(60);
/// 요소 목록 답의 줄 수 한도(답이 너무 길어지지 않게).
const MAX_LINES: usize = 600;

pub fn serve(main: AnyWindowHandle, shell: Entity<Shell>, cx: &mut App) {
    let (tx, rx) = async_channel::unbounded::<String>();
    std::thread::spawn(move || {
        use std::io::BufRead as _;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send_blocking(line).is_err() {
                break;
            }
        }
        // 표준 입력이 닫혔다: 점검기가 끝났다. 받는 쪽이 끝을 알도록 보내는 쪽을 버린다.
    });

    cx.spawn(async move |cx| {
        // 백엔드 확인이 끝나 첫 화면이 나올 때까지(문제 화면이어도) 기다린다.
        let started = std::time::Instant::now();
        while started.elapsed() < READY_TIMEOUT {
            let checking = cx.update(|cx| matches!(shell.read(cx).state, ShellState::Checking));
            if !checking {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        settle(cx, main).await;
        emit(&json!({ "event": "ready" }));

        while let Ok(line) = rx.recv().await {
            let request: Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(e) => {
                    emit(&json!({ "id": Value::Null, "ok": false, "error": format!("bad request: {e}") }));
                    continue;
                }
            };
            let id = request["id"].clone();
            let cmd = request["cmd"].as_str().unwrap_or_default().to_string();
            let args = request.get("args").cloned().unwrap_or(json!({}));
            let reply = match handle(&cmd, &args, main, &shell, cx).await {
                Ok(Reply { text, image }) => {
                    let mut reply = json!({ "id": id, "ok": true, "text": text });
                    if let Some(image) = image {
                        reply["image"] = Value::String(image);
                    }
                    reply
                }
                Err(error) => json!({ "id": id, "ok": false, "error": error }),
            };
            emit(&reply);
            if cmd == "quit" {
                break;
            }
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn emit(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

struct Reply {
    text: String,
    image: Option<String>,
}

impl Reply {
    fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            image: None,
        }
    }
}

type Result<T> = std::result::Result<T, String>;

async fn handle(
    cmd: &str,
    args: &Value,
    main: AnyWindowHandle,
    shell: &Entity<Shell>,
    cx: &mut AsyncApp,
) -> Result<Reply> {
    match cmd {
        "quit" => Ok(Reply::text("bye")),
        "windows" => windows(main, cx).map(Reply::text),
        "file_dialog" => file_dialog(args).map(Reply::text),
        "screenshot" => {
            let window = pick_window(args, main, cx)?;
            settle(cx, window).await;
            screenshot(window, args["scale"].as_f64().unwrap_or(1.0), cx)
        }
        "snapshot" => {
            let window = pick_window(args, main, cx)?;
            settle(cx, window).await;
            on_window(cx, window, |window, _| snapshot(window, args)).map(Reply::text)
        }
        "click" | "hover" => {
            let window = pick_window(args, main, cx)?;
            // 앞선 동작의 결과(닫힌 대화 상자 등)가 다음 프레임에 그려진 뒤 대상을 찾는다.
            settle(cx, window).await;
            let summary = on_window(cx, window, |window, cx| {
                let (point, what) = target(window, args, cmd == "hover")?;
                match (cmd, args["button"].as_str().unwrap_or("left")) {
                    ("hover", _) => {
                        pointer_move(window, point, cx);
                        Ok(format!("hovered {what}"))
                    }
                    (_, "right") => {
                        click(window, point, MouseButton::Right, 1, cx);
                        Ok(format!("right-clicked {what}"))
                    }
                    (_, "double") => {
                        click(window, point, MouseButton::Left, 1, cx);
                        click(window, point, MouseButton::Left, 2, cx);
                        Ok(format!("double-clicked {what}"))
                    }
                    (_, "left") => {
                        click(window, point, MouseButton::Left, 1, cx);
                        Ok(format!("clicked {what}"))
                    }
                    (_, other) => Err(format!("unknown button `{other}`")),
                }
            })?;
            settle(cx, window).await;
            Ok(Reply::text(summary))
        }
        "drag" => {
            let window = pick_window(args, main, cx)?;
            settle(cx, window).await;
            let (dx, dy) = (
                args["dx"].as_f64().unwrap_or(0.) as f32,
                args["dy"].as_f64().unwrap_or(0.) as f32,
            );
            if dx == 0. && dy == 0. {
                return Err("give `dx` and/or `dy` (how far to drag)".into());
            }
            let summary = on_window(cx, window, |window, cx| {
                let (from, what) = target(window, args, false)?;
                drag(window, from, gpui_kit::point(px(dx), px(dy)), cx);
                Ok(format!("dragged {what} by ({dx}, {dy})"))
            })?;
            settle(cx, window).await;
            Ok(Reply::text(summary))
        }
        "type_text" => {
            let window = pick_window(args, main, cx)?;
            // 앞선 동작의 결과(닫힌 대화 상자 등)가 다음 프레임에 그려진 뒤 대상을 찾는다.
            settle(cx, window).await;
            let text = args["text"]
                .as_str()
                .ok_or("`text` is required")?
                .to_string();
            let summary = on_window(cx, window, |window, cx| {
                let mut what = "the focused element".to_string();
                if args.get("id").is_some() || args.get("x").is_some() {
                    let (point, target) = target(window, args, false)?;
                    click(window, point, MouseButton::Left, 1, cx);
                    what = target;
                }
                if args["clear"].as_bool().unwrap_or(false) {
                    window.press("ctrl-a", cx);
                    window.press("backspace", cx);
                }
                window.input(&text, cx);
                Ok(format!("typed {} chars into {what}", text.chars().count()))
            })?;
            settle(cx, window).await;
            Ok(Reply::text(summary))
        }
        "press_key" => {
            let window = pick_window(args, main, cx)?;
            let key = args["key"].as_str().ok_or("`key` is required")?.to_string();
            on_window(cx, window, |window, cx| {
                window.press(&key, cx);
                Ok(())
            })?;
            settle(cx, window).await;
            Ok(Reply::text(format!("pressed {key}")))
        }
        "scroll" => {
            let window = pick_window(args, main, cx)?;
            // 앞선 동작의 결과(닫힌 대화 상자 등)가 다음 프레임에 그려진 뒤 대상을 찾는다.
            settle(cx, window).await;
            let (dx, dy) = (
                args["dx"].as_f64().unwrap_or(0.) as f32,
                args["dy"].as_f64().unwrap_or(0.) as f32,
            );
            let summary = on_window(cx, window, |window, cx| {
                let (point, what) = target(window, args, false)?;
                window.render_frame(cx);
                window.dispatch_event(
                    ScrollEvent {
                        position: point,
                        // 휠을 내리면(dy > 0) 내용이 위로 간다: GPUI 델타는 반대 부호.
                        delta: ScrollDelta::Pixels(gpui_kit::point(px(-dx), px(-dy))),
                        modifiers: window.modifiers(),
                        touch_phase: TouchPhase::Moved,
                        source: ScrollSource::Pointer,
                    }
                    .to_platform_input(),
                    cx,
                );
                Ok(format!("scrolled ({dx}, {dy}) over {what}"))
            })?;
            settle(cx, window).await;
            Ok(Reply::text(summary))
        }
        "navigate" => {
            let name = args["page"].as_str().ok_or("`page` is required")?;
            let page = page(name)?;
            let workspace = cx
                .update(|cx| match &shell.read(cx).state {
                    ShellState::Ready(w) => Some(w.clone()),
                    _ => None,
                })
                .ok_or("the app is not on its main screen (still checking, or showing a problem screen)")?;
            cx.update_window(main, |_, window, cx| {
                workspace.update(cx, |w, cx| w.show(page, window, cx))
            })
            .map_err(|e| e.to_string())?;
            settle(cx, main).await;
            Ok(Reply::text(format!("opened {name}")))
        }
        "resize" => {
            let (w, h) = (
                args["width"].as_f64().ok_or("`width` is required")? as f32,
                args["height"].as_f64().ok_or("`height` is required")? as f32,
            );
            if !(400. ..=4000.).contains(&w) || !(300. ..=3000.).contains(&h) {
                return Err("size out of range".into());
            }
            // 파일·터미널 창도 크기를 바꿀 수 있게 `window` 번호를 따른다(없으면 주 창).
            let target = pick_window(args, main, cx)?;
            cx.update_window(target, |_, window, _| window.resize(size(px(w), px(h))))
                .map_err(|e| e.to_string())?;
            // 창 크기 바뀜은 플랫폼을 한 번 돌아 들어온다.
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            settle(cx, target).await;
            let now = on_window(cx, target, |window, _| Ok(window.viewport_size()))?;
            Ok(Reply::text(format!(
                "window content is now {}x{}",
                f32::from(now.width),
                f32::from(now.height)
            )))
        }
        "set_theme" => {
            // light·dark는 기본 라이트·다크, 그 밖에는 system이나 테마 이름(haven-light, dracula…).
            let id = args["theme"].as_str().unwrap_or("");
            let choice = ThemeChoice::from_id(id);
            if choice == ThemeChoice::System && id != "system" {
                let names: Vec<_> = AppTheme::ALL.iter().map(|t| t.id()).collect();
                return Err(format!(
                    "`theme` must be light, dark, system or one of: {}",
                    names.join(", ")
                ));
            }
            cx.update(|cx| {
                // 점검용 설정 폴더에 저장한다. 사이드바의 테마 단추도 이 값을 보인다.
                AppSettings::update(cx, |s| s.theme = choice);
                for window in cx.windows() {
                    let _ = window.update(cx, |_, window, cx| {
                        apply_theme(choice, Some(window), cx);
                        window.refresh();
                    });
                }
            });
            settle(cx, main).await;
            Ok(Reply::text(format!("theme {}", choice.id())))
        }
        "wait" => {
            let ms = args["ms"].as_u64().unwrap_or(500).min(30_000);
            cx.background_executor()
                .timer(Duration::from_millis(ms))
                .await;
            settle(cx, main).await;
            Ok(Reply::text(format!("waited {ms} ms")))
        }
        other => Err(format!("unknown command `{other}`")),
    }
}

fn page(name: &str) -> Result<Page> {
    Ok(match name {
        "containers" => Page::Containers,
        "images" => Page::Images,
        "volumes" => Page::Volumes,
        "networks" => Page::Networks,
        "ports" => Page::Ports,
        "activity" => Page::Activity,
        "transfers" => Page::Transfers,
        "usage" => Page::Usage,
        "settings" => Page::System,
        other => return Err(format!("unknown page `{other}`")),
    })
}

/// 창에서 할 일을 한다. 창이 닫혔으면 오류.
fn on_window<T>(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    f: impl FnOnce(&mut Window, &mut App) -> Result<T>,
) -> Result<T> {
    cx.update_window(window, |_, window, cx| f(window, cx))
        .map_err(|_| "that window is closed".to_string())?
}

/// 주 창을 먼저, 그다음 열린 순서로.
fn ordered_windows(main: AnyWindowHandle, cx: &mut AsyncApp) -> Vec<AnyWindowHandle> {
    let mut all = cx.update(|cx| cx.windows());
    all.retain(|w| *w != main);
    all.insert(0, main);
    all
}

fn pick_window(args: &Value, main: AnyWindowHandle, cx: &mut AsyncApp) -> Result<AnyWindowHandle> {
    match args["window"].as_u64() {
        None => Ok(main),
        Some(ix) => ordered_windows(main, cx)
            .get(ix as usize)
            .copied()
            .ok_or_else(|| format!("no window #{ix}; call `windows`")),
    }
}

fn windows(main: AnyWindowHandle, cx: &mut AsyncApp) -> Result<String> {
    let mut lines = Vec::new();
    for (ix, handle) in ordered_windows(main, cx).into_iter().enumerate() {
        if let Ok(line) = cx.update_window(handle, |_, window, _| {
            let size = window.viewport_size();
            let title = window.window_title();
            format!(
                "#{ix} {:?} {}x{}{}",
                if title.is_empty() {
                    "CELLAXON Haven Desktop".to_string()
                } else {
                    title
                },
                f32::from(size.width),
                f32::from(size.height),
                if ix == 0 { " (main)" } else { "" }
            )
        }) {
            lines.push(line);
        }
    }
    Ok(lines.join("\n"))
}

/// 백그라운드 작업이 화면에 닿고 그려지도록 잠깐 기다린 뒤 한 번 그린다.
async fn settle(cx: &mut AsyncApp, window: AnyWindowHandle) {
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    let _ = cx.update_window(window, |_, window, cx| window.render_frame(cx));
    cx.background_executor()
        .timer(Duration::from_millis(50))
        .await;
}

fn pointer_move(window: &mut Window, position: Point<Pixels>, cx: &mut App) {
    window.render_frame(cx);
    window.dispatch_event(
        MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: window.modifiers(),
        }
        .to_platform_input(),
        cx,
    );
    window.render_frame(cx);
}

/// 파일 선택·저장 창의 답을 넣어 둔다(`paths` 또는 `cancel`). 아무것도 없으면 마지막 창이 무엇을
/// 물었고 어떻게 끝났는지 알린다.
fn file_dialog(args: &Value) -> Result<String> {
    let paths: Option<Vec<std::path::PathBuf>> = args["paths"].as_array().map(|list| {
        list.iter()
            .filter_map(Value::as_str)
            .map(std::path::PathBuf::from)
            // 상대 경로는 본보기 파일 폴더 기준(점검기는 점검용 폴더의 실제 위치를 모른다).
            .map(|p| match super::sample_files_dir() {
                Some(dir) if p.is_relative() => dir.join(p.to_string_lossy().replace('/', "\\")),
                _ => p,
            })
            .collect()
    });
    let cancel = args["cancel"].as_bool().unwrap_or(false);
    match (paths, cancel) {
        (Some(_), true) => Err("give `paths` or `cancel`, not both".into()),
        (Some(paths), false) if paths.is_empty() => Err("`paths` is empty".into()),
        (Some(paths), false) => {
            let queued = super::queue_file_answer(Some(paths));
            Ok(format!(
                "queued; the next file dialog gets it ({queued} waiting)"
            ))
        }
        (None, true) => {
            let queued = super::queue_file_answer(None);
            Ok(format!("queued a cancel ({queued} waiting)"))
        }
        (None, false) => {
            let (last, waiting) = super::file_prompt_status();
            Ok(format!(
                "last file dialog: {}; {waiting} answer(s) waiting",
                last.unwrap_or_else(|| "none yet".into())
            ))
        }
    }
}

/// 왼쪽 단추를 누른 채 `from`에서 `delta`만큼 여러 걸음으로 옮긴 뒤 뗀다(끌기 시작 문턱을 넘도록
/// 걸음마다 움직임 이벤트를 보낸다).
fn drag(window: &mut Window, from: Point<Pixels>, delta: Point<Pixels>, cx: &mut App) {
    const STEPS: usize = 12;
    pointer_move(window, from, cx);
    let modifiers = window.modifiers();
    window.dispatch_event(
        MouseDownEvent {
            button: MouseButton::Left,
            position: from,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        cx,
    );
    window.render_frame(cx);
    let mut at = from;
    for step in 1..=STEPS {
        let t = step as f32 / STEPS as f32;
        at = gpui_kit::point(from.x + delta.x * t, from.y + delta.y * t);
        window.dispatch_event(
            MouseMoveEvent {
                position: at,
                pressed_button: Some(MouseButton::Left),
                modifiers,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
    }
    window.dispatch_event(
        MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers,
            click_count: 1,
        }
        .to_platform_input(),
        cx,
    );
    window.render_frame(cx);
}

fn click(
    window: &mut Window,
    position: Point<Pixels>,
    button: MouseButton,
    click_count: usize,
    cx: &mut App,
) {
    pointer_move(window, position, cx);
    let modifiers = window.modifiers();
    window.dispatch_event(
        MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        }
        .to_platform_input(),
        cx,
    );
    window.render_frame(cx);
    window.dispatch_event(
        MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        }
        .to_platform_input(),
        cx,
    );
    window.render_frame(cx);
}

fn segment(id: &ElementId) -> String {
    match id {
        // GPUI Kit은 표 칸의 행과 열을 수 하나로 합친다(위 32비트가 행). 읽고 쓰기 쉽게 푼다.
        ElementId::NamedInteger(name, n) if name == "table-cell" => {
            format!("table-cell-{}:{}", n >> 32, n & u64::from(u32::MAX))
        }
        _ => id.to_string(),
    }
}

/// 요소 경로를 읽기 좋게: `id (in 조상/조상)`. 뷰 ID, 코드 위치(소스 경로), 컴포넌트 타입 이름
/// (`gpui_component::…`), 창 틀처럼 모든 요소에 붙는 칸은 뺀다. 조상은 가까운 셋까지.
fn path_text(path: &[ElementId]) -> String {
    let Some((last, ancestors)) = path.split_last() else {
        return String::new();
    };
    let ancestors: Vec<String> = ancestors
        .iter()
        .filter(|id| !matches!(id, ElementId::View(_) | ElementId::CodeLocation(_)))
        .map(segment)
        // 소스 위치로 만든 ID(`…\dialog.rs:830:66-area`)는 사용자 경로가 들어 있고 뜻도 없다.
        .filter(|s| {
            !s.contains("::")
                && !s.contains(".rs:")
                && !matches!(s.as_str(), "window-backdrop" | "root")
        })
        .collect();
    let near = &ancestors[ancestors.len().saturating_sub(3)..];
    let last = segment(last);
    let last = if last.contains(".rs:") {
        "(unnamed)".to_string()
    } else {
        last
    };
    if near.is_empty() {
        last
    } else {
        format!("{last} (in {})", near.join("/"))
    }
}

fn in_scope(element: &ElementSnapshot, scope: Option<&str>) -> bool {
    match scope {
        None => true,
        Some(scope) => {
            let path = element.path();
            path[..path.len().saturating_sub(1)]
                .iter()
                .any(|id| segment(id) == scope)
        }
    }
}

/// 맨 위에 열린 대화 상자의 경로 칸(`dialog-instance-N` 가운데 N이 가장 큰 것). 없으면 `None`.
fn top_dialog<'a>(paths: impl IntoIterator<Item = &'a [ElementId]>) -> Option<String> {
    paths
        .into_iter()
        .flat_map(|path| path.iter().map(segment))
        .filter_map(|s| {
            let n: u64 = s.strip_prefix("dialog-instance-")?.parse().ok()?;
            Some((n, s))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, s)| s)
}

/// 열린 대화 상자 뒤에 가려진 요소인가. 그 대화 상자 안이나 위에 뜨는 팝오버(메뉴·고르기)는 아니다.
fn covered(path: &[ElementId], top: Option<&str>) -> bool {
    let Some(top) = top else {
        return false;
    };
    !path
        .iter()
        .map(segment)
        .any(|s| s == top || s.starts_with("popover"))
}

/// `id`(+`scope`, `index`) 또는 `x`,`y`로 가리킨 곳의 좌표와 설명. `allow_disabled`면 비활성 요소도
/// 가리킨다(왜 못 쓰는지 알려 주는 툴팁을 보려고 올려 두는 `hover`).
fn target(
    window: &mut Window,
    args: &Value,
    allow_disabled: bool,
) -> Result<(Point<Pixels>, String)> {
    if let (Some(x), Some(y)) = (args["x"].as_f64(), args["y"].as_f64()) {
        return Ok((point(px(x as f32), px(y as f32)), format!("({x}, {y})")));
    }
    let id = args["id"]
        .as_str()
        .ok_or("give `id` (from `snapshot`) or `x` and `y`")?;
    let scope = args["scope"].as_str();
    let all = observation::snapshots(window);
    let top = top_dialog(all.iter().map(|e| e.path()));
    let mut matches: Vec<ElementSnapshot> = all
        .into_iter()
        .filter(|e| e.path().last().is_some_and(|last| segment(last) == id))
        .filter(|e| in_scope(e, scope))
        .collect();
    // 보이는 것을 먼저, 위에서 아래로.
    matches.sort_by(|a, b| {
        b.visible()
            .cmp(&a.visible())
            .then(
                a.bounds()
                    .origin
                    .y
                    .partial_cmp(&b.bounds().origin.y)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(
                a.bounds()
                    .origin
                    .x
                    .partial_cmp(&b.bounds().origin.x)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    let describe = |e: &ElementSnapshot| {
        let b = e.bounds();
        format!(
            "{} @{:.0},{:.0} {:.0}x{:.0}{}",
            path_text(e.path()),
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height),
            if e.visible() { "" } else { " (hidden)" }
        )
    };
    let chosen = match args["index"].as_u64() {
        Some(ix) => matches.get(ix as usize).ok_or_else(|| {
            format!("`{id}` has {} match(es); index {ix} is out of range", matches.len())
        })?,
        None => match matches.as_slice() {
            [] => {
                return Err(format!(
                    "no element with id `{id}`{}. Call `snapshot` to see ids, or click by x/y from a screenshot.",
                    scope.map(|s| format!(" inside `{s}`")).unwrap_or_default()
                ))
            }
            [one] => one,
            many => {
                return Err(format!(
                    "`{id}` matches {} elements; pass `index` or `scope`:\n{}",
                    many.len(),
                    many.iter()
                        .enumerate()
                        .map(|(i, e)| format!("  [{i}] {}", describe(e)))
                        .collect::<Vec<_>>()
                        .join("\n")
                ))
            }
        },
    };
    if covered(chosen.path(), top.as_deref()) {
        return Err(format!(
            "`{id}` is behind the open dialog ({}). Finish or close the dialog first (e.g. press_key escape).",
            describe(chosen)
        ));
    }
    if !chosen.visible() {
        return Err(format!(
            "`{id}` is outside the visible area ({}). Scroll it into view first.",
            describe(chosen)
        ));
    }
    if !allow_disabled && chosen.disabled() == Some(true) {
        return Err(format!("`{id}` is disabled ({})", describe(chosen)));
    }
    Ok((chosen.bounds().center(), describe(chosen)))
}

fn snapshot(window: &mut Window, args: &Value) -> Result<String> {
    let scope = args["scope"].as_str();
    let include_hidden = args["include_hidden"].as_bool().unwrap_or(false);
    let with_text = args["text"].as_bool().unwrap_or(true);
    let size = window.viewport_size();
    let mut lines = vec![format!(
        "window {:?} {}x{} (logical px; screenshots use the same coordinates)",
        window.window_title(),
        f32::from(size.width),
        f32::from(size.height)
    )];
    lines.push(
        "## elements: id (in nearest ancestor ids) role \"label\" =value [states] @x,y wxh".into(),
    );
    let mut elements = observation::snapshots(window);
    // 대화 상자가 열려 있으면 그 뒤의 요소는 누를 수 없으니 빼고(`include_hidden`이면 표시만).
    let top = top_dialog(elements.iter().map(|e| e.path()));
    elements.sort_by(|a, b| {
        a.bounds()
            .origin
            .y
            .partial_cmp(&b.bounds().origin.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.bounds()
                    .origin
                    .x
                    .partial_cmp(&b.bounds().origin.x)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    for e in elements
        .iter()
        .filter(|e| include_hidden || (e.visible() && !covered(e.path(), top.as_deref())))
        .filter(|e| in_scope(e, scope))
    {
        let mut states = Vec::new();
        for (flag, name) in [
            (e.checked(), "checked"),
            (e.selected(), "selected"),
            (e.expanded(), "expanded"),
            (e.disabled(), "disabled"),
            (focused(e), "focused"),
        ] {
            if flag == Some(true) {
                states.push(name);
            }
        }
        if !e.visible() {
            states.push("hidden");
        }
        if covered(e.path(), top.as_deref()) {
            states.push("behind-dialog");
        }
        let b = e.bounds();
        let mut line = path_text(e.path());
        if let Some(role) = e.role() {
            line.push_str(&format!(" {role:?}"));
        }
        if let Some(label) = e.label().filter(|l| !l.is_empty()) {
            line.push_str(&format!(" {label:?}"));
        }
        if let Some(value) = e.value().filter(|v| !v.is_empty()) {
            line.push_str(&format!(" ={value:?}"));
        }
        if let Some(placeholder) = e.placeholder().filter(|v| !v.is_empty()) {
            line.push_str(&format!(" placeholder={placeholder:?}"));
        }
        if !states.is_empty() {
            line.push_str(&format!(" [{}]", states.join(",")));
        }
        line.push_str(&format!(
            " @{:.0},{:.0} {:.0}x{:.0}",
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height)
        ));
        lines.push(line);
    }
    if with_text {
        lines.push("## text: \"text\" @x,y".into());
        for t in observation::texts(window)
            .iter()
            .filter(|t| include_hidden || t.visible())
            .filter(|t| !t.is_alternative())
        {
            let b = t.bounds();
            lines.push(format!(
                "{:?} @{:.0},{:.0}",
                t.text(),
                f32::from(b.origin.x),
                f32::from(b.origin.y)
            ));
        }
    }
    if lines.len() > MAX_LINES {
        let more = lines.len() - MAX_LINES;
        lines.truncate(MAX_LINES);
        lines.push(format!("… {more} more lines; narrow with `scope`"));
    }
    Ok(lines.join("\n"))
}

/// 초점 상태. 초점을 받는 요소가 `.test_support().track_focus(..)`로 등록되지 않았으면 GPUI Kit이
/// 패닉하므로, 점검 중 앱이 죽지 않게 받아 내고 알 수 없음으로 둔다(앱 쪽 등록을 고칠 일이다).
fn focused(e: &ElementSnapshot) -> Option<bool> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.focused())).unwrap_or_else(|_| {
        eprintln!(
            "automation: focus binding missing for {}",
            path_text(e.path())
        );
        None
    })
}

/// 지금 창을 PNG로. 기본은 논리 픽셀 크기로 줄여 스크린샷 좌표가 곧 클릭 좌표가 되게 한다.
fn screenshot(window: AnyWindowHandle, scale: f64, cx: &mut AsyncApp) -> Result<Reply> {
    let scale = scale.clamp(0.25, 1.0) as f32;
    let (image, logical) = cx
        .update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window
                .render_to_image()
                .map(|image| (image, window.viewport_size()))
        })
        .map_err(|_| "that window is closed".to_string())?
        .map_err(|e| format!("couldn't capture the window: {e:#}"))?;
    let (w, h) = (
        (f32::from(logical.width) * scale).round().max(1.) as u32,
        (f32::from(logical.height) * scale).round().max(1.) as u32,
    );
    let image = if (w, h) == image.dimensions() {
        image
    } else {
        image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle)
    };
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| format!("couldn't encode PNG: {e}"))?;
    Ok(Reply {
        text: format!(
            "{w}x{h} PNG (window {}x{} logical px{})",
            f32::from(logical.width),
            f32::from(logical.height),
            if scale < 1.0 {
                format!(
                    "; image scaled by {scale}, multiply by {:.2} to get click coordinates",
                    1.0 / scale
                )
            } else {
                String::new()
            }
        ),
        image: Some(base64(&png)),
    })
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        // 세 바이트를 24비트로 모은다(모자라는 바이트는 0).
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[::core::prelude::v1::test]
    fn table_cells_are_named_by_row_and_column() {
        let cell = |n: u64| super::segment(&gpui_kit::ElementId::from(("table-cell", n)));
        assert_eq!(cell(1), "table-cell-0:1");
        assert_eq!(cell((3 << 32) | 2), "table-cell-3:2");
    }

    #[::core::prelude::v1::test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(super::base64(&[0xfb, 0xff]), "+/8=");
    }

    #[::core::prelude::v1::test]
    fn paths_keep_ids_and_drop_noise() {
        use gpui_kit::ElementId;
        let name = |s: &str| ElementId::Name(s.to_string().into());
        let path = [
            name("gpui_component::window_border::WindowBorder"),
            name("window-backdrop"),
            name("root"),
            name(r"C:\Users\me\src\dialog.rs:830:66-area"),
            name("dialog-0"),
            name("surface"),
            name("row-3"),
            name("volume-name"),
        ];
        assert_eq!(
            super::path_text(&path),
            "volume-name (in dialog-0/surface/row-3)"
        );
        assert_eq!(super::path_text(&[name("nav-images")]), "nav-images");
    }

    #[::core::prelude::v1::test]
    fn elements_behind_the_top_dialog_are_covered() {
        use gpui_kit::ElementId;
        let name = |s: &str| ElementId::Name(s.to_string().into());
        let nav = vec![name("root"), name("nav-images")];
        let first = vec![name("dialog-instance-0"), name("dialog"), name("ok")];
        let second = vec![name("dialog-instance-6"), name("dialog"), name("ok")];
        let menu = vec![name("popover:dropdown-menu:x"), name("0")];
        assert_eq!(super::top_dialog([nav.as_slice()]), None);
        assert!(!super::covered(&nav, None));
        let top = super::top_dialog([nav.as_slice(), first.as_slice(), second.as_slice()]);
        assert_eq!(top.as_deref(), Some("dialog-instance-6"));
        assert!(super::covered(&nav, top.as_deref()));
        assert!(super::covered(&first, top.as_deref()));
        assert!(!super::covered(&second, top.as_deref()));
        assert!(!super::covered(&menu, top.as_deref()));
    }

    #[::core::prelude::v1::test]
    fn pages_by_name() {
        assert!(super::page("settings").is_ok());
        assert!(super::page("nope").is_err());
    }
}
