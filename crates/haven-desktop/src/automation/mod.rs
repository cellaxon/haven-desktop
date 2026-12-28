//! 자동 점검 모드(`--automation`, `automation` 기능으로 빌드했을 때만).
//!
//! `haven-mcp`가 이 모드로 앱을 띄운다. 표준 입력으로 받은 JSON 줄 명령(스크린샷, 요소 목록,
//! 클릭, 입력…)을 GUI 스레드에서 실행하고 표준 출력에 JSON 줄로 답한다([`commands`]).
//! 화면 조작(Computer Use) 없이도 다른 에이전트가 앱을 점검할 수 있게 하려는 것이다.
//!
//! 사용자가 쓰는 앱과 섞이지 않게:
//! - 설정·로그·전송 기록은 `HAVEN_AUTOMATION_HOME` 아래에 따로 둔다([`crate::dist`]).
//! - 한 번에 하나만 뜨게 하는 잠금, 트레이, Windows 알림, 자동 시작은 쓰지 않는다.
//! - 기본 백엔드는 메모리 안의 본보기 자료(`fake`)다. 실제 wslc·Docker(`real`)는 MCP 서버가
//!   허락했을 때만 띄운다.
//!
//! 배포 빌드(Store, zip)는 이 기능 없이 빌드하므로 이 코드도, GPUI 시험 지원도 들어가지 않는다.

mod commands;

use std::sync::Arc;

use gpui_kit::*;
use wslc_core::{diag, Wslc};

use crate::settings::{self, apply_theme, AppSettings, SettingsFile, ThemeChoice};
use crate::shell::{AppConfig, Shell};

/// 명령줄에 `--automation`이 있는가.
pub fn requested() -> bool {
    std::env::args().any(|a| a == "--automation")
}

/// 점검용 설정·로그 폴더(`HAVEN_AUTOMATION_HOME`). 자동 점검 모드가 아니면 `None`.
pub fn home() -> Option<std::path::PathBuf> {
    if !requested() {
        return None;
    }
    std::env::var_os("HAVEN_AUTOMATION_HOME").map(std::path::PathBuf::from)
}

/// `file_dialog` 명령으로 넣어 둔 파일 선택 창의 답(앞에서부터 쓴다). `None`은 취소.
static FILE_ANSWERS: std::sync::Mutex<std::collections::VecDeque<Option<Vec<std::path::PathBuf>>>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
/// 마지막으로 열려던 파일 선택 창(무엇을 물었는지, 답했는지).
static LAST_FILE_PROMPT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 파일 선택 창 대신 넣어 둔 답을 하나 꺼낸다. 없으면 취소(`None`).
pub fn take_file_answer(what: &str) -> Option<Vec<std::path::PathBuf>> {
    let answer = FILE_ANSWERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pop_front();
    let outcome = match &answer {
        Some(Some(paths)) => format!(
            "answered with {}",
            paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Some(None) => "cancelled (queued)".to_string(),
        None => "cancelled: nothing queued with file_dialog".to_string(),
    };
    *LAST_FILE_PROMPT.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(format!("{what} -> {outcome}"));
    answer.flatten()
}

/// 다음 파일 선택 창의 답을 넣어 둔다.
fn queue_file_answer(answer: Option<Vec<std::path::PathBuf>>) -> usize {
    let mut queue = FILE_ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    queue.push_back(answer);
    queue.len()
}

/// 마지막 파일 선택 창과 아직 쓰지 않은 답 수.
fn file_prompt_status() -> (Option<String>, usize) {
    (
        LAST_FILE_PROMPT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
        FILE_ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).len(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackendKind {
    Fake,
    Real,
}

struct Options {
    backend: BackendKind,
    theme: ThemeChoice,
    size: (f32, f32),
    visible: bool,
    /// 실제 백엔드에서 함께 다룰 배포판 Docker Engine(쉼표로 나눔).
    docker_distros: Vec<String>,
}

impl Options {
    fn from_env() -> Self {
        let var = |key: &str| std::env::var(key).unwrap_or_default();
        let size = var("HAVEN_AUTOMATION_SIZE")
            .split_once('x')
            .and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)))
            .unwrap_or((1280., 800.));
        Self {
            backend: if var("HAVEN_AUTOMATION_BACKEND") == "real" {
                BackendKind::Real
            } else {
                BackendKind::Fake
            },
            // light·dark(기본 테마)나 테마 이름. 없거나 모르면 기본 라이트.
            theme: match ThemeChoice::from_id(&var("HAVEN_AUTOMATION_THEME")) {
                ThemeChoice::System => ThemeChoice::Fixed(crate::settings::AppTheme::HavenLight),
                fixed => fixed,
            },
            size,
            visible: var("HAVEN_AUTOMATION_VISIBLE") != "0",
            docker_distros: var("HAVEN_AUTOMATION_DOCKER_DISTROS")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
        }
    }
}

/// 본보기 자료 모드에서 파일 창·저장 창이 처음 여는 Windows 폴더(점검용 폴더 안의 본보기 파일).
static SAMPLE_FILES: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// 본보기 자료 모드면 그 폴더. 사용자의 다운로드 폴더(실제 개인 파일)가 화면에 나오지 않게 한다.
pub fn sample_files_dir() -> Option<std::path::PathBuf> {
    SAMPLE_FILES.get().cloned()
}

/// 점검용 폴더에 본보기 파일을 만든다(이미 있으면 그대로 둔다).
fn prepare_sample_files() {
    let Some(home) = home() else {
        return;
    };
    let dir = home.join("files");
    let samples: [(&str, &str); 4] = [
        ("hosts", "127.0.0.1 localhost\n"),
        (
            "nginx/default.conf",
            "server {\n    listen 80;\n    root /usr/share/nginx/html;\n}\n",
        ),
        ("site/index.html", "<h1>Hello</h1>\n"),
        (
            "compose/compose.yaml",
            "services:\n  web:\n    image: nginx:1.27\n    ports:\n      - \"8080:80\"\n    depends_on:\n      - db\n  db:\n    image: postgres:17-alpine\n    environment:\n      POSTGRES_PASSWORD: example\n",
        ),
    ];
    for (name, text) in samples {
        let path = dir.join(name);
        if path.exists() {
            continue;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, text);
    }
    let _ = SAMPLE_FILES.set(dir);
}

/// 본보기 자료 모드의 wslc 설정 파일·세션: 점검용 폴더 안. 사용자의 실제 `settings.yaml`과
/// 세션 디스크를 읽거나 쓰지 않고, 화면에 사용자 이름·경로가 나오지 않게 한다.
fn sample_wslc_location() -> crate::usage_view::WslcLocation {
    let settings = home().map(|home| {
        let dir = home.join("wslc");
        let path = dir.join("settings.yaml");
        if !path.exists() {
            // 저장 위치는 만들지 않는 중립 경로다(읽기만 하므로 디스크 파일이 없다고 나온다).
            // 점검용 폴더는 사용자 폴더 아래라 화면에 사용자 이름이 나오므로 쓰지 않는다.
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&path, "session:\n  storagePath: \"C:\\haven-sample\"\n");
        }
        path
    });
    crate::usage_view::WslcLocation {
        settings,
        session: Some("wslc-cli-me".into()),
    }
}

/// 자동 점검 모드로 앱을 돌린다. 표준 입력이 닫히면(점검기가 끝나면) 앱도 끝난다.
pub fn run() {
    let options = Options::from_env();
    if let Some(path) = settings::log_path() {
        let _ = diag::init(&path);
    }
    diag::install_panic_hook();
    diag::info(&format!(
        "haven-desktop {} 자동 점검 모드 시작 (백엔드: {:?})",
        env!("CARGO_PKG_VERSION"),
        options.backend
    ));

    application()
        .with_assets(crate::style::AppAssets)
        .run(move |cx| {
            init(cx);
            AppSettings::init(settings::settings_path().map(SettingsFile::new), cx);
            crate::terminal::look::register_bundled_font(cx);
            crate::terminal::look::fall_back_if_missing(cx);
            crate::transfers::Transfers::init(
                settings::local_data_dir().map(|d| d.join("transfers.jsonl")),
                None,
                cx,
            );
            // 언어는 HAVEN_DESKTOP_LANG을 따른다(점검기가 정한다).
            let lang = wslc_core::i18n::init(None);
            diag::info(&format!("화면 언어: {}", lang.code()));
            AppSettings::update(cx, |s| s.theme = options.theme);
            apply_theme(options.theme, None, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let backend: Arc<dyn wslc_core::Backend> = match options.backend {
                BackendKind::Fake => {
                    let multi = crate::demo::engines();
                    crate::engines::install(multi.clone(), cx);
                    cx.set_global(crate::demo::distros());
                    cx.set_global(crate::image_updates::RegistryHttp(Arc::new(
                        crate::demo::Registry,
                    )));
                    cx.set_global(sample_wslc_location());
                    prepare_sample_files();
                    multi
                }
                BackendKind::Real => {
                    let multi = Arc::new(wslc_core::engine::Multi::new(Arc::new(Wslc::new())));
                    crate::engines::init(multi.clone(), &options.docker_distros, cx);
                    multi
                }
            };

            let (width, height) = options.size;
            let bounds = if options.visible {
                Bounds::centered(None, size(px(width), px(height)), cx)
            } else {
                // 화면 밖에 둔다. 그려지기는 하므로 스크린샷은 그대로 찍힌다.
                Bounds {
                    origin: point(px(-12000.), px(-12000.)),
                    size: size(px(width), px(height)),
                }
            };
            let window_options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: true,
                focus: options.visible,
                ..Default::default()
            };
            let opened = crate::window_frame::open(
                "CELLAXON Haven Desktop (automation)",
                window_options,
                cx,
                move |window, cx| {
                    cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
                },
            );
            let visible = options.visible;
            cx.spawn(async move |cx| {
                let opened = opened.await;
                cx.update(|cx| {
                    let (window, shell) = match opened {
                        Ok(opened) => opened,
                        Err(err) => {
                            // 점검기는 표준 출력이 닫히는 것으로 앱이 끝났음을 안다.
                            diag::warn(&format!("창을 열 수 없어 끝냄: {err}"));
                            cx.quit();
                            return;
                        }
                    };
                    if !visible {
                        // 화면 밖에 연 창은 Windows가 크기를 바꿔 놓는다. 요청한 크기로 다시 맞춘다.
                        let _ = window.update(cx, |_, window, _| {
                            window.resize(size(px(width), px(height)))
                        });
                    }
                    commands::serve(window, shell, cx);
                });
            })
            .detach();
        });
}
