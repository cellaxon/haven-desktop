//! 이미지·볼륨·네트워크 화면의 여러 개 고르기와 일괄 삭제.

use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::bulk;
use crate::image_table::image_check_all_id;
use crate::networks_view::NETWORK_PREFIX;
use crate::resource_table::{check_all_id, check_id};
use crate::shell::{AppConfig, Shell, ShellState};
use crate::volumes_view::VOLUME_PREFIX;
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

fn has(
    window: AnyWindowHandle,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut TestAppContext,
) -> bool {
    let id = id.into();
    let mut found = false;
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        found = window.try_find(id).is_some();
    })
    .unwrap();
    found
}

fn removes(backend: &FakeBackend, prefix: &str) -> Vec<String> {
    backend
        .resource_calls()
        .into_iter()
        .filter(|c| c.starts_with(prefix))
        .collect()
}

#[gpui_kit::test]
fn checked_volumes_are_removed_together_skipping_those_in_use(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_usage(PG, "shop-data", "");
    let (window, _) = mount(backend.clone(), cx);
    act(window, cx, |w, cx| w.click(Page::Volumes.nav_id(), cx));
    assert!(
        !has(window, bulk::bar_id(VOLUME_PREFIX), cx),
        "고르기 전에는 막대가 없다"
    );

    act(window, cx, |w, cx| w.click(check_all_id(VOLUME_PREFIX), cx));
    assert!(has(window, bulk::bar_id(VOLUME_PREFIX), cx));
    act(window, cx, |w, cx| {
        w.click(bulk::remove_id(VOLUME_PREFIX), cx)
    });
    assert!(
        removes(&backend, "volume rm").is_empty(),
        "묻기 전에는 지우지 않는다"
    );
    act(window, cx, |w, cx| w.within("dialog").click("ok", cx));
    // 쓰는 중인 shop-data는 건너뛰고 익명 볼륨만.
    assert_eq!(removes(&backend, "volume rm"), ["volume rm 999999999999"]);
    // 지운 것은 목록에서 빠지며 풀리고, 건너뛴 것(쓰는 중)은 고른 채로 남는다.
    assert!(has(window, bulk::bar_id(VOLUME_PREFIX), cx));
}

#[gpui_kit::test]
fn built_in_networks_cannot_be_selected(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = mount(backend.clone(), cx);
    act(window, cx, |w, cx| w.click(Page::Networks.nav_id(), cx));
    // bridge의 체크 상자는 잠겨 있고, 모두 고르기에도 들지 않는다.
    act(window, cx, |w, cx| {
        w.click(check_id(NETWORK_PREFIX, "bridge"), cx)
    });
    assert!(!has(window, bulk::bar_id(NETWORK_PREFIX), cx));
    act(window, cx, |w, cx| {
        w.click(check_all_id(NETWORK_PREFIX), cx)
    });
    act(window, cx, |w, cx| {
        w.click(bulk::remove_id(NETWORK_PREFIX), cx)
    });
    act(window, cx, |w, cx| w.within("dialog").click("ok", cx));
    assert_eq!(removes(&backend, "network rm"), ["network rm shop-net"]);
    // 머리를 다시 누르면 모두 푼다.
    act(window, cx, |w, cx| {
        w.click(check_all_id(NETWORK_PREFIX), cx)
    });
    let _ = workspace;
}

#[gpui_kit::test]
fn nothing_removable_only_explains(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_usage(PG, "shop-data,999999999999", "");
    let (window, _) = mount(backend.clone(), cx);
    act(window, cx, |w, cx| w.click(Page::Volumes.nav_id(), cx));
    act(window, cx, |w, cx| w.click(check_all_id(VOLUME_PREFIX), cx));
    act(window, cx, |w, cx| {
        w.click(bulk::remove_id(VOLUME_PREFIX), cx)
    });
    assert!(has(window, "notification", cx));
    assert!(
        !has(window, "dialog", cx),
        "지울 것이 없으면 확인 창을 띄우지 않는다"
    );
    assert!(removes(&backend, "volume rm").is_empty());
}

#[gpui_kit::test]
fn failures_are_reported_and_stay_selected(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.volume_remove_error.lock().unwrap() = Some("볼륨이 사용 중입니다".into());
    let (window, _) = mount(backend.clone(), cx);
    act(window, cx, |w, cx| w.click(Page::Volumes.nav_id(), cx));
    act(window, cx, |w, cx| w.click(check_all_id(VOLUME_PREFIX), cx));
    act(window, cx, |w, cx| {
        w.click(bulk::remove_id(VOLUME_PREFIX), cx)
    });
    act(window, cx, |w, cx| w.within("dialog").click("ok", cx));
    assert_eq!(
        removes(&backend, "volume rm").len(),
        2,
        "하나가 실패해도 계속한다"
    );
    assert!(has(window, "notification", cx));
    assert!(
        has(window, bulk::bar_id(VOLUME_PREFIX), cx),
        "실패한 것은 고른 채로 남아 다시 할 수 있다"
    );
}

#[test]
fn plural_wording_in_english() {
    use crate::check_column::counted;
    wslc_core::i18n::init(Some(wslc_core::i18n::Lang::En));
    assert_eq!(counted("volume", 1), "1 volume");
    assert_eq!(counted("volume", 3), "3 volumes");
    wslc_core::i18n::init(Some(wslc_core::i18n::Lang::Ko));
    assert_eq!(counted("볼륨", 3), "볼륨 3개");
}
#[gpui_kit::test]
fn checked_images_skip_those_used_by_containers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = mount(backend.clone(), cx);
    act(window, cx, |w, cx| w.click(Page::Images.nav_id(), cx));
    act(window, cx, |w, cx| w.click(image_check_all_id(), cx));
    let images = workspace.read_with(cx, |w, cx| w.image_store.read(cx).items.clone());
    let unused: Vec<String> = images
        .iter()
        .filter(|i| i.container_count() == 0)
        .map(|i| {
            if i.dangling() {
                i.id.clone()
            } else {
                i.reference()
            }
        })
        .collect();
    assert!(
        !unused.is_empty() && unused.len() < images.len(),
        "본보기에 둘 다 있어야 한다"
    );
    act(window, cx, |w, cx| {
        w.click(bulk::remove_id(crate::images_view::IMAGE_PREFIX), cx)
    });
    act(window, cx, |w, cx| w.within("dialog").click("ok", cx));
    let calls = backend.image_calls.lock().unwrap().clone();
    let removed: Vec<_> = calls
        .iter()
        .filter(|c| c.starts_with("rmi "))
        .cloned()
        .collect();
    assert_eq!(removed.len(), unused.len(), "{removed:?}");
    assert!(
        removed.iter().all(|c| c.ends_with("force=false")),
        "일괄 삭제는 강제하지 않는다"
    );
}
