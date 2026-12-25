//! 1단계 리뷰에서 고친 문제의 회귀 테스트.

use gpui_kit::{test::TestWindowExt as _, AnyWindowHandle, AppContext as _, TestAppContext};

use super::fake::*;
use crate::container_detail::DetailState;
use crate::container_list::{BULK_STOP_ID, FILTER_ID, PRUNE_ID};
use crate::container_table::{check_id, group_toggle_id};
use crate::store::{Action, StoreEvent};

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| window.click(id, cx))
        .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn filtering_out_a_checked_row_unchecks_it(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);

    click(window, check_id(APP), cx);
    click(window, check_id(BATCH), cx);
    assert_eq!(view.read_with(cx, |v, cx| v.checked(cx)).len(), 2);

    // "shop"으로 거르면 예제-작업는 보이지 않으므로 선택에서도 빠져야 한다.
    cx.update_window(window, |_, window, cx| {
        window.click(FILTER_ID, cx);
        window.input("shop", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, cx| v.checked(cx)), [APP.to_string()]);
}

#[gpui_kit::test]
fn collapsing_a_group_unchecks_its_rows(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_labels(APP, "com.docker.compose.project=shop");
    let (window, view, _store) = mount_list(backend, cx);

    click(window, check_id(APP), cx);
    click(window, check_id(PG), cx);
    click(window, group_toggle_id("shop"), cx);
    assert_eq!(view.read_with(cx, |v, cx| v.checked(cx)), [PG.to_string()]);
}

#[gpui_kit::test]
fn many_failures_are_reported_as_one_notification(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.start_error.lock().unwrap() = Some("세션 오류".into());
    let (_window, _view, store) = mount_list(backend, cx);

    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        let events = events.clone();
        cx.subscribe(&store, move |_, event: &StoreEvent, _| {
            events.borrow_mut().push(event.clone())
        })
        .detach();
    });
    store.update(cx, |store, cx| {
        store.run_action(Action::Start, vec![APP.into(), PG.into(), BATCH.into()], cx)
    });
    cx.run_until_parked();

    let events = events.borrow();
    assert_eq!(events.len(), 1, "{events:?}");
    match &events[0] {
        StoreEvent::ActionFailed { action, error } => {
            assert_eq!(action.as_ref(), "컨테이너 3개를 시작하지 못했습니다");
            assert_eq!(error.message.lines().count(), 3);
            assert!(error.message.contains("shop-api: 세션 오류"));
        }
        other => panic!("unexpected {other:?}"),
    }
    store.read_with(cx, |store, _| assert!(store.busy.is_empty()));
}

#[gpui_kit::test]
fn bulk_actions_run_per_container_and_release_each(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    for id in [APP, PG, BATCH] {
        backend.set_state(id, "running");
    }
    let (window, _view, store) = mount_list(backend.clone(), cx);
    click(window, check_id(APP), cx);
    click(window, check_id(PG), cx);
    click(window, BULK_STOP_ID, cx);

    let calls = backend.calls();
    assert!(calls.contains(&format!("stop {APP}")));
    assert!(calls.contains(&format!("stop {PG}")));
    assert!(!calls.contains(&format!("stop {BATCH}")));
    // 모두 끝난 뒤 목록을 한 번 다시 읽는다.
    assert_eq!(calls.last().map(String::as_str), Some("list"));
    store.read_with(cx, |store, _| assert!(store.busy.is_empty()));
}

#[gpui_kit::test]
fn prune_count_ignores_paused_containers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "paused");
    backend.set_state(PG, "running");
    let (window, view, _store) = mount_list(backend, cx);
    // 정리 대상은 예제-작업(exited) 하나뿐이다.
    let label = view.read_with(cx, |view, cx| {
        view.store
            .read(cx)
            .containers
            .iter()
            .filter(|c| c.is_stopped())
            .count()
    });
    assert_eq!(label, 1);
    click(window, PRUNE_ID, cx);
}

#[gpui_kit::test]
fn detail_reloads_on_container_events_but_not_on_unrelated_refresh(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, view, store) = mount_list(backend.clone(), cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| view.open_detail(PG.into(), window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    let inspects = || {
        backend
            .calls()
            .iter()
            .filter(|c| c.starts_with("inspect"))
            .count()
    };
    assert_eq!(inspects(), 1);

    // 상세 문구만 바뀐 새로 고침에는 다시 읽지 않는다.
    backend.containers.lock().unwrap()[1].status = "Up 10 minutes".into();
    store.update(cx, |store, cx| store.refresh(cx));
    cx.run_until_parked();
    assert_eq!(inspects(), 1);

    // 그 컨테이너의 이벤트(예: 재시작)가 오면 다시 읽는다.
    backend.push_event("container", "restart", PG);
    cx.run_until_parked();
    cx.executor().advance_clock(crate::store::DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(inspects(), 2);
    let detail = view.read_with(cx, |v, _| v.detail.clone()).unwrap();
    detail.read_with(cx, |d, _| {
        assert!(matches!(d.state, DetailState::Loaded(_)))
    });
}
