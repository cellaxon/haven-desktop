//! 같은 이름이 겹칠 때의 확인 대화 상자: 겹치는 항목을 표로 보이고 하나씩 골라 덮어쓴다.
//!
//! - 칸은 전송 창과 같은 순서다: 왼쪽 Windows, 오른쪽 컨테이너. 크기와 수정 시각을 나란히 두고,
//!   더 새것의 시각을 강조한다.
//! - 파일 위의 파일은 덮어쓰고, 폴더 위의 폴더는 합친다(wslc `cp`). 둘 다 처음에는 골라 둔다.
//!   종류가 다르면(파일과 폴더) 있던 것이 지워지므로 고를 수 없고 건너뛴다.
//! - 겹치지 않는 항목은 표에 없고 늘 보낸다. 고르지 않은 항목은 보내지 않는다.

use std::rc::Rc;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dialog::DialogFooter,
    ActiveTheme as _, Disableable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::files;
use wslc_core::i18n::tr;
use wslc_core::{format_bytes, tr};

pub const CLASH_TABLE_ID: &str = "clash-table";
pub const CLASH_ALL_ID: &str = "clash-all";
pub const CLASH_OK_ID: &str = "clash-ok";
pub const CLASH_CANCEL_ID: &str = "clash-cancel";

pub fn clash_check_id(ix: usize) -> ElementId {
    SharedString::from(format!("clash-check-{ix}")).into()
}

/// 한쪽에 있는 항목의 정보.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Side {
    pub is_dir: bool,
    pub size: u64,
    /// 수정 시각(유닉스 초). 모르면 없다.
    pub modified: Option<i64>,
}

/// 겹쳤을 때 어떻게 되는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClashKind {
    /// 파일 위에 파일: 덮어쓴다.
    Replace,
    /// 폴더 위에 폴더: 합친다.
    Merge,
    /// 종류가 다름: 있던 것이 지워지므로 건너뛴다.
    Blocked,
}

pub fn classify(source_is_dir: bool, target_is_dir: bool) -> ClashKind {
    match (source_is_dir, target_is_dir) {
        (false, false) => ClashKind::Replace,
        (true, true) => ClashKind::Merge,
        _ => ClashKind::Blocked,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClashRow {
    pub name: String,
    pub kind: ClashKind,
    pub windows: Side,
    pub container: Side,
}

/// 보내는 방향.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Upload,
    Download,
}

/// 표와 고른 상태. 대화 상자는 그릴 때마다 다시 만들어지므로 상태는 여기 둔다.
pub struct ClashView {
    pub rows: Vec<ClashRow>,
    pub checked: Vec<bool>,
    /// 겹치지 않아 그대로 보내는 개수.
    others: usize,
    direction: Direction,
    /// 행마다 미리 만든 글(Windows, 컨테이너).
    labels: Vec<(SharedString, SharedString)>,
}

impl ClashView {
    pub fn new(rows: Vec<ClashRow>, others: usize, direction: Direction) -> Self {
        let checked = rows.iter().map(|r| r.kind != ClashKind::Blocked).collect();
        let labels = rows
            .iter()
            .map(|r| (side_label(&r.windows), side_label(&r.container)))
            .collect();
        Self {
            rows,
            checked,
            others,
            direction,
            labels,
        }
    }

    /// 보낼 겹친 항목들의 이름.
    pub fn chosen(&self) -> Vec<String> {
        self.rows
            .iter()
            .zip(&self.checked)
            .filter(|(r, c)| **c && r.kind != ClashKind::Blocked)
            .map(|(r, _)| r.name.clone())
            .collect()
    }

    /// 모두 보내면 몇 개인가.
    pub fn total(&self) -> usize {
        self.others + self.chosen().len()
    }

    fn selectable(&self) -> impl Iterator<Item = usize> + '_ {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind != ClashKind::Blocked)
            .map(|(i, _)| i)
    }

    fn all_checked(&self) -> bool {
        self.selectable()
            .all(|i| self.checked.get(i).copied().unwrap_or(false))
    }

    pub fn set_all(&mut self, value: bool, cx: &mut Context<Self>) {
        let ids: Vec<usize> = self.selectable().collect();
        for i in ids {
            if let Some(checked) = self.checked.get_mut(i) {
                *checked = value;
            }
        }
        cx.notify();
    }

    pub fn set(&mut self, ix: usize, value: bool, cx: &mut Context<Self>) {
        if self
            .rows
            .get(ix)
            .is_some_and(|r| r.kind != ClashKind::Blocked)
        {
            if let Some(checked) = self.checked.get_mut(ix) {
                *checked = value;
            }
            cx.notify();
        }
    }
}

fn side_label(side: &Side) -> SharedString {
    let size = if side.is_dir {
        tr("폴더", "Folder").to_string()
    } else {
        format_bytes(side.size)
    };
    size.into()
}

fn time_label(side: &Side) -> String {
    side.modified
        .map(files::format_local_time)
        .unwrap_or_else(|| "—".into())
}

impl Render for ClashView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let (kind_w, side_w) = (px(70.), px(204.));
        let cell = |w: Pixels| div().w(w).flex_shrink_0().truncate();
        // Windows 쪽과 컨테이너 쪽을 세로선으로 나눠, 시각과 옆 칸의 크기가 붙어 읽히지 않게.
        let divider = theme.border;
        let side_cell = move || cell(side_w).border_l_1().border_color(divider).pl_3();

        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .border_b_1()
            .border_color(theme.border)
            .child(
                Checkbox::new(CLASH_ALL_ID)
                    .checked(self.all_checked())
                    .disabled(self.selectable().next().is_none())
                    .on_click(cx.listener(|this, value: &bool, _, cx| this.set_all(*value, cx))),
            )
            .child(div().flex_1().min_w_0().child(tr("이름", "Name")))
            .child(cell(kind_w).child(tr("처리", "Action")))
            .child(side_cell().child(tr("Windows", "Windows")))
            .child(side_cell().child(tr("컨테이너", "Container")));

        let rows = self.rows.iter().enumerate().map(|(ix, row)| {
            let (win, ctr) = self.labels.get(ix).cloned().unwrap_or_default();
            // 더 새것(보내는 쪽이 오래됐으면 덮어쓸 때 조심)을 강조한다.
            let (win_newer, ctr_newer) = match (row.windows.modified, row.container.modified) {
                (Some(a), Some(b)) if a > b => (true, false),
                (Some(a), Some(b)) if b > a => (false, true),
                _ => (false, false),
            };
            let blocked = row.kind == ClashKind::Blocked;
            let kind = match row.kind {
                ClashKind::Replace => tr("덮어씀", "Replace"),
                ClashKind::Merge => tr("합침", "Merge"),
                ClashKind::Blocked => tr("건너뜀", "Skipped"),
            };
            let side = |label: SharedString, side: &Side, newer: bool| {
                div()
                    .w(side_w)
                    .flex_shrink_0()
                    .border_l_1()
                    .border_color(divider)
                    .pl_3()
                    .flex()
                    .gap_2()
                    .child(div().w(px(64.)).flex_shrink_0().truncate().child(label))
                    .child(
                        div()
                            .truncate()
                            .when(newer, |d| {
                                d.text_color(theme.primary)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(time_label(side)),
                    )
            };
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(30.))
                .text_sm()
                .border_b_1()
                .border_color(theme.border.opacity(0.5))
                .when(blocked, |d| d.text_color(muted))
                .child(
                    Checkbox::new(clash_check_id(ix))
                        .checked(self.checked.get(ix).copied().unwrap_or(false) && !blocked)
                        .disabled(blocked)
                        .on_click(
                            cx.listener(move |this, value: &bool, _, cx| this.set(ix, *value, cx)),
                        ),
                )
                .child(div().flex_1().min_w_0().truncate().child(row.name.clone()))
                .child(
                    cell(kind_w)
                        .when(blocked, |d| d.text_color(theme.danger))
                        .child(kind),
                )
                .child(side(win, &row.windows, win_newer))
                .child(side(ctr, &row.container, ctr_newer))
        });

        let blocked = self
            .rows
            .iter()
            .filter(|r| r.kind == ClashKind::Blocked)
            .count();
        let notes = notes(self.direction, blocked, self.others);

        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(notes.into_iter().map(|n| div().text_sm().child(n)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .child(header)
                    .child(
                        div()
                            .id(CLASH_TABLE_ID)
                            .max_h(px(320.))
                            .overflow_y_scroll()
                            .children(rows)
                            .test_support(),
                    ),
            )
    }
}

/// 대화 상자 위쪽의 안내 문장들. 방향(올리기·내려받기)에 맞는 말을 쓴다.
pub(crate) fn notes(direction: Direction, blocked: usize, others: usize) -> Vec<String> {
    let target = match direction {
        Direction::Upload => tr("컨테이너", "container"),
        Direction::Download => tr("Windows", "Windows"),
    };
    let upload = direction == Direction::Upload;
    let mut notes = vec![if upload {
        tr!(
            "{target} 쪽에 같은 이름이 있습니다. 고른 항목만 올립니다. 파일은 덮어쓰고, 폴더는 합쳐집니다(안의 같은 이름 파일은 덮어쓰고 다른 파일은 남음). 더 새로운 쪽의 시각을 강조했습니다.",
            "These items already exist on the {target} side. Only checked items are uploaded: files are replaced, folders are merged (same-name files inside are replaced, others kept). The newer time is highlighted."
        )
    } else {
        tr!(
            "{target} 쪽에 같은 이름이 있습니다. 고른 항목만 내려받습니다. 파일은 덮어쓰고, 폴더는 합쳐집니다(안의 같은 이름 파일은 덮어쓰고 다른 파일은 남음). 더 새로운 쪽의 시각을 강조했습니다.",
            "These items already exist on the {target} side. Only checked items are downloaded: files are replaced, folders are merged (same-name files inside are replaced, others kept). The newer time is highlighted."
        )
    }];
    if blocked == 1 {
        notes.push(tr(
            "종류가 다른 1개(파일과 폴더)는 있던 것이 지워지므로 건너뜁니다.",
            "1 item of a different kind (file vs folder) is skipped, since the existing one would be deleted.",
        ).to_string());
    } else if blocked > 1 {
        notes.push(tr!(
            "종류가 다른 {blocked}개(파일과 폴더)는 있던 것이 지워지므로 건너뜁니다.",
            "{blocked} items of a different kind (file vs folder) are skipped, since the existing ones would be deleted."
        ));
    }
    if others == 1 {
        notes.push(
            if upload {
                tr(
                    "겹치지 않는 1개는 그대로 올립니다.",
                    "1 other item has no conflict and will be uploaded too.",
                )
            } else {
                tr(
                    "겹치지 않는 1개는 그대로 내려받습니다.",
                    "1 other item has no conflict and will be downloaded too.",
                )
            }
            .to_string(),
        );
    } else if others > 1 {
        let n = others;
        notes.push(if upload {
            tr!(
                "겹치지 않는 {n}개는 그대로 올립니다.",
                "{n} other items have no conflict and will be uploaded too."
            )
        } else {
            tr!(
                "겹치지 않는 {n}개는 그대로 내려받습니다.",
                "{n} other items have no conflict and will be downloaded too."
            )
        });
    }
    notes
}

/// 표 대화 상자를 띄운다. 보내기를 누르면 `on_confirm(고른 겹친 항목의 이름들)`을 부른다.
pub fn open(
    window: &mut Window,
    cx: &mut App,
    rows: Vec<ClashRow>,
    others: usize,
    direction: Direction,
    on_confirm: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
) {
    let view = cx.new(|_| ClashView::new(rows, others, direction));
    let on_confirm = Rc::new(on_confirm);
    let title = match direction {
        Direction::Upload => tr(
            "올리기 확인: 같은 이름이 있습니다",
            "Confirm upload: names already exist",
        ),
        Direction::Download => tr(
            "내려받기 확인: 같은 이름이 있습니다",
            "Confirm download: names already exist",
        ),
    };
    window.open_dialog(cx, move |dialog, _, cx| {
        let total = view.read(cx).total();
        let label = match direction {
            Direction::Upload => tr!("{total}개 올리기", "Upload {total}"),
            Direction::Download => tr!("{total}개 내려받기", "Download {total}"),
        };
        let (view_ok, on_ok) = (view.clone(), on_confirm.clone());
        dialog
            .title(crate::ui::dialog_title(title))
            .w(px(820.))
            .child(view.clone())
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new(CLASH_CANCEL_ID)
                            .outline()
                            .label(tr("취소", "Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new(CLASH_OK_ID)
                            .danger()
                            .label(label)
                            .disabled(total == 0)
                            .on_click(move |_, window, cx| {
                                let chosen = view_ok.read(cx).chosen();
                                window.close_dialog(cx);
                                on_ok(chosen, window, cx);
                            }),
                    ),
            )
    });
}

#[cfg(test)]
mod tests {
    use super::{notes, Direction};

    #[test]
    fn notes_follow_the_direction() {
        let down = notes(Direction::Download, 0, 2).join(" ");
        assert!(down.contains("Windows 쪽"), "{down}");
        assert!(down.contains("고른 항목만 내려받습니다"), "{down}");
        assert!(down.contains("2개는 그대로 내려받습니다"), "{down}");
        assert!(!down.contains("올립니다"), "{down}");
        let up = notes(Direction::Upload, 0, 1).join(" ");
        assert!(up.contains("컨테이너 쪽"), "{up}");
        assert!(up.contains("고른 항목만 올립니다"), "{up}");
        assert!(!up.contains("내려받습니다"), "{up}");
    }
}
