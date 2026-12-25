//! 활동 화면: 컨테이너 시작·끝남(종료 코드)·비정상 전환, 이미지 받기·지우기 등을 최근 것부터 보인다.
//!
//! 기록은 [`Store`]가 실시간 이벤트에서 모으고 파일에 남긴다(최근 500개). 실시간 연결이 끊겼거나
//! 앱이 꺼져 있던 사이는 빠졌을 수 있다는 줄이 들어간다. 줄은 보이는 것만 그린다.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    input::{Input, InputEvent, InputState},
    menu::{ContextMenuExt as _, PopupMenuItem},
    ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::activity::{Activity, ActivityKind, Category};
use wslc_core::i18n::tr;
use wslc_core::tr;

use crate::store::{Live, Store};
use crate::style;
use crate::ui::{self, Confirm};

pub const ACTIVITY_LIST_ID: &str = "activity-list";
pub const ACTIVITY_EMPTY_ID: &str = "activity-empty";
pub const ACTIVITY_SEARCH_ID: &str = "activity-search";
pub const ACTIVITY_CLEAR_ID: &str = "activity-clear";
pub const ACTIVITY_OFFLINE_ID: &str = "activity-offline";

/// 화면의 거르개.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Containers,
    Images,
    Storage,
    Problems,
}

impl Filter {
    pub const ALL: [Filter; 5] = [
        Filter::All,
        Filter::Containers,
        Filter::Images,
        Filter::Storage,
        Filter::Problems,
    ];

    fn label(self) -> &'static str {
        match self {
            Filter::All => tr("모두", "All"),
            Filter::Containers => tr("컨테이너", "Containers"),
            Filter::Images => tr("이미지", "Images"),
            Filter::Storage => tr("볼륨·네트워크", "Volumes and networks"),
            Filter::Problems => tr("문제", "Problems"),
        }
    }

    fn matches(self, a: &Activity) -> bool {
        match self {
            Filter::All => true,
            Filter::Containers => a.kind.category() == Category::Container,
            Filter::Images => a.kind.category() == Category::Image,
            Filter::Storage => a.kind.category() == Category::Storage,
            Filter::Problems => a.is_problem() || a.kind == ActivityKind::Gap,
        }
    }
}

pub fn activity_filter_id(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "activity-filter-all",
        Filter::Containers => "activity-filter-containers",
        Filter::Images => "activity-filter-images",
        Filter::Storage => "activity-filter-storage",
        Filter::Problems => "activity-filter-problems",
    }
}

/// 기록 한 줄의 문구. 문제는 색만이 아니라 말로도 알린다("오류 코드").
pub fn describe(a: &Activity) -> String {
    // Docker 엔진의 것은 배포판을 붙인다(`web · Ubuntu-24.04`).
    let s = &crate::engines::titled(&a.subject);
    let text = match a.kind {
        ActivityKind::Created => tr!("{s} 만듦", "Created {s}"),
        ActivityKind::Started => tr!("{s} 시작", "Started {s}"),
        ActivityKind::Exited if a.stopped => tr!("{s} 멈춤", "Stopped {s}"),
        ActivityKind::Exited => match a.code {
            Some(0) => tr!("{s} 끝남(코드 0)", "{s} exited (code 0)"),
            Some(code @ (137 | 143)) => tr!(
                "{s} 강제로 끝남(코드 {code}, 메모리 부족이거나 밖에서 멈춤)",
                "{s} was killed (code {code}, out of memory or stopped from outside)"
            ),
            Some(code) if a.is_problem() => {
                tr!(
                    "{s} 끝남(오류 코드 {code})",
                    "{s} exited with an error (code {code})"
                )
            }
            Some(code) => tr!("{s} 끝남(코드 {code})", "{s} exited (code {code})"),
            None => tr!("{s} 끝남", "{s} exited"),
        },
        ActivityKind::Removed => tr!("{s} 지움", "Removed {s}"),
        ActivityKind::Renamed => tr!("{} → {s} 이름 바꿈", "Renamed {} to {s}", a.old_name),
        ActivityKind::Unhealthy => tr!("{s} 상태 검사 비정상", "{s} became unhealthy"),
        ActivityKind::Healthy => tr!("{s} 상태 검사 정상", "{s} became healthy"),
        ActivityKind::OutOfMemory => tr!("{s} 메모리 부족", "{s} ran out of memory"),
        ActivityKind::ImagePulled => tr!("이미지 {s} 받음", "Pulled image {s}"),
        ActivityKind::ImageRemoved => tr!("이미지 {s} 지움", "Removed image {s}"),
        ActivityKind::ImageTagged => tr!("이미지 {s} 태그 붙임", "Tagged image {s}"),
        ActivityKind::ImageUntagged => tr!("이미지 {s} 태그 뗌", "Untagged image {s}"),
        ActivityKind::ImageLoaded => tr!("이미지 {s} 불러옴", "Loaded image {s}"),
        ActivityKind::VolumeCreated => tr!("볼륨 {s} 만듦", "Created volume {s}"),
        ActivityKind::VolumeRemoved => tr!("볼륨 {s} 지움", "Removed volume {s}"),
        ActivityKind::NetworkCreated => tr!("네트워크 {s} 만듦", "Created network {s}"),
        ActivityKind::NetworkRemoved => tr!("네트워크 {s} 지움", "Removed network {s}"),
        ActivityKind::Gap => {
            let since = a
                .since
                .map(|t| wslc_core::files::local_date_time(t).1[..5].to_string())
                .unwrap_or_default();
            let until = wslc_core::files::local_date_time(a.time).1[..5].to_string();
            tr!(
                "{since}–{until} 기록 없음 (실시간 연결이 끊겼거나 앱이 꺼져 있었습니다)",
                "No events recorded {since}–{until} (connection lost or app closed)"
            )
        }
        ActivityKind::Other => tr!("{s}: 알 수 없는 활동", "{s}: unknown activity"),
    };
    if a.count > 1 && a.kind != ActivityKind::Gap {
        format!("{text} ×{}", a.count)
    } else {
        text
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Normal,
    Problem,
    Gap,
    Good,
}

/// 활동 줄의 "컨테이너 열기". 작업 공간이 컨테이너 화면으로 가서 상세를 연다.
pub struct OpenContainer(pub String);
impl EventEmitter<OpenContainer> for ActivityView {}

/// 줄의 id. 순번이 아니라 기록으로 정해서, 새 기록이 위에 붙어도 열린 메뉴가 다른 줄로 옮겨
/// 가지 않는다(같은 시각·종류·이름은 한 줄로 합쳐지므로 겹치지 않는다).
/// 기록 하나의 줄 열쇠.
pub fn row_key(a: &Activity) -> String {
    format!("{}-{:?}-{}", a.time, a.kind, a.subject)
}

pub fn activity_row_id(key: &str) -> ElementId {
    SharedString::from(format!("activity-row-{key}")).into()
}

/// 그리기 위해 미리 만든 줄.
#[derive(Clone)]
struct Row {
    /// [`activity_row_id`]에 쓰는 값.
    key: SharedString,
    /// 이름(복사·컨테이너 열기에 쓴다).
    subject: SharedString,
    container: bool,
    when: SharedString,
    text: SharedString,
    image: SharedString,
    icon: IconName,
    tone: Tone,
}

fn make_row(a: &Activity, today: &str) -> Row {
    let (date, time, _) = wslc_core::files::local_date_time(a.time);
    // 오늘 것은 시각만, 지난 것은 월-일도.
    let when = if date == today {
        time
    } else {
        format!("{} {time}", &date[5..])
    };
    let (icon, tone) = match a.kind {
        ActivityKind::Gap => (IconName::Unplug, Tone::Gap),
        _ if a.is_problem() => (IconName::CircleAlert, Tone::Problem),
        ActivityKind::Healthy => (IconName::CircleCheck, Tone::Good),
        _ => match a.kind.category() {
            Category::Container => (IconName::Container, Tone::Normal),
            Category::Image => (IconName::Layers, Tone::Normal),
            Category::Storage => (IconName::HardDrive, Tone::Normal),
            Category::Other => (IconName::Info, Tone::Normal),
        },
    };
    Row {
        key: row_key(a).into(),
        subject: a.subject.clone().into(),
        container: a.kind.category() == Category::Container && !a.subject.is_empty(),
        when: when.into(),
        text: describe(a).into(),
        image: crate::engines::name(&a.image).to_string().into(),
        icon,
        tone,
    }
}

pub struct ActivityView {
    store: Entity<Store>,
    pub(crate) filter: Filter,
    search: Entity<InputState>,
    /// (기록 번호, 거르개, 찾는 말)이 같으면 다시 만들지 않는다.
    rows: Vec<Row>,
    rows_key: Option<(u64, Filter, String)>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl ActivityView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "이름·이미지·내용으로 찾기",
                "Search by name, image, text",
            ))
        });
        // 기록이나 연결 상태가 바뀔 때만 다시 그린다(목록은 자원 사용량으로도 자주 알린다).
        let mut seen = {
            let s = store.read(cx);
            (s.activity_version, s.live)
        };
        let subscriptions = vec![
            cx.observe(&store, move |_, store, cx| {
                let s = store.read(cx);
                let now = (s.activity_version, s.live);
                if now != seen {
                    seen = now;
                    cx.notify();
                }
            }),
            cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        Self {
            store,
            filter: Filter::All,
            search,
            rows: Vec::new(),
            rows_key: None,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        cx.notify();
    }

    /// 지금 거르개에 맞는 기록(최근 것부터).
    pub fn visible(&self, cx: &App) -> Vec<Activity> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        self.store
            .read(cx)
            .activity
            .iter()
            .rev()
            .filter(|a| self.filter.matches(a))
            .filter(|a| {
                query.is_empty()
                    || a.subject.to_lowercase().contains(&query)
                    || a.image.to_lowercase().contains(&query)
                    || describe(a).to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    /// 줄을 필요할 때만 다시 만든다.
    fn refresh_rows(&mut self, cx: &App) {
        let key = (
            self.store.read(cx).activity_version,
            self.filter,
            self.search.read(cx).value().to_string(),
        );
        if self.rows_key.as_ref() == Some(&key) {
            return;
        }
        let today = wslc_core::files::local_date_time(now_secs()).0;
        self.rows = self
            .visible(cx)
            .iter()
            .map(|a| make_row(a, &today))
            .collect();
        self.rows_key = Some(key);
    }

    fn render_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let view = cx.entity().downgrade();
        range
            .filter_map(|ix| self.rows.get(ix).cloned())
            .map(|row| {
                // 복사는 보이는 이름으로, 열기는 엔진이 붙은 원래 이름으로 찾는다.
                let (copy_name, open_name, view) = (
                    SharedString::from(crate::engines::name(&row.subject).to_string()),
                    row.subject.clone(),
                    view.clone(),
                );
                let (has_name, container) = (!row.subject.is_empty(), row.container);
                let color = match row.tone {
                    Tone::Normal => muted,
                    Tone::Problem => theme.danger,
                    Tone::Gap => theme.warning,
                    Tone::Good => theme.success,
                };
                div()
                    .id(activity_row_id(&row.key))
                    .test_support()
                    .h(px(36.))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .child(
                        div()
                            .w(px(104.))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(muted)
                            .child(row.when),
                    )
                    .child(style::icon(row.icon).size_4().text_color(color))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(matches!(row.tone, Tone::Problem | Tone::Gap), |d| {
                                d.text_color(color)
                            })
                            .child(row.text),
                    )
                    // 이미지는 줄 글 바로 뒤에 둔다. 오른쪽 끝에 두면 넓은 창에서 글과 1,000px 넘게
                    // 떨어져 어느 줄의 것인지 눈으로 따라가기 어렵다.
                    .children((!row.image.is_empty()).then(|| {
                        // D2Coding은 같은 크기에서 작아 보여서 줄 글과 같은 크기로 쓴다.
                        style::mono(row.image)
                            .flex_shrink_0()
                            .max_w(px(260.))
                            .px_1p5()
                            .rounded(px(4.))
                            .bg(theme.muted.opacity(0.6))
                            .text_xs()
                            .text_color(muted)
                    }))
                    .child(div().flex_1())
                    // 오른쪽 클릭: 이름 복사, 컨테이너 열기.
                    .context_menu(move |menu, _, _| {
                        let (copy_name, open_name, view) =
                            (copy_name.clone(), open_name.clone(), view.clone());
                        let menu = if has_name {
                            menu.item(
                                PopupMenuItem::new(tr("이름 복사", "Copy name"))
                                    .icon(style::icon(IconName::Copy))
                                    .on_click(move |_, window, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_name.to_string(),
                                        ));
                                        crate::ui::notify_success(
                                            window,
                                            cx,
                                            wslc_core::tr!(
                                                "{copy_name} 이름을 복사했습니다",
                                                "Copied the name {copy_name}"
                                            ),
                                        );
                                    }),
                            )
                        } else {
                            menu
                        };
                        if container {
                            menu.item(
                                PopupMenuItem::new(tr("컨테이너 열기", "Open container"))
                                    .icon(style::icon(IconName::Container))
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |_, cx| {
                                            cx.emit(OpenContainer(open_name.to_string()))
                                        })
                                        .ok();
                                    }),
                            )
                        } else {
                            menu
                        }
                    })
                    .into_any_element()
            })
            .collect()
    }

    fn confirm_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("활동 기록 지우기", "Clear activity"),
                tr(
                    "지금까지의 활동 기록을 모두 지웁니다. 컨테이너와 이미지에는 아무 일도 하지 않습니다.",
                    "Clears the whole activity history. Containers and images are not touched.",
                ),
                tr("지우기", "Clear"),
            ),
            move |_, _, cx| store.update(cx, |s, cx| s.clear_activity(cx)),
        );
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

impl Render for ActivityView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_rows(cx);
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let (total, live) = {
            let s = self.store.read(cx);
            (s.activity.len(), s.live)
        };
        let meta = (total > 0).then(|| {
            div()
                .text_sm()
                .text_color(muted)
                .child(tr!(
                    "{total}개 · 최근 {}개까지 보관",
                    "{total} entries · keeps the latest {}",
                    wslc_core::activity::MAX_ENTRIES
                ))
                .into_any_element()
        });
        let header = style::page_header(
            crate::workspace::Page::Activity,
            tr("활동", "Activity"),
            meta,
            [style::tool_button(
                ACTIVITY_CLEAR_ID,
                IconName::Trash,
                tr("기록 지우기", "Clear activity"),
            )
            .disabled(total == 0)
            .on_click(cx.listener(|this, _, window, cx| this.confirm_clear(window, cx)))
            .into_any_element()],
        );
        let filters = style::segmented(
            Filter::ALL.map(|f| {
                style::segment(activity_filter_id(f), f.label(), f == self.filter, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_filter(f, cx)))
            }),
            cx,
        );
        let toolbar = style::list_toolbar(
            filters,
            // 컨테이너 화면의 찾기 칸처럼 돋보기와 지우기 단추를 둔다.
            Input::new(&self.search)
                .id(ACTIVITY_SEARCH_ID)
                .small()
                .prefix(style::icon(IconName::Search).text_color(cx.theme().muted_foreground))
                .cleanable(true),
        );
        // 실시간 연결이 없으면 지금은 기록되지 않는다고 알린다.
        let offline = (live != Live::Connected).then(|| {
            div()
                .id(ACTIVITY_OFFLINE_ID)
                .text_sm()
                .text_color(theme.warning)
                .child(tr(
                    "실시간 연결이 없어 지금은 기록하지 않습니다. 다시 연결되면 이어서 기록합니다.",
                    "There's no live connection, so nothing is recorded right now. Recording resumes when it reconnects.",
                ))
                .test_support()
        });

        let body = if self.rows.is_empty() {
            let (title, detail) = if total == 0 {
                (
                    tr("아직 활동이 없습니다", "No activity yet"),
                    tr(
                        "앱이 켜져 있는 동안 컨테이너를 시작·멈추거나 이미지를 받으면 여기에 남습니다.",
                        "Starting or stopping containers and pulling images while the app runs shows up here.",
                    ),
                )
            } else {
                (
                    tr("맞는 활동이 없습니다", "No matching activity"),
                    tr(
                        "거르개나 찾는 말을 바꿔 보세요.",
                        "Try another filter or search.",
                    ),
                )
            };
            style::empty_state(
                ACTIVITY_EMPTY_ID,
                IconName::Activity,
                title,
                Some(detail.into()),
                cx,
            )
            .flex_1()
            .test_support()
            .into_any_element()
        } else {
            div()
                .id(ACTIVITY_LIST_ID)
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .child(
                    uniform_list(
                        "activity-rows",
                        self.rows.len(),
                        cx.processor(Self::render_rows),
                    )
                    .track_scroll(&self.scroll)
                    .flex_1(),
                )
                .test_support()
                .into_any_element()
        };

        div()
            .id("activity-page")
            .flex()
            .flex_col()
            .size_full()
            .p_4()
            .gap_3()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(header)
            .child(toolbar)
            .children(offline)
            .child(body)
    }
}
