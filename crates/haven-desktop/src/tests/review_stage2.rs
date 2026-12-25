//! 2단계 리뷰에서 고친 문제의 회귀 테스트.

use gpui_kit::TestAppContext;

use super::fake::*;
use crate::store::STATS_INTERVAL;

#[gpui_kit::test]
fn stats_updates_do_not_rebuild_table_rows(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_stats(APP, "5.00%", "10MiB / 1GiB");
    let (_window, view, store) = mount_list(backend.clone(), cx);
    let rebuilds = |cx: &mut TestAppContext| {
        view.read_with(cx, |view, cx| view.table.read(cx).delegate().rebuilds)
    };
    let before = rebuilds(cx);

    for _ in 0..5 {
        cx.executor().advance_clock(STATS_INTERVAL);
        cx.run_until_parked();
    }
    assert_eq!(backend.stats_calls(), 5);
    assert_eq!(
        rebuilds(cx),
        before,
        "사용량만 바뀌면 행을 다시 만들지 않음"
    );
    view.read_with(cx, |view, cx| {
        assert!(view.table.read(cx).delegate().stats.contains_key(APP))
    });

    // 내용이 같은 목록을 다시 읽어도 다시 만들지 않는다.
    store.update(cx, |store, cx| store.refresh(cx));
    cx.run_until_parked();
    assert_eq!(rebuilds(cx), before);

    // 목록이 바뀌면 다시 만든다.
    backend.set_state(PG, "running");
    store.update(cx, |store, cx| store.refresh(cx));
    cx.run_until_parked();
    assert!(rebuilds(cx) > before);
}
