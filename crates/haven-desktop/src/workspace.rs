//! 앱 골격: 왼쪽 내비게이션과 화면 영역.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    ActiveTheme as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::style;

use wslc_core::i18n::tr;
use wslc_core::{Network, Volume};

use crate::activity_view::{ActivityView, OpenContainer};
use crate::container_list::ContainerList;
use crate::endpoints_view::{EndpointsView, OpenPortContainer};
use crate::image_store::ImageStore;
use crate::images_view::ImagesView;
use crate::networks_view::NetworksView;
use crate::resource_store::ResourceStore;
use crate::store::Store;
use crate::system_view::SystemView;
use crate::transfers::ShowTransfer;
use crate::transfers_view::{OpenTransferContainer, RetryTransfer, TransfersView};
use crate::usage_view::{Navigate, UsageView};
use crate::volumes_view::VolumesView;

/// 왼쪽 메뉴(사이드바)의 폭. 상세 패널과 컨테이너 표가 남은 폭을 셈할 때도 쓴다.
pub const SIDEBAR_WIDTH: f32 = 188.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Containers,
    Images,
    Volumes,
    Networks,
    Ports,
    Activity,
    Transfers,
    Usage,
    System,
}

impl Page {
    #[cfg(test)]
    pub const ALL: [Page; 9] = [
        Page::Containers,
        Page::Images,
        Page::Volumes,
        Page::Networks,
        Page::Ports,
        Page::Activity,
        Page::Transfers,
        Page::Usage,
        Page::System,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Containers => tr("컨테이너", "Containers"),
            Page::Images => tr("이미지", "Images"),
            Page::Volumes => tr("볼륨", "Volumes"),
            Page::Networks => tr("네트워크", "Networks"),
            Page::Ports => tr("포트", "Ports"),
            Page::Activity => tr("활동", "Activity"),
            Page::Transfers => tr("파일 전송", "File transfers"),
            Page::Usage => tr("사용량", "Usage"),
            Page::System => tr("설정", "Settings"),
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Page::Containers => IconName::Container,
            Page::Images => IconName::Layers,
            Page::Volumes => IconName::HardDrive,
            Page::Networks => IconName::Network,
            Page::Ports => IconName::Globe,
            Page::Activity => IconName::Activity,
            Page::Transfers => IconName::ArrowLeftRight,
            Page::Usage => IconName::ChartPie,
            Page::System => IconName::Settings,
        }
    }

    /// 내비게이션 버튼의 요소 ID.
    pub fn nav_id(self) -> &'static str {
        match self {
            Page::Containers => "nav-containers",
            Page::Images => "nav-images",
            Page::Volumes => "nav-volumes",
            Page::Networks => "nav-networks",
            Page::Ports => "nav-ports",
            Page::Activity => "nav-activity",
            Page::Transfers => "nav-transfers",
            Page::Usage => "nav-usage",
            Page::System => "nav-system",
        }
    }
}

pub struct Workspace {
    pub(crate) page: Page,
    store: Entity<Store>,
    pub(crate) containers: Entity<ContainerList>,
    pub(crate) image_store: Entity<ImageStore>,
    pub(crate) images: Entity<ImagesView>,
    pub(crate) volume_store: Entity<ResourceStore<Volume>>,
    pub(crate) volumes: Entity<VolumesView>,
    pub(crate) network_store: Entity<ResourceStore<Network>>,
    pub(crate) networks: Entity<NetworksView>,
    pub(crate) ports: Entity<EndpointsView>,
    pub(crate) activity: Entity<ActivityView>,
    pub(crate) transfers: Entity<TransfersView>,
    pub(crate) system: Entity<SystemView>,
    pub(crate) usage: Entity<UsageView>,
    /// 창의 키 입력(F1 등)이 작업 공간의 동작에 닿도록 처음부터 초점을 둔다.
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(
        store: Entity<Store>,
        containers: Entity<ContainerList>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let image_store = cx.new(|cx| ResourceStore::new(store.clone(), cx));
        containers.update(cx, |list, _| list.set_image_store(image_store.clone()));
        let images = cx.new(|cx| ImagesView::new(image_store.clone(), window, cx));
        let volume_store = cx.new(|cx| ResourceStore::new(store.clone(), cx));
        let volumes = cx.new(|cx| VolumesView::new(volume_store.clone(), window, cx));
        let network_store = cx.new(|cx| ResourceStore::new(store.clone(), cx));
        let networks = cx.new(|cx| NetworksView::new(network_store.clone(), window, cx));
        let ports = cx.new(|cx| EndpointsView::new(store.clone(), cx));
        let activity = cx.new(|cx| ActivityView::new(store.clone(), window, cx));
        let transfers = cx.new(|cx| TransfersView::new(window, cx));
        let system = cx.new(|cx| SystemView::new(store.clone(), containers.clone(), window, cx));
        let settings_path = crate::usage_view::WslcLocation::current(cx).settings;
        let usage = cx.new(|cx| {
            UsageView::new(
                store.clone(),
                image_store.clone(),
                volume_store.clone(),
                settings_path,
                window,
                cx,
            )
        });
        // 사이드바의 개수가 화면을 열기 전부터 보이도록 목록을 처음부터 읽는다. 그 뒤로는
        // 이벤트와 저장소의 주기 갱신([`crate::store::FRESHEN_INTERVAL`])에 맞춰 다시 읽는다.
        image_store.update(cx, |s, cx| s.activate(cx));
        volume_store.update(cx, |s, cx| s.activate(cx));
        network_store.update(cx, |s, cx| s.activate(cx));
        let transfer_log = crate::transfers::Transfers::get(cx);
        let subscriptions = vec![
            cx.subscribe_in(&usage, window, |this, _, Navigate(page), window, cx| {
                this.show(*page, window, cx)
            }),
            // 활동 줄의 "컨테이너 열기": 컨테이너 화면으로 가서 상세를 연다.
            cx.subscribe_in(
                &activity,
                window,
                |this, _, OpenContainer(name), window, cx| {
                    this.open_container_by_name(name, window, cx)
                },
            ),
            // 사이드바의 수(컨테이너·포트·못 본 문제)가 바뀔 때만 다시 그린다. 저장소는 자원
            // 사용량을 읽을 때마다 알려서, 그때마다 작업 공간 전체를 다시 그리지 않으려는 것이다.
            {
                let mut shown = None;
                cx.observe(&store, move |_, store, cx| {
                    let now = Some(sidebar_counts(store.read(cx)));
                    if now != shown {
                        shown = now;
                        cx.notify();
                    }
                })
            },
            // 사이드바의 진행 중 전송 수를 맞춘다.
            cx.observe(&transfer_log, |_, _, cx| cx.notify()),
            // 알림의 "파일 전송에서 보기": 파일 전송 화면으로 가서 그 전송을 고른다.
            cx.subscribe_in(
                &transfer_log,
                window,
                |this, _, ShowTransfer(id), window, cx| {
                    this.show(Page::Transfers, window, cx);
                    this.transfers.update(cx, |v, cx| v.select(*id, window, cx));
                },
            ),
            // 포트 카드 머리의 컨테이너 누름.
            cx.subscribe_in(
                &ports,
                window,
                |this, _, event: &OpenPortContainer, window, cx| {
                    this.open_container(Some(&event.id), &event.name, window, cx)
                },
            ),
            // 전송 줄의 "컨테이너 열기".
            cx.subscribe_in(
                &transfers,
                window,
                |this, _, event: &OpenTransferContainer, window, cx| {
                    this.open_container(event.id.as_deref(), &event.name, window, cx)
                },
            ),
            // 전송의 "다시 하기".
            cx.subscribe_in(
                &transfers,
                window,
                |this, _, RetryTransfer(id), window, cx| this.retry_transfer(*id, window, cx),
            ),
        ];
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            system,
            usage,
            focus,
            _subscriptions: subscriptions,
            page: Page::Containers,
            store,
            containers,
            image_store,
            images,
            volume_store,
            volumes,
            network_store,
            networks,
            ports,
            activity,
            transfers,
        }
    }

    /// 이름으로 컨테이너를 찾아 컨테이너 화면에서 상세를 연다. 없으면(이미 지움) 알린다.
    /// 기록에는 id가 없어서, 같은 이름으로 다시 만든 컨테이너면 그것을 연다.
    pub fn open_container_by_name(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_container(None, name, window, cx)
    }

    /// 실패한 전송을 다시 한다(`retry`).
    pub fn retry_transfer(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let plan = crate::transfers::Transfers::get(cx)
            .read(cx)
            .entries()
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| crate::retry::plan(t));
        if let Some(plan) = plan {
            let (store, images) = (self.store.clone(), self.image_store.clone());
            crate::retry::run(plan, store, images, window, cx);
        }
    }

    /// id가 있으면 그 컨테이너를, 없거나 이미 지워졌으면 같은 이름의 컨테이너를 연다.
    pub fn open_container(
        &mut self,
        id: Option<&str>,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let containers = &self.store.read(cx).containers;
        let id = id
            .and_then(|id| containers.iter().find(|c| c.id == id))
            .or_else(|| containers.iter().find(|c| c.names == name))
            .map(|c| c.id.clone());
        match id {
            Some(id) => {
                self.show(Page::Containers, window, cx);
                self.containers
                    .update(cx, |list, cx| list.open_detail(id, window, cx));
            }
            None => crate::ui::notify_warning(
                window,
                cx,
                tr("컨테이너가 없습니다", "The container is gone"),
                wslc_core::tr!(
                    "{name}은(는) 이미 지워졌거나 이름이 바뀌었습니다.",
                    "{name} has been removed or renamed."
                ),
            ),
        }
    }

    /// (실행 중, 전체) 컨테이너 수. 목록을 아직 못 읽었으면 `None`.
    pub fn running_summary(&self, cx: &App) -> Option<ContainerSummary> {
        let store = self.store.read(cx);
        store.loaded.then(|| ContainerSummary {
            running: store.containers.iter().filter(|c| c.is_running()).count(),
            total: store.containers.len(),
            unhealthy: store
                .containers
                .iter()
                .filter(|c| c.health() == Some(wslc_core::ContainerHealth::Unhealthy))
                .count(),
        })
    }

    pub fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        // 활동 화면을 열거나 떠날 때 그때까지의 문제를 본 것으로 친다.
        if page == Page::Activity || self.page == Page::Activity {
            self.store.update(cx, |s, cx| s.mark_activity_seen(cx));
        }
        self.page = page;
        // 자원 사용량은 컨테이너 화면에서만 보이므로 다른 화면에서는 읽지 않는다.
        self.store.update(cx, |store, cx| {
            store.set_stats_enabled(page == Page::Containers, cx)
        });
        // 이미지·볼륨·네트워크 목록은 작업 공간을 만들 때부터 읽고 있다.
        match page {
            // 세션은 밖에서도 바뀌므로 열 때마다 다시 읽는다.
            Page::System => self.system.update(cx, |s, cx| s.refresh(cx)),
            // 디스크 크기와 설정 파일은 밖에서도 바뀌므로 열 때마다 다시 읽는다.
            Page::Usage => self.usage.update(cx, |s, cx| s.refresh(window, cx)),
            // 키보드(위·아래·Enter)를 바로 쓸 수 있게 목록에 초점을 둔다.
            Page::Transfers => self.transfers.update(cx, |v, cx| v.focus(window, cx)),
            Page::Containers
            | Page::Images
            | Page::Volumes
            | Page::Networks
            | Page::Ports
            | Page::Activity => {}
        }
        cx.notify();
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        // 메뉴 옆 개수: 읽어 온 목록만 센다(첫 읽기가 끝나기 전에는 비워 둔다).
        let count = |page: Page, cx: &App| -> Option<String> {
            match page {
                Page::Containers => {
                    let store = self.store.read(cx);
                    store.loaded.then(|| {
                        let running = store.containers.iter().filter(|c| c.is_running()).count();
                        format!("{running}/{}", store.containers.len())
                    })
                }
                Page::Images => {
                    let s = self.image_store.read(cx);
                    s.loaded.then(|| s.items.len().to_string())
                }
                Page::Volumes => {
                    let s = self.volume_store.read(cx);
                    s.loaded.then(|| s.items.len().to_string())
                }
                Page::Networks => {
                    let s = self.network_store.read(cx);
                    s.loaded.then(|| s.items.len().to_string())
                }
                Page::Ports => {
                    let store = self.store.read(cx);
                    let n = crate::endpoints_view::count(store);
                    (store.loaded && n > 0).then(|| n.to_string())
                }
                // 파일 전송: 진행 중인 전송 수.
                Page::Transfers => {
                    let n = crate::transfers::running_count(cx);
                    (n > 0).then(|| n.to_string())
                }
                // 활동: 마지막으로 본 뒤 생긴 문제 수(보고 있는 동안은 세지 않는다).
                Page::Activity => {
                    let n = self.store.read(cx).unseen_problems();
                    (n > 0 && self.page != Page::Activity).then(|| n.to_string())
                }
                Page::Usage | Page::System => None,
            }
        };
        let nav_item = |page: Page| {
            let current = page == self.page;
            let fg = if current {
                theme.sidebar_accent_foreground
            } else {
                theme.sidebar_foreground
            };
            let count = count(page, cx);
            // 활동의 수는 개수가 아니라 못 본 문제라서 눈에 띄는 알약으로 그린다.
            let alert = page == Page::Activity;
            let name = page.label();
            let label: SharedString = match (&count, alert) {
                (Some(n), true) => {
                    wslc_core::tr!("{name}, 못 본 문제 {n}개", "{name}, {n} unseen problems").into()
                }
                _ => name.into(),
            };
            let badge = count.map(|n| {
                if alert {
                    div()
                        .px_1p5()
                        .rounded_full()
                        .bg(theme.danger)
                        .text_color(theme.danger_foreground)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(n)
                } else {
                    div()
                        .font_family(style::mono_font())
                        .text_xs()
                        .text_color(if current { fg } else { theme.muted_foreground })
                        .child(n)
                }
            });
            Button::new(page.nav_id())
                .ghost()
                .w_full()
                .accessibility_label(label)
                .when(current, |b| {
                    b.bg(theme.sidebar_accent)
                        .text_color(fg)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .child(
                            div()
                                .w(px(3.))
                                .h_4()
                                .flex_shrink_0()
                                .rounded_full()
                                .when(current, |d| d.bg(theme.primary)),
                        )
                        .child(style::icon(page.icon()).size_4().text_color(fg))
                        .child(div().flex_1().truncate().child(page.label()))
                        .children(badge),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.show(page, window, cx)))
        };
        let groups: [(&str, &[Page]); 3] = [
            (
                tr("리소스", "Resources"),
                &[
                    Page::Containers,
                    Page::Images,
                    Page::Volumes,
                    Page::Networks,
                ],
            ),
            (
                tr("모니터링", "Monitoring"),
                &[Page::Ports, Page::Activity, Page::Transfers],
            ),
            (tr("시스템", "System"), &[Page::Usage, Page::System]),
        ];
        let nav_groups: Vec<_> = groups
            .into_iter()
            .enumerate()
            .map(|(ix, (heading, pages))| {
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .when(ix > 0, |d| d.pt_2())
                    .child(
                        div()
                            .px_2()
                            .pb_0p5()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.muted_foreground.opacity(0.8))
                            .child(heading),
                    )
                    .children(pages.iter().copied().map(&nav_item))
            })
            .collect();
        let nav = div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .p_2()
            .border_r_1()
            .border_color(theme.sidebar_border)
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            // 앱 이름과 로고는 창 제목 표시줄과 작업 표시줄에 있다. 사이드바는 바로 메뉴로 시작한다.
            .pt_3()
            .children(nav_groups)
            // 맨 아래: 테마 단추(설정 → 일반의 것과 같은 메뉴).
            .child(div().flex_1())
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .child(crate::theme_menu::button(
                        crate::theme_menu::SIDEBAR_THEME_ID,
                        true,
                        cx,
                    )),
            );

        let content: AnyElement = match self.page {
            Page::Containers => self.containers.clone().into_any_element(),
            Page::Images => self.images.clone().into_any_element(),
            Page::Volumes => self.volumes.clone().into_any_element(),
            Page::Networks => self.networks.clone().into_any_element(),
            Page::Ports => self.ports.clone().into_any_element(),
            Page::Activity => self.activity.clone().into_any_element(),
            Page::Transfers => self.transfers.clone().into_any_element(),
            Page::Usage => self.usage.clone().into_any_element(),
            Page::System => self.system.clone().into_any_element(),
        };

        div()
            .id("workspace")
            .test_support()
            .track_focus(&self.focus)
            // F1: 지금 화면의 도움말.
            .on_action(cx.listener(|this, _: &crate::help::OpenHelp, _, cx| {
                crate::help::open(crate::help::Topic::for_page(this.page), cx)
            }))
            .flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(nav)
            .child(div().flex().flex_1().min_w_0().h_full().child(content))
    }
}

/// 사이드바에 보이는 저장소의 수: (읽음, 실행 중, 전체, 포트, 못 본 문제).
fn sidebar_counts(store: &Store) -> (bool, usize, usize, usize, usize) {
    (
        store.loaded,
        store.containers.iter().filter(|c| c.is_running()).count(),
        store.containers.len(),
        crate::endpoints_view::count(store),
        store.unseen_problems(),
    )
}

/// 트레이에 보일 컨테이너 수.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContainerSummary {
    pub running: usize,
    pub total: usize,
    /// 상태 검사가 비정상인 실행 중 컨테이너.
    pub unhealthy: usize,
}
