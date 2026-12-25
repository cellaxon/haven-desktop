//! 3단계 리뷰에서 고친 문제의 회귀 테스트.

use std::sync::Arc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::images_view::{image_run_id, image_tag_id, TAG_INPUT_ID, TAG_SUBMIT_ID};
use crate::run_form::RUN_SUBMIT_ID;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::{Page, Workspace};

const POSTGRES: &str = "c3d4e5f6a7b8";

fn open_images(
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
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(Page::Images.nav_id(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    (window, workspace)
}

#[gpui_kit::test]
fn invalid_tag_explains_why_and_keeps_the_dialog(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(backend.clone(), cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(image_tag_id(POSTGRES), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(TAG_INPUT_ID, cx);
        window.input("has space", cx);
        window.render_frame(cx);
        window.within("dialog").click(TAG_SUBMIT_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx), "틀린 입력이면 닫지 않음");
        assert!(
            window.try_find("notification").is_some(),
            "이유를 알려야 함"
        );
    })
    .unwrap();
    assert!(!backend.image_calls().iter().any(|c| c.starts_with("tag")));
}

#[gpui_kit::test]
fn starting_a_container_is_shown_until_it_finishes(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(backend, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(image_run_id(POSTGRES), cx);
    })
    .unwrap();
    cx.run_until_parked();

    let starting = cx
        .update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.within("dialog").click(RUN_SUBMIT_ID, cx);
            // 백그라운드 작업이 돌기 전: 만드는 중으로 보여야 한다.
            workspace.read(cx).image_store.read(cx).starting
        })
        .unwrap();
    assert_eq!(starting, 1);

    cx.run_until_parked();
    let starting = workspace.read_with(cx, |w, cx| w.image_store.read(cx).starting);
    assert_eq!(starting, 0);
}
