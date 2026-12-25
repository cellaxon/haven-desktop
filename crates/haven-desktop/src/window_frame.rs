//! 앱이 그리는 제목 표시줄. Windows의 기본 제목 표시줄(늘 흰색이나 시스템 색) 대신 테마 색으로
//! 그려 창 위쪽과 본문이 한 화면처럼 보이게 한다(VS Code와 같은 방식).
//!
//! [`open`]으로 연 창은 위에 제목 표시줄([`TitleBar`])이 있고 그 아래에 내용을 둔다. 최소화·최대화·
//! 닫기 단추와 끌어서 옮기기, 두 번 눌러 최대화, 창 가장자리 크기 바꾸기는 Windows가 그대로 한다
//! (단추 자리를 Windows에 알린다). 작업 표시줄과 Alt+Tab에는 창 제목이 그대로 쓰인다.

use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, TitleBar};
use gpui_kit::*;

pub const TITLE_BAR_ID: &str = "app-title-bar";

/// 창 아이콘(제목 표시줄 왼쪽).
static ICON: &[u8] = include_bytes!("../../../assets/brand/icon-16.svg");

/// 제목 표시줄과 그 아래 내용.
pub struct Framed<V> {
    title: SharedString,
    view: Entity<V>,
    icon: Arc<Image>,
}

impl<V> Framed<V> {
    /// 제목 표시줄 아래의 내용.
    #[cfg(test)]
    pub fn view(&self) -> &Entity<V> {
        &self.view
    }
}

impl<V: Render> Render for Framed<V> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, border, muted) = (theme.sidebar, theme.border, theme.muted_foreground);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                TitleBar::new()
                    // 기본은 위에서 아래로 바뀌는 색이다. 사이드바와 같은 한 색으로 칠해 이어 보이게 한다.
                    .bg(background)
                    .border_color(border)
                    .child(
                        div()
                            .id(TITLE_BAR_ID)
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(muted)
                            .child(img(self.icon.clone()).size_4().flex_shrink_0())
                            .child(div().truncate().child(self.title.clone()))
                            .test_support(),
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.view.clone()))
    }
}

/// 제목 표시줄을 앱이 그리는 창을 연다. `options`의 제목 표시줄 설정은 바꾸고 나머지는 그대로 쓴다.
/// 창은 조금 뒤에 열린다. 돌려주는 작업은 [`gpui_kit::open_window`]처럼 `build`가 만든 내용으로 끝나며,
/// 끝나기 전에 버리면 창을 열지 않는다.
pub fn open<V: Render>(
    title: impl Into<SharedString>,
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<Result<(AnyWindowHandle, Entity<V>)>> {
    let title = title.into();
    let base = TitleBar::window_options();
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            // 작업 표시줄·Alt+Tab, 단일 실행 확인(창 제목으로 찾는다)이 쓴다.
            title: Some(title.clone()),
            ..TitleBar::title_bar_options()
        }),
        app_owns_titlebar_drag: base.app_owns_titlebar_drag,
        ..options
    };
    let icon = Arc::new(Image::from_bytes(ImageFormat::Svg, ICON.to_vec()));
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        let view = build(window, cx);
        cx.new(|_| Framed { title, view, icon })
    });
    cx.spawn(async move |cx| {
        let (handle, framed) = opened.await?;
        let view = cx.update(|cx| framed.read(cx).view.clone());
        Ok((handle, view))
    })
}
