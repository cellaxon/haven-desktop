//! 1단계: 일괄 동작, 삭제·강제 종료·정리 확인, 라벨 그룹, 상세 패널, 대량 목록.

use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    point, px, test::TestWindowExt as _, AnyWindowHandle, AppContext as _, TestAppContext,
};

use super::container_list::visible_ids;
use super::fake::*;
use crate::container_detail::{
    DetailState, DETAIL_CLOSE_ID, RAW_JSON_ID, REVEAL_ENV_ID, SHOW_RAW_ID,
};
use crate::container_list::{
    ListOptions, BULK_BAR_ID, BULK_CLEAR_ID, BULK_KILL_ID, BULK_REMOVE_ID, BULK_START_ID,
    FILTER_ID, GROUPING_ID, PRUNE_ID,
};
use crate::container_table::{
    check_id, group_toggle_id, remove_id, restart_id, toggle_id, CHECK_ALL_ID,
};
use crate::ui::CONFIRM_OPTION_ID;

const PROJECT: &str = "com.docker.compose.project";

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| window.click(id, cx))
        .unwrap();
    cx.run_until_parked();
}

fn has(
    window: AnyWindowHandle,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut TestAppContext,
) -> bool {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn dialog_open(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
        .unwrap()
}

fn click_in_dialog(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn bulk_actions_apply_to_checked_containers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, store) = mount_list(backend.clone(), cx);
    assert!(
        !has(window, BULK_BAR_ID, cx),
        "선택이 없으면 일괄 막대가 없다"
    );

    click(window, check_id(APP), cx);
    click(window, check_id(PG), cx);
    assert!(has(window, BULK_BAR_ID, cx));
    view.read_with(cx, |view, cx| {
        let mut checked = view.checked(cx);
        checked.sort();
        let mut expected = vec![APP.to_string(), PG.to_string()];
        expected.sort();
        assert_eq!(checked, expected);
    });

    click(window, BULK_START_ID, cx);
    assert_eq!(state_of(&store, APP, cx), "running");
    assert_eq!(state_of(&store, PG, cx), "running");
    assert_eq!(state_of(&store, BATCH, cx), "exited");

    click(window, BULK_CLEAR_ID, cx);
    assert!(!has(window, BULK_BAR_ID, cx));
}

#[gpui_kit::test]
fn check_all_selects_only_visible_rows(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);

    cx.update_window(window, |_, window, cx| {
        window.click(FILTER_ID, cx);
        window.input("shop", cx);
    })
    .unwrap();
    cx.run_until_parked();
    click(window, CHECK_ALL_ID, cx);

    let mut checked = view.read_with(cx, |view, cx| view.checked(cx));
    checked.sort();
    let mut expected = vec![APP.to_string(), PG.to_string()];
    expected.sort();
    assert_eq!(checked, expected, "필터에 가려진 컨테이너는 선택하지 않음");

    // 다시 누르면 모두 해제.
    click(window, CHECK_ALL_ID, cx);
    assert!(view.read_with(cx, |view, cx| view.checked(cx)).is_empty());
}

#[gpui_kit::test]
fn remove_asks_first_and_honours_the_volume_option(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = mount_list(backend.clone(), cx);

    // 취소하면 아무 일도 없다.
    click(window, remove_id(PG), cx);
    assert!(dialog_open(window, cx), "삭제 전에 확인을 받아야 함");
    click_in_dialog(window, "cancel", cx);
    assert!(!backend.calls().iter().any(|c| c.starts_with("remove")));

    // 익명 볼륨 옵션을 켜고 확인한다.
    click(window, remove_id(PG), cx);
    click_in_dialog(window, CONFIRM_OPTION_ID, cx);
    click_in_dialog(window, "ok", cx);
    assert!(
        backend
            .calls()
            .contains(&format!("remove {PG} volumes=true force=false")),
        "{:?}",
        backend.calls()
    );
    store.read_with(cx, |store, _| assert!(store.container(PG).is_none()));
    assert!(has(window, "notification", cx), "삭제 결과를 알려야 함");
}

#[gpui_kit::test]
fn removing_a_running_container_forces_it(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    let (window, _view, _store) = mount_list(backend.clone(), cx);

    click(window, check_id(APP), cx);
    click(window, check_id(BATCH), cx);
    click(window, BULK_REMOVE_ID, cx);
    click_in_dialog(window, "ok", cx);

    let calls = backend.calls();
    assert!(
        calls.contains(&format!("remove {APP} volumes=false force=true")),
        "{calls:?}"
    );
    assert!(
        calls.contains(&format!("remove {BATCH} volumes=false force=true")),
        "{calls:?}"
    );
    // 삭제 뒤에는 선택이 남지 않는다.
    assert!(!has(window, BULK_BAR_ID, cx));
}

#[gpui_kit::test]
fn kill_requires_confirmation(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    let (window, _view, store) = mount_list(backend.clone(), cx);

    click(window, check_id(APP), cx);
    click(window, BULK_KILL_ID, cx);
    assert!(dialog_open(window, cx));
    assert!(!backend.calls().iter().any(|c| c.starts_with("kill")));
    click_in_dialog(window, "ok", cx);
    assert!(backend.calls().contains(&format!("kill {APP}")));
    assert_eq!(state_of(&store, APP, cx), "exited");
}

#[gpui_kit::test]
fn prune_removes_stopped_containers_after_confirmation(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    let (window, _view, store) = mount_list(backend.clone(), cx);

    click(window, PRUNE_ID, cx);
    assert!(dialog_open(window, cx));
    click_in_dialog(window, "ok", cx);

    assert!(backend.calls().contains(&"prune".to_string()));
    store.read_with(cx, |store, _| {
        let ids: Vec<&str> = store.containers.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, [APP], "실행 중인 컨테이너만 남음");
    });
    assert!(has(window, "notification", cx));
}

#[gpui_kit::test]
fn restart_is_disabled_for_stopped_containers(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    let (window, _view, _store) = mount_list(backend.clone(), cx);

    click(window, restart_id(PG), cx);
    assert!(!backend.calls().iter().any(|c| c.starts_with("restart")));
    click(window, restart_id(APP), cx);
    assert!(backend.calls().contains(&format!("restart {APP}")));
}

#[gpui_kit::test]
fn grouping_by_label_shows_collapsible_groups(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_labels(APP, &format!("{PROJECT}=shop"));
    backend.set_labels(PG, &format!("{PROJECT}=shop,other=x"));
    let (window, view, _store) = mount_list(backend, cx);

    assert!(has(window, group_toggle_id("shop"), cx));
    assert!(has(window, group_toggle_id("그룹 없음"), cx));
    assert!(has(window, toggle_id(APP), cx));

    // 접으면 그룹 안의 행이 사라진다.
    click(window, group_toggle_id("shop"), cx);
    assert!(!has(window, toggle_id(APP), cx));
    assert!(!has(window, toggle_id(PG), cx));
    assert!(has(window, toggle_id(BATCH), cx));

    // 묶기를 끄면 그룹 머리 행 없이 모두 보인다.
    click(window, GROUPING_ID, cx);
    assert!(!has(window, group_toggle_id("shop"), cx));
    assert_eq!(visible_ids(&view, cx).len(), 3);
}

#[gpui_kit::test]
fn grouping_can_start_disabled(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_labels(APP, &format!("{PROJECT}=shop"));
    let options = ListOptions {
        group_by_label: false,
        ..Default::default()
    };
    let (window, _view, _store) = mount_list_with(backend, options, cx);
    assert!(!has(window, group_toggle_id("shop"), cx));
}

#[gpui_kit::test]
fn clicking_a_row_opens_detail_with_env_values_hidden(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend.clone(), cx);

    // 이름순: shop-api(0), shop-db(1), 예제-작업(2). 이름 칸을 누른다.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click_at(("row", 1usize), point(px(120.), px(5.)), cx);
    })
    .unwrap();
    cx.run_until_parked();

    let detail = view
        .read_with(cx, |view, _| view.detail.clone())
        .expect("상세 패널이 열려야 함");
    detail.read_with(cx, |detail, _| {
        assert_eq!(detail.id, PG);
        assert!(matches!(detail.state, DetailState::Loaded(_)));
        assert!(!detail.reveal_env, "환경 변수 값은 기본으로 가림");
    });
    assert!(backend.calls().contains(&format!("inspect {PG}")));

    click(window, REVEAL_ENV_ID, cx);
    detail.read_with(cx, |detail, _| assert!(detail.reveal_env));

    // 원본 JSON은 상세 패널 아래쪽에 생겨 시험 창 밖(스크롤 아래)일 수 있다. 보이지 않는 것도 센다.
    let raw_drawn = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            !window.find_all(RAW_JSON_ID).is_empty()
        })
        .unwrap()
    };
    assert!(!raw_drawn(cx));
    // 버튼이 패널 아래쪽이라 먼저 내린다(사용자가 스크롤하듯).
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            // 스크롤 안의 요소에 휠을 보내면 패널이 내려간다.
            crate::container_detail::ENV_LIST_ID,
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-800.))),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    click(window, SHOW_RAW_ID, cx);
    detail.read_with(cx, |detail, _| {
        assert!(detail.show_raw, "원본 보기를 눌러야 한다")
    });
    assert!(raw_drawn(cx));

    click(window, DETAIL_CLOSE_ID, cx);
    assert!(view.read_with(cx, |view, _| view.detail.is_none()));
}

#[gpui_kit::test]
fn escape_closes_the_detail_panel(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, _store) = mount_list(backend, cx);
    view.update_in_window(window, cx, |view, window, cx| {
        view.open_detail(PG.to_string(), window, cx)
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.detail.is_some()));
    // 표에 초점이 있으면 표가 Escape를 먼저 쓴다(선택 해제). 그래도 패널이 닫혀야 한다.
    cx.update_window(window, |_, window, cx| {
        let focus = gpui_kit::Focusable::focus_handle(view.read(cx).table.read(cx), cx);
        window.focus(&focus, cx);
    })
    .unwrap();
    cx.simulate_keystrokes(window, "escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.detail.is_none()));

    // 찾기 칸에 초점이 있을 때도.
    view.update_in_window(window, cx, |view, window, cx| {
        view.open_detail(PG.to_string(), window, cx)
    });
    click(window, crate::container_list::FILTER_ID, cx);
    cx.simulate_keystrokes(window, "escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.detail.is_none()));
}

#[gpui_kit::test]
fn detail_closes_when_its_container_disappears(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, view, store) = mount_list(backend.clone(), cx);
    view.update_in_window(window, cx, |view, window, cx| {
        view.open_detail(PG.to_string(), window, cx)
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.detail.is_some()));

    // CLI에서 지운 경우.
    backend.containers.lock().unwrap().retain(|c| c.id != PG);
    store.update(cx, |store, cx| store.refresh(cx));
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.detail.is_none()));
}

#[gpui_kit::test]
fn large_lists_render_only_visible_rows(cx: &mut TestAppContext) {
    let backend = FakeBackend::empty();
    *backend.containers.lock().unwrap() = (0..500)
        .map(|i| wslc_core::Container {
            id: format!("c{i:04}"),
            names: format!("svc-{i:04}"),
            state: "exited".into(),
            ..Default::default()
        })
        .collect();
    let (window, view, _store) = mount_list(backend, cx);

    assert_eq!(visible_ids(&view, cx).len(), 500);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(("row", 0usize)).visible());
        assert!(
            window.try_find(("row", 400usize)).is_none(),
            "화면 밖의 행은 그리지 않아야 함"
        );
    })
    .unwrap();
}

trait UpdateInWindow<T: 'static> {
    fn update_in_window<R>(
        &self,
        window: AnyWindowHandle,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut T, &mut gpui_kit::Window, &mut gpui_kit::Context<T>) -> R,
    ) -> R;
}

impl<T: 'static> UpdateInWindow<T> for gpui_kit::Entity<T> {
    fn update_in_window<R>(
        &self,
        window: AnyWindowHandle,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut T, &mut gpui_kit::Window, &mut gpui_kit::Context<T>) -> R,
    ) -> R {
        cx.update_window(window, |_, window, cx| {
            self.update(cx, |this, cx| f(this, window, cx))
        })
        .unwrap()
    }
}
