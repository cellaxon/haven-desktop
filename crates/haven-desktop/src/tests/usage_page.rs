//! 사용량 화면: 세션 디스크, 내용 요약, wslc 세션 자원 설정.
//!
//! 실제 세션 디스크와 wslc 설정 파일은 쓰지 않는다. 디스크는 본보기 값을 넣고, 설정 파일은
//! 테스트마다 임시 폴더에 만든다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};
use wslc_core::disk::{DriveSpace, HostFile, SessionDisk};
use wslc_core::wslc_settings::SessionKey;

use super::fake::*;
use crate::settings::AppSettings;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::usage_view::{
    goto_id, session_input_id, UsageView, CONTENT_CARD_ID, DISK_CARD_ID, GUEST_USAGE_ID,
    MEASURE_ID, RECLAIM_ID, RESTART_NOTICE_ID, SESSION_ERROR_ID, SESSION_RESTART_ID,
    SESSION_SAVE_ID,
};
use crate::workspace::{Page, Workspace};

const TEMPLATE: &str = "# wslc user settings\nsession:\n  # Maximum disk image size (e.g. 500GB default: 1TB)\n  # maxStorageSize: default\n\n  # idleTimeout: default\n";

fn open_usage(
    backend: &Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>, Entity<UsageView>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(None, cx);
    });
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
    click(window, Page::Usage.nav_id(), cx);
    let usage = workspace.read_with(cx, |w, _| w.usage.clone());
    (window, workspace, usage)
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

fn has(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn replace(window: AnyWindowHandle, id: &'static str, text: &str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
        window.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn in_dialog(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 차지하는 크기 2GiB인 본보기 디스크.
fn sample_disk() -> SessionDisk {
    SessionDisk {
        session: "haven-desktop-test".into(),
        vhdx: r"C:\x\storage.vhdx".into(),
        file: Some(HostFile {
            length: 2 << 30,
            allocated: 2 << 30,
        }),
        drive: Some(DriveSpace {
            free: 100 << 30,
            total: 500 << 30,
        }),
    }
}

/// 테스트마다 다른 임시 설정 파일.
fn temp_settings(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("haven-desktop-usage-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.yaml");
    std::fs::write(&path, TEMPLATE).unwrap();
    path
}

fn use_settings(
    usage: &Entity<UsageView>,
    path: &Path,
    window: AnyWindowHandle,
    cx: &mut TestAppContext,
) {
    let path = path.to_path_buf();
    cx.update_window(window, |_, window, cx| {
        usage.update(cx, |u, cx| {
            u.settings_path = Some(path);
            u.refresh(window, cx);
        })
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn shows_disk_and_content_cards_without_starting_the_session(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _, _) = open_usage(&backend, cx);
    assert!(has(window, DISK_CARD_ID, cx));
    assert!(has(window, CONTENT_CARD_ID, cx));
    assert_eq!(
        *backend.guest_disk_calls.lock().unwrap(),
        0,
        "꺼진 세션을 재려고 켜지 않음"
    );
}

#[gpui_kit::test]
fn measuring_shows_guest_usage_and_reclaimable_space(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _, usage) = open_usage(&backend, cx);
    usage.update(cx, |u, cx| {
        u.disk = Some(sample_disk());
        cx.notify();
    });
    assert!(!has(window, RECLAIM_ID, cx));
    click(window, MEASURE_ID, cx);
    assert_eq!(*backend.guest_disk_calls.lock().unwrap(), 1);
    assert!(has(window, GUEST_USAGE_ID, cx));
    assert!(has(window, RECLAIM_ID, cx));
    usage.read_with(cx, |u, _| {
        let guest = u.guest.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(guest.used, 750 << 20);
    });

    // 실패하면 오류를 보이고 되찾을 공간은 감춘다.
    *backend.guest_disk.lock().unwrap() = None;
    click(window, MEASURE_ID, cx);
    assert!(!has(window, RECLAIM_ID, cx));
    usage.read_with(cx, |u, _| assert!(u.guest.as_ref().unwrap().is_err()));
}

#[gpui_kit::test]
fn saving_writes_only_the_changed_keys_and_asks_for_a_restart(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _, usage) = open_usage(&backend, cx);
    let path = temp_settings("save");
    use_settings(&usage, &path, window, cx);

    replace(
        window,
        session_input_id(SessionKey::MaxStorageSize),
        "200GB",
        cx,
    );
    replace(window, session_input_id(SessionKey::CpuCount), "4", cx);
    assert!(!has(window, RESTART_NOTICE_ID, cx));
    click(window, SESSION_SAVE_ID, cx);

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("  maxStorageSize: 200GB\n"), "{text}");
    assert!(text.contains("  cpuCount: 4\n"), "{text}");
    assert!(
        text.contains("  # idleTimeout: default\n"),
        "손대지 않은 키는 그대로"
    );
    assert!(text.contains("# Maximum disk image size"), "주석 유지");
    assert_eq!(
        std::fs::read_to_string(path.with_extension("yaml.bak")).unwrap(),
        TEMPLATE,
        "처음 고칠 때 원본을 남김"
    );
    assert!(!has(window, SESSION_ERROR_ID, cx));
    assert!(has(window, RESTART_NOTICE_ID, cx));

    // 다시 시작: 확인 뒤 기본 세션만 종료한다.
    click(window, SESSION_RESTART_ID, cx);
    in_dialog(window, "ok", cx);
    assert!(backend
        .resource_calls()
        .contains(&"--session haven-desktop-test system session terminate".to_string()));
    assert!(!has(window, RESTART_NOTICE_ID, cx));

    // 비우면 기본값으로 돌린다(주석 처리).
    replace(window, session_input_id(SessionKey::CpuCount), "", cx);
    click(window, SESSION_SAVE_ID, cx);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("  # cpuCount: default\n"), "{text}");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[gpui_kit::test]
fn invalid_values_and_too_small_limits_are_refused(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _, usage) = open_usage(&backend, cx);
    let path = temp_settings("invalid");
    use_settings(&usage, &path, window, cx);

    replace(window, session_input_id(SessionKey::MemorySize), "lots", cx);
    click(window, SESSION_SAVE_ID, cx);
    assert!(has(window, SESSION_ERROR_ID, cx));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), TEMPLATE);

    // 지금 디스크(2GiB)보다 작은 한도는 막는다.
    replace(window, session_input_id(SessionKey::MemorySize), "", cx);
    usage.update(cx, |u, cx| {
        u.disk = Some(sample_disk());
        cx.notify();
    });
    replace(
        window,
        session_input_id(SessionKey::MaxStorageSize),
        "1GB",
        cx,
    );
    click(window, SESSION_SAVE_ID, cx);
    assert!(has(window, SESSION_ERROR_ID, cx));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), TEMPLATE);
    usage.read_with(cx, |u, _| assert!(!u.restart_needed));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[gpui_kit::test]
fn unsaved_input_survives_leaving_the_page_but_file_changes_reload(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _, usage) = open_usage(&backend, cx);
    let path = temp_settings("keep");
    use_settings(&usage, &path, window, cx);
    let value = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window
                .find(session_input_id(SessionKey::IdleTimeout))
                .value()
                .map(|v| v.to_string())
                .unwrap_or_default()
        })
        .unwrap()
    };

    replace(window, session_input_id(SessionKey::IdleTimeout), "90", cx);
    click(window, Page::Images.nav_id(), cx);
    click(window, Page::Usage.nav_id(), cx);
    assert_eq!(value(cx), "90", "파일이 그대로면 입력을 지우지 않음");

    std::fs::write(&path, "session:\n  idleTimeout: 120\n").unwrap();
    click(window, Page::Images.nav_id(), cx);
    click(window, Page::Usage.nav_id(), cx);
    assert_eq!(value(cx), "120", "파일이 바뀌면 다시 읽음");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[gpui_kit::test]
fn flow_style_settings_file_is_left_alone(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _, usage) = open_usage(&backend, cx);
    let path = temp_settings("flow");
    std::fs::write(&path, "session: { cpuCount: 4 }\n").unwrap();
    use_settings(&usage, &path, window, cx);
    replace(window, session_input_id(SessionKey::IdleTimeout), "60", cx);
    click(window, SESSION_SAVE_ID, cx);
    assert!(has(window, SESSION_ERROR_ID, cx));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "session: { cpuCount: 4 }\n"
    );
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[gpui_kit::test]
fn content_rows_open_the_page_that_can_clean_up(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace, _) = open_usage(&backend, cx);
    click(window, goto_id(Page::Images), cx);
    workspace.read_with(cx, |w, _| assert_eq!(w.page, Page::Images));
}
