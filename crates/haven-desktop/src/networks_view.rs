//! 네트워크 화면: 목록(연결된 컨테이너 표시), 만들기, 상세, 컨테이너 연결·해제, 삭제, 정리.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputEvent, InputState},
    table::{DataTable, TableState},
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::{ErrorKind, Network, NetworkForm};

use crate::resource_store::ResourceStore;
use crate::resource_table::{ColumnDef, ResourceTable, TableItem};
use crate::store::{AppError, Store, StoreEvent};
use crate::style;
use crate::ui::{self, Confirm};
use gpui_kit::assets::IconName;
use gpui_kit::component::table::TableDelegate as _;

pub const NETWORK_CREATE_ID: &str = "network-create";
/// 고르기 열과 일괄 막대의 요소 ID 앞머리.
pub const NETWORK_PREFIX: &str = "network";
pub const NETWORK_PRUNE_ID: &str = "network-prune";
pub const NETWORK_REFRESH_ID: &str = "network-refresh";
pub const NETWORKS_FILTER_ID: &str = "networks-filter";
pub const NETWORK_NAME_ID: &str = "network-name";
pub const NETWORK_SUBNET_ID: &str = "network-subnet";
pub const NETWORK_GATEWAY_ID: &str = "network-gateway";
pub const NETWORK_INTERNAL_ID: &str = "network-internal";
pub const NETWORK_SUBMIT_ID: &str = "network-submit";
pub const ATTACH_LIST_ID: &str = "network-attach-list";

fn id_with(prefix: &str, value: &str) -> ElementId {
    SharedString::from(format!("{prefix}-{value}")).into()
}
pub fn network_inspect_id(name: &str) -> ElementId {
    id_with("network-inspect", name)
}
pub fn network_connect_id(name: &str) -> ElementId {
    id_with("network-connect", name)
}
pub fn network_remove_id(name: &str) -> ElementId {
    id_with("network-remove", name)
}
/// 연결 관리 대화 상자에서 컨테이너 하나를 연결하거나 해제하는 버튼.
pub fn attach_toggle_id(container_id: &str) -> ElementId {
    id_with("attach", container_id)
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkRow {
    pub network: Network,
    /// 이 네트워크에 붙은 컨테이너 이름.
    pub used_by: Vec<String>,
    pub busy: bool,
}

impl TableItem for NetworkRow {
    fn key(&self) -> String {
        self.network.name.clone()
    }
    /// 기본 네트워크(bridge 등)는 지울 수 없어 고르지 못하게 한다.
    fn selectable(&self) -> bool {
        !self.network.builtin()
    }

    fn text(&self, col: usize) -> SharedString {
        // "예"만 적고 "아니요"는 비운다. 줄마다 "아니요"가 반복되면 드문 "예"가 묻힌다.
        let yes_no = |b: bool| if b { tr("예", "Yes") } else { "" };
        match col {
            0 => crate::engines::name(&self.network.name).to_string().into(),
            1 => self.network.driver.clone().into(),
            2 => yes_no(self.network.is_internal()).into(),
            3 => yes_no(self.network.ipv6_enabled()).into(),
            4 if self.used_by.is_empty() => "—".into(),
            _ => self.used_by.join(", ").into(),
        }
    }

    fn matches(&self, query: &str) -> bool {
        self.network.name.to_lowercase().contains(query)
            || self.network.driver.to_lowercase().contains(query)
            || self
                .used_by
                .iter()
                .any(|c| c.to_lowercase().contains(query))
    }
}

/// 네트워크 이름 → 붙은 컨테이너 이름.
pub fn network_usage(store: &Store) -> BTreeMap<String, Vec<String>> {
    let mut usage: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &store.containers {
        for network in c.network_names() {
            usage
                .entry(network)
                .or_default()
                .push(crate::engines::name(&c.names).to_string());
        }
    }
    usage
}

pub struct NetworksView {
    pub(crate) networks: Entity<ResourceStore<Network>>,
    store: Entity<Store>,
    table: Entity<TableState<ResourceTable<NetworkRow>>>,
    filter: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl NetworksView {
    pub fn new(
        networks: Entity<ResourceStore<Network>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = networks.read(cx).store.clone();
        let filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "이름·드라이버·컨테이너로 찾기",
                "Filter by name, driver, container",
            ))
        });
        let view = cx.entity().downgrade();
        let table = cx.new(|cx| {
            let delegate = ResourceTable::new(
                vec![
                    ColumnDef {
                        key: "name",
                        name: tr("이름", "Name"),
                        width: 260.,
                        sortable: true,
                        mono: false,
                    },
                    ColumnDef {
                        key: "driver",
                        name: tr("드라이버", "Driver"),
                        width: 90.,
                        sortable: true,
                        mono: false,
                    },
                    ColumnDef {
                        key: "internal",
                        name: tr("내부", "Internal"),
                        width: 76.,
                        sortable: false,
                        mono: false,
                    },
                    ColumnDef {
                        key: "ipv6",
                        name: "IPv6",
                        width: 60.,
                        sortable: false,
                        mono: false,
                    },
                    ColumnDef {
                        key: "used",
                        name: tr("연결된 컨테이너", "Connected containers"),
                        width: 280.,
                        sortable: true,
                        mono: false,
                    },
                ],
                120.,
                move |row: &NetworkRow, cx: &App| {
                    let (v1, v2, v3) = (view.clone(), view.clone(), view.clone());
                    let (a, b, c) = (row.clone(), row.clone(), row.clone());
                    let builtin = row.network.builtin();
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            style::row_button(
                                network_inspect_id(&row.network.name),
                                IconName::Info,
                                tr("상세", "Inspect"),
                            )
                            .on_click(move |_, window, cx| {
                                v1.update(cx, |view, cx| {
                                    view.inspect(a.network.name.clone(), window, cx)
                                })
                                .ok();
                            }),
                        )
                        .child(
                            style::row_button(
                                network_connect_id(&row.network.name),
                                IconName::Cable,
                                tr("연결 관리", "Manage connections"),
                            )
                            .disabled(row.busy || row.network.driver == "host")
                            .on_click(move |_, window, cx| {
                                v2.update(cx, |view, cx| {
                                    view.open_attach(b.network.name.clone(), window, cx)
                                })
                                .ok();
                            }),
                        )
                        .child(
                            // 기본 네트워크는 지울 수 없다.
                            style::danger_row_button(
                                network_remove_id(&row.network.name),
                                IconName::Trash,
                                tr("삭제", "Remove"),
                                row.busy || builtin,
                                cx,
                            )
                            .loading(row.busy)
                            .on_click(move |_, window, cx| {
                                v3.update(cx, |view, cx| {
                                    view.confirm_remove(c.clone(), window, cx)
                                })
                                .ok();
                            }),
                        )
                        .into_any_element()
                },
            );
            TableState::new(delegate.with_selection(NETWORK_PREFIX), window, cx).col_movable(false)
        });
        let subscriptions = vec![
            cx.subscribe_in(&filter, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = state.read(cx).value().to_string();
                    this.table.update(cx, |table, cx| {
                        table.delegate_mut().set_filter(&query);
                        cx.notify();
                    });
                    cx.notify();
                }
            }),
            cx.observe(&networks, |this, _, cx| this.sync(cx)),
            // 체크 상자를 누르면 일괄 막대를 맞춘다.
            cx.observe(&table, |_, _, cx| cx.notify()),
            cx.observe(&store, |this, _, cx| this.sync(cx)),
            cx.subscribe_in(&networks, window, |_, _, event, window, cx| match event {
                StoreEvent::ActionFailed { action, error } => {
                    ui::notify_error(window, cx, action.clone(), error)
                }
                StoreEvent::ActionSucceeded { message } => {
                    ui::notify_success(window, cx, message.clone())
                }
                // 컨테이너 저장소·이미지 저장소만 보낸다.
                StoreEvent::BecameUnhealthy { .. }
                | StoreEvent::Crashed { .. }
                | StoreEvent::TransferDone { .. }
                | StoreEvent::TransferFailed { .. } => {}
            }),
            // 창 너비가 바뀌면 열 너비를 다시 맞춘다(좁은 창에서 열이 동작 열 밑으로 숨지 않게).
            cx.observe_window_bounds(window, |this: &mut Self, window, cx| {
                this.fit_columns(window, cx)
            }),
        ];
        crate::resource_table::fit_table(&table, window, cx);
        Self {
            networks,
            store,
            table,
            filter,
            _subscriptions: subscriptions,
        }
    }

    #[cfg(test)]
    pub fn table_rows(&self, cx: &App) -> Vec<NetworkRow> {
        self.table.read(cx).delegate().rows.clone()
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let usage = network_usage(self.store.read(cx));
        let networks = self.networks.read(cx);
        let rows: Vec<NetworkRow> = networks
            .items
            .iter()
            .map(|n| NetworkRow {
                used_by: usage.get(&n.name).cloned().unwrap_or_default(),
                busy: networks.busy.contains(&n.name),
                network: n.clone(),
            })
            .collect();
        self.table.update(cx, |table, cx| {
            if table.delegate().all_rows != rows {
                table.delegate_mut().set_rows(rows);
                cx.notify();
            }
        });
        cx.notify();
    }

    fn inspect(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let task = self
            .networks
            .update(cx, |networks, cx| networks.inspect(name.clone(), cx));
        // 보일 이름: Docker 엔진 것은 `이름 · 배포판`.
        let name = crate::engines::titled(&name);
        cx.spawn_in(window, async move |_, cx| {
            let result = task.await;
            cx.update(|window, cx| match result {
                Ok(json) => {
                    ui::show_text(window, cx, tr!("{name} 네트워크", "Network {name}"), json)
                }
                Err(error) => ui::notify_error(
                    window,
                    cx,
                    tr!(
                        "{name} 네트워크를 읽지 못했습니다",
                        "Couldn't read network {name}"
                    ),
                    &error,
                ),
            })
            .ok();
        })
        .detach();
    }

    fn confirm_remove(&mut self, row: NetworkRow, window: &mut Window, cx: &mut Context<Self>) {
        let mut description = tr!(
            "{} 네트워크를 삭제합니다.",
            "Removes network {}.",
            crate::engines::titled(&row.network.name)
        );
        if !row.used_by.is_empty() {
            description.push_str(&tr!(
                "\n연결된 컨테이너가 있습니다: {}. 연결을 먼저 끊어야 삭제됩니다.",
                "\nConnected containers: {}. Disconnect them first.",
                row.used_by.join(", ")
            ));
        }
        let networks = self.networks.clone();
        let name = row.network.name.clone();
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("네트워크 삭제", "Remove network"),
                description,
                tr("삭제", "Remove"),
            ),
            move |_, _, cx| {
                let name = name.clone();
                networks.update(cx, |networks, cx| networks.remove(name, cx));
            },
        );
    }

    fn checked(&self, cx: &App) -> Vec<NetworkRow> {
        self.table.read(cx).delegate().checked_rows()
    }

    fn clear_checked(&mut self, cx: &mut Context<Self>) {
        self.table.update(cx, |t, cx| {
            t.delegate_mut().checked.clear();
            cx.notify();
        });
    }

    /// 고른 네트워크를 지운다. 기본 네트워크와 컨테이너가 붙은 것은 건너뛴다.
    fn confirm_remove_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mut removable, mut skipped) = (Vec::new(), Vec::new());
        for row in self.checked(cx) {
            let name = row.network.name.clone();
            if !row.used_by.is_empty() {
                let users = row.used_by.join(", ");
                skipped.push((
                    name,
                    tr!("붙은 컨테이너가 있음({users})", "in use by {users}"),
                ));
            } else {
                removable.push((name.clone(), name.clone(), name));
            }
        }
        let networks = self.networks.clone();
        crate::bulk::confirm_remove(
            window,
            cx,
            tr("네트워크", "network"),
            removable,
            skipped,
            None,
            move |keys, _, cx| {
                networks.update(cx, |n, cx| n.remove_many(keys, cx));
            },
        );
    }

    fn confirm_prune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let networks = self.networks.clone();
        let description = crate::engines::wslc_only(
            tr(
                "컨테이너가 연결되지 않은 사용자 네트워크를 삭제합니다.",
                "Removes user-defined networks with no connected containers.",
            ),
            cx,
        );
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("쓰지 않는 네트워크 정리", "Prune unused networks"),
                description,
                tr("정리", "Prune"),
            ),
            move |_, _, cx| networks.update(cx, |networks, cx| networks.prune(false, cx)),
        );
    }

    /// 컨테이너마다 이 네트워크에 연결하거나 연결을 끊는 대화 상자.
    fn open_attach(&mut self, network: String, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let networks = self.networks.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let muted = cx.theme().muted_foreground;
            // 네트워크와 같은 엔진의 컨테이너만 붙일 수 있다.
            let containers: Vec<_> = store
                .read(cx)
                .containers
                .iter()
                .filter(|c| wslc_core::engine::same_engine(&c.id, &network))
                .cloned()
                .collect();
            let rows = containers.into_iter().map(|c| {
                let attached = c.network_names().contains(&network);
                let (net, id, name) = (
                    network.clone(),
                    c.id.clone(),
                    crate::engines::titled(&c.names),
                );
                let networks = networks.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(crate::engines::name(&c.names).to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(crate::container_rows::status_text(&c)),
                    )
                    .child(
                        Button::new(attach_toggle_id(&c.id))
                            .xsmall()
                            .label(if attached {
                                tr("연결 해제", "Disconnect")
                            } else {
                                tr("연결", "Connect")
                            })
                            .on_click(move |_, window, cx| {
                                let (net, id) = (net.clone(), id.clone());
                                let shown = crate::engines::titled(&net);
                                let failure = if attached {
                                    tr!(
                                        "{name}을(를) {shown}에서 끊지 못했습니다",
                                        "Couldn't disconnect {name} from {shown}"
                                    )
                                } else {
                                    tr!(
                                        "{name}을(를) {shown}에 연결하지 못했습니다",
                                        "Couldn't connect {name} to {shown}"
                                    )
                                };
                                networks.update(cx, |networks, cx| {
                                    networks.run(
                                        Some(net.clone()),
                                        failure,
                                        move |b| {
                                            if attached {
                                                b.disconnect_network(&net, &id)
                                            } else {
                                                b.connect_network(&net, &id)
                                            }
                                        },
                                        |()| None,
                                        cx,
                                    )
                                });
                                window.close_dialog(cx);
                            }),
                    )
            });
            dialog
                .title({
                    let network = crate::engines::titled(&network);
                    crate::ui::dialog_title(tr!("{network} 연결 관리", "Connections: {network}"))
                })
                .width(px(520.))
                .child(
                    // 컨테이너가 많아도 대화 상자가 창 밖으로 넘치지 않게 목록만 굴린다.
                    div()
                        .id(ATTACH_LIST_ID)
                        .max_h(px(420.))
                        .overflow_y_scroll()
                        .pr_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(rows),
                )
        });
    }

    fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let name = input(
            tr("비우면 자동으로 정함", "Leave empty for a random name"),
            window,
            cx,
        );
        let subnet = input(tr("예: 172.30.0.0/16", "e.g. 172.30.0.0/16"), window, cx);
        let gateway = input(tr("예: 172.30.0.1", "e.g. 172.30.0.1"), window, cx);
        let internal = Rc::new(Cell::new(false));
        let networks = self.networks.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let muted = cx.theme().muted_foreground;
            let (name, subnet, gateway) = (name.clone(), subnet.clone(), gateway.clone());
            let (networks, flag) = (networks.clone(), internal.clone());
            let toggle = internal.clone();
            // 만들 곳(Docker를 켰을 때만 보인다).
            let picker = {
                let networks = networks.clone();
                let target = networks.read(cx).effective_target(cx);
                crate::engines::picker(
                    "network",
                    target.as_deref(),
                    std::rc::Rc::new(move |pick, window, cx| {
                        networks.update(cx, |n, cx| n.set_target(pick, cx));
                        window.refresh();
                    }),
                    cx,
                )
            };
            dialog
                .title(crate::ui::dialog_title(tr(
                    "네트워크 만들기",
                    "Create network",
                )))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .children(picker)
                        .child(crate::ui::form_field(
                            tr("이름", "Name"),
                            Input::new(&name).id(NETWORK_NAME_ID),
                            muted,
                        ))
                        .child(
                            div()
                                .flex()
                                .gap_3()
                                .child(
                                    crate::ui::form_field(
                                        tr("서브넷 (선택)", "Subnet (optional)"),
                                        Input::new(&subnet).id(NETWORK_SUBNET_ID),
                                        muted,
                                    )
                                    .flex_1(),
                                )
                                .child(
                                    crate::ui::form_field(
                                        tr("게이트웨이 (선택)", "Gateway (optional)"),
                                        Input::new(&gateway).id(NETWORK_GATEWAY_ID),
                                        muted,
                                    )
                                    .flex_1(),
                                ),
                        )
                        .child(
                            Checkbox::new(NETWORK_INTERNAL_ID)
                                .label(tr(
                                    "외부 접속 막기 (--internal)",
                                    "Block external access (--internal)",
                                ))
                                .checked(internal.get())
                                .on_click(move |value, window, _| {
                                    toggle.set(*value);
                                    window.refresh();
                                }),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .child(crate::ui::footer_slot(
                            DialogClose::new().trigger(|button| button.label(tr("취소", "Cancel"))),
                        ))
                        .child(crate::ui::footer_slot(
                            DialogAction::new().child(
                                Button::new(NETWORK_SUBMIT_ID)
                                    .primary()
                                    .label(tr("만들기", "Create")),
                            ),
                        )),
                )
                .on_ok(move |_, window, cx| {
                    let form = NetworkForm {
                        name: name.read(cx).value().to_string(),
                        subnet: subnet.read(cx).value().to_string(),
                        gateway: gateway.read(cx).value().to_string(),
                        internal: flag.get(),
                        ipv6: false,
                    };
                    if let Err(err) = form.to_args() {
                        let error = AppError {
                            kind: ErrorKind::Cli,
                            message: err.to_string().into(),
                        };
                        ui::notify_error(
                            window,
                            cx,
                            tr("네트워크를 만들 수 없습니다", "Can't create network"),
                            &error,
                        );
                        return false;
                    }
                    let created = form.name.trim().to_string();
                    networks.update(cx, |networks, cx| {
                        let target = networks.target_backend(cx);
                        let created = crate::volumes_view::shown_in(
                            networks.effective_target(cx).as_deref(),
                            &created,
                        );
                        networks.run(
                            None,
                            tr("네트워크를 만들지 못했습니다", "Couldn't create network").into(),
                            move |_| target.and_then(|b| b.create_network(&form)),
                            move |()| {
                                Some(tr!(
                                    "{created} 네트워크를 만들었습니다.",
                                    "Created network {created}."
                                ))
                            },
                            cx,
                        )
                    });
                    true
                })
        });
    }
}

impl Render for NetworksView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let networks = self.networks.read(cx);
        let (loading, loaded, pruning) = (networks.loading, networks.loaded, networks.pruning);
        let load_error = networks.load_error.clone();
        let checked = self.checked(cx);
        let checked_busy = checked.iter().any(|r| r.busy);
        let (shown, total) = {
            let delegate = self.table.read(cx).delegate();
            (delegate.rows.len(), delegate.all_rows.len())
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .p_4()
            .gap_3()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(style::page_header(
                crate::workspace::Page::Networks,
                tr("네트워크", "Networks"),
                style::count_meta_filtered(shown, total, theme.muted_foreground),
                [
                    style::header_button(
                        NETWORK_PRUNE_ID,
                        IconName::Brush,
                        tr("쓰지 않는 네트워크 정리", "Prune unused"),
                    )
                    .loading(pruning)
                    .disabled(pruning)
                    .on_click(cx.listener(|this, _, window, cx| this.confirm_prune(window, cx)))
                    .into_any_element(),
                    Button::new(NETWORK_CREATE_ID)
                        .primary()
                        .icon(style::icon(IconName::Plus))
                        .label(tr("네트워크 만들기", "Create network"))
                        .on_click(cx.listener(|this, _, window, cx| this.open_create(window, cx)))
                        .into_any_element(),
                    // 새로 고침은 다른 화면처럼 맨 오른쪽에.
                    style::tool_button(
                        NETWORK_REFRESH_ID,
                        IconName::RefreshCw,
                        tr("새로 고침", "Refresh"),
                    )
                    .loading(loading)
                    .on_click(
                        cx.listener(|this, _, _, cx| {
                            this.networks.update(cx, |n, cx| n.refresh(cx))
                        }),
                    )
                    .into_any_element(),
                ],
            ))
            .child(
                div().flex().items_center().gap_2().child(
                    div().w(px(260.)).child(
                        Input::new(&self.filter)
                            .id(NETWORKS_FILTER_ID)
                            .cleanable(true)
                            .prefix(
                                style::icon(IconName::Search).text_color(theme.muted_foreground),
                            ),
                    ),
                ),
            )
            .children(load_error.as_ref().map(|error| {
                div()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.danger)
                    .text_color(theme.danger)
                    .text_sm()
                    .child(error.message.clone())
            }))
            .children((!checked.is_empty()).then(|| {
                let (v1, v2) = (cx.entity().downgrade(), cx.entity().downgrade());
                crate::bulk::bar(
                    NETWORK_PREFIX,
                    checked.len(),
                    checked_busy,
                    move |window, cx| {
                        v1.update(cx, |this, cx| this.confirm_remove_checked(window, cx))
                            .ok();
                    },
                    move |_, cx| {
                        v2.update(cx, |this, cx| this.clear_checked(cx)).ok();
                    },
                    cx,
                )
            }))
            .child({
                let placeholder: Option<(IconName, &'static str, Option<&'static str>)> = if !loaded
                {
                    Some((
                        IconName::LoaderCircle,
                        tr("목록을 불러오는 중…", "Loading…"),
                        None,
                    ))
                } else if load_error.is_none() && total == 0 {
                    Some((
                        IconName::Network,
                        tr("네트워크가 없습니다", "No networks"),
                        Some(tr(
                            "오른쪽 위의 '네트워크 만들기'로 새 네트워크를 만들 수 있습니다.",
                            "Use Create network above to make a new network.",
                        )),
                    ))
                } else if load_error.is_none() && shown == 0 {
                    Some((
                        IconName::Search,
                        tr("일치하는 네트워크가 없습니다", "No matching networks"),
                        Some(tr(
                            "다른 검색어를 입력하거나 검색어를 지워 보세요.",
                            "Try a different filter or clear the search.",
                        )),
                    ))
                } else {
                    None
                };
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(style::table_frame(
                        self.table.read(cx).delegate().rows_count(cx),
                        DataTable::new(&self.table)
                            .with_size(crate::style::TABLE_ROW)
                            .accessibility_label(tr("네트워크", "Networks")),
                    ))
                    .children(placeholder.map(|(name, title, detail)| {
                        div()
                            .absolute()
                            .top(px(38.))
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .bg(theme.background)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(style::empty_state(
                                "networks-placeholder",
                                name,
                                title,
                                detail.map(Into::into),
                                cx,
                            ))
                    }))
            })
    }
}

impl NetworksView {
    fn fit_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::resource_table::fit_table(&self.table, window, cx);
    }
}
