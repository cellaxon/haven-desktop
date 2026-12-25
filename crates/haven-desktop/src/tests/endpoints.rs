//! 포트 화면과 상세의 포트 열기·복사.

use std::sync::Arc;

use gpui_kit::{test::TestWindowExt as _, AnyWindowHandle, AppContext as _, TestAppContext};

use super::fake::*;
use crate::container_detail::DETAIL_CLOSE_ID;
use crate::endpoints_view::{container_link_id, endpoint_copy_id, ENDPOINTS_EMPTY_ID};
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::Page;
use wslc_core::endpoints::parse_ports;

#[gpui_kit::test]
fn only_running_containers_with_published_ports_are_listed(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_ports(APP, "127.0.0.1:8080->80/tcp, 127.0.0.1:8443->443/tcp");
    backend.set_ports(PG, "127.0.0.1:5432->5432/tcp");
    backend.set_state(PG, "exited");
    let (_window, _view, store) = mount_list(backend.clone(), cx);
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    let groups = store.read_with(cx, |s, _| crate::endpoints_view::collect(s));
    assert_eq!(groups.len(), 1, "멈춘 컨테이너는 빼야 한다");
    assert_eq!(groups[0].id, APP);
    let addresses: Vec<_> = groups[0].endpoints.iter().map(|e| e.address()).collect();
    assert_eq!(addresses, ["127.0.0.1:8080", "127.0.0.1:8443"]);
    assert_eq!(
        store.read_with(cx, |s, _| crate::endpoints_view::count(s)),
        2
    );
}

#[gpui_kit::test]
fn the_ports_page_lists_and_copies_addresses(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_ports(APP, "127.0.0.1:8080->80/tcp");
    let window = mount_shell_page(&backend, Page::Ports, cx);
    let endpoint = parse_ports("127.0.0.1:8080->80/tcp").remove(0);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(endpoint_copy_id(APP, &endpoint), cx);
    })
    .unwrap();
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()),
        Some("127.0.0.1:8080".to_string())
    );
}

#[gpui_kit::test]
fn the_ports_page_explains_when_nothing_is_published(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let window = mount_shell_page(&backend, Page::Ports, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(ENDPOINTS_EMPTY_ID).is_some());
    })
    .unwrap();
}

/// 전체 앱을 띄우고 `page` 화면으로 간다.
fn mount_shell_page(
    backend: &Arc<FakeBackend>,
    page: Page,
    cx: &mut TestAppContext,
) -> AnyWindowHandle {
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
    cx.update_window(window, |_, window, cx| {
        workspace.update(cx, |w, cx| w.show(page, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    window
}

#[gpui_kit::test]
fn udp_ports_can_be_copied_but_not_opened(cx: &mut TestAppContext) {
    use crate::endpoints_view::endpoint_open_id;
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    // 같은 Windows 포트를 두 주소에 묶은 것도 따로 보인다.
    backend.set_ports(
        APP,
        "127.0.0.1:5353->53/udp, 127.0.0.1:8080->80/tcp, 192.168.1.5:8080->81/tcp",
    );
    let window = mount_shell_page(&backend, Page::Ports, cx);
    let endpoints =
        parse_ports("127.0.0.1:5353->53/udp, 127.0.0.1:8080->80/tcp, 192.168.1.5:8080->81/tcp");
    assert_eq!(endpoints.len(), 3);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let udp = &endpoints[0];
        assert!(window.try_find(endpoint_open_id(APP, udp)).is_none());
        assert!(window.try_find(endpoint_copy_id(APP, udp)).is_some());
        for tcp in &endpoints[1..] {
            assert!(window.try_find(endpoint_open_id(APP, tcp)).is_some());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn clicking_port_container_header_opens_container_detail(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_ports(APP, "127.0.0.1:8080->80/tcp");
    let window = mount_shell_page(&backend, Page::Ports, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(container_link_id(APP), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(DETAIL_CLOSE_ID).is_some());
    })
    .unwrap();
}
