//! 볼륨 화면: 목록(쓰는 컨테이너 표시), 만들기, 상세(원본 JSON), 삭제, 정리.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputEvent, InputState},
    table::{DataTable, TableState},
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::{ErrorKind, Volume, VolumeDriver, VolumeForm};

use crate::resource_store::ResourceStore;
use crate::resource_table::{ColumnDef, ResourceTable, TableItem};
use crate::store::{AppError, Store, StoreEvent};
use crate::style;
use crate::ui::{self, Confirm};
use gpui_kit::assets::IconName;
use gpui_kit::component::table::TableDelegate as _;

pub const VOLUME_CREATE_ID: &str = "volume-create";
/// 고르기 열과 일괄 막대의 요소 ID 앞머리.
pub const VOLUME_PREFIX: &str = "volume";
pub const VOLUME_PRUNE_ID: &str = "volume-prune";
pub const VOLUME_REFRESH_ID: &str = "volume-refresh";
pub const VOLUMES_FILTER_ID: &str = "volumes-filter";
pub const VOLUME_NAME_ID: &str = "volume-name";
pub const VOLUME_SUBMIT_ID: &str = "volume-submit";
pub const VOLUME_SIZE_ID: &str = "volume-size";

fn id_with(prefix: &str, value: &str) -> ElementId {
    SharedString::from(format!("{prefix}-{value}")).into()
}
pub fn volume_inspect_id(name: &str) -> ElementId {
    id_with("volume-inspect", name)
}
pub fn volume_remove_id(name: &str) -> ElementId {
    id_with("volume-remove", name)
}
pub fn volume_driver_id(driver: VolumeDriver) -> &'static str {
    match driver {
        VolumeDriver::Guest => "volume-driver-guest",
        VolumeDriver::Vhd => "volume-driver-vhd",
    }
}

/// 새로 만든 것의 보일 이름: Docker 엔진에 만들었으면 `이름 · 배포판`.
pub(crate) fn shown_in(distro: Option<&str>, name: &str) -> String {
    match distro {
        Some(distro) => crate::engines::titled(&wslc_core::engine::qualify(distro, name)),
        None => name.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VolumeRow {
    pub volume: Volume,
    /// 이 볼륨을 쓰는 컨테이너 이름.
    pub used_by: Vec<String>,
    pub busy: bool,
}

impl TableItem for VolumeRow {
    fn key(&self) -> String {
        self.volume.name.clone()
    }

    fn text(&self, col: usize) -> SharedString {
        match col {
            0 => crate::engines::name(&self.volume.name).to_string().into(),
            1 => self.volume.driver.clone().into(),
            2 if self.used_by.is_empty() => "—".into(),
            2 => self.used_by.join(", ").into(),
            _ if self.volume.mountpoint.is_empty() => "—".into(),
            _ => self.volume.mountpoint.clone().into(),
        }
    }

    fn matches(&self, query: &str) -> bool {
        self.volume.name.to_lowercase().contains(query)
            || self.volume.driver.to_lowercase().contains(query)
            || self.volume.mountpoint.to_lowercase().contains(query)
            || self
                .used_by
                .iter()
                .any(|c| c.to_lowercase().contains(query))
    }
}

/// 볼륨 이름 → 그 볼륨을 쓰는 컨테이너 이름.
pub fn volume_usage(store: &Store) -> BTreeMap<String, Vec<String>> {
    let mut usage: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &store.containers {
        for volume in c.volume_names() {
            usage
                .entry(volume)
                .or_default()
                .push(crate::engines::name(&c.names).to_string());
        }
    }
    usage
}

pub struct VolumesView {
    pub(crate) volumes: Entity<ResourceStore<Volume>>,
    store: Entity<Store>,
    table: Entity<TableState<ResourceTable<VolumeRow>>>,
    filter: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl VolumesView {
    pub fn new(
        volumes: Entity<ResourceStore<Volume>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = volumes.read(cx).store.clone();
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
                        width: 300.,
                        sortable: true,
                        mono: false,
                    },
                    ColumnDef {
                        key: "driver",
                        name: tr("드라이버", "Driver"),
                        width: 80.,
                        sortable: true,
                        mono: false,
                    },
                    ColumnDef {
                        key: "used",
                        name: tr("쓰는 컨테이너", "Used by"),
                        width: 240.,
                        sortable: true,
                        mono: false,
                    },
                    ColumnDef {
                        key: "mountpoint",
                        name: tr("위치", "Mountpoint"),
                        width: 320.,
                        sortable: false,
                        mono: true,
                    },
                ],
                84.,
                move |row: &VolumeRow, cx: &App| {
                    let (v1, v2) = (view.clone(), view.clone());
                    let (inspect, remove) = (row.clone(), row.clone());
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            style::row_button(
                                volume_inspect_id(&row.volume.name),
                                IconName::Info,
                                tr("상세", "Inspect"),
                            )
                            .on_click(move |_, window, cx| {
                                v1.update(cx, |view, cx| {
                                    view.inspect(inspect.volume.name.clone(), window, cx)
                                })
                                .ok();
                            }),
                        )
                        .child(
                            style::danger_row_button(
                                volume_remove_id(&row.volume.name),
                                IconName::Trash,
                                tr("삭제", "Remove"),
                                row.busy,
                                cx,
                            )
                            .loading(row.busy)
                            .on_click(move |_, window, cx| {
                                v2.update(cx, |view, cx| {
                                    view.confirm_remove(remove.clone(), window, cx)
                                })
                                .ok();
                            }),
                        )
                        .into_any_element()
                },
            );
            TableState::new(delegate.with_selection(VOLUME_PREFIX), window, cx).col_movable(false)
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
            cx.observe(&volumes, |this, _, cx| this.sync(cx)),
            // 체크 상자를 누르면 일괄 막대를 맞춘다.
            cx.observe(&table, |_, _, cx| cx.notify()),
            // 쓰는 컨테이너가 바뀌면 다시 그린다.
            cx.observe(&store, |this, _, cx| this.sync(cx)),
            cx.subscribe_in(&volumes, window, |_, _, event, window, cx| match event {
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
            volumes,
            store,
            table,
            filter,
            _subscriptions: subscriptions,
        }
    }

    #[cfg(test)]
    pub fn table_rows(&self, cx: &App) -> Vec<VolumeRow> {
        self.table.read(cx).delegate().rows.clone()
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let usage = volume_usage(self.store.read(cx));
        let volumes = self.volumes.read(cx);
        let rows: Vec<VolumeRow> = volumes
            .items
            .iter()
            .map(|v| VolumeRow {
                used_by: usage.get(&v.name).cloned().unwrap_or_default(),
                busy: volumes.busy.contains(&v.name),
                volume: v.clone(),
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
            .volumes
            .update(cx, |volumes, cx| volumes.inspect(name.clone(), cx));
        // 보일 이름: Docker 엔진 것은 `이름 · 배포판`.
        let name = crate::engines::titled(&name);
        cx.spawn_in(window, async move |_, cx| {
            let result = task.await;
            cx.update(|window, cx| match result {
                Ok(json) => ui::show_text(window, cx, tr!("{name} 볼륨", "Volume {name}"), json),
                Err(error) => ui::notify_error(
                    window,
                    cx,
                    tr!(
                        "{name} 볼륨을 읽지 못했습니다",
                        "Couldn't read volume {name}"
                    ),
                    &error,
                ),
            })
            .ok();
        })
        .detach();
    }

    fn confirm_remove(&mut self, row: VolumeRow, window: &mut Window, cx: &mut Context<Self>) {
        let mut description = tr!(
            "{} 볼륨과 그 안의 데이터를 삭제합니다. 되돌릴 수 없습니다.",
            "Removes volume {} and all its data. This can't be undone.",
            crate::engines::titled(&row.volume.name)
        );
        if !row.used_by.is_empty() {
            description.push_str(&tr!(
                "\n이 볼륨을 쓰는 컨테이너가 있습니다: {}. 컨테이너를 먼저 지워야 삭제됩니다.",
                "\nIn use by: {}. Remove those containers first.",
                row.used_by.join(", ")
            ));
        }
        let volumes = self.volumes.clone();
        let name = row.volume.name.clone();
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("볼륨 삭제", "Remove volume"),
                description,
                tr("삭제", "Remove"),
            ),
            move |_, _, cx| {
                let name = name.clone();
                volumes.update(cx, |volumes, cx| volumes.remove(name, cx));
            },
        );
    }

    fn checked(&self, cx: &App) -> Vec<VolumeRow> {
        self.table.read(cx).delegate().checked_rows()
    }

    /// 모두 고른다(스크린샷용).
    #[cfg(test)]
    pub fn check_all(&mut self, cx: &mut Context<Self>) {
        self.table.update(cx, |t, cx| {
            t.delegate_mut().check_all();
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn clear_checked(&mut self, cx: &mut Context<Self>) {
        self.table.update(cx, |t, cx| {
            t.delegate_mut().checked.clear();
            cx.notify();
        });
    }

    /// 고른 볼륨을 지운다. 컨테이너가 쓰는 것은 건너뛴다(wslc가 거절한다).
    pub(crate) fn confirm_remove_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mut removable, mut skipped) = (Vec::new(), Vec::new());
        for row in self.checked(cx) {
            let name = row.volume.name.clone();
            if row.used_by.is_empty() {
                removable.push((name.clone(), name.clone(), name));
            } else {
                let users = row.used_by.join(", ");
                skipped.push((
                    name,
                    tr!("쓰는 컨테이너가 있음({users})", "in use by {users}"),
                ));
            }
        }
        let volumes = self.volumes.clone();
        crate::bulk::confirm_remove(
            window,
            cx,
            tr("볼륨", "volume"),
            removable,
            skipped,
            Some(
                tr(
                    "볼륨 안의 데이터도 함께 지워집니다.",
                    "The data inside the volumes is removed too.",
                )
                .into(),
            ),
            // 고른 것은 그대로 둔다. 지운 것은 목록에서 빠지며 풀리고, 실패한 것은 남아 다시 할 수 있다.
            move |keys, _, cx| {
                volumes.update(cx, |v, cx| v.remove_many(keys, cx));
            },
        );
    }

    fn confirm_prune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let volumes = self.volumes.clone();
        let description = crate::engines::wslc_only(
            tr(
                "컨테이너가 쓰지 않는 익명 볼륨을 삭제합니다. 그 안의 데이터는 되돌릴 수 없습니다.",
                "Removes anonymous volumes no container uses. Their data can't be recovered.",
            ),
            cx,
        );
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("쓰지 않는 볼륨 정리", "Prune unused volumes"),
                description,
                tr("정리", "Prune"),
            )
            .with_option(tr(
                "이름 있는 볼륨도 포함해 쓰지 않는 볼륨을 모두 삭제 (-a)",
                "Also remove unused named volumes (-a)",
            )),
            move |all, _, cx| volumes.update(cx, |volumes, cx| volumes.prune(all, cx)),
        );
    }

    pub(crate) fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("비우면 자동으로 정함", "Leave empty for a random name"))
        });
        let size =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("예: 10GB", "e.g. 10GB")));
        let driver = Rc::new(Cell::new(VolumeDriver::Guest));
        let volumes = self.volumes.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (name, size, volumes, chosen) =
                (name.clone(), size.clone(), volumes.clone(), driver.clone());
            // 만들 곳. Docker Engine은 드라이버를 고르지 않는다(local).
            let target = volumes.read(cx).effective_target(cx);
            let docker = target.is_some();
            let picker = {
                let volumes = volumes.clone();
                crate::engines::picker(
                    "volume",
                    target.as_deref(),
                    // 대화 상자는 창을 다시 그려야 바뀐 선택이 보인다.
                    Rc::new(move |pick, window, cx| {
                        volumes.update(cx, |v, cx| v.set_target(pick, cx));
                        window.refresh();
                    }),
                    cx,
                )
            };
            let vhd = !docker && driver.get() == VolumeDriver::Vhd;
            // 두 드라이버의 차이(실측): guest는 세션 디스크 안, vhd는 볼륨마다 세션 폴더의
            // volumes 아래 .vhdx 파일 하나이며 크기를 꼭 정해야 한다.
            let driver_hint = if vhd {
                tr(
                    "볼륨마다 따로 .vhdx 파일을 만듭니다. 크기를 정해야 합니다.",
                    "Creates a separate .vhdx file for this volume. Needs a size.",
                )
            } else {
                tr(
                    "세션 디스크 안에 저장합니다(기본값).",
                    "Stored inside the session disk (default).",
                )
            };
            // 드라이버: 설정 화면(테마·커서)과 같은 구간 선택.
            let buttons = style::segmented(
                VolumeDriver::ALL.into_iter().map(|d| {
                    let pick = driver.clone();
                    style::segment(volume_driver_id(d), d.as_arg(), driver.get() == d, cx).on_click(
                        move |_, window, _| {
                            pick.set(d);
                            window.refresh();
                        },
                    )
                }),
                cx,
            );
            let label = |text: &'static str| {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(text)
            };
            dialog
                .title(crate::ui::dialog_title(tr("볼륨 만들기", "Create volume")))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(picker.map(|p| div().pb_2().child(p)))
                        .child(label(tr("이름", "Name")))
                        .child(Input::new(&name).id(VOLUME_NAME_ID))
                        .when(!docker, |this| {
                            this.child(div().h_2())
                                .child(label(tr("드라이버", "Driver")))
                                .child(div().flex().child(buttons))
                                .child(label(driver_hint))
                        })
                        .when(vhd, |this| {
                            this.child(div().h_2())
                                .child(label(tr("크기", "Size")))
                                .child(Input::new(&size).id(VOLUME_SIZE_ID))
                        }),
                )
                .footer(
                    DialogFooter::new()
                        .child(crate::ui::footer_slot(
                            DialogClose::new().trigger(|button| button.label(tr("취소", "Cancel"))),
                        ))
                        .child(crate::ui::footer_slot(
                            DialogAction::new().child(
                                Button::new(VOLUME_SUBMIT_ID)
                                    .primary()
                                    .label(tr("만들기", "Create")),
                            ),
                        )),
                )
                .on_ok(move |_, window, cx| {
                    let docker = volumes.read(cx).effective_target(cx).is_some();
                    let form = VolumeForm {
                        name: name.read(cx).value().to_string(),
                        driver: if docker {
                            VolumeDriver::Guest
                        } else {
                            chosen.get()
                        },
                        size: size.read(cx).value().to_string(),
                    };
                    if let Err(err) = form.to_args() {
                        let error = AppError {
                            kind: ErrorKind::Cli,
                            message: err.to_string().into(),
                        };
                        ui::notify_error(
                            window,
                            cx,
                            tr("볼륨을 만들 수 없습니다", "Can't create volume"),
                            &error,
                        );
                        return false;
                    }
                    volumes.update(cx, |volumes, cx| {
                        let target = volumes.target_backend(cx);
                        let distro = volumes.effective_target(cx);
                        volumes.run(
                            None,
                            tr("볼륨을 만들지 못했습니다", "Couldn't create volume").into(),
                            move |_| target.and_then(|b| b.create_volume(&form)),
                            move |name| {
                                let name = shown_in(distro.as_deref(), &name);
                                Some(tr!("{name} 볼륨을 만들었습니다.", "Created volume {name}."))
                            },
                            cx,
                        )
                    });
                    true
                })
        });
    }
}

impl Render for VolumesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let volumes = self.volumes.read(cx);
        let (loading, loaded, pruning) = (volumes.loading, volumes.loaded, volumes.pruning);
        let load_error = volumes.load_error.clone();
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
                crate::workspace::Page::Volumes,
                tr("볼륨", "Volumes"),
                style::count_meta_filtered(shown, total, theme.muted_foreground),
                [
                    style::header_button(
                        VOLUME_PRUNE_ID,
                        IconName::Brush,
                        tr("쓰지 않는 볼륨 정리", "Prune unused"),
                    )
                    .loading(pruning)
                    .disabled(pruning)
                    .on_click(cx.listener(|this, _, window, cx| this.confirm_prune(window, cx)))
                    .into_any_element(),
                    Button::new(VOLUME_CREATE_ID)
                        .primary()
                        .icon(style::icon(IconName::Plus))
                        .label(tr("볼륨 만들기", "Create volume"))
                        .on_click(cx.listener(|this, _, window, cx| this.open_create(window, cx)))
                        .into_any_element(),
                    // 새로 고침은 다른 화면처럼 맨 오른쪽에.
                    style::tool_button(
                        VOLUME_REFRESH_ID,
                        IconName::RefreshCw,
                        tr("새로 고침", "Refresh"),
                    )
                    .loading(loading)
                    .on_click(
                        cx.listener(|this, _, _, cx| {
                            this.volumes.update(cx, |v, cx| v.refresh(cx))
                        }),
                    )
                    .into_any_element(),
                ],
            ))
            .child(
                div().flex().items_center().gap_2().child(
                    div().w(px(260.)).child(
                        Input::new(&self.filter)
                            .id(VOLUMES_FILTER_ID)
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
                    VOLUME_PREFIX,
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
                        IconName::HardDrive,
                        tr("볼륨이 없습니다", "No volumes"),
                        Some(tr(
                            "오른쪽 위의 '볼륨 만들기'로 새 볼륨을 만들 수 있습니다.",
                            "Use Create volume above to make a new volume.",
                        )),
                    ))
                } else if load_error.is_none() && shown == 0 {
                    Some((
                        IconName::Search,
                        tr("일치하는 볼륨이 없습니다", "No matching volumes"),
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
                            .accessibility_label(tr("볼륨", "Volumes")),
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
                                "volumes-placeholder",
                                name,
                                title,
                                detail.map(Into::into),
                                cx,
                            ))
                    }))
            })
    }
}

impl VolumesView {
    fn fit_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::resource_table::fit_table(&self.table, window, cx);
    }
}

#[cfg(test)]
mod shown_tests {
    #[::core::prelude::v1::test]
    fn created_names_carry_their_engine() {
        assert_eq!(super::shown_in(None, "cache"), "cache");
        assert_eq!(
            super::shown_in(Some("Ubuntu-24.04"), "cache"),
            "cache · Ubuntu-24.04"
        );
    }
}
