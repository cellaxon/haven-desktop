//! 표의 고르기 열(체크 상자) 공용 부품: 고른 열쇠 모음과 칸·머리 그리기.
//!
//! 볼륨·네트워크(resource_table)와 이미지(image_table) 표가 함께 쓴다. 체크 상자를 눌러도 행이
//! 선택되지 않게 마우스 누름을 막고(이미지 화면은 행 선택이 따로 있다), 칸 가운데에 놓는다.

use std::collections::BTreeSet;

use gpui_kit::component::{checkbox::Checkbox, Disableable as _};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;

/// 고른 행의 열쇠들.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CheckSet(BTreeSet<String>);

impl CheckSet {
    pub fn contains(&self, key: &str) -> bool {
        self.0.contains(key)
    }

    pub fn set(&mut self, key: &str, on: bool) {
        if on {
            self.0.insert(key.to_string());
        } else {
            self.0.remove(key);
        }
    }

    /// `keys`를 모두 고르거나 모두 푼다.
    pub fn set_all<'a>(&mut self, keys: impl IntoIterator<Item = &'a str>, on: bool) {
        for key in keys {
            self.set(key, on);
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// 목록에 없는 열쇠는 뺀다(목록을 다시 읽은 뒤).
    pub fn retain<'a>(&mut self, keys: impl IntoIterator<Item = &'a str>) {
        let keys: BTreeSet<&str> = keys.into_iter().collect();
        self.0.retain(|k| keys.contains(k.as_str()));
    }
}

/// 행의 체크 상자. `enabled`가 거짓이면(지울 수 없는 기본 네트워크 등) 흐리게 두고 누를 수 없다.
pub fn check_cell(
    id: ElementId,
    checked: bool,
    enabled: bool,
    name: &str,
    on_toggle: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let label: SharedString = tr!("{name} 고르기", "Select {name}").into();
    div()
        .h_full()
        .flex()
        .items_center()
        // 행 선택(이미지 화면의 강조)으로 번지지 않게 한다.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Checkbox::new(id)
                .checked(checked && enabled)
                .disabled(!enabled)
                .accessibility_label(label)
                .on_click(on_toggle),
        )
        .into_any_element()
}

/// 머리의 "모두 고르기".
pub fn check_header(
    id: ElementId,
    all_checked: bool,
    on_toggle: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .h_full()
        .flex()
        .items_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Checkbox::new(id)
                .checked(all_checked)
                .accessibility_label(tr("모두 고르기", "Select all"))
                .on_click(on_toggle),
        )
        .into_any_element()
}

/// "볼륨 2개" / "2 volumes"(1이면 "1 volume"). `noun`은 `tr`로 고른 단수 낱말.
pub fn counted(noun: &str, n: usize) -> String {
    match wslc_core::i18n::current() {
        wslc_core::i18n::Lang::Ko => format!("{noun} {n}개"),
        wslc_core::i18n::Lang::En if n == 1 => format!("1 {noun}"),
        wslc_core::i18n::Lang::En => format!("{n} {noun}s"),
    }
}
