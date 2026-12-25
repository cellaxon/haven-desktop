//! 도움말: 화면마다 `?` 단추가 도움말 창의 해당 주제를 연다. 창은 하나만 쓴다.

use gpui_kit::{test::TestWindowExt as _, AnyWindowHandle, AppContext as _, TestAppContext};

use super::fake::*;
use crate::help::{HelpView, Topic};
use crate::settings::AppSettings;
use crate::shell::{AppConfig, Shell};
use crate::workspace::Page;

fn open_app(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(None, cx);
    });
    let backend = FakeBackend::with_samples();
    let (window, _) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    window
}

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx)
    })
    .unwrap();
    cx.run_until_parked();
}

/// 열린 도움말 창과 그 주제.
fn help(cx: &mut TestAppContext) -> Option<(AnyWindowHandle, Topic)> {
    let windows = cx.windows();
    windows.into_iter().find_map(|handle| {
        cx.update_window(handle, |root, _, cx| {
            root.downcast::<gpui_kit::component::Root>()
                .ok()
                .and_then(|root| {
                    root.read(cx)
                        .view()
                        .clone()
                        .downcast::<crate::window_frame::Framed<HelpView>>()
                        .ok()
                })
                .map(|framed| framed.read(cx).view().read(cx).topic)
        })
        .ok()
        .flatten()
        .map(|topic| (handle, topic))
    })
}

#[gpui_kit::test]
fn each_page_opens_its_topic_in_one_help_window(cx: &mut TestAppContext) {
    let window = open_app(cx);
    assert!(help(cx).is_none());

    click(window, Page::Images.nav_id(), cx);
    click(window, Topic::button_id(Page::Images), cx);
    let (first, topic) = help(cx).expect("도움말 창이 열린다");
    assert_eq!(topic, Topic::Images);

    // 다른 화면의 ? 는 같은 창에서 주제만 바꾼다.
    click(window, Page::System.nav_id(), cx);
    click(window, Topic::button_id(Page::System), cx);
    let (again, topic) = help(cx).unwrap();
    assert_eq!(again, first);
    assert_eq!(topic, Topic::Settings);
    assert_eq!(cx.windows().len(), 2, "창은 하나만 더 생긴다");

    // 왼쪽 목록에서 고르기.
    click(first, Topic::Automation.nav_id(), cx);
    assert_eq!(help(cx).unwrap().1, Topic::Automation);

    // 본문의 `help:` 링크는 같은 창에서 옮겨 간다. 모르는 주제나 다른 주소는 무시한다.
    cx.update(|cx| crate::help::follow_link(&"help:usage".into(), cx));
    cx.run_until_parked();
    assert_eq!(help(cx).unwrap().1, Topic::Usage);
    cx.update(|cx| crate::help::follow_link(&"help:nope".into(), cx));
    cx.run_until_parked();
    assert_eq!(help(cx).unwrap().1, Topic::Usage);
    assert_eq!(cx.windows().len(), 2);
}

#[gpui_kit::test]
fn every_page_header_has_a_help_button(cx: &mut TestAppContext) {
    let window = open_app(cx);
    for page in [
        Page::Containers,
        Page::Images,
        Page::Volumes,
        Page::Networks,
        Page::Ports,
        Page::Activity,
        Page::Transfers,
        Page::Usage,
        Page::System,
    ] {
        click(window, page.nav_id(), cx);
        let found = cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(Topic::button_id(page)).is_some()
            })
            .unwrap();
        assert!(found, "{page:?} 화면에 ? 단추가 없다");
    }
}

#[gpui_kit::test]
fn f1_opens_the_current_page_topic(cx: &mut TestAppContext) {
    let window = open_app(cx);
    click(window, Page::Volumes.nav_id(), cx);
    cx.simulate_keystrokes(window, "f1");
    cx.run_until_parked();
    assert_eq!(help(cx).map(|h| h.1), Some(Topic::Volumes));

    // 다른 화면에서 다시 누르면 같은 창에서 그 화면의 주제로.
    click(window, Page::Usage.nav_id(), cx);
    cx.simulate_keystrokes(window, "f1");
    cx.run_until_parked();
    assert_eq!(help(cx).map(|h| h.1), Some(Topic::Usage));
    assert_eq!(cx.windows().len(), 2);
}

#[gpui_kit::test]
fn the_setup_guide_offers_help_and_f1_opens_getting_started(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(None, cx);
    });
    let backend = FakeBackend::with_samples();
    *backend.version.lock().unwrap() = VersionReply::NotInstalled;
    let (window, _) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(window, "f1");
    cx.run_until_parked();
    assert_eq!(help(cx).map(|h| h.1), Some(Topic::Start));

    // 설치 안내의 도움말 단추도 '시작하기'를 연다(열린 창이면 그 창에서).
    let (help_window, _) = help(cx).unwrap();
    click(help_window, Topic::Settings.nav_id(), cx);
    click(window, crate::help::SETUP_HELP_ID, cx);
    assert_eq!(help(cx).map(|h| h.1), Some(Topic::Start));
}

/// 창은 조금 뒤에 열린다. 열리기 전에 또 열어도 창은 하나이고, 마지막에 고른 주제를 보인다.
#[gpui_kit::test]
fn opening_help_twice_at_once_shows_one_window(cx: &mut TestAppContext) {
    open_app(cx);
    let before = cx.update(|cx| cx.windows().len());
    cx.update(|cx| {
        crate::help::open(Topic::Start, cx);
        crate::help::open(Topic::Settings, cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows().len()), before + 1);
    assert_eq!(help(cx).map(|h| h.1), Some(Topic::Settings));
}
