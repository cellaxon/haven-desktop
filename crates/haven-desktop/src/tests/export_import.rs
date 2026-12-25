//! 컨테이너 파일 시스템 내보내기와 파일 시스템 tar에서 이미지 가져오기.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::container_detail::DETAIL_EXPORT_ID;
use crate::container_list::ContainerList;
use crate::images_view::{IMPORT_NAME_ID, IMPORT_SUBMIT_ID};
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::{Page, Workspace};
use wslc_core::transfers::{Direction, Outcome, Replace, Status, TransferKind};

fn act(
    window: AnyWindowHandle,
    cx: &mut TestAppContext,
    f: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        f(window, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn detail_of(
    backend: &Arc<FakeBackend>,
    id: &str,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<ContainerList>) {
    let (window, view, _) = mount_list(backend.clone(), cx);
    let id = id.to_string();
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |v, cx| v.open_detail(id, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    (window, view)
}

#[gpui_kit::test]
fn a_stopped_container_is_exported_and_recorded(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "exited");
    let (window, view) = detail_of(&backend, APP, cx);
    let detail = view.read_with(cx, |v, _| v.detail.clone().unwrap());
    let target = PathBuf::from(r"C:\backup\web.tar");
    act(window, cx, |w, cx| {
        detail.update(cx, |d, cx| d.export_to(target.clone(), w, cx))
    });
    assert!(backend
        .file_calls
        .lock()
        .unwrap()
        .contains(&format!(r"export {APP} C:\backup\web.tar")));
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        assert_eq!(transfer.kind, TransferKind::Export);
        assert_eq!(transfer.direction, Direction::Down);
        assert_eq!(transfer.container_id.as_deref(), Some(APP));
        let item = &transfer.items[0];
        assert_eq!(item.to, target.display().to_string());
        assert_eq!(item.replace, Some(Replace::New), "없던 파일");
        assert_eq!(item.status, Status::Done);
        assert_eq!(transfer.outcome(), Outcome::Done);
    });
    let store = view.read_with(cx, |v, _| v.store.clone());
    assert!(
        !store.read_with(cx, |s, _| s.busy.contains(APP)),
        "끝나면 진행 표시를 푼다"
    );
}

#[gpui_kit::test]
fn running_containers_cannot_be_exported(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    let (window, _view) = detail_of(&backend, APP, cx);
    // 실행 중이면 버튼이 잠겨 눌러도 아무 일이 없다.
    act(window, cx, |w, cx| w.click(DETAIL_EXPORT_ID, cx));
    assert!(!backend
        .file_calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.starts_with("export")));
}

#[gpui_kit::test]
fn importing_asks_for_a_name_and_checks_it(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    cx.update(gpui_kit::init);
    let shell_backend = backend.clone();
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(shell_backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    let workspace: Entity<Workspace> = shell.read_with(cx, |s, _| match &s.state {
        ShellState::Ready(w) => w.clone(),
        _ => panic!("준비 상태여야 함"),
    });
    act(window, cx, |w, cx| w.click(Page::Images.nav_id(), cx));
    let images = workspace.read_with(cx, |w, _| w.images.clone());
    let path = PathBuf::from(r"C:\backup\web.tar");

    // 잘못된 이름은 대화 상자를 닫지 않고 알린다.
    act(window, cx, |w, cx| {
        images.update(cx, |v, cx| v.open_import_dialog(path.clone(), w, cx))
    });
    act(window, cx, |w, cx| {
        w.click(IMPORT_NAME_ID, cx);
        w.input("-bad", cx);
    });
    act(window, cx, |w, cx| {
        w.within("dialog").click(IMPORT_SUBMIT_ID, cx)
    });
    assert!(!backend
        .image_calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.starts_with("import")));

    // 이름을 고쳐 가져온다.
    act(window, cx, |w, cx| {
        w.click(IMPORT_NAME_ID, cx);
        w.press("ctrl-a", cx);
        w.input("web:snapshot", cx);
    });
    act(window, cx, |w, cx| {
        w.within("dialog").click(IMPORT_SUBMIT_ID, cx)
    });
    assert!(backend
        .image_calls
        .lock()
        .unwrap()
        .contains(&r"import C:\backup\web.tar web:snapshot".to_string()));
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        assert_eq!(transfer.kind, TransferKind::Import);
        assert_eq!(transfer.direction, Direction::Up);
        assert_eq!(transfer.target, "web:snapshot");
        assert_eq!(transfer.items[0].from, r"C:\backup\web.tar");
        assert_eq!(transfer.items[0].replace, None);
        assert_eq!(transfer.outcome(), Outcome::Done);
    });
    assert_eq!(
        list.read_with(cx, |t, _| t.entries().len()),
        1,
        "잘못된 이름은 남기지 않는다"
    );

    // 이름 없이도 가져온다.
    act(window, cx, |w, cx| {
        images.update(cx, |v, cx| v.open_import_dialog(path.clone(), w, cx))
    });
    act(window, cx, |w, cx| {
        w.within("dialog").click(IMPORT_SUBMIT_ID, cx)
    });
    assert!(backend
        .image_calls
        .lock()
        .unwrap()
        .contains(&r"import C:\backup\web.tar -".to_string()));
}

#[gpui_kit::test]
fn a_failed_export_is_reported_and_released(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "exited");
    *backend.export_error.lock().unwrap() = Some("disk full".into());
    let (window, view) = detail_of(&backend, APP, cx);
    let detail = view.read_with(cx, |v, _| v.detail.clone().unwrap());
    act(window, cx, |w, cx| {
        detail.update(cx, |d, cx| {
            d.export_to(PathBuf::from(r"C:\backup\web.tar"), w, cx)
        })
    });
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        assert_eq!(t.entries().back().unwrap().outcome(), Outcome::Failed)
    });
    let store = view.read_with(cx, |v, _| v.store.clone());
    assert!(!store.read_with(cx, |s, _| s.busy.contains(APP)));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_container_is_not_exported_twice_at_once(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "exited");
    let (window, view) = detail_of(&backend, APP, cx);
    let detail = view.read_with(cx, |v, _| v.detail.clone().unwrap());
    let store = view.read_with(cx, |v, _| v.store.clone());
    // 다른 내보내기가 돌고 있는 것처럼 진행 표시를 걸어 둔다.
    store.update(cx, |s, _| {
        s.busy.insert(APP.to_string());
    });
    act(window, cx, |w, cx| {
        detail.update(cx, |d, cx| {
            d.export_to(PathBuf::from(r"C:\backup\again.tar"), w, cx)
        })
    });
    assert!(!backend
        .file_calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.starts_with("export")));
}

#[gpui_kit::test]
fn exporting_over_a_file_is_recorded_as_overwritten(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view) = detail_of(&backend, APP, cx);
    let detail = view.read_with(cx, |v, _| v.detail.clone().unwrap());
    let dir = std::env::temp_dir().join(format!("haven-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("web.tar");
    std::fs::write(&target, "12345").unwrap();
    let t2 = target.clone();
    act(window, cx, |w, cx| {
        detail.update(cx, |d, cx| d.export_to(t2, w, cx))
    });
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        assert_eq!(transfer.items[0].from, "", "보낸 쪽은 컨테이너 전체");
        assert_eq!(transfer.items[0].replace, Some(Replace::Overwrote));
        assert_eq!(transfer.items[0].size, Some(5));
        assert_eq!(crate::transfers::target_label(transfer), transfer.target);
    });
    let _ = std::fs::remove_dir_all(&dir);
}
