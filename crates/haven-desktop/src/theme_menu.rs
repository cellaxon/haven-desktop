//! 테마 메뉴. 사이드바 맨 아래의 테마 단추와 설정 → 일반의 테마 단추가 같은 메뉴를 연다.
//!
//! 메뉴는 "시스템 설정 따름" 하나와 라이트·다크 묶음으로 나뉜 테마 목록이다. 테마마다 색 견본
//! (바탕·주 색·실행 색)을 보이고, 고른 것에 체크를 단다. 시스템 설정을 따르는 동안 운영체제가
//! 라이트·다크를 바꾸면 단추에 보이는 테마 이름도 따라 바뀐다.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
    ActiveTheme as _, Side, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::i18n::tr;

use crate::settings::{apply_theme, AppSettings, AppTheme, ThemeChoice};
use crate::style;

/// 사이드바 맨 아래의 테마 단추.
pub const SIDEBAR_THEME_ID: &str = "sidebar-theme";
/// 설정 → 일반의 테마 단추.
pub const SETTINGS_THEME_ID: &str = "settings-theme";

/// 테마 메뉴를 스크롤 없이 다 보일 때의 높이(논리 픽셀, 어림값).
const MENU_HEIGHT: f32 = 530.;
/// 메뉴가 쓰지 않을 높이: 사이드바 맨 아래의 테마 단추(메뉴는 그 위로 열린다)와 위아래 여백.
const RESERVED: f32 = 80.;

/// 메뉴의 항목 차례. 점검 도구는 메뉴 항목을 번호로 누르므로(구분선도 센다) 이 차례를 따른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Choice(ThemeChoice),
    Heading(bool),
    Separator,
}

/// 메뉴에 보일 항목: 시스템, 구분선, "라이트" 머리글과 라이트 테마, 구분선, "다크" 머리글과 다크 테마.
pub fn entries() -> Vec<Entry> {
    let mut entries = vec![Entry::Choice(ThemeChoice::System)];
    for dark in [false, true] {
        entries.push(Entry::Separator);
        entries.push(Entry::Heading(dark));
        entries.extend(
            AppTheme::ALL
                .into_iter()
                .filter(|t| t.is_dark() == dark)
                .map(|t| Entry::Choice(ThemeChoice::Fixed(t))),
        );
    }
    entries
}

/// 지금 고른 테마(설정)와 실제로 입힌 테마.
fn current(cx: &App) -> (ThemeChoice, AppTheme) {
    let choice = if cx.has_global::<AppSettings>() {
        AppSettings::get(cx).theme
    } else {
        ThemeChoice::System
    };
    (choice, style::applied_theme(cx))
}

/// 단추에 보일 이름. 시스템 설정을 따를 때는 지금 쓰는 기본 테마를 괄호에 적는다.
pub fn current_label(cx: &App) -> String {
    let (choice, applied) = current(cx);
    match choice {
        ThemeChoice::System => {
            let name = applied.label();
            wslc_core::tr!("시스템 설정 ({name})", "System ({name})")
        }
        ThemeChoice::Fixed(theme) => theme.label().to_string(),
    }
}

/// 테마를 바꾸고 저장한 뒤 모든 창(터미널·파일 창 포함)을 다시 그린다.
pub fn choose(choice: ThemeChoice, window: &mut Window, cx: &mut App) {
    if cx.has_global::<AppSettings>() {
        AppSettings::update(cx, |s| s.theme = choice);
    }
    apply_theme(choice, Some(window), cx);
    for handle in cx.windows() {
        let _ = handle.update(cx, |_, window, _| window.refresh());
    }
    window.refresh();
}

/// 색 견본 세 칸.
fn swatch_row(theme: AppTheme, cx: &App) -> Div {
    // 바탕 견본이 메뉴·사이드바 바탕과 비슷해도 보이게 진한 테두리(입력 칸 테두리 색).
    let border = cx.theme().input;
    div()
        .flex()
        .flex_shrink_0()
        .gap_0p5()
        .children(style::swatches(theme).map(|color| {
            div()
                .size(px(10.))
                .rounded_sm()
                .border_1()
                .border_color(border)
                .bg(color)
        }))
}

fn build(menu: PopupMenu, window: &Window, cx: &App) -> PopupMenu {
    let (choice, _) = current(cx);
    // 메뉴 전체 높이는 약 530px다. 그보다 넉넉한 창에서는 스크롤 없이 모두 보인다(스크롤하면 고른
    // 항목으로 내려가 맨 위 "시스템 설정 따름"이 잘린다). 낮은 창에서만 창 높이에 맞춰 스크롤한다.
    let height = window.viewport_size().height;
    let mut menu = menu.check_side(Side::Right).min_w(px(230.)).when(
        height < px(MENU_HEIGHT + RESERVED),
        |menu| {
            menu.scrollable(true)
                .max_h((height - px(RESERVED)).max(px(240.)))
        },
    );
    for entry in entries() {
        menu = match entry {
            Entry::Separator => menu.separator(),
            Entry::Heading(dark) => menu.label(if dark {
                tr("다크", "Dark")
            } else {
                tr("라이트", "Light")
            }),
            Entry::Choice(item) => {
                let checked = item == choice;
                menu.item(
                    PopupMenuItem::element(move |_, cx| match item {
                        // flex_1: 체크 표시를 오른쪽 끝에 둔다.
                        ThemeChoice::System => div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(style::icon(IconName::Monitor).size_3p5())
                            .child(tr("시스템 설정 따름", "Follow system")),
                        ThemeChoice::Fixed(theme) => div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(swatch_row(theme, cx))
                            .child(theme.label()),
                    })
                    .checked(checked)
                    .on_click(move |_, window, cx| choose(item, window, cx)),
                )
            }
        };
    }
    menu
}

/// 테마 단추. `sidebar`면 사이드바 폭을 채우는 "테마 / 지금 이름" 카드, 아니면 설정 화면의 작은 단추.
pub fn button(id: &'static str, sidebar: bool, cx: &App) -> impl IntoElement {
    let (choice, applied) = current(cx);
    let label = current_label(cx);
    let muted = cx.theme().muted_foreground;
    let title = wslc_core::tr!("테마: {label}", "Theme: {label}");
    let chevron = || {
        style::icon(IconName::ChevronsUpDown)
            .size_3p5()
            .text_color(muted)
    };
    let content = if sidebar {
        // 사이드바는 좁으므로 윗줄에 색 견본과 "테마"(시스템 설정을 따르면 "테마 · 시스템"),
        // 아랫줄 전체에 지금 테마 이름을 둔다.
        let heading = if choice == ThemeChoice::System {
            tr("테마 · 시스템", "Theme · System")
        } else {
            tr("테마", "Theme")
        };
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_0p5()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .w_full()
                    .child(swatch_row(applied, cx))
                    .child(div().flex_1().text_xs().text_color(muted).child(heading))
                    .child(chevron()),
            )
            .child(
                div()
                    .w_full()
                    .text_sm()
                    .text_left()
                    .truncate()
                    .child(applied.label()),
            )
    } else {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(swatch_row(applied, cx))
            .child(label)
            .child(chevron())
    };
    Button::new(id)
        .when(sidebar, |b| {
            let card = style::card_bg(cx);
            let hover = cx.theme().accent;
            let pressed = cx.theme().muted;
            b.custom(
                gpui_kit::component::button::ButtonCustomVariant::new(cx)
                    .color(card)
                    .foreground(cx.theme().foreground)
                    .hover(hover)
                    .active(pressed),
            )
            .border_1()
            .border_color(cx.theme().border)
            .w_full()
            .h_auto()
            .py_1p5()
            .px_2p5()
        })
        .when(!sidebar, |b| b.outline().small())
        .tooltip(title.clone())
        .accessibility_label(title)
        .child(content)
        .dropdown_menu_with_anchor(
            if sidebar {
                Anchor::BottomLeft
            } else {
                Anchor::TopLeft
            },
            move |menu, window, cx| build(menu, window, cx),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn menu_lists_system_then_light_then_dark_themes() {
        let entries = entries();
        assert_eq!(entries[0], Entry::Choice(ThemeChoice::System));
        assert_eq!(entries[1], Entry::Separator);
        assert_eq!(entries[2], Entry::Heading(false));
        let choices: Vec<_> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Choice(ThemeChoice::Fixed(t)) => Some(*t),
                _ => None,
            })
            .collect();
        assert_eq!(choices, AppTheme::ALL);
        let dark_heading = entries
            .iter()
            .position(|e| *e == Entry::Heading(true))
            .unwrap();
        assert!(entries[..dark_heading]
            .iter()
            .all(|e| !matches!(e, Entry::Choice(ThemeChoice::Fixed(t)) if t.is_dark())));
        assert!(entries[dark_heading..]
            .iter()
            .all(|e| !matches!(e, Entry::Choice(ThemeChoice::Fixed(t)) if !t.is_dark())));
    }
}
