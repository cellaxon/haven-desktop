//! 볼륨·네트워크 화면이 함께 쓰는 표 대리자: (고르기 열), 글자 열 몇 개, 오른쪽에 고정한 동작 열.

use std::rc::Rc;

use gpui_kit::component::table::{Column, ColumnSort, TableDelegate, TableState};
use gpui_kit::component::ActiveTheme as _;
use wslc_core::i18n::tr;

use crate::check_column::{check_cell, check_header, CheckSet};
use gpui_kit::*;

/// 글자 열 정의.
#[derive(Debug, Clone, Copy)]
pub struct ColumnDef {
    pub key: &'static str,
    pub name: &'static str,
    pub width: f32,
    pub sortable: bool,
    /// 경로·주소처럼 기계용 문자열이면 고정폭 글꼴로 쓴다.
    pub mono: bool,
}

/// 표의 한 행.
pub trait TableItem: Clone + 'static {
    /// `col`번째 글자 열의 내용.
    fn text(&self, col: usize) -> SharedString;
    /// 고르기에 쓰는 열쇠(이름). 고르기 열이 있을 때만 쓴다.
    fn key(&self) -> String {
        self.text(0).to_string()
    }
    /// 고를 수 있는가. 지울 수 없는 행(기본 네트워크 등)은 체크 상자를 잠근다.
    fn selectable(&self) -> bool {
        true
    }
    /// 빠른 찾기 문자열(소문자)과 맞는가.
    fn matches(&self, _query: &str) -> bool {
        true
    }
}

/// 행 하나의 동작 버튼을 그리는 함수.
pub type ActionsFn<T> = Rc<dyn Fn(&T, &App) -> AnyElement>;

/// 왼쪽 탐색 막대와 화면 여백·세로 스크롤 막대를 뺀, 표가 쓸 수 있는 대략의 너비.
pub fn table_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) - 188. - 32. - 16.
}

/// 열 너비들을 `avail`에 맞춘다. 넘치면 [`FIT_MIN`]보다 넓은 열만 넓은 만큼 비례해서 줄인다.
/// 그래도 모자라면 모두 [`FIT_MIN`]에서 멈춘다(그때는 가로 스크롤).
pub fn fit_widths(widths: &[f32], avail: f32) -> Vec<f32> {
    let total: f32 = widths.iter().sum();
    let spare: f32 = widths.iter().map(|w| (w - FIT_MIN).max(0.)).sum();
    if total <= avail || spare <= 0. {
        return widths.to_vec();
    }
    let factor = ((total - avail) / spare).min(1.);
    widths
        .iter()
        .map(|w| (w - (w - FIT_MIN).max(0.) * factor).floor())
        .collect()
}

/// 창 너비에 열 너비를 맞추는 표 대리자.
pub trait FitColumns {
    /// 표가 쓸 수 있는 너비를 바꾼다. 열이 달라지면 참.
    fn set_available(&mut self, avail: f32) -> bool;
}

/// 표 열 너비를 지금 창 너비에 맞춘다. 달라졌을 때만 표를 다시 그린다.
pub fn fit_table<D: TableDelegate + FitColumns>(
    table: &Entity<TableState<D>>,
    window: &mut Window,
    cx: &mut App,
) {
    let avail = table_width(window);
    table.update(cx, |table, cx| {
        if table.delegate_mut().set_available(avail) {
            table.refresh(cx);
            cx.notify();
        }
    });
}

/// 맞출 때 줄이는 열의 가장 좁은 너비.
pub const FIT_MIN: f32 = 110.;

pub struct ResourceTable<T: TableItem> {
    /// 표가 쓸 수 있는 너비([`table_width`]). 열을 여기에 맞춘다.
    avail: f32,
    columns: Vec<ColumnDef>,
    actions_width: f32,
    /// 행마다 동작 버튼을 그린다.
    actions: ActionsFn<T>,
    pub all_rows: Vec<T>,
    pub rows: Vec<T>,
    pub filter: String,
    sort: Option<(usize, bool)>,
    /// 고르기 열의 요소 ID 앞머리. 없으면 고르기 열이 없다.
    check_prefix: Option<&'static str>,
    /// 고른 행의 열쇠. 목록이 바뀌면 없어진 것은 뺀다.
    pub checked: CheckSet,
}

impl<T: TableItem> ResourceTable<T> {
    pub fn new(
        columns: Vec<ColumnDef>,
        actions_width: f32,
        actions: impl Fn(&T, &App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            avail: f32::INFINITY,
            columns,
            actions_width,
            actions: Rc::new(actions),
            all_rows: Vec::new(),
            rows: Vec::new(),
            filter: String::new(),
            sort: None,
            check_prefix: None,
            checked: CheckSet::default(),
        }
    }

    /// 맨 앞에 고르기(체크 상자) 열을 둔다. 요소 ID는 `{prefix}-check-{열쇠}`, 머리는 `{prefix}-check-all`.
    pub fn with_selection(mut self, prefix: &'static str) -> Self {
        self.check_prefix = Some(prefix);
        self
    }

    /// 지금 너비에 맞춘 열 너비(고르기·동작 열 제외).
    fn fitted(&self) -> Vec<f32> {
        let widths: Vec<f32> = self.columns.iter().map(|c| c.width).collect();
        let fixed = self.actions_width + if self.check_prefix.is_some() { 36. } else { 0. };
        fit_widths(&widths, self.avail - fixed)
    }

    fn offset(&self) -> usize {
        usize::from(self.check_prefix.is_some())
    }

    /// 행을 바꾸고 현재 거르개·정렬(기본은 첫 열 오름차순)을 적용한다. 없어진 행의 고르기는 푼다.
    pub fn set_rows(&mut self, rows: Vec<T>) {
        self.all_rows = rows;
        self.rebuild();
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.filter = filter.trim().to_lowercase();
        self.rebuild();
    }

    pub fn rebuild(&mut self) {
        let query = &self.filter;
        let mut rows: Vec<T> = self
            .all_rows
            .iter()
            .filter(|r| query.is_empty() || r.matches(query))
            .cloned()
            .collect();
        let (col, descending) = self.sort.unwrap_or((0, false));
        rows.sort_by(|a, b| {
            let ord = a.text(col).cmp(&b.text(col));
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });
        let keys: Vec<String> = rows.iter().map(TableItem::key).collect();
        self.checked.retain(keys.iter().map(String::as_str));
        self.rows = rows;
    }

    /// 고른 행들(표 순서).
    pub fn checked_rows(&self) -> Vec<T> {
        self.rows
            .iter()
            .filter(|r| r.selectable() && self.checked.contains(&r.key()))
            .cloned()
            .collect()
    }

    fn selectable_keys(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter(|r| r.selectable())
            .map(TableItem::key)
            .collect()
    }

    fn all_checked(&self) -> bool {
        let keys = self.selectable_keys();
        !keys.is_empty() && keys.iter().all(|k| self.checked.contains(k))
    }

    /// 고른 것을 모두 푼다.
    pub fn clear_checked(&mut self) {
        self.checked.clear();
    }

    /// 고를 수 있는 행을 모두 고른다.
    pub fn check_all(&mut self) {
        let keys = self.selectable_keys();
        self.checked.set_all(keys.iter().map(String::as_str), true);
    }
}

pub fn check_id(prefix: &str, key: &str) -> ElementId {
    SharedString::from(format!("{prefix}-check-{key}")).into()
}

pub fn check_all_id(prefix: &str) -> ElementId {
    SharedString::from(format!("{prefix}-check-all")).into()
}

impl<T: TableItem> FitColumns for ResourceTable<T> {
    fn set_available(&mut self, avail: f32) -> bool {
        let before = self.fitted();
        self.avail = avail;
        before != self.fitted()
    }
}

impl<T: TableItem> TableDelegate for ResourceTable<T> {
    fn columns_count(&self, _: &App) -> usize {
        self.offset() + self.columns.len() + 1
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        if self.check_prefix.is_some() && col_ix == 0 {
            return crate::style::table_column("check", "")
                .width(px(36.))
                .resizable(false)
                .movable(false)
                .selectable(false)
                .paddings(crate::style::check_cell_padding());
        }
        match self.columns.get(col_ix - self.offset()) {
            Some(def) => {
                let width = self
                    .fitted()
                    .get(col_ix - self.offset())
                    .copied()
                    .unwrap_or(def.width);
                let column = crate::style::table_column(def.key, def.name).width(px(width));
                if def.sortable {
                    column.sortable()
                } else {
                    column
                }
            }
            None => crate::style::table_column("actions", "")
                .width(px(self.actions_width))
                .resizable(false)
                .movable(false)
                .selectable(false)
                .paddings(crate::style::action_cell_padding())
                .fixed_right(),
        }
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let col = col_ix.saturating_sub(self.offset());
        self.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((col, false)),
            ColumnSort::Descending => Some((col, true)),
        };
        let rows = std::mem::take(&mut self.all_rows);
        self.set_rows(rows);
        cx.notify();
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if let (Some(prefix), 0) = (self.check_prefix, col_ix) {
            return check_header(
                check_all_id(prefix),
                self.all_checked(),
                cx.listener(|table, value: &bool, _, cx| {
                    let d = table.delegate_mut();
                    if *value {
                        d.check_all();
                    } else {
                        d.clear_checked();
                    }
                    cx.notify();
                }),
            );
        }
        let name = self
            .columns
            .get(col_ix - self.offset())
            .map(|d| d.name)
            .unwrap_or("");
        div().w_full().child(name).into_any_element()
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(row) = self.rows.get(row_ix) else {
            return div().into_any_element();
        };
        if let (Some(prefix), 0) = (self.check_prefix, col_ix) {
            let key = row.key();
            let checked = self.checked.contains(&key);
            return check_cell(
                check_id(prefix, &key),
                checked,
                row.selectable(),
                &row.text(0),
                cx.listener(move |table, value: &bool, _, cx| {
                    table.delegate_mut().checked.set(&key, *value);
                    cx.notify();
                }),
            );
        }
        let col = col_ix - self.offset();
        let theme = cx.theme();
        match self.columns.get(col) {
            // 첫 열은 이름과 엔진 표시(배포판, 또는 Docker를 켰을 때 wslc). 열쇠에 엔진이 들어 있다.
            Some(_) if col == 0 => crate::engines::name_cell(&row.key(), cx),
            Some(def) if def.mono => {
                let text = row.text(col);
                let mut el = crate::style::mono(text.clone()).w_full();
                if text.as_ref() == "—" {
                    el = el.text_color(theme.muted_foreground);
                }
                el.into_any_element()
            }
            Some(_) => {
                let text = row.text(col);
                let muted = text.as_ref() == "—" || text.as_ref() == tr("아니요", "No");
                let yes = text.as_ref() == tr("예", "Yes");
                let mut el = div().w_full().truncate().child(text);
                if muted {
                    el = el.text_color(theme.muted_foreground);
                } else if yes {
                    el = el.text_color(theme.info).font_weight(FontWeight::MEDIUM);
                }
                el.into_any_element()
            }
            None => (self.actions)(row, cx),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        let col = col_ix.checked_sub(self.offset())?;
        (col < self.columns.len())
            .then(|| self.rows.get(row_ix).map(|row| row.text(col)))
            .flatten()
    }
}

#[cfg(test)]
mod fit_tests {
    use super::{fit_widths, FIT_MIN};

    #[test]
    fn wide_columns_shrink_first_and_fit() {
        // 볼륨 표: 이름·드라이버·쓰는 컨테이너·위치.
        let widths = [300., 80., 240., 320.];
        assert_eq!(fit_widths(&widths, 2000.), widths.to_vec(), "넓으면 그대로");
        let fitted = fit_widths(&widths, 674.);
        assert!(fitted.iter().sum::<f32>() <= 674., "{fitted:?}");
        assert_eq!(fitted[1], 80., "좁은 열은 줄이지 않는다");
        assert!(fitted.iter().all(|w| *w >= 80.), "{fitted:?}");
        // 아주 좁으면 FIT_MIN에서 멈춘다(가로 스크롤).
        let tiny = fit_widths(&widths, 100.);
        assert_eq!(tiny, vec![FIT_MIN, 80., FIT_MIN, FIT_MIN]);
    }
}
