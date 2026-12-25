//! 공유 상태 저장소의 실시간 갱신: events 구독, 묶어서 다시 읽기, 주기 갱신, 재연결.

use gpui_kit::TestAppContext;

use super::fake::*;
use crate::store::{Live, DEBOUNCE, FRESHEN_INTERVAL, RECONNECT_AFTER_POLLS};

#[gpui_kit::test]
fn container_events_trigger_one_debounced_refresh(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, _view, store) = mount_list(backend.clone(), cx);
    assert_eq!(backend.list_calls(), 1);

    // CLI에서 컨테이너를 시작한 것처럼 상태를 바꾸고 이벤트를 연달아 보낸다.
    backend.set_state(PG, "running");
    backend.push_event("container", "start", PG);
    backend.push_event("network", "connect", "net1");
    backend.push_event("container", "health_status: healthy", PG);
    cx.run_until_parked();
    assert_eq!(
        backend.list_calls(),
        1,
        "묶음 대기 시간 전에는 다시 읽지 않음"
    );

    cx.executor().advance_clock(DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(
        backend.list_calls(),
        2,
        "이벤트 여러 개에 한 번만 다시 읽음"
    );
    assert_eq!(state_of(&store, PG, cx), "running");
}

#[gpui_kit::test]
fn a_quiet_live_list_is_still_reread_now_and_then(cx: &mut TestAppContext) {
    // 이벤트가 없어도 `Up 1 second` 같은 문구가 굳지 않게 가끔 다시 읽는다.
    let backend = FakeBackend::with_samples();
    let (_window, _view, store) = mount_list(backend.clone(), cx);
    store.read_with(cx, |store, _| assert_eq!(store.live, Live::Connected));
    assert_eq!(backend.list_calls(), 1);
    cx.executor().advance_clock(FRESHEN_INTERVAL);
    cx.run_until_parked();
    assert_eq!(backend.list_calls(), 2);
}

#[gpui_kit::test]
fn events_that_do_not_change_the_list_are_ignored(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, _view, _store) = mount_list(backend.clone(), cx);

    backend.push_event("volume", "create", "v1");
    backend.push_event("container", "exec_create: sh", PG);
    backend.push_event("container", "resize", PG);
    cx.run_until_parked();
    cx.executor().advance_clock(DEBOUNCE * 4);
    cx.run_until_parked();
    assert_eq!(backend.list_calls(), 1);
}

#[gpui_kit::test]
fn failed_subscription_falls_back_to_polling_then_reconnects(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.events_fail.lock().unwrap() = true;
    let (_window, _view, store) = mount_list(backend.clone(), cx);

    store.read_with(cx, |store, _| assert_eq!(store.live, Live::Polling));
    assert_eq!(backend.events_calls(), 1);
    assert_eq!(backend.list_calls(), 1);

    // 주기마다 다시 읽는다.
    backend.set_state(APP, "running");
    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
    assert_eq!(backend.list_calls(), 2);
    assert_eq!(state_of(&store, APP, cx), "running");

    // 정해진 횟수만큼 주기 갱신한 뒤 재연결한다. 이번에는 성공한다.
    *backend.events_fail.lock().unwrap() = false;
    for _ in 1..RECONNECT_AFTER_POLLS {
        cx.executor().advance_clock(POLL);
        cx.run_until_parked();
    }
    assert_eq!(backend.events_calls(), 2);
    store.read_with(cx, |store, _| assert_eq!(store.live, Live::Connected));
    // 재연결하면 끊긴 사이의 변화를 맞추려고 한 번 더 읽는다.
    assert_eq!(backend.list_calls(), 1 + RECONNECT_AFTER_POLLS as usize + 1);
}

#[gpui_kit::test]
fn ended_stream_switches_to_polling(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, _view, store) = mount_list(backend.clone(), cx);
    store.read_with(cx, |store, _| assert_eq!(store.live, Live::Connected));

    backend.end_events("서비스가 다시 시작되었습니다.");
    cx.run_until_parked();
    store.read_with(cx, |store, _| assert_eq!(store.live, Live::Polling));

    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
    assert_eq!(backend.list_calls(), 2);
}

#[gpui_kit::test]
fn refresh_requested_while_loading_runs_once_more(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, _view, store) = mount_list(backend.clone(), cx);

    // 읽는 중에 두 번 더 요청해도 끝난 뒤 한 번만 더 읽는다.
    store.update(cx, |store, cx| {
        store.refresh(cx);
        store.refresh(cx);
        store.refresh(cx);
    });
    cx.run_until_parked();
    assert_eq!(backend.list_calls(), 3);
}
