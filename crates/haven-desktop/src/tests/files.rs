//! 컨테이너 파일 탐색: 상세 패널의 "파일" 버튼이 여는 파일 창의 컨테이너 칸.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::container_files::{file_row_id, FilesView, Listing, FILES_MESSAGE_ID, FILES_UP_ID};
use wslc_core::transfers::{Direction, Replace, Status, TransferKind};

/// 컨테이너 상세의 "파일" 버튼으로 파일 창을 열고 그 창과 컨테이너 칸을 돌려준다.
fn open_files(
    backend: &Arc<FakeBackend>,
    id: &str,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<FilesView>) {
    let (window, view, _store) = mount_list(backend.clone(), cx);
    let id = id.to_string();
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |v, cx| v.open_detail(id, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    click(window, crate::container_detail::DETAIL_FILES_ID, cx);
    let id = id_of(&view, cx);
    let (files_window, transfer) = cx
        .update(|cx| crate::file_transfer::open_view(&id, cx))
        .expect("파일 창");
    let files = transfer.read_with(cx, |t, _| t.remote.clone());
    (files_window, files)
}

fn id_of(view: &Entity<crate::container_list::ContainerList>, cx: &mut TestAppContext) -> String {
    view.read_with(cx, |v, cx| v.detail.as_ref().unwrap().read(cx).id.clone())
}

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn double_click(
    window: AnyWindowHandle,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut TestAppContext,
) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn names(files: &Entity<FilesView>, cx: &mut TestAppContext) -> Vec<String> {
    files.read_with(cx, |f, _| match &f.listing {
        Listing::Loaded(entries) => entries.iter().map(|e| e.name.clone()).collect(),
        other => panic!("목록이 아님: {other:?}"),
    })
}

#[gpui_kit::test]
fn stopped_containers_are_not_browsed(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, files) = open_files(&backend, APP, cx);
    assert_eq!(
        files.read_with(cx, |f, _| f.listing.clone()),
        Listing::NotRunning
    );
    assert!(backend.file_calls.lock().unwrap().is_empty());
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(FILES_MESSAGE_ID).is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn folders_open_on_double_click_and_up_goes_back(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, files) = open_files(&backend, PG, cx);
    // 폴더가 먼저(폴더를 가리키는 링크 포함), 그다음 파일.
    assert_eq!(names(&files, cx), ["bin", "etc", "proc", "tmp"]);

    double_click(window, file_row_id("etc"), cx);
    assert_eq!(files.read_with(cx, |f, _| f.path.clone()), "/etc");
    assert_eq!(names(&files, cx), ["ssl", "alpine-release", "hosts"]);

    // 파일을 두 번 누르면 옮기지 않고 미리 본다(대화 상자는 닫는다).
    double_click(window, file_row_id("hosts"), cx);
    assert_eq!(files.read_with(cx, |f, _| f.path.clone()), "/etc");
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
    })
    .unwrap();
    cx.run_until_parked();

    click(window, FILES_UP_ID, cx);
    assert_eq!(files.read_with(cx, |f, _| f.path.clone()), "/");
    assert_eq!(
        *backend.file_calls.lock().unwrap(),
        [
            format!("ls {PG} /"),
            format!("ls {PG} /etc"),
            format!(
                "head {PG} /etc/hosts {}",
                wslc_core::files::PREVIEW_LIMIT + 1
            ),
            format!("ls {PG} /")
        ]
    );
}

#[gpui_kit::test]
fn a_missing_folder_shows_the_reason(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (_window, files) = open_files(&backend, PG, cx);
    files.update(cx, |f, cx| f.navigate("//nope/./x/../".into(), cx));
    cx.run_until_parked();
    files.read_with(cx, |f, _| {
        assert_eq!(f.path, "/nope", "겹친 /, ., ..을 정리한다");
        assert!(
            matches!(&f.listing, Listing::Failed(e) if e.message.contains("can't cd")),
            "{:?}",
            f.listing
        );
    });
}

#[gpui_kit::test]
fn download_copies_into_the_chosen_folder(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, files) = open_files(&backend, PG, cx);
    files.update(cx, |f, cx| f.navigate("/etc".into(), cx));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        files.update(cx, |f, cx| {
            f.download_to("/etc/hosts".into(), PathBuf::from(r"C:\backup"), window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(backend
        .file_calls
        .lock()
        .unwrap()
        .contains(&format!(r"cp-from {PG} /etc/hosts C:\backup")));
    // 파일 전송 기록에 남는다.
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        assert_eq!(transfer.kind, TransferKind::Files);
        assert_eq!(transfer.direction, Direction::Down);
        assert_eq!(transfer.container_id.as_deref(), Some(PG));
        let item = &transfer.items[0];
        assert_eq!(item.from, "/etc/hosts");
        assert_eq!(item.to, r"C:\backup\hosts");
        assert_eq!(item.replace, Some(Replace::New));
        assert_eq!(item.is_dir, Some(false));
        assert_eq!(item.status, Status::Done);
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn upload_asks_before_overwriting(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, files) = open_files(&backend, PG, cx);
    files.update(cx, |f, cx| f.navigate("/etc".into(), cx));
    cx.run_until_parked();

    // 새 이름은 바로 올린다.
    cx.update_window(window, |_, window, cx| {
        files.update(cx, |f, cx| {
            f.upload(vec![PathBuf::from(r"C:\work\new.conf")], window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(backend
        .file_calls
        .lock()
        .unwrap()
        .contains(&format!(r"cp-to C:\work\new.conf {PG} /etc")));

    // 같은 이름이 있으면 묻고, 확인해야 올린다.
    backend.file_calls.lock().unwrap().clear();
    cx.update_window(window, |_, window, cx| {
        files.update(cx, |f, cx| {
            f.upload(vec![PathBuf::from(r"C:\work\hosts")], window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!backend
        .file_calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.starts_with("cp-to")));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window
            .within("dialog")
            .click(crate::clash_dialog::CLASH_OK_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(backend
        .file_calls
        .lock()
        .unwrap()
        .contains(&format!(r"cp-to C:\work\hosts {PG} /etc")));
}

#[gpui_kit::test]
fn starting_the_container_loads_the_list(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, files) = open_files(&backend, PG, cx);
    assert_eq!(
        files.read_with(cx, |f, _| f.listing.clone()),
        Listing::NotRunning
    );
    // 앱 밖에서 시작했고, 목록 갱신으로 알게 됐다.
    backend.set_state(PG, "running");
    files.update(cx, |f, cx| {
        f.store().update(cx, |s, cx| s.refresh(cx));
    });
    cx.run_until_parked();
    assert_eq!(names(&files, cx), ["bin", "etc", "proc", "tmp"]);
}

#[gpui_kit::test]
fn download_asks_before_replacing_a_windows_file(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, files) = open_files(&backend, PG, cx);
    // 지금 보는 폴더의 항목이어야 종류(파일)를 알고 덮어쓸 수 있다.
    files.update(cx, |f, cx| f.navigate("/etc".into(), cx));
    cx.run_until_parked();
    let dir = std::env::temp_dir().join(format!("haven-desktop-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hosts"), "old").unwrap();
    let target = dir.clone();
    cx.update_window(window, |_, window, cx| {
        files.update(cx, |f, cx| {
            f.download_to("/etc/hosts".into(), target, window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !backend
            .file_calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.starts_with("cp-from")),
        "묻기 전에는 복사하지 않는다"
    );
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window
            .within("dialog")
            .click(crate::clash_dialog::CLASH_OK_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(backend
        .file_calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.starts_with(&format!("cp-from {PG} /etc/hosts"))));
    std::fs::remove_dir_all(&dir).ok();
}

#[gpui_kit::test]
fn names_windows_cannot_store_are_refused(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, files) = open_files(&backend, PG, cx);
    cx.update_window(window, |_, window, cx| {
        files.update(cx, |f, cx| {
            f.download_to(
                "/tmp/a:b.txt".into(),
                PathBuf::from(r"C:\backup"),
                window,
                cx,
            )
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!backend
        .file_calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.starts_with("cp-from")));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some());
    })
    .unwrap();
}
