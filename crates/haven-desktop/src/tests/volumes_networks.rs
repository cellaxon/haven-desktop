//! 4단계: 볼륨과 네트워크 화면.

use std::sync::Arc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::networks_view::{
    attach_toggle_id, network_connect_id, network_inspect_id, network_remove_id,
    NETWORKS_FILTER_ID, NETWORK_CREATE_ID, NETWORK_NAME_ID, NETWORK_SUBMIT_ID, NETWORK_SUBNET_ID,
};
use crate::shell::{AppConfig, Shell, ShellState};
use crate::ui::{CONFIRM_OPTION_ID, TEXT_DIALOG_ID};
use crate::volumes_view::{
    volume_inspect_id, volume_remove_id, VOLUMES_FILTER_ID, VOLUME_CREATE_ID, VOLUME_NAME_ID,
    VOLUME_PRUNE_ID, VOLUME_SUBMIT_ID,
};
use crate::workspace::{Page, Workspace};

fn mount(
    backend: Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.update(gpui_kit::init);
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    let workspace = shell.read_with(cx, |shell, _| match &shell.state {
        ShellState::Ready(w) => w.clone(),
        _ => panic!("준비 상태여야 함"),
    });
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

fn in_dialog(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(id, cx);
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

fn has(
    window: AnyWindowHandle,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut TestAppContext,
) -> bool {
    let id = id.into();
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

#[gpui_kit::test]
fn volumes_show_which_containers_use_them(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_usage(PG, "/mnt/{guid},shop-data", "shop-net");
    let (window, workspace) = mount(backend.clone(), cx);
    // 사이드바 개수를 위해 화면을 열기 전부터 읽는다.
    assert!(backend.resource_calls().contains(&"volume ls".to_string()));

    click(window, Page::Volumes.nav_id(), cx);
    let rows = workspace.read_with(cx, |w, cx| {
        w.volumes
            .read(cx)
            .table_rows(cx)
            .into_iter()
            .map(|r| (r.volume.name, r.used_by))
            .collect::<Vec<_>>()
    });
    assert!(rows.contains(&("shop-data".to_string(), vec!["shop-db".to_string()])));
    assert!(rows.contains(&("999999999999".to_string(), vec![])));
}

#[gpui_kit::test]
fn creating_a_volume_validates_the_name(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = mount(backend.clone(), cx);
    click(window, Page::Volumes.nav_id(), cx);

    click(window, VOLUME_CREATE_ID, cx);
    type_into(window, VOLUME_NAME_ID, "-bad", cx);
    in_dialog(window, VOLUME_SUBMIT_ID, cx);
    assert!(dialog_open(window, cx), "틀린 이름이면 닫지 않음");
    assert!(!backend
        .resource_calls()
        .iter()
        .any(|c| c.starts_with("volume create")));

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(VOLUME_NAME_ID, cx);
        for _ in 0..4 {
            window.press("backspace", cx);
        }
        window.input("cache", cx);
    })
    .unwrap();
    cx.run_until_parked();
    in_dialog(window, VOLUME_SUBMIT_ID, cx);
    assert!(!dialog_open(window, cx));
    assert!(backend
        .resource_calls()
        .contains(&"volume create --driver guest cache".to_string()));
}

#[gpui_kit::test]
fn removing_a_volume_in_use_shows_the_cli_message(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_usage(PG, "shop-data", "");
    *backend.volume_remove_error.lock().unwrap() = Some("볼륨이 사용 중입니다: shop-data".into());
    let (window, workspace) = mount(backend.clone(), cx);
    click(window, Page::Volumes.nav_id(), cx);

    click(window, volume_remove_id("shop-data"), cx);
    in_dialog(window, "ok", cx);
    assert!(backend
        .resource_calls()
        .contains(&"volume rm shop-data".to_string()));
    assert!(
        has(window, "notification", cx),
        "CLI 문구를 알림으로 보여야 함"
    );
    let still_there = workspace.read_with(cx, |w, cx| {
        w.volume_store
            .read(cx)
            .items
            .iter()
            .any(|v| v.name == "shop-data")
    });
    assert!(still_there);
}

#[gpui_kit::test]
fn volume_prune_needs_the_option_for_named_volumes(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = mount(backend.clone(), cx);
    click(window, Page::Volumes.nav_id(), cx);

    click(window, VOLUME_PRUNE_ID, cx);
    in_dialog(window, "ok", cx);
    assert!(backend
        .resource_calls()
        .contains(&"volume prune all=false".to_string()));

    click(window, VOLUME_PRUNE_ID, cx);
    in_dialog(window, CONFIRM_OPTION_ID, cx);
    in_dialog(window, "ok", cx);
    assert!(backend
        .resource_calls()
        .contains(&"volume prune all=true".to_string()));
}

#[gpui_kit::test]
fn inspecting_shows_raw_json(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = mount(backend.clone(), cx);
    click(window, Page::Volumes.nav_id(), cx);
    click(window, volume_inspect_id("shop-data"), cx);
    assert!(has(window, TEXT_DIALOG_ID, cx));
    assert!(backend
        .resource_calls()
        .contains(&"volume inspect shop-data".to_string()));
}

#[gpui_kit::test]
fn inspecting_a_network_shows_raw_json(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = mount(backend.clone(), cx);
    click(window, Page::Networks.nav_id(), cx);
    click(window, network_inspect_id("shop-net"), cx);
    assert!(backend
        .resource_calls()
        .contains(&"network inspect shop-net".to_string()));
}

#[gpui_kit::test]
fn builtin_networks_cannot_be_removed(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = mount(backend.clone(), cx);
    click(window, Page::Networks.nav_id(), cx);

    click(window, network_remove_id("bridge"), cx);
    assert!(
        !dialog_open(window, cx),
        "기본 네트워크 삭제 버튼은 꺼져 있어야 함"
    );

    click(window, network_remove_id("shop-net"), cx);
    in_dialog(window, "ok", cx);
    assert!(backend
        .resource_calls()
        .contains(&"network rm shop-net".to_string()));
}

#[gpui_kit::test]
fn creating_a_network_checks_the_subnet(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = mount(backend.clone(), cx);
    click(window, Page::Networks.nav_id(), cx);

    click(window, NETWORK_CREATE_ID, cx);
    type_into(window, NETWORK_NAME_ID, "api-net", cx);
    type_into(window, NETWORK_SUBNET_ID, "10.10.0.0", cx);
    in_dialog(window, NETWORK_SUBMIT_ID, cx);
    assert!(dialog_open(window, cx), "CIDR가 아니면 닫지 않음");

    type_into(window, NETWORK_SUBNET_ID, "/24", cx);
    in_dialog(window, NETWORK_SUBMIT_ID, cx);
    assert!(!dialog_open(window, cx));
    assert!(backend
        .resource_calls()
        .contains(&"network create --subnet 10.10.0.0/24 api-net".to_string()));
}

#[gpui_kit::test]
fn attach_dialog_connects_and_disconnects_containers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_usage(PG, "", "shop-net");
    let (window, _workspace) = mount(backend.clone(), cx);
    click(window, Page::Networks.nav_id(), cx);

    click(window, network_connect_id("shop-net"), cx);
    in_dialog(window, attach_toggle_id(APP), cx);
    assert!(backend
        .resource_calls()
        .contains(&format!("network connect shop-net {APP}")));
    assert!(!dialog_open(window, cx));

    click(window, network_connect_id("shop-net"), cx);
    in_dialog(window, attach_toggle_id(PG), cx);
    assert!(backend
        .resource_calls()
        .contains(&format!("network disconnect shop-net {PG}")));
}

#[gpui_kit::test]
fn volumes_and_networks_filter_by_query(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = mount(backend, cx);

    click(window, Page::Volumes.nav_id(), cx);
    assert!(has(window, volume_inspect_id("shop-data"), cx));
    assert!(has(window, volume_inspect_id("999999999999"), cx));
    type_into(window, VOLUMES_FILTER_ID, "shop", cx);
    assert!(has(window, volume_inspect_id("shop-data"), cx));
    assert!(!has(window, volume_inspect_id("999999999999"), cx));

    click(window, Page::Networks.nav_id(), cx);
    assert!(has(window, network_inspect_id("shop-net"), cx));
    assert!(has(window, network_inspect_id("bridge"), cx));
    type_into(window, NETWORKS_FILTER_ID, "shop", cx);
    let shown = workspace.read_with(cx, |w, cx| w.networks.read(cx).table_rows(cx).len());
    assert_eq!(shown, 1);
    assert!(has(window, network_inspect_id("shop-net"), cx));
    assert!(!has(window, network_inspect_id("bridge"), cx));
}
