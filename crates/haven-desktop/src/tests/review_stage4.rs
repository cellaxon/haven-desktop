//! 4단계 리뷰에서 고친 문제의 회귀 테스트: 이미지도 공통 저장소를 쓰고, 상세 보기가 있다.

use gpui_kit::{test::TestWindowExt as _, AppContext as _, TestAppContext};

use super::fake::*;
use crate::images_view::image_inspect_id;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::ui::TEXT_DIALOG_ID;
use crate::workspace::Page;

#[gpui_kit::test]
fn images_have_a_raw_json_detail_like_volumes_and_networks(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    cx.update(gpui_kit::init);
    let backend_for_shell = backend.clone();
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend_for_shell, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, _| matches!(s.state, ShellState::Ready(_))));

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(Page::Images.nav_id(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(image_inspect_id("c3d4e5f6a7b8"), cx);
    })
    .unwrap();
    cx.run_until_parked();

    assert!(backend
        .image_calls()
        .contains(&"image inspect postgres:16-alpine".to_string()));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(TEXT_DIALOG_ID).visible());
    })
    .unwrap();
}
