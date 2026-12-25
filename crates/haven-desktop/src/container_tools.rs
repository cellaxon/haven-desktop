//! 컨테이너 상세의 "더 보기" 기능: 연결(attach)과 세션 Docker로 하는 일.
//!
//! wslc에 없는 명령(일시 중지, 프로세스, 바뀐 파일, 이미지로 만들기, 자원 제한 바꾸기, 이미지
//! 기록)은 세션 VM 안의 Docker로 한다([`wslc_core::session_docker`]). 문서에 없는 내부 구조라
//! 쓸 수 없으면 그렇다고 알린다.

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputState},
    ActiveTheme as _, WindowExt as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::session_docker as sd;
use wslc_core::tr;

use crate::store::{AppError, Store};
use crate::ui;

pub const COMMIT_NAME_ID: &str = "commit-name";
pub const COMMIT_MESSAGE_ID: &str = "commit-message";
pub const COMMIT_SUBMIT_ID: &str = "commit-submit";
pub const LIMITS_MEMORY_ID: &str = "limits-memory";
pub const LIMITS_CPUS_ID: &str = "limits-cpus";
pub const LIMITS_SUBMIT_ID: &str = "limits-submit";

/// 컨테이너의 주 프로세스에 연결하는 터미널 창을 연다. 창을 닫아도 컨테이너는 계속 돈다.
pub fn attach(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    let (name, backend) = {
        let s = store.read(cx);
        (s.display_name(id), s.backend())
    };
    let title = tr!("{name} (연결)", "{name} (attached)");
    match backend.attach_command(id) {
        Ok(command) => crate::terminal::open_or_notify(&title, name, command, window, cx),
        Err(err) => ui::notify_error(
            window,
            cx,
            crate::terminal::open_failed(&name),
            &AppError::from(err),
        ),
    }
}

/// 세션 Docker 명령을 뒤에서 실행하고, 끝나면 `done`에 결과를 넘긴다.
fn run(
    store: &Entity<Store>,
    args: Vec<String>,
    window: &mut Window,
    cx: &mut App,
    done: impl FnOnce(Result<String, AppError>, &mut Window, &mut App) + 'static,
) {
    let backend = store.read(cx).backend();
    run_with(backend, args, window, cx, done);
}

fn run_with(
    backend: std::sync::Arc<dyn wslc_core::Backend>,
    args: Vec<String>,
    window: &mut Window,
    cx: &mut App,
    done: impl FnOnce(Result<String, AppError>, &mut Window, &mut App) + 'static,
) {
    let task = cx
        .background_executor()
        .spawn(async move { backend.session_docker(&args).map_err(AppError::from) });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            cx.update(|window, cx| done(result, window, cx)).ok();
        })
        .detach();
}

/// 일시 중지하거나 다시 계속한다. 끝나면 목록을 다시 읽는다.
pub fn toggle_pause(
    store: &Entity<Store>,
    id: &str,
    paused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let args = if paused {
        sd::unpause_args(id)
    } else {
        sd::pause_args(id)
    };
    let s = store.clone();
    run(store, args, window, cx, move |result, window, cx| {
        match result {
            Ok(_) => {}
            Err(err) => ui::notify_error(
                window,
                cx,
                if paused {
                    tr("다시 계속하지 못했습니다", "Couldn't resume")
                } else {
                    tr("일시 중지하지 못했습니다", "Couldn't pause")
                },
                &err,
            ),
        }
        s.update(cx, |s, cx| s.refresh(cx));
    });
}

/// 컨테이너 안의 프로세스 목록(`docker top`).
pub fn show_processes(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    let name = store.read(cx).display_name(id);
    run(
        store,
        sd::top_args(id),
        window,
        cx,
        move |result, window, cx| match result {
            // 열로 나눠 보인다: 글 그대로면 공백으로 넓게 맞춘 열 때문에 명령이 창 밖으로 밀린다.
            Ok(text) => match sd::parse_top(&text) {
                Some((header, rows)) => ui::show_grid(
                    window,
                    cx,
                    tr!("{name}의 프로세스", "Processes in {name}"),
                    None,
                    Some(header.into_iter().map(Into::into).collect()),
                    rows.into_iter()
                        .map(|row| row.into_iter().map(ui::GridCell::new).collect())
                        .collect(),
                ),
                None => ui::show_table(
                    window,
                    cx,
                    tr!("{name}의 프로세스", "Processes in {name}"),
                    None,
                    text,
                ),
            },
            Err(err) => ui::notify_error(
                window,
                cx,
                tr("프로세스를 읽지 못했습니다", "Couldn't read the processes"),
                &err,
            ),
        },
    );
}

/// 이미지와 비교해 바뀐 파일(`docker diff`).
pub fn show_changes(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    let name = store.read(cx).display_name(id);
    run(
        store,
        sd::diff_args(id),
        window,
        cx,
        move |result, window, cx| match result {
            Ok(text) => {
                let changes = sd::parse_diff(&text);
                let summary = if changes.is_empty() {
                    tr(
                        "이미지와 달라진 파일이 없습니다.",
                        "No files differ from the image.",
                    )
                    .to_string()
                } else {
                    tr!(
                        "이미지와 달라진 항목 {}개 (볼륨 안 파일 제외)",
                        "{} changes from the image (files in volumes not included)",
                        changes.len()
                    )
                };
                // 추가는 초록, 삭제는 빨강(다른 화면의 상태 색과 같게), 변경은 기본색.
                let theme = cx.theme();
                let rows = changes
                    .iter()
                    .map(|c| {
                        let label = ui::GridCell::new(c.kind.label());
                        let label = match c.kind {
                            sd::ChangeKind::Added => label.color(theme.success),
                            sd::ChangeKind::Deleted => label.color(theme.danger),
                            sd::ChangeKind::Changed => label,
                        };
                        vec![label, ui::GridCell::new(c.path.clone())]
                    })
                    .collect();
                ui::show_grid(
                    window,
                    cx,
                    tr!("{name}의 바뀐 파일", "Changed files in {name}"),
                    Some(summary.into()),
                    None,
                    rows,
                )
            }
            Err(err) => ui::notify_error(
                window,
                cx,
                tr(
                    "바뀐 파일을 읽지 못했습니다",
                    "Couldn't read the changed files",
                ),
                &err,
            ),
        },
    );
}

/// 이미지 기록(층마다 만든 때, 크기, 명령).
pub fn show_history(
    backend: std::sync::Arc<dyn wslc_core::Backend>,
    image: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let image = image.to_string();
    let title = tr!("{image}의 기록", "History of {image}");
    run_with(
        backend,
        sd::history_args(&image),
        window,
        cx,
        move |result, window, cx| match result {
            Ok(text) => {
                // 크기는 앱의 다른 곳과 같은 꼴로(`221MB` → `210.8 MiB`).
                let rows: Vec<_> = sd::parse_history(&text)
                    .into_iter()
                    .map(|mut r| {
                        r.size = wslc_core::display_size(&r.size);
                        r
                    })
                    .collect();
                let header = vec![
                    tr("크기", "Size").into(),
                    tr("만든 때", "Created").into(),
                    tr("명령", "Command").into(),
                ];
                let rows = rows
                    .into_iter()
                    .map(|r| {
                        let command = r
                            .command
                            .replace("/bin/sh -c #(nop) ", "")
                            .trim_end_matches("# buildkit")
                            .trim_end()
                            .to_string();
                        vec![
                            ui::GridCell::new(r.size).right(),
                            ui::GridCell::new(r.created),
                            ui::GridCell::new(command),
                        ]
                    })
                    .collect();
                ui::show_grid(window, cx, title, None, Some(header), rows)
            }
            Err(err) => ui::notify_error(
                window,
                cx,
                tr(
                    "이미지 기록을 읽지 못했습니다",
                    "Couldn't read the image history",
                ),
                &err,
            ),
        },
    );
}

/// 컨테이너를 이미지로 만드는 대화 상자(`docker commit`).
pub fn open_commit(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    let name = store.read(cx).display_name(id);
    let suggestion = format!("{}:snapshot", name.to_ascii_lowercase());
    let reference = cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(tr("예: myapp:1.0", "e.g. myapp:1.0"));
        s.set_value(suggestion, window, cx);
        s
    });
    let message = cx.new(|cx| {
        InputState::new(window, cx).placeholder(tr(
            "설명(선택). 예: 설정을 마친 상태",
            "Note (optional). e.g. configured",
        ))
    });
    let (store, id) = (store.clone(), id.to_string());
    window.open_dialog(cx, move |dialog, _, cx| {
        let muted = cx.theme().muted_foreground;
        let (reference, message, store, id) =
            (reference.clone(), message.clone(), store.clone(), id.clone());
        let (r, m) = (reference.clone(), message.clone());
        dialog
            .title(crate::ui::dialog_title(tr("이미지로 만들기", "Save as image")))
            .width(px(480.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .child(div().text_xs().text_color(muted).child(tr(
                        "지금 파일 시스템과 설정으로 이미지를 만듭니다. 만드는 동안 컨테이너가 잠깐 멈춥니다. 볼륨 안의 데이터는 들어가지 않습니다.",
                        "Makes an image from the current filesystem and settings. The container pauses briefly. Data in volumes isn't included.",
                    )))
                    .child(div().text_xs().text_color(muted).child(tr("이미지 이름", "Image name")))
                    .child(Input::new(&r).id(COMMIT_NAME_ID))
                    .child(div().text_xs().text_color(muted).child(tr("설명", "Note")))
                    .child(Input::new(&m).id(COMMIT_MESSAGE_ID)),
            )
            .footer(
                DialogFooter::new()
                    .child(ui::footer_slot(
                        DialogClose::new().trigger(|b| b.label(tr("취소", "Cancel"))),
                    ))
                    .child(ui::footer_slot(DialogAction::new().child(
                        Button::new(COMMIT_SUBMIT_ID)
                            .primary()
                            .label(tr("만들기", "Create")),
                    ))),
            )
            .on_ok(move |_, window, cx| {
                let value = reference.read(cx).value().to_string();
                let image = match wslc_core::check_image_ref(&value) {
                    Ok(image) => image.to_string(),
                    Err(err) => {
                        ui::notify_error(
                            window,
                            cx,
                            tr("이미지 이름이 맞지 않습니다", "Not a valid image name"),
                            &AppError::from(wslc_core::Error::Cli {
                                code: None,
                                message: err.message,
                            }),
                        );
                        return false;
                    }
                };
                let note = message.read(cx).value().to_string();
                let args = sd::commit_args(&id, &image, &note);
                let s = store.clone();
                run(&store, args, window, cx, move |result, window, cx| match result {
                    Ok(_) => {
                        s.update(cx, |s, cx| {
                            s.image_activity += 1;
                            cx.notify();
                        });
                        ui::notify_success(
                            window,
                            cx,
                            tr!(
                                "이미지 {image}을(를) 만들었습니다. 이미지 화면에서 볼 수 있습니다.",
                                "Created image {image}. It's on the Images page."
                            ),
                        )
                    }
                    Err(err) => ui::notify_error(
                        window,
                        cx,
                        tr("이미지를 만들지 못했습니다", "Couldn't create the image"),
                        &err,
                    ),
                });
                true
            })
    });
}

/// 메모리·CPU 제한을 바꾸는 대화 상자(`docker update`). 다시 만들지 않고 바로 적용된다.
pub fn open_limits(
    store: &Entity<Store>,
    id: &str,
    current: (Option<String>, Option<String>),
    window: &mut Window,
    cx: &mut App,
) {
    let input =
        |placeholder: &'static str, value: Option<String>, window: &mut Window, cx: &mut App| {
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(placeholder);
                if let Some(v) = value {
                    s.set_value(v, window, cx);
                }
                s
            })
        };
    let memory = input(tr("예: 512m, 2g", "e.g. 512m, 2g"), current.0, window, cx);
    let cpus = input(tr("예: 0.5, 2", "e.g. 0.5, 2"), current.1, window, cx);
    let (store, id) = (store.clone(), id.to_string());
    window.open_dialog(cx, move |dialog, _, cx| {
        let muted = cx.theme().muted_foreground;
        let (memory, cpus, store, id) = (memory.clone(), cpus.clone(), store.clone(), id.clone());
        let (mi, ci) = (memory.clone(), cpus.clone());
        let label = move |text: &'static str| div().text_xs().text_color(muted).child(text);
        dialog
            .title(crate::ui::dialog_title(tr(
                "자원 제한 바꾸기",
                "Change resource limits",
            )))
            .width(px(440.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .child(div().text_xs().text_color(muted).child(tr(
                        "다시 만들지 않고 바로 적용됩니다. 비운 칸은 그대로 둡니다.",
                        "Applies right away without recreating. Empty fields are left as they are.",
                    )))
                    .child(label(tr("메모리 한도", "Memory limit")))
                    .child(Input::new(&mi).id(LIMITS_MEMORY_ID))
                    .child(label(tr("CPU 수", "CPUs")))
                    .child(Input::new(&ci).id(LIMITS_CPUS_ID)),
            )
            .footer(
                DialogFooter::new()
                    .child(ui::footer_slot(
                        DialogClose::new().trigger(|b| b.label(tr("취소", "Cancel"))),
                    ))
                    .child(ui::footer_slot(
                        DialogAction::new().child(
                            Button::new(LIMITS_SUBMIT_ID)
                                .primary()
                                .label(tr("바꾸기", "Change")),
                        ),
                    )),
            )
            .on_ok(move |_, window, cx| {
                let (m, c) = (
                    memory.read(cx).value().to_string(),
                    cpus.read(cx).value().to_string(),
                );
                let (m, c) = match sd::check_limits(&m, &c) {
                    Ok(v) => v,
                    Err(err) => {
                        ui::notify_error(
                            window,
                            cx,
                            tr("제한 값이 맞지 않습니다", "Not a valid limit"),
                            &AppError::from(wslc_core::Error::Cli {
                                code: None,
                                message: err.to_string(),
                            }),
                        );
                        return false;
                    }
                };
                let args = sd::update_args(&id, m.as_deref(), c.as_deref());
                let s = store.clone();
                run(&store, args, window, cx, move |result, window, cx| {
                    match result {
                        Ok(_) => ui::notify_success(
                            window,
                            cx,
                            tr("자원 제한을 바꿨습니다.", "Resource limits changed."),
                        ),
                        Err(err) => ui::notify_error(
                            window,
                            cx,
                            tr(
                                "자원 제한을 바꾸지 못했습니다",
                                "Couldn't change the limits",
                            ),
                            &err,
                        ),
                    }
                    s.update(cx, |s, cx| s.refresh(cx));
                });
                true
            })
    });
}

/// 같은 설정으로 다시 만드는 실행 양식을 연다. 컨테이너와 이미지 설정을 읽어 채운다.
pub fn open_recreate(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    let backend = store.read(cx).backend();
    let id = id.to_string();
    let read = {
        let (backend, id) = (backend.clone(), id.clone());
        cx.background_executor().spawn(async move {
            let detail = backend.inspect_container(&id)?;
            // 원본 JSON의 이미지에는 엔진 접두어가 없다. 같은 엔진의 이미지를 읽도록 붙인다.
            let image = crate::engines::qualify_for(
                wslc_core::engine::distro_of(&id),
                detail.raw["Config"]["Image"].as_str().unwrap_or_default(),
            );
            // 이미지가 없어졌어도 컨테이너 설정만으로 채운다(이미지 기본값을 빼지 못할 뿐).
            let image_json = backend
                .inspect_image(&image)
                .ok()
                .and_then(|text| serde_json::from_str::<Vec<serde_json::Value>>(&text).ok())
                .and_then(|v| v.into_iter().next());
            Ok::<_, wslc_core::Error>(wslc_core::recreate::from_inspect(
                &detail.raw,
                image_json.as_ref(),
            ))
        })
    };
    let store = store.clone();
    window
        .spawn(cx, async move |cx| {
            let result = read.await;
            cx.update(|window, cx| match result {
                Err(err) => ui::notify_error(
                    window,
                    cx,
                    tr("설정을 읽지 못했습니다", "Couldn't read the settings"),
                    &AppError::from(err),
                ),
                Ok(recreated) => {
                    let name = recreated.form.name.clone();
                    open_recreate_form(
                        &store,
                        &id,
                        recreated.form,
                        recreated.notes,
                        Some(name),
                        window,
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
}

/// 다시 만들기 양식을 띄운다. `original_name`이 있으면 지금 컨테이너가 있다(바꾸기 선택을 보인다).
fn open_recreate_form(
    store: &Entity<Store>,
    id: &str,
    values: wslc_core::RunForm,
    notes: Vec<String>,
    original_name: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let exists = original_name.is_some();
    let distro = wslc_core::engine::distro_of(id).map(str::to_string);
    let form = cx.new(|cx| {
        let mut view = crate::run_form::RunFormView::with_form(values, window, cx);
        if distro.is_some() {
            view = view.for_docker();
        }
        view.notes = notes;
        view.replace = exists.then_some(true);
        view.original_name = original_name;
        view
    });
    let (store, id) = (store.clone(), id.to_string());
    let on_run: crate::run_form::OnRun =
        std::rc::Rc::new(move |spec, values, replace, window, cx| {
            recreate(&store, &id, spec, values, replace && exists, window, cx)
        });
    let title = match distro {
        Some(d) => tr!(
            "같은 설정으로 다시 만들기 · Docker · {d}",
            "Recreate with the same settings · Docker · {d}"
        ),
        None => tr(
            "같은 설정으로 다시 만들기",
            "Recreate with the same settings",
        )
        .to_string(),
    };
    crate::run_form::show_dialog_with(
        form,
        title,
        tr("다시 만들기", "Recreate"),
        on_run,
        window,
        cx,
    );
}

/// 다시 만들기의 결과.
enum Outcome {
    Created(String),
    /// 아무것도 지우지 않았다(미리 확인에서 걸렸거나, 지우지 않고 만들다 실패).
    Failed(AppError),
    /// 지금 컨테이너는 지웠는데 새로 만들지 못했다.
    RemovedButFailed(AppError),
}

/// 다시 만든다. `replace`면 지금 컨테이너를 멈추고 지운 뒤 만든다(같은 이름을 쓰려면).
/// 지우기 전에 새로 만들 수 있는지(이미지와 네트워크가 있는지) 먼저 본다. 그래도 지운 뒤 실패하면
/// 그렇다고 알리고 같은 값으로 양식을 다시 연다.
fn recreate(
    store: &Entity<Store>,
    id: &str,
    spec: wslc_core::RunSpec,
    values: wslc_core::RunForm,
    replace: bool,
    window: &mut Window,
    cx: &mut App,
) {
    // 다시 만들기는 그 컨테이너의 엔진 안에서 한다. 양식 값(이미지·네트워크)은 엔진 접두어가 없는
    // 원래 이름이므로 그 엔진의 백엔드에 접두어를 뗀 ID로 바로 부른다.
    let distro = wslc_core::engine::distro_of(id).map(str::to_string);
    let backend = match crate::engines::backend_for(distro.as_deref(), store.read(cx).backend(), cx)
    {
        Ok(backend) => backend,
        Err(err) => {
            ui::notify_error(
                window,
                cx,
                tr("다시 만들지 못했습니다", "Couldn't recreate"),
                &AppError::from(err),
            );
            return;
        }
    };
    let id = crate::engines::name(id).to_string();
    let image = spec.image.clone();
    let task = {
        let id = id.clone();
        cx.background_executor().spawn(async move {
            let fail = |e: wslc_core::Error| Outcome::Failed(AppError::from(e));
            if let Err(e) = backend.inspect_image(&spec.image) {
                return fail(e);
            }
            if let Some(network) = &spec.advanced.network {
                match backend.list_networks() {
                    Ok(list) if list.iter().any(|n| &n.name == network) => {}
                    Ok(_) => {
                        return Outcome::Failed(AppError {
                            kind: wslc_core::ErrorKind::Cli,
                            message: tr!(
                                "네트워크 {network}이 없습니다. 먼저 만들거나 고급 옵션에서 바꾸세요.",
                                "The network {network} doesn't exist. Create it first or change it under Advanced options."
                            )
                            .into(),
                        })
                    }
                    Err(e) => return fail(e),
                }
            }
            if replace {
                // 양식을 연 사이에 상태가 바뀌었을 수 있으니 지금 상태로 멈춘다.
                match backend.inspect_container(&id) {
                    Ok(detail) if detail.state.running => {
                        if let Err(e) = backend.stop(&id) {
                            return fail(e);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => return fail(e),
                }
                if let Err(e) = backend.remove(&id, false, false) {
                    return fail(e);
                }
            }
            match backend.run_container(&spec) {
                Ok(new_id) => Outcome::Created(new_id),
                Err(e) if replace => Outcome::RemovedButFailed(AppError::from(e)),
                Err(e) => fail(e),
            }
        })
    };
    let store = store.clone();
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            cx.update(|window, cx| {
                match result {
                    Outcome::Created(new_id) => {
                        let short: String = new_id.chars().take(12).collect();
                        ui::notify_success(
                            window,
                            cx,
                            tr!(
                                "{image}로 다시 만들었습니다({short}).",
                                "Recreated from {image} ({short})."
                            ),
                        )
                    }
                    Outcome::Failed(err) => ui::notify_error(
                        window,
                        cx,
                        tr(
                            "다시 만들지 못했습니다(지금 컨테이너는 그대로입니다)",
                            "Couldn't recreate (the current container is unchanged)",
                        ),
                        &err,
                    ),
                    Outcome::RemovedButFailed(err) => {
                        ui::notify_error(
                            window,
                            cx,
                            tr(
                                "지금 컨테이너는 지웠지만 새로 만들지 못했습니다",
                                "The current container was removed, but the new one couldn't be created",
                            ),
                            &err,
                        );
                        // 같은 값으로 다시 열어 고쳐서 만들 수 있게 한다.
                        let note = tr(
                            "앞서 지운 컨테이너의 설정입니다. 고쳐서 다시 실행하세요.",
                            "These are the settings of the container that was removed. Fix them and run again.",
                        )
                        .to_string();
                        open_recreate_form(&store, &id, values, vec![note], None, window, cx);
                    }
                }
                store.update(cx, |s, cx| s.refresh(cx));
            })
            .ok();
        })
        .detach();
}
