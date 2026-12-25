//! 컨테이너 표(DataTable)의 대리자: 열 정의, 셀 그리기, 체크 선택, 그룹 접기, 정렬.

use std::collections::{BTreeSet, HashMap, HashSet};

use gpui_kit::component::{
    checkbox::Checkbox,
    table::{Column, ColumnSort, TableDelegate, TableState},
    ActiveTheme as _, Disableable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::{format_bytes, Container, ContainerStats};

use crate::container_list::ContainerList;
use crate::container_rows::{build_rows, Row, RowOptions, Sort, SortKey};
use crate::store::{Action, Store};
use crate::style;
use gpui_kit::assets::IconName;

pub const CHECK_ALL_ID: &str = "check-all";

fn id_with(prefix: &str, value: &str) -> ElementId {
    SharedString::from(format!("{prefix}-{value}")).into()
}

/// 시작/중지 버튼. 필터나 정렬로 행 순서가 바뀌어도 같은 ID를 유지한다.
pub fn toggle_id(container_id: &str) -> ElementId {
    id_with("toggle", container_id)
}
pub fn restart_id(container_id: &str) -> ElementId {
    id_with("restart", container_id)
}
pub fn remove_id(container_id: &str) -> ElementId {
    id_with("remove", container_id)
}
pub fn check_id(container_id: &str) -> ElementId {
    id_with("check", container_id)
}
pub fn compose_up_id(project: &str) -> ElementId {
    SharedString::from(format!("compose-up-{project}")).into()
}
pub fn compose_restart_id(project: &str) -> ElementId {
    SharedString::from(format!("compose-restart-{project}")).into()
}
pub fn compose_down_id(project: &str) -> ElementId {
    SharedString::from(format!("compose-down-{project}")).into()
}

pub fn group_toggle_id(group: &str) -> ElementId {
    id_with("group", group)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Col {
    Check,
    Name,
    Image,
    State,
    Cpu,
    Memory,
    Status,
    Ports,
    Id,
    Actions,
}

const COLUMNS: [Col; 10] = [
    Col::Check,
    Col::Name,
    Col::Image,
    Col::State,
    Col::Cpu,
    Col::Memory,
    Col::Status,
    Col::Ports,
    Col::Id,
    Col::Actions,
];

/// 상세 패널이 열려 표가 좁을 때의 열. 오른쪽에 고정된 동작 열 밑으로 잘린 열이 숨지 않게
/// 덜 중요한 열(CPU, 메모리, 최근 상태, 포트, ID)을 빼고, 남은 열이 표 폭을 나눠 쓴다
/// ([`Col::column`]). 자원 사용량·포트는 상세 패널에 있다.
const COMPACT_COLUMNS: [Col; 5] = [Col::Check, Col::Name, Col::Image, Col::State, Col::Actions];

/// 상세 패널을 연 좁은 창: 이미지까지 넣으면 칸마다 몇 글자만 남으므로 이름과 상태만 둔다.
const NARROW_COLUMNS: [Col; 4] = [Col::Check, Col::Name, Col::State, Col::Actions];

/// 체크 열과 동작 열(고정 폭)의 합. 나머지를 이름·이미지·상태가 나눈다.
const FIXED_COMPACT_WIDTH: f32 = 40. + 120.;
/// 이름·이미지·상태가 나눠 쓸 폭이 이보다 좁으면 이미지 열을 뺀다.
const MIN_WIDTH_WITH_IMAGE: f32 = 420.;

/// 상세 패널이 열렸을 때 이름·이미지·상태 열의 폭. `room`은 세 열(좁으면 두 열)이 나눠 쓸 폭.
fn compact_width(col: Col, room: f32) -> Option<f32> {
    let with_image = room >= MIN_WIDTH_WITH_IMAGE;
    match (col, with_image) {
        (Col::Name, true) => Some((room * 0.38).floor()),
        (Col::Image, true) => Some((room * 0.30).floor()),
        (Col::State, true) => Some(room - (room * 0.38).floor() - (room * 0.30).floor()),
        (Col::Name, false) => Some((room * 0.56).floor()),
        (Col::State, false) => Some(room - (room * 0.56).floor()),
        _ => None,
    }
}

impl Col {
    /// `compact`: 상세 패널이 열렸을 때 이름·이미지·상태가 나눠 쓸 폭(`None`이면 넓은 표).
    fn column(self, compact: Option<f32>) -> Column {
        let (key, name, width) = match self {
            Col::Check => ("check", "", 40.),
            Col::Name => ("name", tr("이름", "Name"), 240.),
            Col::Image => ("image", tr("이미지", "Image"), 170.),
            // 상태 검사 결과가 붙을 수 있다(실행 중 · 비정상).
            Col::State => ("state", tr("상태", "State"), 175.),
            Col::Status => ("status", tr("최근 상태", "Status"), 170.),
            Col::Cpu => ("cpu", "CPU", 64.),
            Col::Memory => ("memory", tr("메모리", "Memory"), 90.),
            Col::Ports => ("ports", tr("포트", "Ports"), 170.),
            Col::Id => ("id", "ID", 110.),
            // 아이콘 버튼 세 개(32px)와 간격.
            Col::Actions => ("actions", "", 120.),
        };
        let width = match compact {
            Some(room) => compact_width(self, room).unwrap_or(width),
            None => width,
        };
        let column = crate::style::table_column(key, name).width(px(width));
        match self {
            Col::Name | Col::Image | Col::State | Col::Id => column.sortable(),
            Col::Check => column
                .resizable(false)
                .movable(false)
                .selectable(false)
                .paddings(crate::style::check_cell_padding()),
            // 창이 좁아 가로로 스크롤해도 동작 버튼은 항상 보이게 오른쪽에 고정한다.
            Col::Actions => column
                .resizable(false)
                .movable(false)
                .selectable(false)
                .paddings(crate::style::action_cell_padding())
                .fixed_right(),
            Col::Status | Col::Ports | Col::Cpu | Col::Memory => column,
        }
    }

    fn sort_key(self) -> Option<SortKey> {
        match self {
            Col::Name => Some(SortKey::Name),
            Col::Image => Some(SortKey::Image),
            Col::State => Some(SortKey::State),
            Col::Id => Some(SortKey::Id),
            _ => None,
        }
    }
}

/// 사용량을 아직 못 읽은 칸. 실행 중이면 빈칸이 고장처럼 보이므로 "—", 멈춘 컨테이너는 빈칸.
fn no_stats(c: &Container) -> String {
    if c.is_running() {
        "—".into()
    } else {
        String::new()
    }
}

/// 표의 포트 칸: `127.0.0.1:8080->80/tcp, 127.0.0.1:8443->443/tcp`를 `8080→80, 8443→443`으로.
/// 기본인 127.0.0.1과 `/tcp`는 빼고, 다른 주소나 udp는 남긴다. 전체는 상세 패널과 포트 화면에 있다.
pub fn ports_summary(ports: &str) -> String {
    ports
        .split(", ")
        .filter(|p| !p.is_empty())
        .map(|p| {
            let p = p.strip_prefix("127.0.0.1:").unwrap_or(p);
            let p = p.strip_suffix("/tcp").unwrap_or(p);
            p.replace("->", "→")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `sha256:…` 이미지 참조와 긴 ID를 칸에 맞게 줄인다.
pub fn short(text: &str, max: usize) -> String {
    let text = text.strip_prefix("sha256:").unwrap_or(text);
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let head: String = text.chars().take(max).collect();
        format!("{head}…")
    }
}

/// 칸 안의 버튼·체크 상자를 눌렀을 때 행 선택(상세 패널 열기)으로 번지지 않게 한다.
fn isolate(element: impl IntoElement) -> AnyElement {
    div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(element)
        .into_any_element()
}

/// 오른쪽에 고정한 동작 열의 왼쪽 경계. 상세 패널을 열어 표가 좁아지면 다른 열이 이 열 밑으로
/// 가려지는데, 경계가 없으면 "최근 상태"가 글자 중간에서 잘리고 아이콘과 붙어 보인다.
fn actions_edge(child: impl IntoElement, border: Hsla) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .border_l_1()
        .border_color(border)
        .pl_2()
        .child(child)
        .into_any_element()
}

fn text(value: impl Into<SharedString>) -> AnyElement {
    div()
        .w_full()
        .truncate()
        .child(value.into())
        .into_any_element()
}

pub struct ContainerTable {
    store: Entity<Store>,
    list: WeakEntity<ContainerList>,
    /// 표에 그리는 행. [`ContainerTable::rebuild`]가 만든다.
    pub rows: Vec<Row>,
    /// 체크한 컨테이너 ID.
    pub checked: BTreeSet<String>,
    pub collapsed: HashSet<String>,
    pub sort: Sort,
    // rebuild 입력. ContainerList가 채운다.
    pub(crate) source: Vec<Container>,
    pub(crate) busy: BTreeSet<String>,
    /// 실행 중인 컨테이너의 마지막 자원 사용량.
    pub(crate) stats: HashMap<String, ContainerStats>,
    /// 행을 다시 만든 횟수. 불필요한 재구성을 막는 회귀 테스트용.
    pub(crate) rebuilds: usize,
    pub(crate) filter: String,
    pub(crate) grouping: bool,
    pub(crate) group_keys: Vec<String>,
    /// 상세 패널이 열려 좁은 표인지([`COMPACT_COLUMNS`]).
    pub(crate) compact: bool,
    /// 그때 표의 폭(논리 픽셀). 칸 폭을 나누고, 좁으면 이미지 열을 뺀다.
    pub(crate) compact_width: f32,
}

impl ContainerTable {
    pub fn new(
        store: Entity<Store>,
        list: WeakEntity<ContainerList>,
        group_keys: Vec<String>,
    ) -> Self {
        Self {
            store,
            list,
            rows: Vec::new(),
            checked: BTreeSet::new(),
            collapsed: HashSet::new(),
            sort: Sort::default(),
            source: Vec::new(),
            busy: BTreeSet::new(),
            stats: HashMap::new(),
            rebuilds: 0,
            filter: String::new(),
            grouping: true,
            group_keys,
            compact: false,
            compact_width: 600.,
        }
    }

    fn cols(&self) -> &'static [Col] {
        match self.compact_room() {
            Some(room) if room < MIN_WIDTH_WITH_IMAGE => &NARROW_COLUMNS,
            Some(_) => &COMPACT_COLUMNS,
            None => &COLUMNS,
        }
    }

    /// 열 번호의 열. 창 폭이 바뀌어 열 수가 달라진 직후 지난 번호가 오면 `None`.
    fn col(&self, col_ix: usize) -> Option<Col> {
        self.cols().get(col_ix).copied()
    }

    /// 상세 패널이 열렸을 때 이름·이미지·상태가 나눠 쓸 폭.
    fn compact_room(&self) -> Option<f32> {
        self.compact
            .then(|| (self.compact_width - FIXED_COMPACT_WIDTH).max(0.))
    }

    /// 입력이 바뀐 뒤 행을 다시 만든다.
    ///
    /// 보이지 않게 된 컨테이너(사라졌거나, 필터에 걸렸거나, 접힌 그룹 안)의 체크는 지운다.
    /// 화면에 보이지 않는 컨테이너가 일괄 삭제·강제 종료되는 일을 막기 위해서다.
    pub fn rebuild(&mut self) {
        self.rebuilds += 1;
        self.rows = build_rows(
            &self.source,
            &RowOptions {
                filter: &self.filter,
                grouping: self.grouping,
                group_keys: &self.group_keys,
                sort: self.sort,
                collapsed: &self.collapsed,
            },
        );
        let visible: HashSet<String> = self.visible_items().map(|c| c.id.clone()).collect();
        self.checked.retain(|id| visible.contains(id));
    }

    /// 지금 보이는 컨테이너.
    pub fn visible_items(&self) -> impl Iterator<Item = &Container> {
        self.rows.iter().filter_map(|row| match row {
            Row::Item(c) => Some(c),
            Row::Group(_) => None,
        })
    }

    fn all_visible_checked(&self) -> bool {
        let mut any = false;
        for c in self.visible_items() {
            any = true;
            if !self.checked.contains(&c.id) {
                return false;
            }
        }
        any
    }

    pub fn set_checked(&mut self, id: &str, checked: bool) {
        if checked {
            self.checked.insert(id.to_string());
        } else {
            self.checked.remove(id);
        }
    }

    /// 보이는 컨테이너를 모두 체크하거나 모두 해제한다.
    pub fn set_all_visible(&mut self, checked: bool) {
        let ids: Vec<String> = self.visible_items().map(|c| c.id.clone()).collect();
        for id in ids {
            self.set_checked(&id, checked);
        }
    }

    pub fn toggle_group(&mut self, name: &str) {
        if !self.collapsed.remove(name) {
            self.collapsed.insert(name.to_string());
        }
        self.rebuild();
    }

    fn render_actions(&self, c: &Container, cx: &App) -> AnyElement {
        let running = c.is_running();
        let busy = self.busy.contains(&c.id);
        let store = self.store.clone();
        let list = self.list.clone();
        let (toggle_store, restart_store) = (store.clone(), store);
        let (toggle_target, restart_target, remove_target) =
            (c.id.clone(), c.id.clone(), c.id.clone());

        let (toggle_icon, toggle_label) = if running {
            (IconName::Square, tr("중지", "Stop"))
        } else {
            (IconName::Play, tr("시작", "Start"))
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                style::row_button(toggle_id(&c.id), toggle_icon, toggle_label)
                    .loading(busy)
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        let action = if running { Action::Stop } else { Action::Start };
                        let id = toggle_target.clone();
                        toggle_store.update(cx, |store, cx| store.run_action(action, vec![id], cx));
                    }),
            )
            .child(
                style::row_button(
                    restart_id(&c.id),
                    IconName::RotateCw,
                    tr("재시작", "Restart"),
                )
                .disabled(busy || !running)
                .on_click(move |_, _, cx| {
                    let id = restart_target.clone();
                    restart_store.update(cx, |store, cx| {
                        store.run_action(Action::Restart, vec![id], cx)
                    });
                }),
            )
            .child(
                style::danger_row_button(
                    remove_id(&c.id),
                    IconName::Trash,
                    tr("삭제", "Remove"),
                    busy,
                    cx,
                )
                .on_click(move |_, window, cx| {
                    let id = remove_target.clone();
                    list.update(cx, |list, cx| list.confirm_remove(vec![id], window, cx))
                        .ok();
                }),
            )
            .into_any_element()
    }
}

impl TableDelegate for ContainerTable {
    fn columns_count(&self, _: &App) -> usize {
        self.cols().len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        // 지난 열 번호면 이름 열 모양으로 둔다(다음 그리기에서 맞는 열 수로 다시 묻는다).
        self.col(col_ix)
            .unwrap_or(Col::Name)
            .column(self.compact_room())
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        if let Some(key) = self.col(col_ix).and_then(Col::sort_key) {
            self.sort = match sort {
                ColumnSort::Default => Sort::default(),
                ColumnSort::Ascending => Sort {
                    key,
                    descending: false,
                },
                ColumnSort::Descending => Sort {
                    key,
                    descending: true,
                },
            };
            self.rebuild();
            cx.notify();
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
            let checked = self.all_visible_checked();
            return Checkbox::new(CHECK_ALL_ID)
                .checked(checked)
                .on_click(cx.listener(|table, value: &bool, _, cx| {
                    table.delegate_mut().set_all_visible(*value);
                    cx.notify();
                }))
                .into_any_element();
        }
        if col == Col::Actions {
            return actions_edge(div(), cx.theme().border);
        }
        div()
            .w_full()
            .child(col.column(self.compact_room()).name)
            .into_any_element()
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let row = div().id(("row", row_ix));
        match self.rows.get(row_ix) {
            Some(Row::Group(_)) => row.bg(cx.theme().muted),
            _ => row,
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (Some(row), Some(col)) = (self.rows.get(row_ix), self.col(col_ix)) else {
            return div().into_any_element();
        };
        match row {
            Row::Group(group) => match col {
                Col::Check => {
                    let name = group.name.clone();
                    isolate(
                        style::row_button(
                            group_toggle_id(&group.name),
                            if group.collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            },
                            if group.collapsed {
                                tr("펼치기", "Expand")
                            } else {
                                tr("접기", "Collapse")
                            },
                        )
                        .on_click(cx.listener(move |table, _, _, cx| {
                            table.delegate_mut().toggle_group(&name);
                            cx.notify();
                        })),
                    )
                }
                Col::Name => {
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::engines::name(&group.name).to_string()),
                        )
                        .child(div().text_color(theme.muted_foreground).child(
                            if group.total == 1 {
                                wslc_core::tr!("1개 · 실행 {}", "1 · {} running", group.running)
                            } else {
                                wslc_core::tr!(
                                    "{}개 · 실행 {}",
                                    "{} · {} running",
                                    group.total,
                                    group.running
                                )
                            },
                        ))
                        .into_any_element()
                }
                // 묶음 줄의 이미지 칸은 비어 있으니 엔진 표시를 둔다(이름 칸이 좁다).
                // "그룹 없음"은 여러 엔진의 컨테이너가 섞일 수 있어 표시하지 않는다.
                Col::Image => div()
                    .flex()
                    .children(
                        (group.name != crate::container_rows::ungrouped())
                            .then(|| crate::engines::badge(&group.name, cx))
                            .flatten(),
                    )
                    .into_any_element(),
                // Compose 묶음의 버튼은 행 동작과 같은 오른쪽 칸에 둔다.
                Col::Actions => actions_edge(
                    div()
                        .flex()
                        .gap_1()
                        .children(group.compose.clone().map(|compose| {
                            // Compose로 띄운 묶음: 다시 올리기(파일이 남아 있으면)와 내리기.
                            let store = self.store.clone();
                            // Docker 엔진의 프로젝트는 그 엔진의 docker compose가 다시 올린다(앱의
                            // Compose는 wslc로 올리므로 여기서는 숨긴다).
                            let file = compose
                                .config_file
                                .clone()
                                .filter(|_| {
                                    wslc_core::engine::distro_of(&compose.project).is_none()
                                })
                                .filter(|f| std::path::Path::new(f).exists());
                            let project = compose.project.clone();
                            let (restart_store, restart_project) = (store.clone(), project.clone());
                            let restarting = self
                                .busy
                                .contains(&crate::compose_view::restart_busy_key(&project));
                            div()
                                .flex()
                                .gap_1()
                                .children(file.map(|file| {
                                    let store = store.clone();
                                    isolate(
                                        style::row_button(
                                            compose_up_id(&compose.project),
                                            IconName::Play,
                                            tr(
                                                "Compose 파일로 다시 올리기",
                                                "Bring up again from the Compose file",
                                            ),
                                        )
                                        .on_click(
                                            move |_, window, cx| {
                                                crate::compose_view::open_file(
                                                    store.clone(),
                                                    file.clone().into(),
                                                    window,
                                                    cx,
                                                )
                                            },
                                        ),
                                    )
                                }))
                                .child(isolate(
                                    style::row_button(
                                        compose_restart_id(&compose.project),
                                        IconName::RotateCw,
                                        tr(
                                            "프로젝트 다시 시작(기대는 서비스부터)",
                                            "Restart the project (dependencies first)",
                                        ),
                                    )
                                    .loading(restarting)
                                    .disabled(restarting)
                                    .on_click(
                                        move |_, window, cx| {
                                            crate::compose_view::restart(
                                                restart_store.clone(),
                                                restart_project.clone(),
                                                window,
                                                cx,
                                            )
                                        },
                                    ),
                                ))
                                .child(isolate(
                                    style::row_button(
                                        compose_down_id(&compose.project),
                                        IconName::CircleStop,
                                        tr(
                                            "프로젝트 내리기(멈추고 지우기)",
                                            "Take down the project (stop and remove)",
                                        ),
                                    )
                                    .on_click(
                                        move |_, window, cx| {
                                            crate::compose_view::confirm_down(
                                                store.clone(),
                                                project.clone(),
                                                window,
                                                cx,
                                            )
                                        },
                                    ),
                                ))
                        })),
                    theme.border,
                ),
                _ => div().into_any_element(),
            },
            Row::Item(c) => match col {
                Col::Check => {
                    let id = c.id.clone();
                    isolate(
                        Checkbox::new(check_id(&c.id))
                            .checked(self.checked.contains(&c.id))
                            .on_click(cx.listener(move |table, value: &bool, _, cx| {
                                table.delegate_mut().set_checked(&id, *value);
                                cx.notify();
                            })),
                    )
                }
                Col::Name => {
                    // 묶음 머리에 이미 엔진이 보이면 행마다 다시 붙이지 않는다(이름 칸이 좁다).
                    let engine_in_header = self.grouping
                        && c.group(&self.group_keys)
                            .is_some_and(|g| wslc_core::engine::distro_of(&g).is_some());
                    if engine_in_header {
                        text(crate::engines::name(&c.names).to_string())
                    } else {
                        crate::engines::name_cell(&c.names, cx)
                    }
                }
                Col::Image => text(short(crate::engines::name(&c.image), 40)),
                Col::State => {
                    let (label, color) = style::container_status(c, cx);
                    style::status_dot(label, color).into_any_element()
                }
                Col::Status => div()
                    .w_full()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(wslc_core::humanize::status(&c.status))
                    .into_any_element(),
                Col::Cpu => {
                    let val = self
                        .stats
                        .get(&c.id)
                        .map(|s| s.cpu_perc.clone())
                        .unwrap_or_else(|| no_stats(c));
                    let muted = val == "—";
                    div()
                        .w_full()
                        .text_right()
                        .pr_2()
                        .font_family(style::mono_font())
                        .truncate()
                        .when(muted, |d| d.text_color(theme.muted_foreground))
                        .child(val)
                        .into_any_element()
                }
                Col::Memory => {
                    let val = self
                        .stats
                        .get(&c.id)
                        .and_then(|s| s.mem_used_bytes())
                        .map(format_bytes)
                        .unwrap_or_else(|| no_stats(c));
                    let muted = val == "—";
                    div()
                        .w_full()
                        .text_right()
                        .pr_2()
                        .font_family(style::mono_font())
                        .truncate()
                        .when(muted, |d| d.text_color(theme.muted_foreground))
                        .child(val)
                        .into_any_element()
                }
                // 포트는 숫자와 화살표뿐이라 고정폭 글꼴이면 옆 칸보다 굵고 커 보인다. 일반 글꼴로.
                Col::Ports => div()
                    .w_full()
                    .truncate()
                    .child(ports_summary(&c.ports))
                    .into_any_element(),
                Col::Id => style::mono(short(crate::engines::name(&c.id), 12))
                    .w_full()
                    .text_color(theme.muted_foreground)
                    .into_any_element(),
                Col::Actions => actions_edge(isolate(self.render_actions(c, cx)), theme.border),
            },
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        match (self.rows.get(row_ix)?, self.col(col_ix)?) {
            (Row::Group(g), Col::Name) => Some(crate::engines::titled(&g.name).into()),
            (Row::Item(c), Col::Name) => Some(crate::engines::titled(&c.names).into()),
            (Row::Item(c), Col::Image) => Some(crate::engines::name(&c.image).to_string().into()),
            (Row::Item(c), Col::State) => Some(c.state.clone().into()),
            (Row::Item(c), Col::Status) => Some(wslc_core::humanize::status(&c.status).into()),
            _ => None,
        }
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        // 빈 상태 안내는 ContainerList가 표 아래에 그린다.
        div()
    }
}

#[cfg(test)]
mod tests {
    use super::{compact_width, ports_summary, Col, MIN_WIDTH_WITH_IMAGE};

    #[test]
    fn ports_are_shortened_for_the_table() {
        assert_eq!(
            ports_summary("127.0.0.1:8080->80/tcp, 127.0.0.1:8443->443/tcp"),
            "8080→80, 8443→443"
        );
        assert_eq!(ports_summary("0.0.0.0:5353->53/udp"), "0.0.0.0:5353→53/udp");
        assert_eq!(ports_summary(""), "");
    }

    #[test]
    fn compact_columns_share_the_table_width() {
        // 넓은 패널 옆: 이름·이미지·상태가 남은 폭을 남김없이 나눈다.
        let room = 600.;
        let sum: f32 = [Col::Name, Col::Image, Col::State]
            .into_iter()
            .map(|c| compact_width(c, room).unwrap())
            .sum();
        assert_eq!(sum, room);
        // 좁으면 이미지 열 없이 이름·상태만.
        let narrow = MIN_WIDTH_WITH_IMAGE - 1.;
        assert_eq!(compact_width(Col::Image, narrow), None);
        let sum: f32 = [Col::Name, Col::State]
            .into_iter()
            .map(|c| compact_width(c, narrow).unwrap())
            .sum();
        assert_eq!(sum, narrow);
        assert_eq!(compact_width(Col::Actions, room), None);
    }
}
