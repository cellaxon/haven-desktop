//! 컨테이너 목록 화면: 버튼, 오류 표시, 필터.

use gpui_kit::{
    test::TestWindowExt as _, AppContext as _, ElementInputHandler, Entity, InputHandler as _,
    TestAppContext,
};

use super::fake::*;
use crate::container_list::{ContainerList, ListOptions, FILTER_ID, PLACEHOLDER_ID, REFRESH_ID};
use crate::container_table::toggle_id;
use crate::store::{Live, Store};

pub fn visible_ids(view: &Entity<ContainerList>, cx: &mut TestAppContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        view.table
            .read(cx)
            .delegate()
            .visible_items()
            .map(|c| c.id.clone())
            .collect()
    })
}

#[gpui_kit::test]
fn loads_containers_and_subscribes_to_events_on_open(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = mount_list(backend.clone(), cx);

    store.read_with(cx, |store, _| {
        assert_eq!(store.containers.len(), 3);
        assert!(!store.loading);
        assert!(store.load_error.is_none());
        assert_eq!(store.live, Live::Connected);
    });
    assert_eq!(backend.calls(), ["list"]);
    assert_eq!(backend.events_calls(), 1);

    // 행마다 시작/중지 버튼이 실제로 그려져 있다.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        for id in [APP, PG, BATCH] {
            assert!(
                window.find(toggle_id(id)).visible(),
                "{id} 버튼이 보여야 함"
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn shows_loading_then_empty_state_instead_of_a_bare_empty_table(cx: &mut TestAppContext) {
    let backend = FakeBackend::empty();
    cx.update(gpui_kit::init);
    // 첫 목록을 읽기 전 모습을 봐야 하므로, 남은 일을 돌리지 않고 바로 여는 시험용 창을 쓴다.
    let mut built = None;
    let window = cx.add_window(|window, cx| {
        let store = cx.new(|cx| Store::new(backend.clone(), POLL, cx));
        let view = cx.new(|cx| {
            ContainerList::new(
                store.clone(),
                "wslc test",
                ListOptions::default(),
                window,
                cx,
            )
        });
        built = Some(store);
        gpui_kit::base::Root::new(view, window, cx)
    });
    let window: gpui_kit::AnyWindowHandle = window.into();
    let store = built.unwrap();

    // 첫 목록을 읽기 전: "0개"가 아니라 불러오는 중이라고 보여 준다.
    store.read_with(cx, |store, _| assert!(!store.loaded));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(PLACEHOLDER_ID).visible());
    })
    .unwrap();

    // 다 읽었는데 비어 있으면 "없음" 안내가 남는다.
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        assert!(store.loaded && store.containers.is_empty())
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(PLACEHOLDER_ID).visible());
    })
    .unwrap();

    // 컨테이너가 생기면 안내가 사라진다.
    *backend.containers.lock().unwrap() = FakeBackend::with_samples()
        .containers
        .lock()
        .unwrap()
        .clone();
    store.update(cx, |store, cx| store.refresh(cx));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(PLACEHOLDER_ID).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn clicking_toggle_starts_then_stops_the_container(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = mount_list(backend.clone(), cx);

    cx.update_window(window, |_, window, cx| window.click(toggle_id(PG), cx))
        .unwrap();
    cx.run_until_parked();

    // 시작 명령 뒤에 목록을 다시 읽는다.
    assert_eq!(backend.calls(), ["list", &format!("start {PG}"), "list"]);
    assert_eq!(state_of(&store, PG, cx), "running");
    assert_eq!(state_of(&store, APP, cx), "exited");
    store.read_with(cx, |store, _| assert!(store.busy.is_empty()));

    // 실행 중인 컨테이너의 같은 버튼은 중지로 동작한다.
    cx.update_window(window, |_, window, cx| window.click(toggle_id(PG), cx))
        .unwrap();
    cx.run_until_parked();

    assert_eq!(backend.calls().last().unwrap(), "list");
    assert!(backend.calls().contains(&format!("stop {PG}")));
    assert_eq!(state_of(&store, PG, cx), "exited");
}

#[gpui_kit::test]
fn start_failure_shows_notification_and_releases_buttons(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.start_error.lock().unwrap() = Some("세션을 시작할 수 없습니다.".into());
    let (window, _view, store) = mount_list(backend.clone(), cx);

    cx.update_window(window, |_, window, cx| window.click(toggle_id(APP), cx))
        .unwrap();
    cx.run_until_parked();

    store.read_with(cx, |store, _| {
        assert!(store.busy.is_empty(), "실패 후 버튼이 다시 풀려야 함");
        // 동작 실패는 목록 오류가 아니다.
        assert!(store.load_error.is_none());
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("notification").is_some(),
            "실패 알림이 떠야 함"
        );
    })
    .unwrap();
    assert_eq!(state_of(&store, APP, cx), "exited");
    // 실패해도 실제 상태와 맞추려고 목록을 한 번 다시 읽는다. 행 버튼은 상세 패널을 열지 않는다.
    assert_eq!(backend.calls(), ["list", &format!("start {APP}"), "list"]);

    // 오류 뒤에도 다른 컨테이너를 조작할 수 있다.
    *backend.start_error.lock().unwrap() = None;
    cx.update_window(window, |_, window, cx| window.click(toggle_id(PG), cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(state_of(&store, PG, cx), "running");
}

#[gpui_kit::test]
fn list_failure_shows_banner_until_next_success(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.list_error.lock().unwrap() = Some("세션이 없습니다.".into());
    let (window, _view, store) = mount_list(backend.clone(), cx);

    store.read_with(cx, |store, _| {
        let error = store.load_error.as_ref().expect("목록 오류가 있어야 함");
        assert_eq!(error.message.as_ref(), "세션이 없습니다.");
        assert!(error.hint().is_none(), "CLI 문구는 그대로 보여 준다");
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("load-error").visible());
    })
    .unwrap();

    *backend.list_error.lock().unwrap() = None;
    cx.update_window(window, |_, window, cx| window.click(REFRESH_ID, cx))
        .unwrap();
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        assert!(store.load_error.is_none());
        assert_eq!(store.containers.len(), 3);
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("load-error").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn refresh_button_reloads_the_list(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = mount_list(backend.clone(), cx);

    // 화면 밖에서 상태가 바뀐 경우.
    backend.set_state(APP, "running");
    assert_eq!(state_of(&store, APP, cx), "exited");

    cx.update_window(window, |_, window, cx| window.click(REFRESH_ID, cx))
        .unwrap();
    cx.run_until_parked();

    assert_eq!(backend.calls(), ["list", "list"]);
    assert_eq!(state_of(&store, APP, cx), "running");
}

#[gpui_kit::test]
fn typing_in_filter_hides_rows_that_do_not_match(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);

    cx.update_window(window, |_, window, cx| {
        window.click(FILTER_ID, cx);
        // 대소문자를 구분하지 않는다.
        window.input("POST", cx);
        assert_eq!(window.find(FILTER_ID).value(), Some("POST"));
    })
    .unwrap();
    assert_eq!(visible_ids(&view, cx), [PG]);
    // 입력 변경 이벤트는 창 업데이트가 끝난 뒤 화면에 전달되므로 다음 프레임에서 확인한다.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(toggle_id(PG)).is_some());
        assert!(window.try_find(toggle_id(APP)).is_none());
        assert!(window.try_find(toggle_id(BATCH)).is_none());
    })
    .unwrap();

    // 지우면 전부 다시 보인다.
    cx.update_window(window, |_, window, cx| {
        for _ in 0..4 {
            window.press("backspace", cx);
        }
        assert_eq!(window.find(FILTER_ID).value(), Some(""));
    })
    .unwrap();
    assert_eq!(visible_ids(&view, cx).len(), 3);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        for id in [APP, PG, BATCH] {
            assert!(window.try_find(toggle_id(id)).is_some());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn filter_matches_hangul_text(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);

    cx.update_window(window, |_, window, cx| {
        window.click(FILTER_ID, cx);
        window.input("예제", cx);
        assert_eq!(window.find(FILTER_ID).value(), Some("예제"));
    })
    .unwrap();
    assert_eq!(visible_ids(&view, cx), [BATCH]);
}

/// 한글 조합(자모 → 음절 → 확정)을 입력 핸들러 프로토콜로 흉내 낸다.
/// OS의 IME나 후보 창을 구동하는 것은 아니다.
#[gpui_kit::test]
fn hangul_composition_updates_filter_when_committed(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);
    let filter = view.read_with(cx, |view, _| view.filter.clone());

    cx.update_window(window, |_, window, cx| {
        window.click(FILTER_ID, cx);
        let bounds = window.find(FILTER_ID).bounds();
        let mut ime = ElementInputHandler::new(bounds, filter.clone());

        // ㅇ → 예 : 조합 중에는 같은 자리의 글자가 바뀐다.
        ime.replace_and_mark_text_in_range(None, "ㅇ", Some(1..1), window, cx);
        ime.replace_and_mark_text_in_range(None, "예", Some(1..1), window, cx);
        window.render_frame(cx);
        assert_eq!(window.find(FILTER_ID).value(), Some("예"));
        assert_eq!(ime.marked_text_range(window, cx), Some(0..1));

        // 확정 후 다음 음절을 조합해 확정한다.
        ime.replace_text_in_range(None, "예", window, cx);
        ime.replace_and_mark_text_in_range(None, "ㅈ", Some(1..1), window, cx);
        ime.replace_and_mark_text_in_range(None, "제", Some(1..1), window, cx);
        ime.replace_text_in_range(None, "제", window, cx);
        window.render_frame(cx);
        assert_eq!(window.find(FILTER_ID).value(), Some("예제"));
        assert_eq!(ime.marked_text_range(window, cx), None);
    })
    .unwrap();

    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.table.read(cx).delegate().filter, "예제")
    });
    assert_eq!(visible_ids(&view, cx), [BATCH]);
}
