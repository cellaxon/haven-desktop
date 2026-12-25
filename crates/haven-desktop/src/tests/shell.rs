//! 첫 실행 점검과 안내 화면.

use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};
use wslc_core::Health;

use super::fake::*;
use crate::shell::{AppConfig, Shell, ShellState, DOCS_ID, DOCS_URL, GUIDE_ID, RETRY_ID};
use crate::system_view::SYSTEM_REFRESH_ID;
use crate::workspace::Page;

fn mount_shell(
    backend: Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>) {
    cx.update(gpui_kit::init);
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    (window, shell)
}

fn problem(shell: &Entity<Shell>, cx: &mut TestAppContext) -> Option<Health> {
    shell.read_with(cx, |shell, _| match &shell.state {
        ShellState::Problem(health) => Some(health.clone()),
        _ => None,
    })
}

fn is_ready(shell: &Entity<Shell>, cx: &mut TestAppContext) -> bool {
    shell.read_with(cx, |shell, _| matches!(shell.state, ShellState::Ready(_)))
}

#[gpui_kit::test]
fn ready_wslc_opens_the_container_list(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, shell) = mount_shell(backend.clone(), cx);

    assert!(is_ready(&shell, cx));
    assert_eq!(backend.list_calls(), 1);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(GUIDE_ID).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn navigation_switches_pages(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _shell) = mount_shell(backend, cx);

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(crate::container_list::FILTER_ID).visible());
        assert!(window.try_find(SYSTEM_REFRESH_ID).is_none());

        window.click(Page::System.nav_id(), cx);
        window.render_frame(cx);
        assert!(window.find(SYSTEM_REFRESH_ID).visible());
        assert!(window.try_find(crate::container_list::FILTER_ID).is_none());

        window.click(Page::Containers.nav_id(), cx);
        window.render_frame(cx);
        assert!(window.find(crate::container_list::FILTER_ID).visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn missing_wslc_shows_guide_and_retry_recovers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.version.lock().unwrap() = VersionReply::NotInstalled;
    let (window, shell) = mount_shell(backend.clone(), cx);

    assert_eq!(problem(&shell, cx), Some(Health::NotInstalled));
    assert_eq!(backend.list_calls(), 0, "점검이 실패하면 목록을 읽지 않음");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.find(GUIDE_ID).visible(),
            "빈 화면이 아니라 안내가 보여야 함"
        );
        assert!(window.find(RETRY_ID).visible());
    })
    .unwrap();

    // 사용자가 WSL을 설치한 뒤 다시 확인을 누른다.
    *backend.version.lock().unwrap() = VersionReply::Ok("wslc 3.0.5.0".into());
    cx.update_window(window, |_, window, cx| window.click(RETRY_ID, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(is_ready(&shell, cx));
    assert_eq!(backend.list_calls(), 1);
}

#[gpui_kit::test]
fn old_wslc_is_reported_with_the_found_version(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.version.lock().unwrap() = VersionReply::Ok("wslc 2.9.3.0".into());
    let (_window, shell) = mount_shell(backend, cx);

    assert_eq!(
        problem(&shell, cx),
        Some(Health::Unsupported {
            found: "wslc 2.9.3.0".into()
        })
    );
}

#[gpui_kit::test]
fn unavailable_service_shows_cli_message_verbatim(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.info_error.lock().unwrap() = Some("가상 머신 플랫폼을 사용할 수 없습니다.".into());
    let (window, shell) = mount_shell(backend, cx);

    assert_eq!(
        problem(&shell, cx),
        Some(Health::Unavailable {
            message: "가상 머신 플랫폼을 사용할 수 없습니다.".into()
        })
    );
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("cli-message").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn docs_button_opens_the_guide_url(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.version.lock().unwrap() = VersionReply::NotInstalled;
    let (window, _shell) = mount_shell(backend, cx);

    cx.update_window(window, |_, window, cx| window.click(DOCS_ID, cx))
        .unwrap();
    assert_eq!(cx.opened_url().as_deref(), Some(DOCS_URL));
}
