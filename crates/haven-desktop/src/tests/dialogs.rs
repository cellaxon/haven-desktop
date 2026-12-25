//! 공통 확인 대화 상자.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use gpui_kit::component::{button::Button, WindowExt as _};
use gpui_kit::{
    div, test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Context, IntoElement,
    ParentElement as _, Render, Styled as _, TestAppContext, Window,
};

use super::fake::test_window_options;
use crate::ui::{self, Confirm};

const ACTION_ID: &str = "danger-action";

struct ConfirmView {
    confirmed: Arc<AtomicUsize>,
}

impl Render for ConfirmView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let confirmed = self.confirmed.clone();
        div()
            .size_full()
            .child(
                Button::new(ACTION_ID)
                    .label("삭제")
                    .on_click(move |_, window, cx| {
                        let confirmed = confirmed.clone();
                        ui::confirm(
                            window,
                            cx,
                            Confirm::danger("컨테이너 삭제", "컨테이너 1개가 삭제됩니다.", "삭제"),
                            move |_, _, _| {
                                confirmed.fetch_add(1, Ordering::SeqCst);
                            },
                        );
                    }),
            )
    }
}

fn mount(cx: &mut TestAppContext) -> (AnyWindowHandle, Arc<AtomicUsize>) {
    cx.update(gpui_kit::init);
    let confirmed = Arc::new(AtomicUsize::new(0));
    let counter = confirmed.clone();
    let (window, _) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |_, cx| {
            cx.new(|_| ConfirmView { confirmed: counter })
        })
    });
    (window, confirmed)
}

#[gpui_kit::test]
fn cancel_does_not_run_the_action(cx: &mut TestAppContext) {
    let (window, confirmed) = mount(cx);
    cx.update_window(window, |_, window, cx| {
        window.click(ACTION_ID, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.within("dialog").click("cancel", cx);
        assert!(!window.has_active_dialog(cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(confirmed.load(Ordering::SeqCst), 0);
}

#[gpui_kit::test]
fn confirm_runs_the_action_once(cx: &mut TestAppContext) {
    let (window, confirmed) = mount(cx);
    cx.update_window(window, |_, window, cx| {
        window.click(ACTION_ID, cx);
        window.render_frame(cx);
        window.within("dialog").click("ok", cx);
        assert!(!window.has_active_dialog(cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(confirmed.load(Ordering::SeqCst), 1);
}
