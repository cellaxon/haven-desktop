//! 파일 전송 창: 왼쪽 Windows 칸과 오른쪽 컨테이너 칸 사이로 주고받기.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, Modifiers, TestAppContext,
};

use super::fake::*;
use crate::clash_dialog::{clash_check_id, CLASH_OK_ID};
use crate::container_detail::DETAIL_FILES_ID;
use crate::container_files::{file_row_id, FilesView, Listing, FILES_DROP_ID};
use crate::file_transfer::{
    local_row_id, LocalListing, LocalPane, TransferView, LOCAL_DROP_ID, LOCAL_UP_ID,
    TRANSFER_DOWNLOAD_ID, TRANSFER_UPLOAD_ID,
};
use crate::store::Store;

/// 시험마다 따로 쓰는 Windows 폴더: notes.txt, report.csv, conf\, etc\.
struct LocalDir(PathBuf);

impl LocalDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "haven-desktop-transfer-{tag}-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("conf")).unwrap();
        std::fs::create_dir_all(dir.join("etc")).unwrap();
        std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        std::fs::write(dir.join("report.csv"), "a,b").unwrap();
        Self(dir)
    }
}

impl Drop for LocalDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn mount(
    backend: &Arc<FakeBackend>,
    dir: &Path,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<TransferView>) {
    cx.update(gpui_kit::init);
    let backend = backend.clone();
    let dir = dir.to_path_buf();
    let opened = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, move |window, cx| {
            let store = cx.new(|cx| Store::new(backend, POLL, cx));
            cx.new(|cx| TransferView::new(store, PG.into(), Some(dir), window, cx))
        })
    });
    cx.run_until_parked();
    opened
}

fn panes(
    view: &Entity<TransferView>,
    cx: &mut TestAppContext,
) -> (Entity<LocalPane>, Entity<FilesView>) {
    view.read_with(cx, |v, _| (v.local.clone(), v.remote.clone()))
}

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

fn ctrl() -> Modifiers {
    Modifiers {
        control: true,
        ..Default::default()
    }
}

fn file_calls(backend: &FakeBackend) -> Vec<String> {
    backend.file_calls.lock().unwrap().clone()
}

fn cp_calls(backend: &FakeBackend) -> Vec<String> {
    file_calls(backend)
        .into_iter()
        .filter(|c| c.starts_with("cp-"))
        .collect()
}

#[gpui_kit::test]
fn both_panes_list_their_folders(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("list");
    let (_window, view) = mount(&backend, &local_dir.0, cx);
    let (local, remote) = panes(&view, cx);
    local.read_with(cx, |l, _| match &l.listing {
        LocalListing::Loaded(entries) => {
            let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
            assert_eq!(names, ["conf", "etc", "notes.txt", "report.csv"]);
        }
        other => panic!("{other:?}"),
    });
    remote.read_with(cx, |r, _| assert!(matches!(r.listing, Listing::Loaded(_))));
}

#[gpui_kit::test]
fn focus_state_of_both_panes_is_observable(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("focus");
    let (window, _view) = mount(&backend, &local_dir.0, cx);
    assert_focus_observable(window, cx);
}

#[gpui_kit::test]
fn click_selects_and_double_click_opens(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("select");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (local, remote) = panes(&view, cx);

    act(window, cx, |w, cx| w.click(file_row_id("etc"), cx));
    act(window, cx, |w, cx| {
        w.click_with_modifiers(file_row_id("tmp"), ctrl(), cx)
    });
    remote.read_with(cx, |r, _| {
        assert_eq!(r.path, "/", "한 번 누르면 들어가지 않고 고른다");
        assert!(r.selection.contains("etc") && r.selection.contains("tmp"));
    });

    act(window, cx, |w, cx| w.double_click(file_row_id("etc"), cx));
    remote.read_with(cx, |r, _| assert_eq!(r.path, "/etc"));

    // 왼쪽 칸도 같다. 위 폴더로 가면 부모 폴더.
    act(window, cx, |w, cx| w.double_click(local_row_id("conf"), cx));
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(local_dir.0.join("conf").as_path()))
    });
    act(window, cx, |w, cx| w.click(LOCAL_UP_ID, cx));
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(local_dir.0.as_path()))
    });
}

#[gpui_kit::test]
fn download_button_copies_the_selection_into_the_windows_folder(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("download");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();

    act(window, cx, |w, cx| {
        w.click(file_row_id("alpine-release"), cx)
    });
    act(window, cx, |w, cx| {
        w.click_with_modifiers(file_row_id("hosts"), ctrl(), cx)
    });
    act(window, cx, |w, cx| w.click(TRANSFER_DOWNLOAD_ID, cx));

    let target = local_dir.0.display().to_string();
    assert_eq!(
        cp_calls(&backend),
        [
            format!("cp-from {PG} /etc/alpine-release {target}"),
            format!("cp-from {PG} /etc/hosts {target}"),
        ]
    );
    // 한 번에 고른 것은 전송 하나에 항목 둘로 남는다.
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        let from: Vec<_> = transfer.items.iter().map(|i| i.from.as_str()).collect();
        assert_eq!(from, ["/etc/alpine-release", "/etc/hosts"]);
        assert_eq!(transfer.outcome(), wslc_core::transfers::Outcome::Done);
    });
    remote.read_with(cx, |r, _| assert!(r.busy.is_none()));
}

#[gpui_kit::test]
fn upload_button_sends_the_windows_selection(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("upload");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/tmp".into(), cx));
    cx.run_until_parked();

    act(window, cx, |w, cx| w.click(local_row_id("notes.txt"), cx));
    act(window, cx, |w, cx| {
        w.click_with_modifiers(local_row_id("conf"), ctrl(), cx)
    });
    act(window, cx, |w, cx| w.click(TRANSFER_UPLOAD_ID, cx));

    let conf = local_dir.0.join("conf").display().to_string();
    let notes = local_dir.0.join("notes.txt").display().to_string();
    assert_eq!(
        cp_calls(&backend),
        [
            format!("cp-to {conf} {PG} /tmp"),
            format!("cp-to {notes} {PG} /tmp"),
        ],
        "폴더도 통째로, 목록 순서대로"
    );
}

#[gpui_kit::test]
fn dragging_across_transfers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("drag");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();

    act(window, cx, |w, cx| {
        w.drag_to(file_row_id("hosts"), LOCAL_DROP_ID, cx)
    });
    let target = local_dir.0.display().to_string();
    assert_eq!(
        cp_calls(&backend),
        [format!("cp-from {PG} /etc/hosts {target}")]
    );

    backend.file_calls.lock().unwrap().clear();
    act(window, cx, |w, cx| {
        w.drag_to(local_row_id("report.csv"), FILES_DROP_ID, cx)
    });
    let report = local_dir.0.join("report.csv").display().to_string();
    assert_eq!(cp_calls(&backend), [format!("cp-to {report} {PG} /etc")]);
}

#[gpui_kit::test]
fn uploading_a_folder_onto_a_folder_asks_first(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("merge");
    let (window, _view) = mount(&backend, &local_dir.0, cx);

    // 컨테이너 / 에도 etc 폴더가 있다.
    act(window, cx, |w, cx| w.click(local_row_id("etc"), cx));
    act(window, cx, |w, cx| w.click(TRANSFER_UPLOAD_ID, cx));
    assert!(cp_calls(&backend).is_empty(), "묻기 전에는 올리지 않는다");
    act(window, cx, |w, cx| {
        w.within("dialog").click(CLASH_OK_ID, cx)
    });
    let etc = local_dir.0.join("etc").display().to_string();
    assert_eq!(cp_calls(&backend), [format!("cp-to {etc} {PG} /")]);
}

#[gpui_kit::test]
fn kernel_folders_cannot_be_downloaded(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("proc");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    act(window, cx, |w, cx| w.click(file_row_id("proc"), cx));
    remote.read_with(cx, |r, _| assert!(r.selected_sources().is_none()));
    act(window, cx, |w, cx| w.click(TRANSFER_DOWNLOAD_ID, cx));
    assert!(cp_calls(&backend).is_empty());
}

#[gpui_kit::test]
fn the_files_button_opens_one_window_per_container(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, view, _store) = mount_list(backend.clone(), cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |v, cx| v.open_detail(PG.into(), window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    let before = cx.windows().len();
    act(window, cx, |w, cx| w.click(DETAIL_FILES_ID, cx));
    assert_eq!(cx.windows().len(), before + 1);
    act(window, cx, |w, cx| w.click(DETAIL_FILES_ID, cx));
    assert_eq!(cx.windows().len(), before + 1, "있던 창을 앞으로 가져온다");
}

fn notified(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    let mut found = false;
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        found = window.try_find("notification").is_some();
    })
    .unwrap();
    found
}

#[gpui_kit::test]
fn path_bar_buttons_jump_and_the_blank_area_edits(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("crumbs");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (local, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc/ssl".into(), cx));
    cx.run_until_parked();

    // 컨테이너: /, etc, ssl 버튼. etc를 누르면 /etc로.
    let bar = remote.read_with(cx, |r, _| r.path_bar());
    let etc = bar.read_with(cx, |b, _| b.segment_id(1));
    act(window, cx, |w, cx| w.click(etc, cx));
    remote.read_with(cx, |r, _| assert_eq!(r.path, "/etc"));

    // 빈 곳을 누르면 입력 칸. 고쳐서 Enter로 옮긴다.
    let blank = bar.read_with(cx, |b, _| b.blank_id());
    act(window, cx, |w, cx| w.click(blank.clone(), cx));
    assert!(bar.read_with(cx, |b, _| b.editing));
    act(window, cx, |w, cx| {
        w.input("/tmp", cx);
        w.press("enter", cx);
    });
    remote.read_with(cx, |r, _| assert_eq!(r.path, "/tmp"));
    assert!(!bar.read_with(cx, |b, _| b.editing));

    // Esc는 고치던 것을 버린다.
    act(window, cx, |w, cx| w.click(blank, cx));
    act(window, cx, |w, cx| {
        w.input("/nowhere", cx);
        w.press("escape", cx);
    });
    assert!(!bar.read_with(cx, |b, _| b.editing));
    remote.read_with(cx, |r, _| assert_eq!(r.path, "/tmp"));

    // Windows: 내 PC, 드라이브, … 맨 앞(내 PC)을 누르면 드라이브 목록.
    let local_bar = local.read_with(cx, |l, _| l.path_bar());
    let this_pc = local_bar.read_with(cx, |b, _| b.segment_id(0));
    act(window, cx, |w, cx| w.click(this_pc, cx));
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir, None);
        assert!(matches!(&l.listing, LocalListing::Loaded(d) if d.iter().all(|e| e.is_drive)));
    });
}

#[gpui_kit::test]
fn a_relative_windows_path_is_refused(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("relative");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (local, _) = panes(&view, cx);
    let bar = local.read_with(cx, |l, _| l.path_bar());
    let blank = bar.read_with(cx, |b, _| b.blank_id());
    act(window, cx, |w, cx| w.click(blank, cx));
    act(window, cx, |w, cx| {
        w.input("Users", cx);
        w.press("enter", cx);
    });
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(local_dir.0.as_path()))
    });
    assert!(notified(window, cx));
}

#[gpui_kit::test]
fn a_dropped_drive_is_not_uploaded(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("drive");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    act(window, cx, |w, cx| {
        remote.update(cx, |r, cx| r.upload(vec![PathBuf::from(r"D:\")], w, cx))
    });
    assert!(cp_calls(&backend).is_empty());
    assert!(notified(window, cx));
}

#[gpui_kit::test]
fn a_file_never_replaces_a_folder_or_the_other_way(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("kinds");
    // Windows 쪽 파일 이름이 컨테이너 /의 폴더(tmp)와 같다.
    std::fs::write(local_dir.0.join("tmp"), "file").unwrap();
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);

    // 올리기: 파일 tmp → 컨테이너 폴더 /tmp 자리. wslc는 폴더를 지우고 파일로 바꾸므로 표에서
    // 고를 수 없고, 보낼 것이 없어 보내기 버튼도 잠긴다.
    act(window, cx, |w, cx| w.click(local_row_id("tmp"), cx));
    act(window, cx, |w, cx| w.click(TRANSFER_UPLOAD_ID, cx));
    act(window, cx, |w, cx| {
        w.within("dialog").click(clash_check_id(0), cx);
        w.within("dialog").click(CLASH_OK_ID, cx);
    });
    assert!(cp_calls(&backend).is_empty());
    act(window, cx, |w, cx| {
        use gpui_kit::component::WindowExt as _;
        w.close_dialog(cx)
    });

    // 내려받기: 컨테이너 폴더 /tmp → Windows 파일 tmp 자리. 마찬가지로 막는다.
    act(window, cx, |w, cx| {
        remote.update(cx, |r, cx| {
            r.download_many(vec!["/tmp".into()], local_dir.0.clone(), w, cx)
        })
    });
    assert!(cp_calls(&backend).is_empty());
}

#[gpui_kit::test]
fn device_names_and_case_clashes_are_not_downloaded(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("names");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    for sources in [
        vec!["/tmp/nul".to_string()],
        vec!["/tmp/notes.".to_string()],
        vec!["/tmp/README".to_string(), "/tmp/readme".to_string()],
    ] {
        act(window, cx, |w, cx| {
            remote.update(cx, |r, cx| {
                r.download_many(sources, local_dir.0.clone(), w, cx)
            })
        });
    }
    assert!(cp_calls(&backend).is_empty());
}

#[test]
fn clashes_follow_what_wslc_cp_does() {
    use crate::clash_dialog::{classify, ClashKind};
    assert_eq!(classify(false, false), ClashKind::Replace);
    assert_eq!(classify(true, true), ClashKind::Merge);
    assert_eq!(classify(false, true), ClashKind::Blocked);
    assert_eq!(classify(true, false), ClashKind::Blocked);
}

#[gpui_kit::test]
fn unchecking_every_clash_leaves_nothing_to_send(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("uncheck");
    std::fs::write(local_dir.0.join("hosts"), "new hosts").unwrap();
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();

    act(window, cx, |w, cx| w.click(local_row_id("hosts"), cx));
    act(window, cx, |w, cx| w.click(TRANSFER_UPLOAD_ID, cx));
    // 하나뿐인 겹침을 풀면 보낼 것이 없어 보내기 버튼이 잠긴다.
    act(window, cx, |w, cx| {
        w.within("dialog").click(clash_check_id(0), cx)
    });
    act(window, cx, |w, cx| {
        w.within("dialog").click(CLASH_OK_ID, cx)
    });
    assert!(cp_calls(&backend).is_empty());
    // 다시 고르면 보낸다.
    act(window, cx, |w, cx| {
        w.within("dialog").click(clash_check_id(0), cx)
    });
    act(window, cx, |w, cx| {
        w.within("dialog").click(CLASH_OK_ID, cx)
    });
    let hosts = local_dir.0.join("hosts").display().to_string();
    assert_eq!(cp_calls(&backend), [format!("cp-to {hosts} {PG} /etc")]);
}

/// 마지막 파일 전송 기록.
fn last_transfer(cx: &mut TestAppContext) -> wslc_core::transfers::Transfer {
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        t.entries()
            .back()
            .map(|t| (**t).clone())
            .expect("전송 기록")
    })
}

#[gpui_kit::test]
fn uploads_record_overwrites_skips_sizes_and_failures(cx: &mut TestAppContext) {
    use wslc_core::transfers::{Direction, Outcome, Replace, Status, TransferKind};
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("record-upload");
    std::fs::write(local_dir.0.join("hosts"), "new hosts").unwrap();
    std::fs::write(local_dir.0.join("app.conf"), "x=1").unwrap();
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();

    // 겹치는 hosts는 풀어(건너뜀) 새 app.conf만 보낸다.
    act(window, cx, |w, cx| w.click(local_row_id("app.conf"), cx));
    act(window, cx, |w, cx| {
        w.click_with_modifiers(local_row_id("hosts"), ctrl(), cx)
    });
    act(window, cx, |w, cx| w.click(TRANSFER_UPLOAD_ID, cx));
    act(window, cx, |w, cx| {
        w.within("dialog").click(clash_check_id(0), cx)
    });
    act(window, cx, |w, cx| {
        w.within("dialog").click(CLASH_OK_ID, cx)
    });
    let app_conf = local_dir.0.join("app.conf").display().to_string();
    assert_eq!(cp_calls(&backend), [format!("cp-to {app_conf} {PG} /etc")]);
    let t = last_transfer(cx);
    assert_eq!((t.kind, t.direction), (TransferKind::Files, Direction::Up));
    assert_eq!(t.container_id.as_deref(), Some(PG));
    assert_eq!(t.items.len(), 2, "건너뛴 것도 남긴다");
    let conf = t.items.iter().find(|i| i.from == app_conf).unwrap();
    assert_eq!(conf.to, "/etc/app.conf");
    assert_eq!(conf.replace, Some(Replace::New));
    assert_eq!(conf.size, Some(3));
    assert_eq!(conf.status, Status::Done);
    let hosts = t.items.iter().find(|i| i.from.ends_with("hosts")).unwrap();
    assert_eq!(hosts.replace, Some(Replace::Skipped));
    assert_eq!(t.outcome(), Outcome::Done);
    assert!(t.finished.is_some());

    // 덮어쓰기로 보냈는데 실패하면 그 글과 함께 남는다.
    let hosts_path = local_dir.0.join("hosts").display().to_string();
    *backend.upload_error.lock().unwrap() = Some((hosts_path.clone(), "disk full".into()));
    act(window, cx, |w, cx| w.click(local_row_id("hosts"), cx));
    act(window, cx, |w, cx| w.click(TRANSFER_UPLOAD_ID, cx));
    act(window, cx, |w, cx| {
        w.within("dialog").click(CLASH_OK_ID, cx)
    });
    let t = last_transfer(cx);
    assert_eq!(t.items[0].from, hosts_path);
    assert_eq!(t.items[0].replace, Some(Replace::Overwrote));
    assert!(
        matches!(&t.items[0].status, Status::Failed(m) if m.contains("disk full")),
        "{:?}",
        t.items[0].status
    );
    assert_eq!(t.outcome(), Outcome::Failed);
}

#[gpui_kit::test]
fn downloads_record_overwrites(cx: &mut TestAppContext) {
    use wslc_core::transfers::{Outcome, Replace};
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("record-download");
    std::fs::write(local_dir.0.join("hosts"), "old").unwrap();
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();
    act(window, cx, |w, cx| w.click(file_row_id("hosts"), cx));
    act(window, cx, |w, cx| w.click(TRANSFER_DOWNLOAD_ID, cx));
    // 겹침을 확인하고 보내면 덮어쓴 것으로 남는다.
    act(window, cx, |w, cx| {
        w.within("dialog").click(CLASH_OK_ID, cx)
    });
    let t = last_transfer(cx);
    assert_eq!(t.items[0].from, "/etc/hosts");
    assert_eq!(t.items[0].replace, Some(Replace::Overwrote));
    assert_eq!(t.outcome(), Outcome::Done);
}

#[gpui_kit::test]
fn a_skipped_item_before_a_sent_one_keeps_the_results_in_place(cx: &mut TestAppContext) {
    use wslc_core::transfers::{Outcome, Replace, Status};
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("record-order");
    // 컨테이너 /etc에 이미 있는 alpine-release(앞)는 건너뛰고, 새 zz.conf(뒤)는 보내다 실패한다.
    std::fs::write(local_dir.0.join("alpine-release"), "3.20").unwrap();
    std::fs::write(local_dir.0.join("zz.conf"), "x").unwrap();
    let zz = local_dir.0.join("zz.conf").display().to_string();
    *backend.upload_error.lock().unwrap() = Some((zz.clone(), "denied".into()));
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();
    act(window, cx, |w, cx| {
        w.click(local_row_id("alpine-release"), cx)
    });
    act(window, cx, |w, cx| {
        w.click_with_modifiers(local_row_id("zz.conf"), ctrl(), cx)
    });
    act(window, cx, |w, cx| w.click(TRANSFER_UPLOAD_ID, cx));
    act(window, cx, |w, cx| {
        w.within("dialog").click(clash_check_id(0), cx)
    });
    act(window, cx, |w, cx| {
        w.within("dialog").click(CLASH_OK_ID, cx)
    });
    let t = last_transfer(cx);
    assert_eq!(t.items[0].replace, Some(Replace::Skipped));
    assert_eq!(t.items[0].status, Status::Done);
    assert_eq!(t.items[1].from, zz);
    assert!(matches!(&t.items[1].status, Status::Failed(m) if m.contains("denied")));
    assert_eq!(t.outcome(), Outcome::Failed);
}

#[gpui_kit::test]
fn the_same_name_twice_is_not_uploaded(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (a, b) = (LocalDir::new("dup-a"), LocalDir::new("dup-b"));
    std::fs::write(a.0.join("x.txt"), "a").unwrap();
    std::fs::write(b.0.join("x.txt"), "b").unwrap();
    let (window, view) = mount(&backend, &a.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/tmp".into(), cx));
    cx.run_until_parked();
    let paths = vec![a.0.join("x.txt"), b.0.join("x.txt")];
    cx.update_window(window, |_, window, cx| {
        remote.update(cx, |r, cx| r.upload(paths, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cp_calls(&backend).is_empty(), "서로 덮으므로 보내지 않는다");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some(), "까닭을 알린다");
    })
    .unwrap();
}

/// 다시 하기(받기): 전송 창을 양쪽 폴더로 열고 컨테이너 쪽에서 실패한 이름만 골라 둔다. 보내지는
/// 않고, 사용자가 내려받기를 누르면 그것만 받는다.
#[gpui_kit::test]
fn retry_selects_the_failed_downloads(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("retry-down");
    let (window, _list, store) = mount_list(backend.clone(), cx);
    let dir = local_dir.0.clone();
    act(window, cx, |w, cx| {
        crate::file_transfer::open_prepared(
            store.clone(),
            crate::file_transfer::Prepared {
                id: PG.into(),
                local_dir: dir,
                remote_dir: "/etc".into(),
                upload: false,
                names: vec!["hosts".into(), "gone".into()],
                left_out: 0,
            },
            w,
            cx,
        )
    });
    let (handle, view) = cx
        .update(|cx| crate::file_transfer::open_view(PG, cx))
        .expect("전송 창");
    let (local, remote) = panes(&view, cx);
    remote.read_with(cx, |r, _| {
        assert_eq!(r.path, "/etc");
        assert!(r.selection.contains("hosts"));
        assert!(!r.selection.contains("gone"), "없어진 이름은 빠진다");
    });
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(local_dir.0.as_path()))
    });
    assert!(cp_calls(&backend).is_empty(), "보내기는 사용자가 누른다");
    assert!(notified(handle, cx), "무엇을 골라 두었는지 알린다");
    act(handle, cx, |w, cx| w.click(TRANSFER_DOWNLOAD_ID, cx));
    let target = local_dir.0.display().to_string();
    assert_eq!(
        cp_calls(&backend),
        [format!("cp-from {PG} /etc/hosts {target}")]
    );
}

/// 다시 하기(올리기): Windows 쪽에서 고르고, 컨테이너 쪽은 올릴 폴더로 옮긴다.
#[gpui_kit::test]
fn retry_selects_the_failed_uploads(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("retry-up");
    let (window, _list, store) = mount_list(backend.clone(), cx);
    let dir = local_dir.0.clone();
    act(window, cx, |w, cx| {
        crate::file_transfer::open_prepared(
            store.clone(),
            crate::file_transfer::Prepared {
                id: PG.into(),
                local_dir: dir,
                remote_dir: "/etc".into(),
                upload: true,
                names: vec!["notes.txt".into()],
                left_out: 0,
            },
            w,
            cx,
        )
    });
    let (_, view) = cx
        .update(|cx| crate::file_transfer::open_view(PG, cx))
        .expect("전송 창");
    let (local, remote) = panes(&view, cx);
    local.read_with(cx, |l, _| {
        assert!(l.selection.contains("notes.txt"));
        assert!(!l.selection.contains("report.csv"));
    });
    remote.read_with(cx, |r, _| assert_eq!(r.path, "/etc"));
    assert!(cp_calls(&backend).is_empty());
}

/// 다시 하기로 골라 둔 이름은 그 폴더 몫이다. 목록이 오기 전에 다른 폴더로 옮기면 같은 이름이
/// 있어도 고르지 않는다(엉뚱한 파일을 올리지 않게).
#[gpui_kit::test]
fn retry_names_are_not_picked_in_another_folder(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (a, b) = (LocalDir::new("pending-a"), LocalDir::new("pending-b"));
    std::fs::write(a.0.join("x.txt"), "a").unwrap();
    std::fs::write(b.0.join("x.txt"), "b").unwrap();
    let (_window, view) = mount(&backend, &a.0, cx);
    let (local, _) = panes(&view, cx);
    let (dir_a, dir_b) = (a.0.clone(), b.0.clone());
    local.update(cx, |l, cx| {
        l.show(dir_a, vec!["x.txt".into()], cx);
        l.navigate(Some(dir_b), cx);
    });
    cx.run_until_parked();
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(b.0.as_path()));
        assert!(!l.selection.contains("x.txt"));
    });
}

/// 탐색기에서 왼쪽 칸으로 끌어 놓으면 복사하지 않고 그 위치를 연다(파일이면 골라 둔다).
#[gpui_kit::test]
fn dropping_from_explorer_on_the_left_opens_that_place(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (start, other) = (LocalDir::new("drop-start"), LocalDir::new("drop-other"));
    std::fs::write(other.0.join("x.txt"), "x").unwrap();
    std::fs::create_dir_all(other.0.join("sub")).unwrap();
    let (_window, view) = mount(&backend, &start.0, cx);
    let (local, _) = panes(&view, cx);
    let file = other.0.join("x.txt");
    local.update(cx, |l, cx| l.open_dropped(&[file], cx));
    cx.run_until_parked();
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(other.0.as_path()));
        assert!(l.selection.contains("x.txt"));
    });
    let sub = other.0.join("sub");
    local.update(cx, |l, cx| l.open_dropped(std::slice::from_ref(&sub), cx));
    cx.run_until_parked();
    local.read_with(cx, |l, _| assert_eq!(l.dir.as_deref(), Some(sub.as_path())));
    assert!(!start.0.join("x.txt").exists(), "복사하지 않는다");
}

fn picked_local(local: &Entity<LocalPane>, cx: &mut TestAppContext) -> Vec<&'static str> {
    let all = ["conf", "etc", "notes.txt", "report.csv"];
    local.read_with(cx, |l, _| {
        all.into_iter()
            .filter(|n| l.selection.contains(n))
            .collect()
    })
}

/// 키보드: 누른 칸에서만 움직인다. 화살표(Shift면 범위), Ctrl+A, Enter로 열기, Backspace로 위 폴더
/// (떠나온 폴더를 골라 둔다), F5로 새로 고침.
#[gpui_kit::test]
fn keyboard_moves_opens_and_goes_up(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("keys");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (local, remote) = panes(&view, cx);
    let press = |key: &str, cx: &mut TestAppContext| {
        let key = key.to_string();
        act(window, cx, move |w, cx| w.press(&key, cx));
    };

    act(window, cx, |w, cx| w.click(local_row_id("notes.txt"), cx));
    press("down", cx);
    assert_eq!(picked_local(&local, cx), ["report.csv"]);
    press("shift-up", cx);
    assert_eq!(picked_local(&local, cx), ["notes.txt", "report.csv"]);
    press("ctrl-a", cx);
    assert_eq!(
        picked_local(&local, cx),
        ["conf", "etc", "notes.txt", "report.csv"]
    );
    press("home", cx);
    assert_eq!(picked_local(&local, cx), ["conf"]);
    press("enter", cx);
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(local_dir.0.join("conf").as_path()))
    });
    press("backspace", cx);
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(local_dir.0.as_path()));
        assert_eq!(l.selection.cursor(), Some(0), "떠나온 폴더에서 이어 간다");
    });
    assert_eq!(picked_local(&local, cx), ["conf"]);
    press("down", cx);
    assert_eq!(picked_local(&local, cx), ["etc"]);

    // 새 파일은 F5로 보인다.
    std::fs::write(local_dir.0.join("new.txt"), "n").unwrap();
    press("f5", cx);
    local.read_with(cx, |l, _| match &l.listing {
        LocalListing::Loaded(entries) => assert!(entries.iter().any(|e| e.name == "new.txt")),
        other => panic!("{other:?}"),
    });

    // 컨테이너 칸을 누르면 키는 그 칸으로 간다. 왼쪽은 그대로.
    act(window, cx, |w, cx| w.click(file_row_id("etc"), cx));
    press("enter", cx);
    remote.read_with(cx, |r, _| assert_eq!(r.path, "/etc"));
    press("backspace", cx);
    remote.read_with(cx, |r, _| {
        assert_eq!(r.path, "/");
        assert!(r.selection.contains("etc"));
    });
    local.read_with(cx, |l, _| {
        assert_eq!(l.dir.as_deref(), Some(local_dir.0.as_path()))
    });
    assert!(cp_calls(&backend).is_empty(), "키로는 보내지 않는다");
}

#[gpui_kit::test]
fn cancelling_a_download_stops_the_rest_and_removes_the_partial_new_file(cx: &mut TestAppContext) {
    use wslc_core::transfers::{Outcome, Status};
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("cancel-download");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();
    // 첫 파일을 받는 도중에 취소한다.
    *backend.cancel_copy_of.lock().unwrap() = Some("/etc/alpine-release".into());

    act(window, cx, |w, cx| {
        w.click(file_row_id("alpine-release"), cx)
    });
    act(window, cx, |w, cx| {
        w.click_with_modifiers(file_row_id("hosts"), ctrl(), cx)
    });
    act(window, cx, |w, cx| w.click(TRANSFER_DOWNLOAD_ID, cx));

    assert!(
        cp_calls(&backend).is_empty(),
        "취소한 뒤의 항목은 보내지 않음: {:?}",
        cp_calls(&backend)
    );
    assert!(
        !local_dir.0.join("alpine-release").exists(),
        "새로 만들던 파일은 지움"
    );
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| {
        let transfer = t.entries().back().unwrap();
        let status: Vec<_> = transfer.items.iter().map(|i| i.status.clone()).collect();
        assert_eq!(status, [Status::Cancelled, Status::Cancelled]);
        assert_eq!(transfer.outcome(), Outcome::Interrupted);
        assert!(!t.can_cancel(transfer.id), "끝난 전송은 취소할 것이 없음");
    });
    remote.read_with(cx, |r, _| {
        assert!(r.busy.is_none());
        assert!(r.busy_transfer.is_none());
    });
    // 취소한 것은 다시 시도할 수 있다.
    list.read_with(cx, |t, _| {
        assert!(crate::retry::can_retry(t.entries().back().unwrap()))
    });
}

#[gpui_kit::test]
fn double_clicking_a_file_previews_its_text_without_copying(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    backend.file_contents.lock().unwrap().insert(
        "/etc/alpine-release".into(),
        b"\x7fELF\x02\x01\x01\x00binary".to_vec(),
    );
    let local_dir = LocalDir::new("preview");
    let (window, view) = mount(&backend, &local_dir.0, cx);
    let (_, remote) = panes(&view, cx);
    remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
    cx.run_until_parked();

    let dialog_open = |cx: &mut TestAppContext| {
        use gpui_kit::component::WindowExt as _;
        cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    };
    act(window, cx, |w, cx| w.double_click(file_row_id("hosts"), cx));
    let limit = wslc_core::files::PREVIEW_LIMIT + 1;
    assert!(
        file_calls(&backend).contains(&format!("head {PG} /etc/hosts {limit}")),
        "{:?}",
        file_calls(&backend)
    );
    assert!(cp_calls(&backend).is_empty(), "미리 보기는 복사하지 않음");
    assert!(dialog_open(cx), "글 파일은 미리 보기 대화 상자");
    act(window, cx, |w, cx| {
        assert!(w.try_find(crate::ui::LINES_DIALOG_ID).is_some());
        use gpui_kit::component::WindowExt as _;
        w.close_dialog(cx);
    });

    // 글이 아닌 파일은 대화 상자를 열지 않고 알린다. 기록에도 남기지 않는다.
    act(window, cx, |w, cx| {
        w.double_click(file_row_id("alpine-release"), cx)
    });
    assert!(!dialog_open(cx));
    let list = cx.update(crate::transfers::Transfers::get);
    list.read_with(cx, |t, _| assert!(t.entries().is_empty()));
}

/// 전송 창이 열리는 중에 또 열어도 창은 하나이고, 다시 하기로 고른 것이 그 창에 담긴다.
#[gpui_kit::test]
fn opening_the_transfer_window_twice_at_once_shows_one_window(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let local_dir = LocalDir::new("open-twice");
    let (window, _list, store) = mount_list(backend, cx);
    let dir = local_dir.0.clone();
    let before = cx.update(|cx| cx.windows().len());
    act(window, cx, |w, cx| {
        crate::file_transfer::open(store.clone(), PG.into(), w, cx);
        crate::file_transfer::open_prepared(
            store.clone(),
            crate::file_transfer::Prepared {
                id: PG.into(),
                local_dir: dir,
                remote_dir: "/etc".into(),
                upload: false,
                names: vec!["hosts".into()],
                left_out: 0,
            },
            w,
            cx,
        );
    });
    assert_eq!(cx.update(|cx| cx.windows().len()), before + 1);
    let (_, view) = cx
        .update(|cx| crate::file_transfer::open_view(PG, cx))
        .expect("전송 창");
    let (_, remote) = panes(&view, cx);
    remote.read_with(cx, |r, _| assert!(r.selection.contains("hosts")));
}
