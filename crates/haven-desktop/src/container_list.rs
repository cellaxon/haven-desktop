//! 컨테이너 목록 화면: 가상 스크롤 표, 체크 일괄 동작, 라벨 그룹, 정리, 상세 패널.

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    switch::Switch,
    table::{DataTable, TableEvent, TableState},
    ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::*;

use crate::container_detail::{CloseDetail, ContainerDetailView};
use crate::container_rows::Row;
use crate::container_table::ContainerTable;
use crate::settings::AppSettings;
use crate::store::{Action, Live, Store, StoreEvent};
use crate::style;
use crate::ui::{self, Confirm};
use gpui_kit::assets::IconName;
use gpui_kit::component::table::TableDelegate as _;
use wslc_core::i18n::tr;
use wslc_core::tr;

/// 상태 검사가 비정상이 된 컨테이너를 알리는 문구.
pub fn unhealthy_message(names: &[String]) -> String {
    match names {
        [name] => tr!(
            "{name} 컨테이너의 상태 검사가 실패해 비정상이 되었습니다.",
            "Container {name} failed its health check and is now unhealthy."
        ),
        _ => {
            // 이름은 앞의 몇 개만 적는다. 알림이 화면을 덮지 않게.
            let n = names.len();
            let mut list = names
                .iter()
                .take(UNHEALTHY_NAMES_SHOWN)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let more = n.saturating_sub(UNHEALTHY_NAMES_SHOWN);
            if more > 0 {
                list.push_str(&tr!(" 외 {more}개", " and {more} more"));
            }
            tr!(
                "컨테이너 {n}개의 상태 검사가 실패해 비정상이 되었습니다: {list}",
                "{n} containers failed their health checks and are now unhealthy: {list}"
            )
        }
    }
}

/// 비정상 알림에 이름을 적을 최대 컨테이너 수.
const UNHEALTHY_NAMES_SHOWN: usize = 5;

pub const FILTER_ID: &str = "filter";
pub const REFRESH_ID: &str = "refresh";
pub const PRUNE_ID: &str = "prune";
pub const GROUPING_ID: &str = "grouping";
pub const LIVE_ID: &str = "live-status";
/// 목록이 비었을 때(불러오는 중, 없음, 필터 결과 없음) 보이는 안내.
pub const PLACEHOLDER_ID: &str = "list-placeholder";
pub const BULK_BAR_ID: &str = "bulk-bar";
pub const BULK_START_ID: &str = "bulk-start";
pub const BULK_STOP_ID: &str = "bulk-stop";
pub const BULK_RESTART_ID: &str = "bulk-restart";
pub const BULK_KILL_ID: &str = "bulk-kill";
pub const BULK_REMOVE_ID: &str = "bulk-remove";
pub const BULK_CLEAR_ID: &str = "bulk-clear";
/// 머리의 "실행" 단추(새 컨테이너).
pub const RUN_NEW_ID: &str = "containers-run";

/// 표시 설정.
#[derive(Debug, Clone)]
pub struct ListOptions {
    pub group_label_keys: Vec<String>,
    pub group_by_label: bool,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            group_label_keys: vec!["com.docker.compose.project".into()],
            group_by_label: true,
        }
    }
}

pub struct ContainerList {
    pub(crate) store: Entity<Store>,
    pub(crate) table: Entity<TableState<ContainerTable>>,
    pub(crate) filter: Entity<InputState>,
    pub(crate) detail: Option<Entity<ContainerDetailView>>,
    /// 열린 상세 패널의 닫기 요청 구독. 패널을 바꾸면 함께 바뀐다.
    _detail_subscription: Option<Subscription>,
    /// 표에 마지막으로 옮긴 [`Store::containers_version`].
    synced_version: u64,
    version: SharedString,
    /// "실행" 단추가 여는 실행 양식이 쓰는 이미지 저장소. 작업 공간이 만든 뒤 넣어 준다
    /// ([`ContainerList::set_image_store`]). 없으면 단추를 보이지 않는다.
    image_store: Option<Entity<crate::image_store::ImageStore>>,
    /// 상세 패널을 목록 위에 겹쳐 띄우는 중인가(좁은 창). 그리기마다 창 폭으로 정한다.
    overlay: bool,
    _subscriptions: Vec<Subscription>,
}

impl ContainerList {
    pub fn set_image_store(&mut self, images: Entity<crate::image_store::ImageStore>) {
        self.image_store = Some(images);
    }

    pub fn new(
        store: Entity<Store>,
        version: impl Into<SharedString>,
        options: ListOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "이름·이미지·상태·그룹으로 찾기",
                "Search by name, image, state, group",
            ))
        });
        let list = cx.entity().downgrade();
        let table = cx.new(|cx| {
            let mut delegate =
                ContainerTable::new(store.clone(), list, options.group_label_keys.clone());
            delegate.grouping = options.group_by_label;
            TableState::new(delegate, window, cx).col_movable(false)
        });

        let subscriptions = vec![
            cx.subscribe_in(&filter, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_lowercase();
                    this.table.update(cx, |table, cx| {
                        table.delegate_mut().filter = text;
                        table.delegate_mut().rebuild();
                        cx.notify();
                    });
                }
            }),
            cx.observe(&store, |this, _, cx| this.sync_from_store(cx)),
            // 체크 상태가 바뀌면 일괄 동작 막대를 다시 그린다.
            cx.observe(&table, |_, _, cx| cx.notify()),
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(row_ix) = event {
                    let id = match table.read(cx).delegate().rows.get(*row_ix) {
                        Some(Row::Item(c)) => c.id.clone(),
                        _ => return,
                    };
                    this.open_detail(id, window, cx);
                }
            }),
            cx.subscribe_in(&store, window, |_, _, event, window, cx| match event {
                StoreEvent::ActionFailed { action, error } => {
                    ui::notify_error(window, cx, action.clone(), error);
                }
                StoreEvent::ActionSucceeded { message } => {
                    ui::notify_success(window, cx, message.clone());
                }
                // 이미지 저장소만 보낸다.
                StoreEvent::TransferDone { .. } | StoreEvent::TransferFailed { .. } => {}
                StoreEvent::BecameUnhealthy { names } => {
                    let message = unhealthy_message(names);
                    crate::toast::notify(
                        crate::toast::Kind::Problem,
                        tr("컨테이너가 비정상입니다", "A container is unhealthy"),
                        &message,
                        window,
                        cx,
                    );
                    ui::notify_unhealthy(window, cx, message);
                }
                StoreEvent::Crashed { texts } => {
                    let title = if texts.len() == 1 {
                        tr(
                            "컨테이너가 예상 밖으로 끝났습니다",
                            "A container stopped unexpectedly",
                        )
                        .to_string()
                    } else {
                        let n = texts.len();
                        wslc_core::tr!(
                            "컨테이너 {n}개가 예상 밖으로 끝났습니다",
                            "{n} containers stopped unexpectedly"
                        )
                    };
                    let body = crate::toast::summarize(texts);
                    crate::toast::notify(crate::toast::Kind::Problem, &title, &body, window, cx);
                    // 창이 앞에 있으면 앱 안에서도 알린다(활동 화면에도 남는다).
                    ui::notify_warning(window, cx, title, body);
                }
            }),
        ];

        let mut this = Self {
            store,
            table,
            filter,
            detail: None,
            _detail_subscription: None,
            // 첫 동기화에서 반드시 행을 만들도록 저장소와 다른 값으로 시작한다.
            synced_version: u64::MAX,
            version: version.into(),
            image_store: None,
            overlay: false,
            _subscriptions: subscriptions,
        };
        this.sync_from_store(cx);
        this
    }

    /// 저장소의 목록과 진행 상태를 표에 옮긴다. 사라진 컨테이너의 상세 패널은 닫는다.
    ///
    /// 목록이나 진행 상태가 바뀌었을 때만 행을 다시 만든다. 자원 사용량만 바뀐 알림은
    /// 사용량 값만 바꾼다.
    fn sync_from_store(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let rows_changed = store.containers_version != self.synced_version
            || self.table.read(cx).delegate().busy != store.busy;
        let containers = rows_changed.then(|| store.containers.clone());
        let busy = store.busy.clone();
        let stats = store.stats.clone();
        self.synced_version = store.containers_version;
        if let Some(detail) = &self.detail {
            let id = detail.read(cx).id.clone();
            if store.loaded && store.container(&id).is_none() {
                self.detail = None;
                self._detail_subscription = None;
            }
        }
        self.sync_compact(cx);
        self.table.update(cx, |table, cx| {
            let delegate = table.delegate_mut();
            delegate.stats = stats;
            if let Some(containers) = containers {
                delegate.source = containers;
                delegate.busy = busy;
                delegate.rebuild();
            }
            cx.notify();
        });
        cx.notify();
    }

    pub fn close_detail(&mut self, cx: &mut Context<Self>) {
        self.detail = None;
        self._detail_subscription = None;
        self.sync_compact(cx);
        cx.notify();
    }

    pub fn open_detail(&mut self, id: String, _: &mut Window, cx: &mut Context<Self>) {
        if self.detail.as_ref().is_some_and(|d| d.read(cx).id == id) {
            return;
        }
        let store = self.store.clone();
        let detail = cx.new(|cx| ContainerDetailView::new(store, id, cx));
        self._detail_subscription = Some(cx.subscribe(&detail, |this, _, _: &CloseDetail, cx| {
            this.close_detail(cx)
        }));
        self.detail = Some(detail);
        self.sync_compact(cx);
        cx.notify();
    }

    /// 상세 패널이 열려 있으면 표 폭을 알려 칸 폭을 나누게 한다(창 크기나 패널 폭이 바뀔 때).
    /// 끄는 동안 매번 다시 만들지 않도록 4px 단위로 맞춘다.
    fn sync_compact_width(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.detail.is_none() {
            return;
        }
        let viewport = f32::from(window.viewport_size().width);
        let panel =
            crate::container_detail::fit_width(crate::container_detail::saved_width(cx), viewport);
        let overlay = crate::container_detail::overlays(panel, viewport);
        if overlay != self.overlay {
            self.overlay = overlay;
            self.sync_compact(cx);
        }
        // 사이드바, 목록의 안쪽 여백(양쪽 16px)과 표 테두리를 뺀다.
        let width = ((viewport - crate::workspace::SIDEBAR_WIDTH - panel - 34.) / 4.).floor() * 4.;
        if self.table.read(cx).delegate().compact_width == width {
            return;
        }
        self.table.update(cx, |table, cx| {
            table.delegate_mut().compact_width = width;
            table.refresh(cx);
            cx.notify();
        });
    }

    /// 상세 패널이 목록 옆에 열려 있으면 표의 열을 줄인다(잘린 열이 동작 열 밑으로 숨지 않게).
    /// 좁은 창에서 패널이 목록 위에 겹쳐 뜨면([`Self::overlay`]) 표는 원래 열을 그대로 쓴다.
    fn sync_compact(&mut self, cx: &mut Context<Self>) {
        let compact = self.detail.is_some() && !self.overlay;
        if self.table.read(cx).delegate().compact == compact {
            return;
        }
        self.table.update(cx, |table, cx| {
            table.delegate_mut().compact = compact;
            table.refresh(cx);
            cx.notify();
        });
    }

    pub(crate) fn set_grouping(&mut self, grouping: bool, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            table.delegate_mut().grouping = grouping;
            table.delegate_mut().rebuild();
            cx.notify();
        });
        if cx.has_global::<AppSettings>() {
            AppSettings::update(cx, |s| s.group_by_label = grouping);
        }
        cx.notify();
    }

    /// 묶음에 쓸 라벨 키를 바꾼다(설정 화면).
    pub fn set_group_keys(&mut self, keys: Vec<String>, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            table.delegate_mut().group_keys = keys;
            table.delegate_mut().rebuild();
            cx.notify();
        });
        cx.notify();
    }

    /// 체크한 컨테이너 ID(목록에 남아 있는 것만).
    pub fn checked(&self, cx: &App) -> Vec<String> {
        self.table
            .read(cx)
            .delegate()
            .checked
            .iter()
            .cloned()
            .collect()
    }

    fn clear_checked(&mut self, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            table.delegate_mut().checked.clear();
            cx.notify();
        });
    }

    fn run_on_checked(&mut self, action: Action, cx: &mut Context<Self>) {
        let ids = self.checked(cx);
        self.store
            .update(cx, |store, cx| store.run_action(action, ids, cx));
    }

    fn names(&self, ids: &[String], cx: &App) -> String {
        let store = self.store.read(cx);
        let mut names: Vec<String> = ids
            .iter()
            .take(3)
            .map(|id| {
                store
                    .container(id)
                    .map(|c| crate::engines::titled(&c.names))
                    .unwrap_or_else(|| crate::engines::name(id).chars().take(12).collect())
            })
            .collect();
        if ids.len() > 3 {
            names.push(tr!("외 {}개", "and {} more", ids.len() - 3));
        }
        names.join(", ")
    }

    /// 삭제 전에 묻는다. 실행 중인 컨테이너가 있으면 강제로 중지한 뒤 지운다고 알린다.
    pub fn confirm_remove(
        &mut self,
        ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        let running = {
            let store = self.store.read(cx);
            ids.iter()
                .filter(|id| store.container(id).is_some_and(|c| c.is_running()))
                .count()
        };
        let names = self.names(&ids, cx);
        let mut description = tr!(
            "{names}을(를) 삭제합니다. 되돌릴 수 없습니다.",
            "{names} will be removed. This can't be undone."
        );
        if running > 0 {
            description.push_str(&if running == 1 {
                tr!(
                    "\n실행 중인 컨테이너 {running}개는 강제로 중지한 뒤 삭제합니다.",
                    "\nThe running container will be force-stopped first."
                )
            } else {
                tr!(
                    "\n실행 중인 컨테이너 {running}개는 강제로 중지한 뒤 삭제합니다.",
                    "\n{running} running containers will be force-stopped first."
                )
            });
        }
        let count = ids.len();
        let store = self.store.clone();
        let list = cx.entity().downgrade();
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                if count == 1 {
                    tr!("컨테이너 {count}개 삭제", "Remove container")
                } else {
                    tr!("컨테이너 {count}개 삭제", "Remove {count} containers")
                },
                description,
                tr("삭제", "Remove"),
            )
            .with_option(tr("익명 볼륨도 함께 삭제", "Also remove anonymous volumes")),
            move |volumes, _, cx| {
                let action = Action::Remove {
                    volumes,
                    force: running > 0,
                };
                let ids = ids.clone();
                store.update(cx, |store, cx| store.run_action(action, ids, cx));
                list.update(cx, |list, cx| list.clear_checked(cx)).ok();
            },
        );
    }

    fn confirm_kill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.checked(cx);
        if ids.is_empty() {
            return;
        }
        let store = self.store.clone();
        let count = ids.len();
        let names = self.names(&ids, cx);
        let request = Confirm::danger(
            if count == 1 {
                tr!("컨테이너 {count}개 강제 종료", "Kill container")
            } else {
                tr!("컨테이너 {count}개 강제 종료", "Kill {count} containers")
            },
            tr!(
                "{names}을(를) 즉시 종료합니다. 저장하지 않은 작업이 사라질 수 있습니다.",
                "{names} will be stopped immediately. Unsaved work may be lost."
            ),
            tr("강제 종료", "Kill"),
        );
        ui::confirm(window, cx, request, move |_, _, cx| {
            let ids = ids.clone();
            store.update(cx, |store, cx| store.run_action(Action::Kill, ids, cx));
        });
    }

    fn stopped_count(&self, cx: &App) -> usize {
        self.store
            .read(cx)
            .containers
            .iter()
            // 정리는 wslc에서만 한다(Docker 엔진의 것은 세지 않는다).
            .filter(|c| c.is_stopped() && wslc_core::engine::distro_of(&c.id).is_none())
            .count()
    }

    fn confirm_prune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.stopped_count(cx);
        if count == 0 {
            return;
        }
        let store = self.store.clone();
        let description = crate::engines::wslc_only(
            if count == 1 {
                tr!(
                    "중지된 컨테이너 {count}개가 삭제됩니다. 되돌릴 수 없습니다.",
                    "1 stopped container will be removed. This can't be undone."
                )
            } else {
                tr!(
                    "중지된 컨테이너 {count}개가 삭제됩니다. 되돌릴 수 없습니다.",
                    "{count} stopped containers will be removed. This can't be undone."
                )
            },
            cx,
        );
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("중지된 컨테이너 정리", "Prune stopped containers"),
                description,
                tr("정리", "Prune"),
            ),
            move |_, _, cx| store.update(cx, |store, cx| store.prune(cx)),
        );
    }

    fn render_bulk_bar(&self, checked: &[String], cx: &mut Context<Self>) -> impl IntoElement {
        let bar_bg = cx.theme().muted;
        let busy = {
            let store = self.store.read(cx);
            checked.iter().any(|id| store.busy.contains(id))
        };
        let button = |id: &'static str, label: &'static str| {
            Button::new(id).small().label(label).disabled(busy)
        };
        div()
            .id(BULK_BAR_ID)
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(bar_bg)
            .child(
                div()
                    .text_sm()
                    .child(tr!("{}개 선택", "{} selected", checked.len())),
            )
            .child(
                button(BULK_START_ID, tr("시작", "Start"))
                    .on_click(cx.listener(|this, _, _, cx| this.run_on_checked(Action::Start, cx))),
            )
            .child(
                button(BULK_STOP_ID, tr("중지", "Stop"))
                    .on_click(cx.listener(|this, _, _, cx| this.run_on_checked(Action::Stop, cx))),
            )
            .child(
                button(BULK_RESTART_ID, tr("재시작", "Restart")).on_click(
                    cx.listener(|this, _, _, cx| this.run_on_checked(Action::Restart, cx)),
                ),
            )
            .child(
                button(BULK_KILL_ID, tr("강제 종료", "Kill"))
                    .on_click(cx.listener(|this, _, window, cx| this.confirm_kill(window, cx))),
            )
            .child(
                crate::style::danger_soft(button(BULK_REMOVE_ID, tr("삭제", "Remove")), cx)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let ids = this.checked(cx);
                        this.confirm_remove(ids, window, cx)
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new(BULK_CLEAR_ID)
                    .small()
                    .outline()
                    .label(tr("선택 해제", "Clear selection"))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_checked(cx))),
            )
            .test_support()
    }
}

impl Render for ContainerList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_compact_width(window, cx);
        let theme = cx.theme().clone();
        let checked = self.checked(cx);
        let stopped = self.stopped_count(cx);
        let (visible, grouping) = {
            let delegate = self.table.read(cx).delegate();
            (delegate.visible_items().count(), delegate.grouping)
        };
        let store = self.store.read(cx);
        let total = store.containers.len();
        let running = store.containers.iter().filter(|c| c.is_running()).count();
        let summary = if visible == total {
            tr!("{running}/{total} 실행 중", "{running}/{total} running")
        } else {
            tr!(
                "{total}개 중 {visible}개 표시 · 실행 중 {running}개",
                "Showing {visible} of {total} · Running: {running}"
            )
        };
        let (live_color, live_text): (Hsla, SharedString) = match store.live {
            Live::Connected => (theme.success, tr("실시간", "Live").into()),
            Live::Connecting => (theme.muted_foreground, tr("연결 중", "Connecting").into()),
            Live::Polling => (
                theme.warning,
                tr!(
                    "{}초마다 갱신",
                    "Every {}s",
                    store.poll_interval().as_secs()
                )
                .into(),
            ),
        };
        let loading = store.loading;
        let pruning = store.pruning;
        let load_error = store.load_error.clone();
        let compact = self.detail.is_some() && !self.overlay;
        let placeholder: Option<(IconName, &'static str, Option<&'static str>)> = if !store.loaded {
            Some((
                IconName::LoaderCircle,
                tr("목록을 불러오는 중…", "Loading…"),
                Some(tr(
                    "wslc 세션이 쉬고 있었다면 처음 한 번은 시간이 걸릴 수 있습니다.",
                    "If the wslc session was idle, the first load can take a while.",
                )),
            ))
        } else if load_error.is_some() {
            None
        } else if store.containers.is_empty() {
            Some((
                IconName::Container,
                tr("컨테이너가 없습니다", "No containers"),
                Some(tr(
                    "이미지 화면에서 이미지를 골라 실행하면 여기에 나타납니다.",
                    "Run an image from the Images page and it shows up here.",
                )),
            ))
        } else if visible == 0 {
            Some((
                IconName::Search,
                tr(
                    "필터와 맞는 컨테이너가 없습니다",
                    "No containers match the filter",
                ),
                Some(tr(
                    "이름, 이미지, 상태, 그룹 이름으로 찾습니다.",
                    "Searches name, image, state and group.",
                )),
            ))
        } else {
            None
        };

        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_4()
            .gap_3()
            .child(style::page_header(
                crate::workspace::Page::Containers,
                tr("컨테이너", "Containers"),
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(
                            div()
                                .id(LIVE_ID)
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(live_color.opacity(0.12))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(live_color)
                                .child(div().size_1p5().rounded_full().bg(live_color))
                                .child(live_text)
                                .test_support(),
                        )
                        .child(summary)
                        .children((!compact).then(|| div().text_xs().child(self.version.clone())))
                        .into_any_element(),
                ),
                // 보조(Compose) → 주 동작(실행) → 새로 고침. 볼륨·네트워크 화면의 "만들기"와 같은 자리.
                std::iter::once(
                    // 상세 패널이 열려 목록이 좁으면 아이콘만 둔다(머리 단추가 목록 폭을 넘지 않게).
                    if compact {
                        style::tool_button(
                            crate::compose_view::COMPOSE_OPEN_ID,
                            IconName::Layers,
                            "Compose",
                        )
                    } else {
                        style::header_button(
                            crate::compose_view::COMPOSE_OPEN_ID,
                            IconName::Layers,
                            "Compose",
                        )
                    }
                    .tooltip(tr(
                        "Compose 파일(docker-compose.yml)로 컨테이너 묶음을 올립니다",
                        "Bring up a group of containers from a Compose file (docker-compose.yml)",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        crate::compose_view::pick_and_open(this.store.clone(), window, cx)
                    }))
                    .into_any_element(),
                )
                .chain(self.image_store.clone().map(|images| {
                    // 이 화면의 주 동작: 이미지를 적어 새 컨테이너를 실행한다(이미지 화면의 실행과 같은 양식).
                    Button::new(RUN_NEW_ID)
                        .primary()
                        .icon(style::icon(IconName::Play))
                        .label(tr("실행", "Run"))
                        .tooltip(tr(
                            "이미지를 골라 새 컨테이너를 실행합니다",
                            "Start a new container from an image",
                        ))
                        .on_click(move |_, window, cx| {
                            crate::run_form::open_run_dialog("", images.clone(), window, cx);
                        })
                        .into_any_element()
                }))
                .chain(std::iter::once(
                    style::tool_button(REFRESH_ID, IconName::RefreshCw, tr("새로 고침", "Refresh"))
                        .loading(loading)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.store.update(cx, |store, cx| store.refresh(cx));
                        }))
                        .into_any_element(),
                )),
            ))
            .child(
                // 2단 툴바: 찾기 칸 + 프로젝트별 묶기·정리.
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_3()
                    .gap_y_2()
                    .child(
                        div().w(px(280.)).min_w(px(150.)).flex_shrink(1.).child(
                            Input::new(&self.filter)
                                .id(FILTER_ID)
                                .small()
                                .prefix(
                                    style::icon(IconName::Search)
                                        .text_color(theme.muted_foreground),
                                )
                                .cleanable(true),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .ml_auto()
                            .child(
                                Switch::new(GROUPING_ID)
                                    .small()
                                    .label(tr("프로젝트별로 묶기", "Group by project"))
                                    .checked(grouping)
                                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                                        this.set_grouping(*value, cx)
                                    })),
                            )
                            .child(
                                Button::new(PRUNE_ID)
                                    .small()
                                    .outline()
                                    .icon(style::icon(IconName::Brush))
                                    .label(tr!(
                                        "중지된 컨테이너 정리 ({stopped})",
                                        "Prune stopped ({stopped})"
                                    ))
                                    .loading(pruning)
                                    .disabled(stopped == 0 || pruning)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm_prune(window, cx)
                                    })),
                            ),
                    ),
            )
            .children((!checked.is_empty()).then(|| self.render_bulk_bar(&checked, cx)))
            .children(load_error.map(|error| {
                div()
                    .id("load-error")
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.danger)
                    .text_color(theme.danger)
                    .text_sm()
                    .child(error.message.clone())
                    .children(error.hint().map(|hint| div().child(hint)))
                    .test_support()
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(style::table_frame(
                        self.table.read(cx).delegate().rows_count(cx),
                        DataTable::new(&self.table)
                            .with_size(crate::style::TABLE_ROW)
                            .accessibility_label(tr("컨테이너", "Containers")),
                    ))
                    // 빈 상태 안내는 표 머리 아래 빈 자리에 띄운다.
                    .children(placeholder.map(|(name, title, detail)| {
                        div().absolute().top(px(48.)).left_0().right_0().child(
                            style::empty_state(
                                PLACEHOLDER_ID,
                                name,
                                title,
                                detail.map(Into::into),
                                cx,
                            )
                            .test_support(),
                        )
                    })),
            );

        let overlay = self.overlay;
        div()
            .flex()
            .size_full()
            .relative()
            // Escape로 상세 패널을 닫는다(겹쳐 뜬 패널은 특히 닫는 길이 손에 익어야 한다).
            // 표가 Escape를 받아(선택 해제) 위로 올려 보내지 않으므로 먼저 받는 단계에서 본다.
            // 전파는 막지 않는다: 표의 선택 해제·찾기 칸의 처리도 그대로 일어난다.
            // 대화 상자는 따로 떠 있어 그 Escape는 여기로 오지 않는다.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && this.detail.is_some() {
                    this.close_detail(cx);
                }
            }))
            // 표처럼 Escape를 단축키(취소 동작)로 묶은 요소에 초점이 있으면 키 이벤트 대신 동작이
            // 온다. 그 동작도 먼저 받아 패널을 닫고, 표의 처리(선택 해제)는 이어지게 한다.
            .capture_action(
                cx.listener(|this, _: &gpui_kit::base::actions::Cancel, _, cx| {
                    if this.detail.is_some() {
                        this.close_detail(cx);
                    }
                    cx.propagate();
                }),
            )
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(main)
            .children(self.detail.clone().map(|detail| {
                if overlay {
                    // 좁은 창: 목록 오른쪽 위에 겹쳐 띄운다(목록은 원래 폭 그대로).
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .bottom_0()
                        .child(detail)
                        .into_any_element()
                } else {
                    detail.into_any_element()
                }
            }))
    }
}
