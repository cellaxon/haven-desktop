//! 앱에 넣은 도움말. 화면마다 머리글의 `?` 단추가 이 창의 해당 주제를 연다.
//!
//! 본문은 `assets/help/<언어>/<주제>.md`(마크다운), 그림은 `assets/help/shots/<언어>-<이름>.png`
//! (본보기 자료로 찍은 화면, `scripts/help-screenshots.ps1`로 다시 만든다). 둘 다 실행 파일에
//! 넣는다. 본문 안의 `help:<주제>` 링크는 이 창에서 그 주제로 옮겨 가고, `https://` 링크는
//! 브라우저로 연다.

use std::borrow::Cow;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    text::TextView,
    ActiveTheme as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::i18n::{current, tr, Lang};

use crate::workspace::Page;

pub const HELP_VIEW_ID: &str = "help";
pub const SETUP_HELP_ID: &str = "setup-help";

actions!(help, [OpenHelp]);

struct KeysBound;
impl Global for KeysBound {}

/// F1로 도움말을 연다. 작업 공간은 지금 화면의 주제를 열고([`OpenHelp`]를 직접 받는다), 그 밖
/// (설치 안내 화면, 터미널·파일 창)에서는 여기 둔 앱 전역 처리가 받아 '시작하기'를 연다. 도움말
/// 창이 이미 열려 있으면 주제는 그대로 두고 앞으로만 가져온다.
pub fn init(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    cx.bind_keys([KeyBinding::new("f1", OpenHelp, None)]);
    cx.on_action(|_: &OpenHelp, cx| {
        let open_window = cx
            .try_global::<HelpWindow>()
            .and_then(|w| w.open.as_ref().map(|(h, _)| *h));
        match open_window {
            Some(handle) if handle.update(cx, |_, w, _| w.activate_window()).is_ok() => {}
            _ => open(Topic::Start, cx),
        }
    });
}
pub const HELP_BODY_ID: &str = "help-body";

/// 도움말 주제. 순서가 왼쪽 목록의 순서다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Start,
    Concepts,
    Tutorial,
    Containers,
    Images,
    Volumes,
    Networks,
    Ports,
    Activity,
    Transfers,
    Usage,
    Settings,
    Troubleshooting,
    Automation,
}

impl Topic {
    pub const ALL: [Topic; 14] = [
        Topic::Start,
        Topic::Concepts,
        Topic::Tutorial,
        Topic::Containers,
        Topic::Images,
        Topic::Volumes,
        Topic::Networks,
        Topic::Ports,
        Topic::Activity,
        Topic::Transfers,
        Topic::Usage,
        Topic::Settings,
        Topic::Troubleshooting,
        Topic::Automation,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Topic::Start => "start",
            Topic::Concepts => "concepts",
            Topic::Tutorial => "tutorial",
            Topic::Containers => "containers",
            Topic::Images => "images",
            Topic::Volumes => "volumes",
            Topic::Networks => "networks",
            Topic::Ports => "ports",
            Topic::Activity => "activity",
            Topic::Transfers => "transfers",
            Topic::Usage => "usage",
            Topic::Settings => "settings",
            Topic::Troubleshooting => "troubleshooting",
            Topic::Automation => "automation",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Topic> {
        Topic::ALL.into_iter().find(|t| t.slug() == slug)
    }

    pub fn title(self) -> &'static str {
        match self {
            Topic::Start => tr("시작하기", "Getting started"),
            Topic::Concepts => tr("개념 이해하기", "Key ideas"),
            Topic::Tutorial => tr("따라 하기", "Tutorials"),
            Topic::Containers => tr("컨테이너", "Containers"),
            Topic::Images => tr("이미지와 실행", "Images and running"),
            Topic::Volumes => tr("볼륨", "Volumes"),
            Topic::Networks => tr("네트워크", "Networks"),
            Topic::Ports => tr("포트", "Ports"),
            Topic::Activity => tr("활동", "Activity"),
            Topic::Transfers => tr("파일 주고받기", "File transfers"),
            Topic::Usage => tr("사용량", "Usage"),
            Topic::Settings => tr("설정", "Settings"),
            Topic::Troubleshooting => tr("문제 해결", "Troubleshooting"),
            Topic::Automation => tr(
                "자동 점검(MCP, 개발자용)",
                "Automated checks (MCP, developers)",
            ),
        }
    }

    /// 화면의 `?` 단추가 여는 주제.
    pub fn for_page(page: Page) -> Topic {
        match page {
            Page::Containers => Topic::Containers,
            Page::Images => Topic::Images,
            Page::Volumes => Topic::Volumes,
            Page::Networks => Topic::Networks,
            Page::Ports => Topic::Ports,
            Page::Activity => Topic::Activity,
            Page::Transfers => Topic::Transfers,
            Page::Usage => Topic::Usage,
            Page::System => Topic::Settings,
        }
    }

    pub fn nav_id(self) -> SharedString {
        format!("help-topic-{}", self.slug()).into()
    }

    pub fn button_id(page: Page) -> SharedString {
        format!("help-open-{}", Topic::for_page(page).slug()).into()
    }
}

macro_rules! docs {
    ($($slug:literal),* $(,)?) => {
        /// (언어 코드, 주제, 본문)
        const DOCS: &[(&str, &str, &str)] = &[
            $(
                ("ko", $slug, include_str!(concat!("../../../assets/help/ko/", $slug, ".md"))),
                ("en", $slug, include_str!(concat!("../../../assets/help/en/", $slug, ".md"))),
            )*
        ];
    };
}

docs!(
    "start",
    "concepts",
    "tutorial",
    "containers",
    "images",
    "volumes",
    "networks",
    "ports",
    "activity",
    "transfers",
    "usage",
    "settings",
    "troubleshooting",
    "automation",
);

macro_rules! shots {
    ($($name:literal),* $(,)?) => {
        /// (자원 경로, PNG)
        const SHOTS: &[(&str, &[u8])] = &[
            $(
                (concat!("help/shots/ko-", $name, ".png"),
                    include_bytes!(concat!("../../../assets/help/shots/ko-", $name, ".png"))),
                (concat!("help/shots/en-", $name, ".png"),
                    include_bytes!(concat!("../../../assets/help/shots/en-", $name, ".png"))),
            )*
        ];
    };
}

shots!(
    "overview",
    "image-container",
    "lifecycle",
    "containers",
    "container-detail",
    "run",
    "images",
    "volumes",
    "networks",
    "ports",
    "activity",
    "files",
    "transfers",
    "usage",
    "settings",
);

fn lang_code(lang: Lang) -> &'static str {
    match lang {
        Lang::Ko => "ko",
        Lang::En => "en",
    }
}

/// 주제의 본문(지금 언어).
pub fn markdown(topic: Topic) -> &'static str {
    let lang = lang_code(current());
    DOCS.iter()
        .find(|(l, slug, _)| *l == lang && *slug == topic.slug())
        .map(|(_, _, text)| *text)
        .unwrap_or_default()
}

/// 앱 자원 공급원이 부르는 그림 읽기(`help/shots/...`).
pub fn asset(path: &str) -> Option<Cow<'static, [u8]>> {
    SHOTS
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, bytes)| Cow::Borrowed(*bytes))
}

pub fn asset_paths() -> impl Iterator<Item = &'static str> {
    SHOTS.iter().map(|(p, _)| *p)
}

/// 본문의 그림 주소(`shots/containers.png`)를 지금 언어의 넣어 둔 그림으로.
fn image_source(uri: &SharedUri) -> ImageSource {
    let name = uri.trim_start_matches("shots/");
    let path = format!("help/shots/{}-{name}", lang_code(current()));
    ImageSource::Resource(Resource::Embedded(path.into()))
}

/// 열린 도움말 창(하나만 연다).
#[derive(Default)]
struct HelpWindow {
    open: Option<(AnyWindowHandle, WeakEntity<HelpView>)>,
    /// 여는 중이면 열린 뒤 보일 주제. 그사이 다시 열면 창을 더 띄우지 않고 이것만 바꾼다.
    opening: Option<Topic>,
}
impl Global for HelpWindow {}

/// 도움말 창을 그 주제로 연다. 이미 열려 있으면 주제를 바꾸고 앞으로 가져온다.
pub fn open(topic: Topic, cx: &mut App) {
    if let Some((handle, view)) = cx.try_global::<HelpWindow>().and_then(|w| w.open.clone()) {
        if let Some(view) = view.upgrade() {
            let shown = handle.update(cx, |_, window, cx| {
                view.update(cx, |v, cx| v.show(topic, cx));
                window.activate_window();
            });
            if shown.is_ok() {
                return;
            }
        }
    }
    if cx
        .default_global::<HelpWindow>()
        .opening
        .replace(topic)
        .is_some()
    {
        return;
    }
    let bounds = Bounds::centered(None, size(px(1040.), px(760.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.), px(420.))),
        ..Default::default()
    };
    let opened = crate::window_frame::open(
        tr(
            "CELLAXON Haven Desktop 도움말",
            "CELLAXON Haven Desktop help",
        ),
        options,
        cx,
        move |_, cx| cx.new(|_| HelpView::new(topic)),
    );
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            let state = cx.default_global::<HelpWindow>();
            let latest = state.opening.take();
            match opened {
                Ok((handle, view)) => {
                    state.open = Some((handle, view.downgrade()));
                    if let Some(latest) = latest {
                        view.update(cx, |v, cx| v.show(latest, cx));
                    }
                }
                Err(err) => crate::diag::warn(&format!("도움말 창을 열지 못함: {err}")),
            }
        });
    })
    .detach();
}

/// 본문 링크를 누르면: `help:<주제>`는 이 창에서, 웹 주소는 브라우저로.
pub(crate) fn follow_link(link: &SharedString, cx: &mut App) {
    if let Some(slug) = link.strip_prefix("help:") {
        if let Some(topic) = Topic::from_slug(slug) {
            open(topic, cx);
        }
    } else if link.starts_with("https://") {
        cx.open_url(link);
    }
}

/// 화면 머리글의 `?` 단추.
pub fn button(page: Page) -> Button {
    let topic = Topic::for_page(page);
    crate::style::tool_button(
        Topic::button_id(page),
        IconName::CircleQuestionMark,
        tr("도움말", "Help"),
    )
    .on_click(move |_, _, cx| open(topic, cx))
}

pub struct HelpView {
    pub(crate) topic: Topic,
    scroll: ScrollHandle,
}

impl HelpView {
    fn new(topic: Topic) -> Self {
        Self {
            topic,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn show(&mut self, topic: Topic, cx: &mut Context<Self>) {
        if self.topic != topic {
            self.topic = topic;
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }
}

impl Render for HelpView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let nav = div()
            .flex()
            .flex_col()
            .gap_0p5()
            .w(px(220.))
            .flex_shrink_0()
            .p_3()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .px_2()
                    .pb_2()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("도움말", "Help")),
            )
            .children(Topic::ALL.map(|topic| {
                // 앱 사이드바와 같은 모양: 왼쪽 정렬, 고른 항목은 주 색을 옅게 깐 바탕.
                let current = topic == self.topic;
                let fg = if current {
                    theme.sidebar_accent_foreground
                } else {
                    theme.sidebar_foreground
                };
                Button::new(topic.nav_id())
                    .ghost()
                    .small()
                    .w_full()
                    .accessibility_label(topic.title())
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
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(fg)
                                    .child(topic.title()),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.show(topic, cx)))
            }));
        let topic = self.topic;
        let body = div()
            .id(HELP_BODY_ID)
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div().px_8().py_6().max_w(px(760.)).child(
                    TextView::markdown(
                        SharedString::from(format!(
                            "help-doc-{}-{}",
                            lang_code(current()),
                            topic.slug()
                        )),
                        markdown(topic),
                    )
                    .selectable(true)
                    .image_source(image_source)
                    .on_link_click(|link, _, _, cx| follow_link(link, cx)),
                ),
            )
            .test_support();
        div()
            .id(HELP_VIEW_ID)
            .flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(nav)
            .child(body)
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn every_topic_has_text_in_both_languages_and_links_resolve() {
        for topic in Topic::ALL {
            for lang in ["ko", "en"] {
                let (_, _, text) = DOCS
                    .iter()
                    .find(|(l, s, _)| *l == lang && *s == topic.slug())
                    .unwrap_or_else(|| panic!("{lang}/{} 없음", topic.slug()));
                assert!(text.starts_with("# "), "{lang}/{} 제목", topic.slug());
                // 본문의 help: 링크와 그림이 모두 있는지.
                for part in text.split("](").skip(1) {
                    let target = part.split(')').next().unwrap();
                    if let Some(slug) = target.strip_prefix("help:") {
                        assert!(
                            Topic::from_slug(slug).is_some(),
                            "{lang}/{}: {target}",
                            topic.slug()
                        );
                    } else if let Some(name) = target.strip_prefix("shots/") {
                        let path = format!("help/shots/{lang}-{name}");
                        assert!(
                            asset(&path).is_some(),
                            "{lang}/{}: {path} 없음",
                            topic.slug()
                        );
                    } else {
                        assert!(
                            target.starts_with("https://"),
                            "{lang}/{}: {target}",
                            topic.slug()
                        );
                    }
                }
            }
        }
    }
}
