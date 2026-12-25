//! 토스트 알림: 창이 앞에 없을 때만, 종류별 설정을 따라, 비정상·예상 밖 종료를 보낸다.

use std::sync::Arc;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, VisualTestContext};

use super::fake::*;
use crate::settings::AppSettings;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::toast::Sent;
use crate::workspace::Workspace;

fn open(
    backend: &Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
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
    (window, workspace)
}

fn sent(cx: &mut TestAppContext) -> Vec<(String, String)> {
    cx.read(|cx| {
        cx.try_global::<Sent>()
            .map(|s| s.0.clone())
            .unwrap_or_default()
    })
}

#[gpui_kit::test]
fn crashes_are_toasted_only_when_the_window_is_not_in_front(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open(&backend, cx);
    cx.update_window(window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    // 창이 앞에 있으면 앱 안 알림으로 충분하다.
    backend.push_event_with("container", "die", &[("name", "web"), ("exitCode", "1")]);
    cx.run_until_parked();
    cx.executor().advance_clock(crate::store::CRASH_BATCH);
    cx.run_until_parked();
    assert!(sent(cx).is_empty());

    VisualTestContext::from_window(window, cx).deactivate_window();
    backend.push_event_with("container", "die", &[("name", "db"), ("exitCode", "3")]);
    // 사용자가 멈춘 것(kill 뒤 137)은 알리지 않는다.
    backend.push_event_with("container", "kill", &[("name", "api")]);
    backend.push_event_with("container", "die", &[("name", "api"), ("exitCode", "137")]);
    cx.run_until_parked();
    cx.executor().advance_clock(crate::store::CRASH_BATCH);
    cx.run_until_parked();
    let toasts = sent(cx);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(toasts[0].1.contains("db"), "{toasts:?}");

    // 설정에서 끄면 보내지 않는다.
    cx.update(|cx| AppSettings::update(cx, |s| s.notify_problems = false));
    backend.push_event_with("container", "die", &[("name", "other"), ("exitCode", "4")]);
    cx.run_until_parked();
    cx.executor().advance_clock(crate::store::CRASH_BATCH);
    cx.run_until_parked();
    assert_eq!(sent(cx).len(), 1);
}

#[gpui_kit::test]
fn crash_bursts_and_restart_loops_send_one_toast(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open(&backend, cx);
    VisualTestContext::from_window(window, cx).deactivate_window();
    // WSL이 멈춰 넷이 한꺼번에 끝났다.
    for name in ["a", "b", "c", "d"] {
        backend.push_event_with("container", "die", &[("name", name), ("exitCode", "255")]);
    }
    cx.run_until_parked();
    cx.executor().advance_clock(crate::store::CRASH_BATCH);
    cx.run_until_parked();
    let toasts = sent(cx);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(toasts[0].0.contains('4'), "{toasts:?}");
    assert!(
        toasts[0].1.contains("a") && toasts[0].1.contains('1'),
        "앞 셋과 '외 1개': {toasts:?}"
    );
    // 같은 컨테이너가 재시작을 되풀이해도 한동안 다시 알리지 않는다.
    for _ in 0..5 {
        backend.push_event_with("container", "die", &[("name", "a"), ("exitCode", "255")]);
    }
    cx.run_until_parked();
    cx.executor().advance_clock(crate::store::CRASH_BATCH);
    cx.run_until_parked();
    assert_eq!(sent(cx).len(), 1);
}

#[gpui_kit::test]
fn queued_pulls_are_toasted_once_at_the_end(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    VisualTestContext::from_window(window, cx).deactivate_window();
    cx.update_window(window, |_, window, cx| {
        let images = workspace.read(cx).images.clone();
        images.update(cx, |v, cx| {
            v.queue_pulls(vec!["alpine:3.20".into(), "nginx:1.27".into()], window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    backend.finish_pull("alpine:3.20", true);
    cx.run_until_parked();
    assert!(sent(cx).is_empty(), "줄이 남아 있으면 아직 알리지 않는다");
    backend.finish_pull("nginx:1.27", false);
    cx.run_until_parked();
    let toasts = sent(cx);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(toasts[0].0.contains("2개 중 1개"), "{toasts:?}");
    assert!(toasts[0].1.contains("nginx:1.27"), "{toasts:?}");
}

#[gpui_kit::test]
fn finished_pulls_are_toasted_when_away(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    VisualTestContext::from_window(window, cx).deactivate_window();
    cx.update_window(window, |_, window, cx| {
        let images = workspace.read(cx).images.clone();
        images.update(cx, |v, cx| {
            v.queue_pulls(vec!["alpine:3.20".into()], window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    backend.finish_pull("alpine:3.20", true);
    cx.run_until_parked();
    let toasts = sent(cx);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(toasts[0].0.contains("alpine:3.20"), "{toasts:?}");
}
