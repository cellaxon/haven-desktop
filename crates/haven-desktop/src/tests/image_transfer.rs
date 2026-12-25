//! 6단계: 빌드, 올리기, 저장·불러오기, 레지스트리 로그인.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::images_view::{
    BUILD_CONTEXT_ID, BUILD_OPEN_ID, BUILD_SUBMIT_ID, BUILD_TAG_ID, LOGIN_PASSWORD_ID,
    LOGIN_SERVER_ID, LOGIN_SUBMIT_ID, LOGIN_USER_ID, LOGOUT_ID, PULL_PROGRESS_ID, PUSH_ID, SAVE_ID,
    SELECTED_BAR_ID,
};
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::{Page, Workspace};

const POSTGRES: &str = "c3d4e5f6a7b8";
const DANGLING: &str = "d4e5f6a7b8c9";

fn open_images(
    backend: &Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.update(gpui_kit::init);
    let backend = backend.clone();
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    let workspace = shell.read_with(cx, |shell, _| match &shell.state {
        ShellState::Ready(workspace) => workspace.clone(),
        _ => panic!("준비 상태여야 함"),
    });
    click(window, Page::Images.nav_id(), cx);
    (window, workspace)
}

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx)
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_into(window: AnyWindowHandle, id: &'static str, text: &str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn has(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn dialog_open(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
        .unwrap()
}

fn in_dialog(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 표에서 이미지를 고른 것과 같게 한다.
fn select(workspace: &Entity<Workspace>, id: &str, cx: &mut TestAppContext) {
    workspace.update(cx, |w, cx| {
        let image = w
            .image_store
            .read(cx)
            .items
            .iter()
            .find(|i| i.id == id)
            .cloned();
        w.images.update(cx, |view, cx| {
            view.selected = image;
            cx.notify();
        });
    });
    cx.run_until_parked();
}

fn image_refs(workspace: &Entity<Workspace>, cx: &mut TestAppContext) -> Vec<String> {
    workspace.read_with(cx, |w, cx| {
        w.image_store
            .read(cx)
            .items
            .iter()
            .map(|i| i.reference())
            .collect()
    })
}

#[gpui_kit::test]
fn build_dialog_validates_then_streams_progress(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    click(window, BUILD_OPEN_ID, cx);
    assert!(dialog_open(window, cx));

    // 컨텍스트가 상대 경로면 대화 상자를 닫지 않는다.
    type_into(window, BUILD_CONTEXT_ID, "src\\app", cx);
    in_dialog(window, BUILD_SUBMIT_ID, cx);
    assert!(dialog_open(window, cx));
    assert!(!backend.image_calls().iter().any(|c| c.starts_with("build")));

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(BUILD_CONTEXT_ID, cx);
        window.press("home", cx);
        window.input("C:\\", cx);
    })
    .unwrap();
    type_into(window, BUILD_TAG_ID, "app:1", cx);
    in_dialog(window, BUILD_SUBMIT_ID, cx);
    assert!(!dialog_open(window, cx));
    assert!(
        backend
            .image_calls()
            .contains(&"build --progress plain --tag app:1 C:\\src\\app".to_string()),
        "{:?}",
        backend.image_calls()
    );
    assert!(has(window, PULL_PROGRESS_ID, cx));

    backend.push_pull("#1 [internal] load build definition from Dockerfile");
    backend.push_pull("#5 [2/2] RUN echo hi");
    cx.run_until_parked();
    let lines = workspace.read_with(cx, |w, cx| w.images.read(cx).pulling().map(|p| p.lines));
    assert_eq!(lines, Some(2));

    backend.finish_pull("app:1", true);
    cx.run_until_parked();
    assert!(!has(window, PULL_PROGRESS_ID, cx));
    // 앞의 검증 오류 알림과 성공 알림이 함께 떠 있으므로 목록으로 확인한다.
    assert!(image_refs(&workspace, cx).contains(&"app:1".to_string()));
}

#[gpui_kit::test]
fn push_uses_the_selected_reference(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    assert!(!has(window, SELECTED_BAR_ID, cx), "고르기 전에는 숨김");

    select(&workspace, POSTGRES, cx);
    assert!(has(window, SELECTED_BAR_ID, cx));
    click(window, PUSH_ID, cx);
    assert!(backend
        .image_calls()
        .contains(&"push postgres:16-alpine".to_string()));
    backend.push_pull("a1b2c3d4e5f6: Pushed");
    backend.finish_pull("postgres:16-alpine", true);
    cx.run_until_parked();
    assert!(!has(window, PULL_PROGRESS_ID, cx));
}

#[gpui_kit::test]
fn untagged_images_cannot_be_pushed(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    select(&workspace, DANGLING, cx);
    click(window, PUSH_ID, cx);
    assert!(!backend.image_calls().iter().any(|c| c.starts_with("push")));
    assert!(has(window, "notification", cx));
}

#[gpui_kit::test]
fn selection_clears_when_the_image_disappears(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    select(&workspace, POSTGRES, cx);
    backend.images.lock().unwrap().retain(|i| i.id != POSTGRES);
    workspace.update(cx, |w, cx| w.image_store.update(cx, |s, cx| s.refresh(cx)));
    cx.run_until_parked();
    assert!(!has(window, SELECTED_BAR_ID, cx));
}

#[gpui_kit::test]
fn save_asks_for_a_file_name(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    select(&workspace, POSTGRES, cx);
    click(window, SAVE_ID, cx);
    assert!(cx.did_prompt_for_new_path());
    let target = PathBuf::from("C:\\backup\\pg.tar");
    let chosen = target.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    cx.run_until_parked();
    assert!(
        backend
            .image_calls()
            .contains(&format!("save postgres:16-alpine {}", target.display())),
        "{:?}",
        backend.image_calls()
    );
    assert!(has(window, "notification", cx));
}

#[gpui_kit::test]
fn load_adds_the_image_and_reports_the_output(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    workspace.update(cx, |w, cx| {
        w.images.update(cx, |view, cx| {
            view.load_from(PathBuf::from("C:\\backup\\loaded.tar"), cx)
        })
    });
    cx.run_until_parked();
    assert!(backend
        .image_calls()
        .contains(&"load C:\\backup\\loaded.tar".to_string()));
    assert!(image_refs(&workspace, cx).contains(&"loaded:1.0".to_string()));
    assert!(has(window, "notification", cx));
    // 파일 전송 기록에 올림으로 남는다(덮을 파일이 없어 덮어쓰기는 해당 없음).
    use wslc_core::transfers::{Direction, Outcome, TransferKind};
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        assert_eq!(transfer.kind, TransferKind::ImageLoad);
        assert_eq!(transfer.direction, Direction::Up);
        assert_eq!(transfer.items[0].from, "C:\\backup\\loaded.tar");
        assert_eq!(transfer.items[0].replace, None);
        assert_eq!(transfer.outcome(), Outcome::Done);
    });
}

#[gpui_kit::test]
fn the_more_menu_opens_the_login_dialog(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    assert!(!dialog_open(window, cx));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(crate::images_view::MORE_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    // 불러오기, 가져오기, (구분선), 레지스트리 로그인.
    cx.update_window(window, |_, window, cx| {
        for key in ["down", "down", "down", "enter"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        dialog_open(window, cx),
        "메뉴의 로그인 항목이 대화 상자를 연다"
    );
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(LOGIN_SERVER_ID).is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn login_sends_the_password_only_through_stdin(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    open_login(window, &workspace, cx);
    type_into(window, LOGIN_SERVER_ID, "ghcr.io", cx);
    type_into(window, LOGIN_USER_ID, "me", cx);

    // 암호가 없으면 닫지 않는다.
    in_dialog(window, LOGIN_SUBMIT_ID, cx);
    assert!(dialog_open(window, cx));

    type_into(window, LOGIN_PASSWORD_ID, "s3cret", cx);
    in_dialog(window, LOGIN_SUBMIT_ID, cx);
    assert!(!dialog_open(window, cx));
    let calls = backend.image_calls();
    assert!(calls.contains(&"registry login --username me --password-stdin ghcr.io".to_string()));
    assert!(!calls.iter().any(|c| c.contains("s3cret")));
    assert_eq!(
        backend.login_password.lock().unwrap().as_deref(),
        Some("s3cret")
    );
}

#[gpui_kit::test]
fn logout_uses_the_server_field(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    open_login(window, &workspace, cx);
    type_into(window, LOGIN_SERVER_ID, "ghcr.io", cx);
    in_dialog(window, LOGOUT_ID, cx);
    assert!(!dialog_open(window, cx));
    assert!(backend
        .image_calls()
        .contains(&"logout ghcr.io".to_string()));
}

// ── 6단계 리뷰 ──

#[gpui_kit::test]
fn selection_follows_the_same_tag_not_just_the_id(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    {
        // 같은 이미지에 태그가 둘.
        let mut images = backend.images.lock().unwrap();
        let mut extra = images[0].clone();
        extra.tag = "16".into();
        images.push(extra);
    }
    let (window, workspace) = open_images(&backend, cx);
    select_ref(&workspace, "postgres:16", cx);
    let highlighted = workspace.read_with(cx, |w, cx| w.images.read(cx).highlighted(cx));
    assert_eq!(highlighted.as_deref(), Some("postgres:16"));

    // 그 태그만 지워지면 ID가 남아 있어도 선택을 푼다.
    backend
        .images
        .lock()
        .unwrap()
        .retain(|i| i.reference() != "postgres:16");
    refresh(&workspace, cx);
    assert!(!has(window, SELECTED_BAR_ID, cx));
    let highlighted = workspace.read_with(cx, |w, cx| w.images.read(cx).highlighted(cx));
    assert_eq!(highlighted, None);
}

#[gpui_kit::test]
fn highlight_moves_with_the_selected_image(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, workspace) = open_images(&backend, cx);
    select_ref(&workspace, "postgres:16-alpine", cx);

    // 앞에 새 이미지가 끼어들어 줄 번호가 바뀌어도 같은 이미지를 가리킨다.
    {
        let mut images = backend.images.lock().unwrap();
        let mut first = images[0].clone();
        first.id = "0123456789ab".into();
        first.repository = "aaa".into();
        images.insert(0, first);
    }
    refresh(&workspace, cx);
    let highlighted = workspace.read_with(cx, |w, cx| w.images.read(cx).highlighted(cx));
    assert_eq!(highlighted.as_deref(), Some("postgres:16-alpine"));
    let selected = workspace.read_with(cx, |w, cx| {
        w.images.read(cx).selected.as_ref().map(|i| i.reference())
    });
    assert_eq!(selected.as_deref(), Some("postgres:16-alpine"));
}

#[gpui_kit::test]
fn a_second_job_is_refused_with_a_reason(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    select(&workspace, POSTGRES, cx);
    click(window, PUSH_ID, cx);
    assert!(has(window, PULL_PROGRESS_ID, cx));

    // 대화 상자가 열려 있던 사이에 작업이 시작된 경우와 같다.
    let window_handle = window;
    cx.update_window(window_handle, |_, window, cx| {
        workspace.update(cx, |w, cx| {
            w.images.update(cx, |view, cx| {
                view.start_build(
                    wslc_core::BuildForm {
                        context: "C:\\src".into(),
                        ..Default::default()
                    },
                    window,
                    cx,
                )
            })
        })
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!backend.image_calls().iter().any(|c| c.starts_with("build")));
    assert!(has(window, "notification", cx));
}

/// 표에서 줄을 누른 것과 같게 한다(표의 강조까지).
fn select_ref(workspace: &Entity<Workspace>, reference: &str, cx: &mut TestAppContext) {
    workspace.update(cx, |w, cx| {
        w.images
            .update(cx, |view, cx| view.select_reference(reference, cx))
    });
    cx.run_until_parked();
}

fn refresh(workspace: &Entity<Workspace>, cx: &mut TestAppContext) {
    workspace.update(cx, |w, cx| w.image_store.update(cx, |s, cx| s.refresh(cx)));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn saved_images_are_listed_in_downloads(cx: &mut TestAppContext) {
    use crate::transfers::Transfers;
    use crate::transfers_view::transfer_reveal_id;
    use wslc_core::transfers::{Direction, Replace, Status, TransferKind};
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    select(&workspace, POSTGRES, cx);
    click(window, SAVE_ID, cx);
    cx.simulate_new_path_selection(|_| Some(PathBuf::from("C:\\backup\\pg.tar")));
    cx.run_until_parked();
    let list = cx.update(Transfers::get);
    let id = list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        assert_eq!(transfer.kind, TransferKind::ImageSave);
        assert_eq!(transfer.direction, Direction::Down);
        assert_eq!(transfer.target, "postgres:16-alpine");
        let item = &transfer.items[0];
        assert_eq!(item.to, "C:\\backup\\pg.tar");
        assert_eq!(item.replace, Some(Replace::New));
        assert_eq!(item.status, Status::Done);
        transfer.id
    });
    // 사이드바의 "파일 전송" 화면에 보인다.
    click(window, crate::workspace::Page::Transfers.nav_id(), cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(transfer_reveal_id(id)).is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn saving_a_busy_image_is_not_recorded_as_running(cx: &mut TestAppContext) {
    use crate::transfers::Transfers;
    let backend = FakeBackend::with_samples();
    let (_window, workspace) = open_images(&backend, cx);
    // 같은 이미지에 다른 작업이 도는 중.
    workspace.update(cx, |w, cx| {
        w.image_store.update(cx, |s, cx| {
            s.busy.insert(POSTGRES.to_string());
            s.save(
                POSTGRES.into(),
                "postgres:16-alpine".into(),
                "C:\\backup\\pg.tar".into(),
                cx,
            );
        })
    });
    cx.run_until_parked();
    let list = cx.update(Transfers::get);
    list.read_with(cx, |t, _| assert_eq!(t.running(), 0));
    assert!(!backend.image_calls().iter().any(|c| c.starts_with("save")));
}

/// 이미지 저장·불러오기의 끝 알림은 전송 번호를 싣는다("파일 전송에서 보기").
#[gpui_kit::test]
fn image_jobs_tell_which_transfer_they_were(cx: &mut TestAppContext) {
    use crate::store::StoreEvent;
    use crate::transfers::Transfers;
    use std::cell::RefCell;
    use std::rc::Rc;
    let backend = FakeBackend::with_samples();
    let (_window, workspace) = open_images(&backend, cx);
    let store = workspace.read_with(cx, |w, _| w.image_store.clone());
    // (끝남, 전송 번호, 저장한 파일)
    type Seen = (bool, u64, Option<PathBuf>);
    let seen: Rc<RefCell<Vec<Seen>>> = Rc::default();
    let _sub = cx.update(|cx| {
        let seen = seen.clone();
        cx.subscribe(&store, move |_, event, _| match event {
            StoreEvent::TransferDone {
                transfer, saved, ..
            } => seen.borrow_mut().push((true, *transfer, saved.clone())),
            StoreEvent::TransferFailed { transfer, .. } => {
                seen.borrow_mut().push((false, *transfer, None))
            }
            // 같은 작업의 일반 알림이 또 나오면 알림이 두 번 뜬다.
            StoreEvent::ActionSucceeded { .. } | StoreEvent::ActionFailed { .. } => seen
                .borrow_mut()
                .push((false, 0, Some(PathBuf::from("일반 알림")))),
            _ => {}
        })
    });
    let last_id = |cx: &mut TestAppContext| {
        let list = cx.update(Transfers::get);
        list.read_with(cx, |t, _| t.entries().back().unwrap().id)
    };

    store.update(cx, |s, cx| {
        s.save(
            POSTGRES.into(),
            "postgres:16-alpine".into(),
            "C:\\backup\\pg.tar".into(),
            cx,
        )
    });
    cx.run_until_parked();
    let saved = last_id(cx);
    store.update(cx, |s, cx| s.load("C:\\backup\\pg.tar".into(), cx));
    cx.run_until_parked();
    let loaded = last_id(cx);
    *backend.load_error.lock().unwrap() = Some("archive/tar: invalid tar header".into());
    store.update(cx, |s, cx| s.load("C:\\backup\\bad.tar".into(), cx));
    cx.run_until_parked();
    let failed = last_id(cx);
    store.update(cx, |s, cx| {
        s.import("C:\\backup\\rootfs.tar".into(), "rootfs:1".into(), cx)
    });
    cx.run_until_parked();
    let imported = last_id(cx);

    assert_eq!(
        *seen.borrow(),
        vec![
            (true, saved, Some(PathBuf::from("C:\\backup\\pg.tar"))),
            (true, loaded, None),
            (false, failed, None),
            (true, imported, None),
        ]
    );
    assert!(saved < loaded && loaded < failed && failed < imported);
    let list = cx.update(Transfers::get);
    list.read_with(cx, |t, _| assert_eq!(t.running(), 0));
}

/// 진행 중 수는 바뀐 전송만 보고 맞추므로 다시 센 값과 늘 같아야 한다(밀려남·지우기·되돌리기).
#[gpui_kit::test]
fn the_running_count_matches_a_recount(cx: &mut TestAppContext) {
    use crate::transfers::Transfers;
    use wslc_core::transfers::{Direction, Status, TransferItem, TransferKind, MAX_TRANSFERS};
    cx.update(gpui_kit::init);
    let list = cx.update(Transfers::get);
    let recount = |t: &Transfers| t.entries().iter().filter(|t| t.is_running()).count();
    let begin = |cx: &mut TestAppContext| {
        list.update(cx, |t, cx| {
            t.begin(
                TransferKind::Files,
                Direction::Down,
                "c".into(),
                None,
                vec![TransferItem::new("/a", "C:\\a", None)],
                cx,
            )
        })
    };
    // 맨 처음 것은 진행 중인 채로 한도에 밀려난다.
    let first = begin(cx);
    for _ in 0..MAX_TRANSFERS {
        let id = begin(cx);
        list.update(cx, |t, cx| t.finish(id, cx));
    }
    list.read_with(cx, |t, _| {
        assert!(t.entries().iter().all(|e| e.id != first));
        assert_eq!(t.running(), recount(t));
        assert_eq!(t.running(), 0);
    });
    // 진행 중 하나, 끝난 항목을 다시 대기로(끝난 → 진행 중).
    let live = begin(cx);
    let done = begin(cx);
    list.update(cx, |t, cx| t.set_item(done, 0, Status::Done, None, cx));
    list.read_with(cx, |t, _| assert_eq!((t.running(), recount(t)), (1, 1)));
    list.update(cx, |t, cx| {
        t.update_item(done, 0, |item| item.status = Status::Waiting, cx)
    });
    list.read_with(cx, |t, _| assert_eq!((t.running(), recount(t)), (2, 2)));
    // 끝난 것을 지우면 진행 중인 것만 남는다.
    list.update(cx, |t, cx| {
        t.finish(done, cx);
        t.clear_finished(cx);
    });
    list.read_with(cx, |t, _| {
        assert_eq!((t.running(), recount(t)), (1, 1));
        assert_eq!(t.entries()[0].id, live);
    });
}

/// 같은 이미지에 다른 작업이 돌아 시작하지 않은 저장은 진행 중으로 남지 않는다(`run_transfer`).
#[gpui_kit::test]
fn a_transfer_refused_as_busy_is_closed(cx: &mut TestAppContext) {
    use crate::transfers::Transfers;
    use wslc_core::transfers::{Direction, TransferItem, TransferKind};
    let backend = FakeBackend::with_samples();
    let (_window, workspace) = open_images(&backend, cx);
    let store = workspace.read_with(cx, |w, _| w.image_store.clone());
    let list = cx.update(Transfers::get);
    let id = list.update(cx, |t, cx| {
        t.begin(
            TransferKind::ImageSave,
            Direction::Down,
            "postgres:16-alpine".into(),
            None,
            vec![TransferItem::new("postgres:16-alpine", "C:\\x.tar", None)],
            cx,
        )
    });
    store.update(cx, |s, cx| {
        s.busy.insert(POSTGRES.to_string());
        s.run_transfer(
            Some(POSTGRES.to_string()),
            "save".into(),
            |_| Ok(()),
            |_| None,
            |_, _| {},
            crate::resource_store::TransferNote { id, saved: None },
            cx,
        );
    });
    cx.run_until_parked();
    list.read_with(cx, |t, _| {
        assert_eq!(t.running(), 0);
        let transfer = t.entries().iter().find(|t| t.id == id).unwrap();
        assert!(transfer.finished.is_some());
    });
}

/// 레지스트리 로그인 대화 상자를 연다("더 보기" 메뉴의 항목과 같은 일).
fn open_login(
    window: gpui_kit::AnyWindowHandle,
    workspace: &gpui_kit::Entity<crate::workspace::Workspace>,
    cx: &mut gpui_kit::TestAppContext,
) {
    cx.update_window(window, |_, window, cx| {
        let images = workspace.read(cx).images.clone();
        images.update(cx, |v, cx| v.open_login_dialog(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

/// 다시 하기(가져오기): Docker 엔진에서 한 것은 그 엔진으로만 다시 한다. 그 엔진을 껐으면
/// 다른 엔진(wslc)에 대신 하지 않고 알리기만 한다.
#[gpui_kit::test]
fn a_retry_in_a_turned_off_engine_only_warns(cx: &mut TestAppContext) {
    use crate::transfers::Transfers;
    use wslc_core::transfers::{Direction, TransferItem, TransferKind};
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    let list = cx.update(Transfers::get);
    let id = list.update(cx, |t, cx| {
        let id = t.begin(
            TransferKind::Import,
            Direction::Up,
            "rootfs:1".into(),
            None,
            vec![TransferItem::new("C:\\backup\\rootfs.tar", "", None)],
            cx,
        );
        t.set_engine(id, Some("Ubuntu-24.04".into()), cx);
        t.finish_one(id, Err("x".into()), None, cx);
        id
    });
    let engine = list.read_with(cx, |t, _| {
        t.entries()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.engine.clone())
    });
    assert_eq!(engine.as_deref(), Some("Ubuntu-24.04"));
    cx.update_window(window, |_, window, cx| {
        workspace.update(cx, |w, cx| w.retry_transfer(id, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    assert!(has(window, "notification", cx));
    assert!(!has(window, "dialog", cx));
    assert!(!backend
        .image_calls()
        .iter()
        .any(|c| c.starts_with("import")));
}

/// 다시 하기(이미지 저장): 확인을 받고 같은 파일로 다시 저장한다. 이미지가 없으면 알리기만 한다.
#[gpui_kit::test]
fn a_failed_image_save_is_retried_after_confirming(cx: &mut TestAppContext) {
    use crate::transfers::Transfers;
    use wslc_core::transfers::{Direction, TransferItem, TransferKind};
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    let list = cx.update(Transfers::get);
    let failed = |reference: &str, cx: &mut TestAppContext| {
        let reference = reference.to_string();
        list.update(cx, |t, cx| {
            let id = t.begin(
                TransferKind::ImageSave,
                Direction::Down,
                reference.clone(),
                None,
                vec![TransferItem::new(reference, "C:\\backup\\pg.tar", None)],
                cx,
            );
            t.finish_one(id, Err("disk full".into()), None, cx);
            id
        })
    };
    let retry = |id: u64, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            workspace.update(cx, |w, cx| w.retry_transfer(id, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    };
    let gone = failed("nothing:1", cx);
    retry(gone, cx);
    assert!(has(window, "notification", cx));
    assert!(!has(window, "dialog", cx));

    let id = failed("postgres:16-alpine", cx);
    retry(id, cx);
    assert!(
        !backend.image_calls().iter().any(|c| c.starts_with("save")),
        "확인하기 전에는 하지 않는다"
    );
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(backend
        .image_calls()
        .iter()
        .any(|c| c == "save postgres:16-alpine C:\\backup\\pg.tar"));
}
