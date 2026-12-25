//! 컨테이너 상태 검사(HEALTHCHECK): 목록 표시, 비정상 알림, 상세의 검사 기록.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{test::TestWindowExt as _, AppContext as _, TestAppContext};

use super::fake::*;
use crate::container_detail::DETAIL_HEALTH_ID;
use crate::store::StoreEvent;

/// 저장소가 보낸 "비정상이 됨" 알림의 이름들을 모은다.
fn watch_unhealthy(
    store: &gpui_kit::Entity<crate::store::Store>,
    cx: &mut TestAppContext,
) -> Rc<RefCell<Vec<Vec<String>>>> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    cx.update(|cx| {
        cx.subscribe(store, move |_, event: &StoreEvent, _| {
            if let StoreEvent::BecameUnhealthy { names } = event {
                sink.borrow_mut().push(names.clone());
            }
        })
        .detach()
    });
    seen
}

fn refresh(store: &gpui_kit::Entity<crate::store::Store>, cx: &mut TestAppContext) {
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn turning_unhealthy_is_reported_once(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    backend.set_health(PG, "healthy");
    let (window, _view, store) = mount_list(backend.clone(), cx);
    let seen = watch_unhealthy(&store, cx);

    backend.set_health(PG, "unhealthy");
    refresh(&store, cx);
    assert_eq!(*seen.borrow(), [vec!["shop-db".to_string()]]);
    // 경고 알림이 뜬다.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some());
    })
    .unwrap();

    // 계속 비정상이면 다시 알리지 않는다.
    refresh(&store, cx);
    assert_eq!(seen.borrow().len(), 1);

    // 회복했다가 다시 비정상이 되면 또 알린다.
    backend.set_health(PG, "healthy");
    refresh(&store, cx);
    backend.set_health(PG, "unhealthy");
    refresh(&store, cx);
    assert_eq!(seen.borrow().len(), 2);
}

#[gpui_kit::test]
fn already_unhealthy_at_start_is_not_announced(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    backend.set_health(PG, "unhealthy");
    let (_window, _view, store) = mount_list(backend.clone(), cx);
    let seen = watch_unhealthy(&store, cx);
    refresh(&store, cx);
    assert!(seen.borrow().is_empty());
    // 목록에는 비정상으로 보인다.
    let text = store.read_with(cx, |s, _| {
        crate::container_rows::status_text(s.container(PG).unwrap())
    });
    assert_eq!(text, "실행 중 · 비정상");
}

#[gpui_kit::test]
fn a_failed_first_read_does_not_cause_a_burst_of_warnings(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    backend.set_health(PG, "unhealthy");
    // wslc가 막 깨어나는 중이라 첫 목록 읽기가 실패했다.
    *backend.list_error.lock().unwrap() = Some("시간 초과".into());
    let (_window, _view, store) = mount_list(backend.clone(), cx);
    let seen = watch_unhealthy(&store, cx);
    *backend.list_error.lock().unwrap() = None;
    refresh(&store, cx);
    assert!(
        seen.borrow().is_empty(),
        "이미 비정상이던 것은 알리지 않는다"
    );
    backend.set_health(PG, "healthy");
    refresh(&store, cx);
    backend.set_health(PG, "unhealthy");
    refresh(&store, cx);
    assert_eq!(seen.borrow().len(), 1);
}

#[gpui_kit::test]
fn many_unhealthy_names_are_shortened() {
    let names: Vec<String> = (1..=8).map(|i| format!("c{i}")).collect();
    let message = crate::container_list::unhealthy_message(&names);
    assert!(
        message.contains("c5") && !message.contains("c6"),
        "{message}"
    );
    assert!(message.contains("외 3개"), "{message}");
}

#[gpui_kit::test]
fn detail_shows_the_health_check_and_recent_results(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    backend.set_health(PG, "unhealthy");
    backend.set_state(APP, "running");
    let (window, view, _store) = mount_list(backend.clone(), cx);

    let open = |id: &str, cx: &mut TestAppContext| {
        let id = id.to_string();
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |v, cx| v.open_detail(id, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
    };

    // 상태 검사가 없는 컨테이너에는 구역이 없다.
    open(APP, cx);
    cx.update_window(window, |_, window, _| {
        assert!(window.try_find(DETAIL_HEALTH_ID).is_none());
    })
    .unwrap();

    open(PG, cx);
    cx.update_window(window, |_, window, _| {
        assert!(window.try_find(DETAIL_HEALTH_ID).is_some());
    })
    .unwrap();
}
