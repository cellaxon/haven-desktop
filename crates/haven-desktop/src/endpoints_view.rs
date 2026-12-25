//! 포트 화면: 실행 중인 컨테이너가 Windows에 게시한 포트를 한곳에 모아 보인다.
//!
//! TCP는 "열기"로 브라우저에서 `http://localhost:포트`를 연다(443·8443은 https). 포트가 웹 서버인지는
//! 알 수 없으므로 "주소 복사"를 함께 둔다. UDP는 복사만 한다. 목록은 컨테이너 목록을 따르므로 따로
//! 읽지 않는다.

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::*;
use wslc_core::endpoints::Endpoint;
use wslc_core::i18n::tr;
use wslc_core::tr;

use crate::store::Store;
use crate::style;

pub const ENDPOINTS_ID: &str = "endpoints";
pub const ENDPOINTS_EMPTY_ID: &str = "endpoints-empty";

/// 포트 카드 머리글에서 컨테이너를 누르면 컨테이너 화면의 상세 패널로 이동한다.
pub struct OpenPortContainer {
    pub id: String,
    pub name: String,
}

pub fn container_link_id(container: &str) -> ElementId {
    SharedString::from(format!("endpoint-container-{container}")).into()
}

/// 줄을 가리는 열쇠: 주소·포트·프로토콜·컨테이너 쪽까지(같은 포트를 다른 주소에 묶을 수 있다).
fn endpoint_key(endpoint: &Endpoint) -> String {
    format!(
        "{}-{}-{}",
        endpoint.address(),
        endpoint.target(),
        endpoint.protocol
    )
}

pub fn endpoint_open_id(container: &str, endpoint: &Endpoint) -> ElementId {
    SharedString::from(format!(
        "endpoint-open-{container}-{}",
        endpoint_key(endpoint)
    ))
    .into()
}

pub fn endpoint_copy_id(container: &str, endpoint: &Endpoint) -> ElementId {
    SharedString::from(format!(
        "endpoint-copy-{container}-{}",
        endpoint_key(endpoint)
    ))
    .into()
}

/// 컨테이너 하나와 그 엔드포인트들.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerEndpoints {
    pub id: String,
    pub name: String,
    pub image: String,
    pub endpoints: Vec<Endpoint>,
}

/// 실행 중이고 게시한 포트가 있는 컨테이너들(이름 순).
pub fn collect(store: &Store) -> Vec<ContainerEndpoints> {
    let mut out: Vec<ContainerEndpoints> = store
        .containers
        .iter()
        .filter(|c| c.is_running())
        .filter_map(|c| {
            let endpoints = c.endpoints();
            (!endpoints.is_empty()).then(|| ContainerEndpoints {
                id: c.id.clone(),
                // 이름 옆에 엔진 표시를 따로 붙이므로 이름만.
                name: crate::engines::name(&c.names).to_string(),
                // 이름 없는 이미지는 `sha256:…`로 온다. 목록처럼 ID 앞 12자만.
                image: {
                    let image = crate::engines::name(&c.image);
                    match image.strip_prefix("sha256:") {
                        Some(id) => id.chars().take(12).collect(),
                        None => image.to_string(),
                    }
                },
                endpoints,
            })
        })
        .collect();
    out.sort_by_key(|c| c.name.to_lowercase());
    out
}

/// 사이드바에 보일 개수(엔드포인트 수). 그릴 때마다 부르므로 이름 찾기·정렬 없이 센다.
pub fn count(store: &Store) -> usize {
    store
        .containers
        .iter()
        .filter(|c| c.is_running())
        .map(|c| c.endpoints().len())
        .sum()
}

/// 열기·복사 버튼 한 쌍. 컨테이너 상세의 포트에서도 쓴다.
pub fn endpoint_actions(container: &str, endpoint: &Endpoint) -> Div {
    let url = endpoint.url();
    let address = endpoint.address();
    div()
        .flex()
        .items_center()
        .gap_1()
        .flex_shrink_0()
        .children(url.map(|url| {
            style::row_button(
                endpoint_open_id(container, endpoint),
                IconName::ExternalLink,
                tr("브라우저에서 열기", "Open in browser"),
            )
            .on_click(move |_, _, cx| cx.open_url(&url))
        }))
        .child(
            style::row_button(
                endpoint_copy_id(container, endpoint),
                IconName::Copy,
                tr("주소 복사", "Copy address"),
            )
            .on_click(move |_, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
                crate::ui::notify_success(
                    window,
                    cx,
                    tr!("{address} 주소를 복사했습니다.", "Copied {address}."),
                );
            }),
        )
}

pub struct EndpointsView {
    store: Entity<Store>,
    _subscription: Subscription,
}

impl EventEmitter<OpenPortContainer> for EndpointsView {}

impl EndpointsView {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            _subscription: subscription,
        }
    }
}

impl Render for EndpointsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let groups = collect(self.store.read(cx));
        let total: usize = groups.iter().map(|g| g.endpoints.len()).sum();
        let meta = (total > 0).then(|| {
            div()
                .text_sm()
                .text_color(muted)
                .child(tr!(
                    "컨테이너 {}개 · 포트 {total}개",
                    "{} containers · {total} ports",
                    groups.len()
                ))
                .into_any_element()
        });
        let header =
            style::page_header(crate::workspace::Page::Ports, tr("포트", "Ports"), meta, []);

        let body = if groups.is_empty() {
            style::empty_state(
                ENDPOINTS_EMPTY_ID,
                IconName::Globe,
                tr(
                    "게시한 포트가 있는 실행 중 컨테이너가 없습니다",
                    "No running container publishes a port",
                ),
                Some(
                    tr(
                        "컨테이너를 실행할 때 포트를 게시하면(예: -p 8080:80) 여기에서 바로 열 수 있습니다.",
                        "Publish a port when you run a container (for example -p 8080:80) to open it from here.",
                    )
                    .into(),
                ),
                cx,
            )
            .test_support()
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .children(groups.into_iter().map(|g| {
                    let rows = g.endpoints.iter().map(|e| {
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .h(px(32.))
                            .px_3()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .w(px(220.))
                                    .flex_shrink_0()
                                    .child(style::mono(e.address())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(muted)
                                    .truncate()
                                    .child(tr!("→ 컨테이너 {}", "→ container {}", e.target())),
                            )
                            .child(endpoint_actions(&g.id, e))
                    });
                    let open_id = g.id.clone();
                    let open_name = g.name.clone();
                    style::card(cx)
                        .overflow_hidden()
                        .child(
                            div()
                                .id(container_link_id(&g.id))
                                .flex()
                                .items_center()
                                .gap_2()
                                .h(px(38.))
                                .px_3()
                                .bg(theme.table_head)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.list_hover))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(OpenPortContainer {
                                        id: open_id.clone(),
                                        name: open_name.clone(),
                                    });
                                }))
                                .child(style::icon(IconName::Container).small().text_color(muted))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(g.name.clone()),
                                )
                                .children(crate::engines::badge(&g.id, cx))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .text_color(muted)
                                        .truncate()
                                        .child(g.image.clone()),
                                )
                                .child(
                                    style::icon(IconName::ChevronRight)
                                        .small()
                                        .text_color(muted),
                                )
                                .test_support(),
                        )
                        .children(rows)
                }))
                .into_any_element()
        };

        div()
            .id(ENDPOINTS_ID)
            .flex()
            .flex_col()
            .gap_4()
            .size_full()
            .p_4()
            .overflow_y_scroll()
            .child(header)
            .child(body)
            .test_support()
    }
}
