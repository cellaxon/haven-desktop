//! 2단계: 로그 보기와 자원 사용량.

use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::container_detail::{ContainerDetailView, DetailTab, USAGE_ID, USAGE_WAITING_ID};
use crate::container_list::ContainerList;
use crate::container_logs::{
    LogState, LogView, LOG_COPY_ID, LOG_EMPTY_ID, LOG_FILTER_ID, LOG_PAUSE_ID, LOG_SAVE_ID,
    LOG_TAIL, LOG_TAIL_CHOICES,
};
use crate::shell::{AppConfig, Shell};
use crate::store::{STATS_HISTORY, STATS_INTERVAL};
use crate::workspace::Page;

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx)
    })
    .unwrap();
    cx.run_until_parked();
}

fn shows(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn open_detail(
    window: AnyWindowHandle,
    view: &Entity<ContainerList>,
    id: &str,
    cx: &mut TestAppContext,
) -> Entity<ContainerDetailView> {
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| view.open_detail(id.to_string(), window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    view.read_with(cx, |view, _| view.detail.clone()).unwrap()
}

fn log_view(detail: &Entity<ContainerDetailView>, cx: &mut TestAppContext) -> Entity<LogView> {
    detail
        .read_with(cx, |d, _| d.logs.clone())
        .expect("로그 탭을 연 뒤에는 로그 보기가 있어야 함")
}

#[gpui_kit::test]
fn stats_are_polled_for_running_containers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_stats(APP, "12.50%", "100MiB / 1GiB");
    let (_window, _view, store) = mount_list(backend.clone(), cx);
    assert_eq!(backend.stats_calls(), 0);

    cx.executor().advance_clock(STATS_INTERVAL);
    cx.run_until_parked();
    assert_eq!(backend.stats_calls(), 1);
    store.read_with(cx, |store, _| {
        assert_eq!(store.stats[APP].cpu_percent(), Some(12.5));
        assert_eq!(store.stats_history[APP].len(), 1);
    });

    // 기록은 정해진 개수까지만 남는다.
    for _ in 0..STATS_HISTORY + 5 {
        cx.executor().advance_clock(STATS_INTERVAL);
        cx.run_until_parked();
    }
    store.read_with(cx, |store, _| {
        assert_eq!(store.stats_history[APP].len(), STATS_HISTORY)
    });
}

#[gpui_kit::test]
fn stats_are_not_polled_when_nothing_runs(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, _view, _store) = mount_list(backend.clone(), cx);
    for _ in 0..3 {
        cx.executor().advance_clock(STATS_INTERVAL);
        cx.run_until_parked();
    }
    assert_eq!(backend.stats_calls(), 0);
}

#[gpui_kit::test]
fn stats_pause_while_another_page_is_shown(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_stats(APP, "1.00%", "1MiB / 1GiB");
    cx.update(gpui_kit::init);
    let backend_for_shell: Arc<FakeBackend> = backend.clone();
    let (window, _shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend_for_shell, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();

    click(window, Page::Images.nav_id(), cx);
    for _ in 0..3 {
        cx.executor().advance_clock(STATS_INTERVAL);
        cx.run_until_parked();
    }
    assert_eq!(backend.stats_calls(), 0, "다른 화면에서는 읽지 않음");

    click(window, Page::Containers.nav_id(), cx);
    cx.executor().advance_clock(STATS_INTERVAL);
    cx.run_until_parked();
    assert_eq!(backend.stats_calls(), 1);
}

#[gpui_kit::test]
fn usage_tab_explains_when_container_is_stopped(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);
    let detail = open_detail(window, &view, PG, cx);
    click(window, DetailTab::Usage.tab_id(), cx);
    detail.read_with(cx, |d, _| assert_eq!(d.tab, DetailTab::Usage));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(USAGE_ID).visible());
    })
    .unwrap();
    assert!(
        !shows(window, USAGE_WAITING_ID, cx),
        "멈춘 컨테이너는 기다리지 않음"
    );
}

#[gpui_kit::test]
fn usage_tab_waits_for_the_first_reading_of_a_running_container(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_stats(APP, "12.50%", "100MiB / 1GiB");
    let (window, view, _store) = mount_list(backend, cx);
    open_detail(window, &view, APP, cx);
    click(window, DetailTab::Usage.tab_id(), cx);
    // 첫 값을 읽기 전: "실행 중일 때만"이 아니라 읽는 중이라고 알린다.
    assert!(shows(window, USAGE_WAITING_ID, cx));

    cx.executor().advance_clock(STATS_INTERVAL);
    cx.run_until_parked();
    assert!(!shows(window, USAGE_WAITING_ID, cx));
    assert!(shows(window, USAGE_ID, cx));
}

#[gpui_kit::test]
fn logs_tab_follows_filters_and_copies(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, view, _store) = mount_list(backend.clone(), cx);
    let detail = open_detail(window, &view, PG, cx);
    assert!(
        backend.logs_calls.lock().unwrap().is_empty(),
        "탭을 열기 전에는 읽지 않음"
    );

    click(window, DetailTab::Logs.tab_id(), cx);
    assert_eq!(
        *backend.logs_calls.lock().unwrap(),
        [(PG.to_string(), LOG_TAIL, true)]
    );
    let logs = log_view(&detail, cx);
    logs.read_with(cx, |l, _| assert_eq!(l.state, LogState::Streaming));
    assert!(
        shows(window, LOG_EMPTY_ID, cx),
        "줄이 없으면 빈 상자 대신 안내"
    );

    backend.push_log("server started", false);
    backend.push_log("ERROR connection refused", true);
    backend.push_log("request handled", false);
    cx.run_until_parked();
    logs.read_with(cx, |l, _| assert_eq!(l.buffer.len(), 3));
    assert!(!shows(window, LOG_EMPTY_ID, cx));

    // 검색하면 맞는 줄만 남고, 복사도 그 줄만 한다.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(LOG_FILTER_ID, cx);
        window.input("error", cx);
    })
    .unwrap();
    cx.run_until_parked();
    logs.read_with(cx, |l, _| assert_eq!(l.buffer.visible_len(), 1));
    click(window, LOG_COPY_ID, cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("ERROR connection refused"));

    // 패널을 닫으면 로그 스트림도 버린다(실제 wslc logs -f 프로세스가 끝난다).
    assert!(!backend.logs_receiver_dropped());
    view.update(cx, |view, cx| {
        view.detail = None;
        cx.notify();
    });
    drop(logs);
    drop(detail);
    // 마지막으로 그린 화면이 패널을 붙잡고 있으므로 한 번 다시 그린다.
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    assert!(backend.logs_receiver_dropped());
}

#[gpui_kit::test]
fn logs_follow_again_when_the_container_restarts(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, view, _store) = mount_list(backend.clone(), cx);
    let detail = open_detail(window, &view, PG, cx);
    click(window, DetailTab::Logs.tab_id(), cx);
    let logs = log_view(&detail, cx);

    // 컨테이너가 멈추면 스트림이 끝난다.
    backend.set_state(PG, "exited");
    backend.end_logs();
    cx.run_until_parked();
    logs.read_with(cx, |l, _| assert_eq!(l.state, LogState::Ended));

    // 다시 시작되면(이벤트) 새로 따라간다.
    backend.set_state(PG, "running");
    backend.push_event("container", "start", PG);
    cx.run_until_parked();
    cx.executor().advance_clock(crate::store::DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(backend.logs_calls.lock().unwrap().len(), 2);
    logs.read_with(cx, |l, _| assert_eq!(l.state, LogState::Streaming));
}

#[gpui_kit::test]
fn logs_can_be_paused_and_reloaded_with_more_lines(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, view, _store) = mount_list(backend.clone(), cx);
    let detail = open_detail(window, &view, PG, cx);
    click(window, DetailTab::Logs.tab_id(), cx);
    let logs = log_view(&detail, cx);
    backend.push_log("first", false);
    cx.run_until_parked();

    // 멈추면 새 줄은 화면에 넣지 않고 모아 두고, 다시 누르면 넣는다.
    click(window, LOG_PAUSE_ID, cx);
    backend.push_log("second", false);
    backend.push_log("third", false);
    cx.run_until_parked();
    logs.read_with(cx, |l, _| {
        assert_eq!(l.buffer.len(), 1);
        assert_eq!(l.buffer.held_len(), 2);
    });
    click(window, LOG_PAUSE_ID, cx);
    logs.read_with(cx, |l, _| {
        assert!(!l.buffer.paused());
        assert_eq!(l.buffer.visible_text(false), "first\nsecond\nthird");
    });

    // 가져올 줄 수를 바꾸면 그만큼 다시 가져온다.
    logs.update(cx, |l, cx| l.set_tail(LOG_TAIL_CHOICES[2], cx));
    cx.run_until_parked();
    assert_eq!(
        *backend.logs_calls.lock().unwrap(),
        [
            (PG.to_string(), LOG_TAIL, true),
            (PG.to_string(), LOG_TAIL_CHOICES[2], true)
        ]
    );
    logs.read_with(cx, |l, _| assert_eq!(l.state, LogState::Streaming));
}

#[gpui_kit::test]
fn logs_are_saved_to_a_text_file(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let (window, view, _store) = mount_list(backend.clone(), cx);
    let _detail = open_detail(window, &view, PG, cx);
    click(window, DetailTab::Logs.tab_id(), cx);
    backend.push_log("server started", false);
    backend.push_log("ready", false);
    cx.run_until_parked();

    let target = std::env::temp_dir().join(format!(
        "haven-desktop-logs-{}-{:?}.txt",
        std::process::id(),
        std::thread::current().id()
    ));
    click(window, LOG_SAVE_ID, cx);
    assert!(cx.did_prompt_for_new_path());
    let chosen = target.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    cx.run_until_parked();
    let saved = std::fs::read_to_string(&target).unwrap();
    std::fs::remove_file(&target).ok();
    assert_eq!(saved, "server started\nready");
}

fn detail_width(window: AnyWindowHandle, cx: &mut TestAppContext) -> f32 {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        f32::from(
            window
                .find(crate::container_detail::DETAIL_ID)
                .bounds()
                .size
                .width,
        )
    })
    .unwrap()
}

/// 상세 패널 폭은 탭을 바꿔도 그대로다(가장 넓은 로그 탭 기준).
#[gpui_kit::test]
fn detail_width_stays_the_same_across_tabs(cx: &mut TestAppContext) {
    cx.update(|cx| crate::settings::AppSettings::init(None, cx));
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);
    open_detail(window, &view, APP, cx);
    let widths: Vec<f32> = DetailTab::ALL
        .into_iter()
        .map(|tab| {
            click(window, tab.tab_id(), cx);
            detail_width(window, cx)
        })
        .collect();
    assert!(
        widths.iter().all(|w| (w - widths[0]).abs() < 0.5),
        "{widths:?}"
    );
}

/// 끌어서 바꾼 폭은 설정에 남아 다른 컨테이너를 열어도 쓰이고, 창 폭에 맞춰 줄어든다.
#[gpui_kit::test]
fn detail_width_can_be_changed_and_is_kept(cx: &mut TestAppContext) {
    use crate::container_detail::{fit_width, DETAIL_DEFAULT_WIDTH, DETAIL_MIN_WIDTH};
    cx.update(|cx| crate::settings::AppSettings::init(None, cx));
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);
    let detail = open_detail(window, &view, APP, cx);
    detail.update(cx, |d, cx| d.resize(420., cx));
    // 테스트 창(1100)에서는 목록 몫을 남기느라 그린 폭이 줄 수 있다. 남긴 값은 그대로다.
    let shown = fit_width(420., 1100.);
    assert!((detail_width(window, cx) - shown).abs() < 0.5);
    cx.update(|cx| assert_eq!(crate::settings::AppSettings::get(cx).detail_width, 420.));

    open_detail(window, &view, PG, cx);
    assert!((detail_width(window, cx) - shown).abs() < 0.5);

    // 넓은 창에서는 기본 폭 그대로, 좁은 창에서는 목록 몫을 남기되 최소 폭 아래로는 줄지 않는다.
    assert_eq!(fit_width(DETAIL_DEFAULT_WIDTH, 1600.), DETAIL_DEFAULT_WIDTH);
    assert!(fit_width(DETAIL_DEFAULT_WIDTH, 1100.) < DETAIL_DEFAULT_WIDTH);
    assert_eq!(fit_width(DETAIL_DEFAULT_WIDTH, 700.), DETAIL_MIN_WIDTH);
    assert_eq!(fit_width(100., 1600.), DETAIL_MIN_WIDTH);

    // 좁은 창(목록이 440px 아래로 남는 폭)에서는 패널을 목록 위에 겹쳐 띄운다.
    use crate::container_detail::overlays;
    assert!(overlays(fit_width(DETAIL_DEFAULT_WIDTH, 800.), 800.));
    assert!(!overlays(fit_width(DETAIL_DEFAULT_WIDTH, 1100.), 1100.));
    assert!(!overlays(fit_width(DETAIL_DEFAULT_WIDTH, 1600.), 1600.));
}
