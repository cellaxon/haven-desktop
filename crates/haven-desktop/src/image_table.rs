//! 이미지 표(DataTable)의 대리자. 동작 열은 오른쪽에 고정해 좁은 창에서도 보인다.

use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    table::{Column, ColumnSort, TableDelegate, TableState},
    ActiveTheme as _, Disableable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::{display_size, parse_size, Image};

use crate::check_column::{check_cell, check_header, CheckSet};
use crate::images_view::IMAGE_PREFIX;
use crate::images_view::{
    image_history_id, image_inspect_id, image_remove_id, image_run_id, image_tag_id, ImagesView,
};
use crate::resource_table::{check_all_id, check_id};
use crate::style::row_button;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Col {
    Check,
    Reference,
    Id,
    Size,
    Created,
    Used,
    Actions,
}

const COLUMNS: [Col; 7] = [
    Col::Check,
    Col::Reference,
    Col::Id,
    Col::Size,
    Col::Created,
    Col::Used,
    Col::Actions,
];

/// 좁은 창의 열: ID를 뺀다(이미지 정보 창에 있다). 이름·만든 때·쓰는 컨테이너가 잘려
/// 동작 열 밑으로 숨지 않게.
const NARROW_COLUMNS: [Col; 6] = [
    Col::Check,
    Col::Reference,
    Col::Size,
    Col::Created,
    Col::Used,
    Col::Actions,
];

/// 아주 좁은 창의 열: 만든 때·쓰는 컨테이너도 뺀다(정보 창에 있다). 모든 칸을 같은 비율로
/// 줄이면 이미지 이름이 몇 글자만 남아 줄을 가를 수 없다.
const TIGHT_COLUMNS: [Col; 4] = [Col::Check, Col::Reference, Col::Size, Col::Actions];

/// 이미지 이름 칸에 남길 폭. 좁은 열 묶음에서 이름 칸이 이보다 좁아지면 아주 좁은 묶음을 쓴다.
const MIN_REFERENCE_WIDTH: f32 = 220.;

impl Col {
    fn width(self) -> f32 {
        self.base().2
    }

    fn column(self) -> Column {
        self.column_with(self.width())
    }

    fn base(self) -> (&'static str, &'static str, f32) {
        match self {
            Col::Check => ("check", "", 36.),
            Col::Reference => ("reference", tr("이미지", "Image"), 340.),
            Col::Id => ("id", "ID", 120.),
            Col::Size => ("size", tr("크기", "Size"), 90.),
            Col::Created => ("created", tr("만든 때", "Created"), 130.),
            Col::Used => ("used", tr("쓰는 컨테이너", "Used by"), 124.),
            Col::Actions => ("actions", "", 196.),
        }
    }

    fn column_with(self, width: f32) -> Column {
        let (key, name, _) = self.base();
        let column = crate::style::table_column(key, name).width(px(width));
        match self {
            Col::Reference | Col::Size | Col::Used => column.sortable(),
            Col::Check => column
                .resizable(false)
                .movable(false)
                .selectable(false)
                .paddings(crate::style::check_cell_padding()),
            Col::Actions => column
                .resizable(false)
                .movable(false)
                .selectable(false)
                .paddings(crate::style::action_cell_padding())
                .fixed_right(),
            _ => column,
        }
    }
}

fn text(value: impl Into<SharedString>) -> AnyElement {
    div()
        .w_full()
        .truncate()
        .child(value.into())
        .into_any_element()
}

pub struct ImageTable {
    view: WeakEntity<ImagesView>,
    pub all_rows: Vec<Image>,
    pub rows: Vec<Image>,
    pub filter: String,
    pub busy: BTreeSet<String>,
    sort: Option<(Col, bool)>,
    /// 고른 줄(`row_key`). 한 이미지에 태그가 여럿이면 줄마다 따로 고른다.
    pub checked: CheckSet,
    /// 표가 쓸 수 있는 너비([`crate::resource_table::table_width`]).
    avail: f32,
}

/// 줄을 가리는 열쇠: ID와 참조.
pub fn row_key(image: &Image) -> String {
    format!("{}|{}", image.id, image.reference())
}

pub fn image_check_id(image: &Image) -> ElementId {
    check_id(IMAGE_PREFIX, &row_key(image))
}

pub fn image_check_all_id() -> ElementId {
    check_all_id(IMAGE_PREFIX)
}

impl ImageTable {
    pub fn new(view: WeakEntity<ImagesView>) -> Self {
        Self {
            view,
            all_rows: Vec::new(),
            rows: Vec::new(),
            filter: String::new(),
            busy: BTreeSet::new(),
            sort: None,
            checked: CheckSet::default(),
            avail: f32::INFINITY,
        }
    }

    /// 지금 너비에서 보일 열. 모든 열이 들어가지 않으면 ID를 빼고, 그래도 이름 칸이
    /// [`MIN_REFERENCE_WIDTH`]보다 좁아지면 만든 때·쓰는 컨테이너도 뺀다.
    fn cols(&self) -> &'static [Col] {
        let sum = |cols: &[Col]| -> f32 { cols.iter().map(|c| c.width()).sum() };
        let others = sum(&NARROW_COLUMNS) - Col::Reference.width();
        if self.avail >= sum(&COLUMNS) {
            &COLUMNS
        } else if self.avail - others >= MIN_REFERENCE_WIDTH {
            &NARROW_COLUMNS
        } else {
            &TIGHT_COLUMNS
        }
    }

    /// 열 번호의 열. 창 폭이 바뀌어 열 수가 달라진 직후 지난 번호가 오면 `None`.
    fn col(&self, col_ix: usize) -> Option<Col> {
        self.cols().get(col_ix).copied()
    }

    /// 열마다 지금 너비에 맞춘 너비.
    fn widths(&self) -> Vec<f32> {
        let cols = self.cols();
        let flexible = |c: &&Col| !matches!(c, Col::Check | Col::Actions);
        let fixed: f32 = cols
            .iter()
            .filter(|c| !flexible(c))
            .map(|c| c.width())
            .sum();
        let base: Vec<f32> = cols.iter().filter(flexible).map(|c| c.width()).collect();
        let mut fitted = crate::resource_table::fit_widths(&base, self.avail - fixed).into_iter();
        cols.iter()
            .map(|c| match c {
                Col::Check | Col::Actions => c.width(),
                _ => fitted.next().unwrap_or(c.width()),
            })
            .collect()
    }

    /// 목록을 바꾸고 현재 거르개·정렬을 적용한다. 기본은 참조 이름순.
    pub fn set_rows(&mut self, rows: Vec<Image>) {
        self.all_rows = rows;
        self.rebuild();
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.filter = filter.trim().to_lowercase();
        self.rebuild();
    }

    pub fn rebuild(&mut self) {
        let query = &self.filter;
        let mut rows: Vec<Image> = self
            .all_rows
            .iter()
            .filter(|i| {
                query.is_empty()
                    || i.reference().to_lowercase().contains(query)
                    || crate::engines::short_id(&i.id)
                        .to_lowercase()
                        .contains(query)
                    || wslc_core::engine::distro_of(&i.id)
                        .is_some_and(|d| d.to_lowercase().contains(query))
            })
            .cloned()
            .collect();
        let (col, descending) = self.sort.unwrap_or((Col::Reference, false));
        rows.sort_by(|a, b| {
            let ord = match col {
                Col::Size => parse_size(&a.size).cmp(&parse_size(&b.size)),
                Col::Used => a.container_count().cmp(&b.container_count()),
                _ => crate::engines::name(&a.reference())
                    .cmp(crate::engines::name(&b.reference()))
                    .then_with(|| a.reference().cmp(&b.reference())),
            };
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });
        let keys: Vec<String> = rows.iter().map(row_key).collect();
        self.checked.retain(keys.iter().map(String::as_str));
        self.rows = rows;
    }

    /// 고른 줄들(표 순서).
    pub fn checked_rows(&self) -> Vec<Image> {
        self.rows
            .iter()
            .filter(|i| self.checked.contains(&row_key(i)))
            .cloned()
            .collect()
    }
}

impl crate::resource_table::FitColumns for ImageTable {
    fn set_available(&mut self, avail: f32) -> bool {
        let before = (self.cols().len(), self.widths());
        self.avail = avail;
        before != (self.cols().len(), self.widths())
    }
}

impl TableDelegate for ImageTable {
    fn columns_count(&self, _: &App) -> usize {
        self.cols().len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        // 지난 열 번호면 이미지 열 모양으로 둔다(다음 그리기에서 맞는 열 수로 다시 묻는다).
        let col = self.col(col_ix).unwrap_or(Col::Reference);
        col.column_with(self.widths().get(col_ix).copied().unwrap_or(col.width()))
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let Some(col) = self.col(col_ix) else {
            return;
        };
        self.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((col, false)),
            ColumnSort::Descending => Some((col, true)),
        };
        let rows = std::mem::take(&mut self.all_rows);
        self.set_rows(rows);
        cx.notify();
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let (Some(image), Some(col)) = (self.rows.get(row_ix), self.col(col_ix)) else {
            return div().into_any_element();
        };
        match col {
            Col::Check => {
                let key = row_key(image);
                check_cell(
                    image_check_id(image),
                    self.checked.contains(&key),
                    true,
                    &image.reference(),
                    cx.listener(move |table, value: &bool, _, cx| {
                        table.delegate_mut().checked.set(&key, *value);
                        cx.notify();
                    }),
                )
            }
            // 태그 없는 이미지: 이름 자리에 ID를 되풀이하지 않고 "태그 없음"으로. ID 열이 빠진
            // 좁은 창에서는 구별되도록 짧은 ID를 곁들인다.
            Col::Reference if image.dangling() => {
                let muted = cx.theme().muted_foreground;
                let narrow = !self.cols().contains(&Col::Id);
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .text_color(muted)
                            .child(wslc_core::i18n::tr("태그 없음", "Untagged")),
                    )
                    .when(narrow, |row| {
                        row.child(
                            crate::style::mono(crate::engines::short_id(&image.id))
                                .text_color(muted),
                        )
                    })
                    .children(crate::engines::badge(&image.reference(), cx))
                    .into_any_element()
            }
            Col::Reference => crate::engines::name_cell(&image.reference(), cx),
            Col::Id => crate::style::mono(crate::engines::name(&image.id).to_string())
                .w_full()
                .text_color(cx.theme().muted_foreground)
                .into_any_element(),
            Col::Size => div()
                .w_full()
                .text_right()
                .pr_2()
                .font_family(crate::style::mono_font())
                .truncate()
                .child(display_size(&image.size))
                .into_any_element(),
            Col::Created => text(wslc_core::humanize::since(&image.created_since)),
            Col::Used => {
                let count = image.container_count();
                div()
                    .w_full()
                    .text_right()
                    .pr_2()
                    .font_family(crate::style::mono_font())
                    .when(count == 0, |d| d.text_color(cx.theme().muted_foreground))
                    .child(count.to_string())
                    .into_any_element()
            }
            Col::Actions => {
                let busy = self.busy.contains(&image.id);
                let primary = cx.theme().primary;
                let (run, tag, remove) = (image.clone(), image.clone(), image.clone());
                let (v1, v2, v3) = (self.view.clone(), self.view.clone(), self.view.clone());
                let (v4, inspect) = (self.view.clone(), image.clone());
                let (v5, history) = (self.view.clone(), image.reference());
                div()
                    .flex()
                    .gap_1()
                    .child(
                        row_button(
                            image_inspect_id(&image.id),
                            IconName::Info,
                            tr("상세", "Inspect"),
                        )
                        .on_click(move |_, window, cx| {
                            v4.update(cx, |view, cx| view.inspect(&inspect, window, cx))
                                .ok();
                        }),
                    )
                    .child(
                        row_button(
                            image_history_id(&image.id),
                            IconName::Clock,
                            tr("기록(만든 단계)", "History (build steps)"),
                        )
                        .on_click(move |_, window, cx| {
                            v5.update(cx, |view, cx| {
                                let backend = view.images.read(cx).backend();
                                crate::container_tools::show_history(backend, &history, window, cx)
                            })
                            .ok();
                        }),
                    )
                    .child(
                        row_button(image_run_id(&image.id), IconName::Play, tr("실행", "Run"))
                            .disabled(busy)
                            .when(!busy, |b| b.text_color(primary))
                            .on_click(move |_, window, cx| {
                                v1.update(cx, |view, cx| view.open_run(&run, window, cx))
                                    .ok();
                            }),
                    )
                    .child(
                        row_button(image_tag_id(&image.id), IconName::Tag, tr("태그", "Tag"))
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                v2.update(cx, |view, cx| {
                                    view.open_tag_dialog(tag.clone(), window, cx)
                                })
                                .ok();
                            }),
                    )
                    .child(
                        crate::style::danger_row_button(
                            image_remove_id(&image.id),
                            IconName::Trash,
                            tr("삭제", "Remove"),
                            busy,
                            cx,
                        )
                        .loading(busy)
                        .on_click(move |_, window, cx| {
                            v3.update(cx, |view, cx| {
                                view.confirm_remove(remove.clone(), window, cx)
                            })
                            .ok();
                        }),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(col) = self.col(col_ix) else {
            return div().into_any_element();
        };
        if col == Col::Check {
            let all = !self.rows.is_empty()
                && self.rows.iter().all(|i| self.checked.contains(&row_key(i)));
            return check_header(
                image_check_all_id(),
                all,
                cx.listener(|table, value: &bool, _, cx| {
                    let d = table.delegate_mut();
                    let keys: Vec<String> = d.rows.iter().map(row_key).collect();
                    d.checked.set_all(keys.iter().map(String::as_str), *value);
                    cx.notify();
                }),
            );
        }
        div().w_full().child(col.column().name).into_any_element()
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        let image = self.rows.get(row_ix)?;
        match self.col(col_ix)? {
            Col::Reference => Some(crate::engines::titled(&image.reference()).into()),
            Col::Size => Some(display_size(&image.size).into()),
            _ => None,
        }
    }
}
