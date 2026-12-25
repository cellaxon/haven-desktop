//! 이미지·볼륨·네트워크 화면이 함께 쓰는 여러 개 고르기: "N개 선택 · 삭제 · 선택 해제" 막대와 삭제 확인.
//!
//! 쓰는 중인 것처럼 지울 수 없는 항목은 확인 창에서 까닭과 함께 "건너뜀"으로 보이고 지우지 않는다.
//! 컨테이너 화면의 막대와 같은 모양이다.

use gpui_kit::component::{button::Button, ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;

use crate::check_column::counted;
use crate::ui::{self, Confirm};

pub fn bar_id(prefix: &str) -> ElementId {
    SharedString::from(format!("{prefix}-bulk-bar")).into()
}
pub fn remove_id(prefix: &str) -> ElementId {
    SharedString::from(format!("{prefix}-bulk-remove")).into()
}
pub fn clear_id(prefix: &str) -> ElementId {
    SharedString::from(format!("{prefix}-bulk-clear")).into()
}

/// 고른 것이 있을 때 표 위에 보이는 막대.
pub fn bar(
    prefix: &'static str,
    count: usize,
    busy: bool,
    on_remove: impl Fn(&mut Window, &mut App) + 'static,
    on_clear: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    div()
        .id(bar_id(prefix))
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_1()
        .rounded_md()
        .bg(cx.theme().muted)
        .child(
            div()
                .text_sm()
                .child(tr!("{count}개 선택", "{count} selected")),
        )
        .child(
            // 확인 대화 상자를 연다. 확정은 대화 상자의 진한 빨강 버튼이 한다.
            crate::style::danger_soft(Button::new(remove_id(prefix)), cx)
                .small()
                .label(tr("삭제", "Remove"))
                .disabled(busy)
                .on_click(move |_, window, cx| on_remove(window, cx)),
        )
        .child(div().flex_1())
        .child(
            Button::new(clear_id(prefix))
                .small()
                .outline()
                .label(tr("선택 해제", "Clear selection"))
                .on_click(move |_, window, cx| on_clear(window, cx)),
        )
        .test_support()
}

/// 지울 대상 이름을 한 줄에 하나씩(`· 이름`). 이름 중간에서 줄이 바뀌지 않고, 많으면
/// 앞의 [`LIST_MAX`]개만 보이고 나머지는 "외 N개"로 줄인다.
pub fn name_list(names: &[String]) -> String {
    let mut lines: Vec<String> = names
        .iter()
        .take(LIST_MAX)
        .map(|name| format!("· {name}"))
        .collect();
    if names.len() > LIST_MAX {
        let rest = names.len() - LIST_MAX;
        lines.push(tr!("· 외 {rest}개", "· and {rest} more"));
    }
    lines.join("\n")
}

/// 확인 창에 이름을 늘어놓는 최대 수.
const LIST_MAX: usize = 6;

/// 지울 것(진행 표시 열쇠, 지울 대상, 보일 이름)과 건너뛸 것(이름, 까닭)을 보이고, 확인하면
/// `on_confirm((열쇠, 대상) 목록)`을 부른다. 지울 것이 하나도 없으면 까닭만 알린다.
/// 이름은 엔진 키여도 된다: Docker 엔진 것은 `이름 · 배포판`으로 보인다.
pub fn confirm_remove(
    window: &mut Window,
    cx: &mut App,
    noun: &'static str,
    removable: Vec<(String, String, String)>,
    skipped: Vec<(String, String)>,
    warning: Option<String>,
    on_confirm: impl Fn(Vec<(String, String)>, &mut Window, &mut App) + 'static,
) {
    let skipped_lines: Vec<String> = skipped
        .iter()
        .map(|(name, why)| format!("· {}: {why}", crate::engines::titled(name)))
        .collect();
    if removable.is_empty() {
        let what = counted(noun, skipped.len());
        ui::notify_warning(
            window,
            cx,
            tr!(
                "고른 {what}를 지울 수 없습니다",
                "Can't remove the selected {what}"
            ),
            skipped_lines.join("\n"),
        );
        return;
    }
    let what = counted(noun, removable.len());
    let names: Vec<String> = removable
        .iter()
        .map(|(_, _, name)| crate::engines::titled(name))
        .collect();
    // 제목이 "{what} 삭제"이므로 본문은 무엇이 지워지는지와 되돌릴 수 없다는 것만 말한다.
    let mut description = name_list(&names);
    description.push_str("\n\n");
    if let Some(warning) = warning {
        description.push_str(&warning);
        description.push(' ');
    }
    description.push_str(tr("되돌릴 수 없습니다.", "This can't be undone."));
    if !skipped_lines.is_empty() {
        description.push_str(&tr!(
            "\n\n다음은 건너뜁니다:\n{}",
            "\n\nThese are skipped:\n{}",
            skipped_lines.join("\n")
        ));
    }
    let keys: Vec<(String, String)> = removable
        .into_iter()
        .map(|(key, target, _)| (key, target))
        .collect();
    ui::confirm(
        window,
        cx,
        Confirm::danger(
            tr!("{what} 삭제", "Remove {what}"),
            description,
            tr("삭제", "Remove"),
        ),
        move |_, window, cx| on_confirm(keys.clone(), window, cx),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn name_list_puts_one_name_per_line_and_folds_the_rest() {
        let names: Vec<String> = (1..=8).map(|i| format!("vol-{i}")).collect();
        let list = name_list(&names[..2]);
        assert_eq!(list, "· vol-1\n· vol-2");
        let list = name_list(&names);
        let lines: Vec<&str> = list.lines().collect();
        assert_eq!(lines.len(), LIST_MAX + 1);
        assert_eq!(lines[0], "· vol-1");
        assert!(lines[LIST_MAX].contains('2'), "{list}");
    }
}
