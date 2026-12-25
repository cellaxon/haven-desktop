//! 활동 화면: 실시간 이벤트에서 모은 기록, 거르개, 찾기, 끊김 표시, 지우기.

use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::activity_view::{activity_filter_id, Filter, ACTIVITY_EMPTY_ID, ACTIVITY_LIST_ID};
use crate::settings::AppSettings;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::{Page, Workspace};

fn open_activity(
    backend: &Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(None, cx);
    });
    let backend = backend.clone();
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    let workspace = shell.read_with(cx, |shell, _| match &shell.state {
        ShellState::Ready(workspace) => workspace.clone(),
        _ => panic!("준비 상태여야 함"),
    });
    click(window, Page::Activity.nav_id(), cx);
    (window, workspace)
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

fn has(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn visible(workspace: &Entity<Workspace>, cx: &mut TestAppContext) -> Vec<String> {
    workspace.read_with(cx, |w, cx| {
        w.activity
            .read(cx)
            .visible(cx)
            .iter()
            .map(crate::activity_view::describe)
            .collect()
    })
}

#[gpui_kit::test]
fn events_become_activity_newest_first(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_activity(&backend, cx);
    assert!(has(window, ACTIVITY_EMPTY_ID, cx));
    backend.push_event_with("container", "start", &[("name", "web"), ("image", "nginx")]);
    backend.push_event_with(
        "container",
        "exec_die",
        &[("name", "web"), ("exitCode", "1")],
    );
    backend.push_event_with("container", "die", &[("name", "web"), ("exitCode", "2")]);
    backend.push_event_with("image", "pull", &[("name", "alpine:3.20")]);
    cx.run_until_parked();
    assert!(has(window, ACTIVITY_LIST_ID, cx));
    assert_eq!(
        visible(&workspace, cx),
        [
            "이미지 alpine:3.20 받음",
            "web 끝남(오류 코드 2)",
            "web 시작"
        ],
        "exec는 남기지 않는다"
    );

    // 문제만: 0이 아닌 코드로 끝난 것.
    click(window, activity_filter_id(Filter::Problems), cx);
    assert_eq!(visible(&workspace, cx), ["web 끝남(오류 코드 2)"]);
    click(window, activity_filter_id(Filter::Images), cx);
    assert_eq!(visible(&workspace, cx), ["이미지 alpine:3.20 받음"]);
}

#[gpui_kit::test]
fn a_dropped_live_connection_leaves_a_gap_line(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, workspace) = open_activity(&backend, cx);
    backend.end_events("서비스가 다시 시작되었습니다.");
    cx.run_until_parked();
    for _ in 0..crate::store::RECONNECT_AFTER_POLLS {
        cx.executor().advance_clock(POLL);
        cx.run_until_parked();
    }
    let rows = visible(&workspace, cx);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].contains("기록 없음"), "{rows:?}");
}

#[gpui_kit::test]
fn clearing_asks_first(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_activity(&backend, cx);
    backend.push_event_with("container", "start", &[("name", "web")]);
    cx.run_until_parked();
    click(window, crate::activity_view::ACTIVITY_CLEAR_ID, cx);
    assert_eq!(visible(&workspace, cx).len(), 1, "확인 전에는 그대로");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(visible(&workspace, cx).is_empty());
}

#[gpui_kit::test]
fn stopping_is_recorded_as_stopped_not_as_a_problem(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_activity(&backend, cx);
    // wslc stop의 실제 순서: kill → kill → die(137) → stop.
    backend.push_event_with("container", "kill", &[("name", "web"), ("signal", "15")]);
    backend.push_event_with("container", "kill", &[("name", "web"), ("signal", "9")]);
    backend.push_event_with("container", "die", &[("name", "web"), ("exitCode", "137")]);
    backend.push_event_with("container", "stop", &[("name", "web")]);
    // kill 없이 137로 끝난 것(메모리 부족 등)은 문제다.
    backend.push_event_with("container", "die", &[("name", "db"), ("exitCode", "137")]);
    cx.run_until_parked();
    assert_eq!(
        visible(&workspace, cx),
        [
            "db 강제로 끝남(코드 137, 메모리 부족이거나 밖에서 멈춤)",
            "web 멈춤"
        ]
    );
    click(window, activity_filter_id(Filter::Problems), cx);
    assert_eq!(visible(&workspace, cx).len(), 1);
}

#[gpui_kit::test]
fn activity_is_saved_and_clear_is_not_undone_by_a_pending_save(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, workspace) = open_activity(&backend, cx);
    let dir = std::env::temp_dir().join(format!("haven-activity-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("activity.jsonl");
    let store = workspace.read_with(cx, |w, cx| w.containers.read(cx).store.clone());
    store.update(cx, |s, cx| s.set_activity_file(path.clone(), cx));
    backend.push_event_with("container", "start", &[("name", "web")]);
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    let saved = wslc_core::activity::load(&path).unwrap();
    assert_eq!(saved.len(), 1);
    // 새 활동 뒤 저장을 기다리는 사이에 지우면, 그 저장이 지운 것을 되살리지 않는다.
    backend.push_event_with("container", "die", &[("name", "web"), ("exitCode", "0")]);
    cx.run_until_parked();
    store.update(cx, |s, cx| s.clear_activity(cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    assert!(wslc_core::activity::load(&path).unwrap().is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

#[gpui_kit::test]
fn unseen_problems_are_counted_until_the_page_is_opened(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_activity(&backend, cx);
    click(window, Page::Containers.nav_id(), cx);
    backend.push_event_with("container", "die", &[("name", "web"), ("exitCode", "1")]);
    backend.push_event_with("container", "start", &[("name", "db")]);
    cx.run_until_parked();
    let unseen = |cx: &mut TestAppContext| {
        workspace.read_with(cx, |w, cx| {
            w.containers.read(cx).store.read(cx).unseen_problems()
        })
    };
    assert_eq!(unseen(cx), 1, "문제만 센다");
    click(window, Page::Activity.nav_id(), cx);
    assert_eq!(unseen(cx), 0, "활동 화면을 열면 본 것으로 친다");
    // 본 뒤 같은 문제가 되풀이되면(앞 줄에 합쳐져도) 다시 센다.
    click(window, Page::Containers.nav_id(), cx);
    backend.push_event_with("container", "die", &[("name", "web"), ("exitCode", "1")]);
    cx.run_until_parked();
    assert_eq!(unseen(cx), 1, "합쳐진 되풀이도 센다");
}

#[gpui_kit::test]
fn open_container_goes_to_the_containers_page(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_activity(&backend, cx);
    let (name, id) = workspace.read_with(cx, |w, cx| {
        let c = &w.containers.read(cx).store.read(cx).containers[0];
        (c.names.clone(), c.id.clone())
    });
    cx.update_window(window, |_, window, cx| {
        workspace.update(cx, |w, cx| w.open_container_by_name(&name, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
    workspace.read_with(cx, |w, _| assert_eq!(w.page, Page::Containers));
    let opened = workspace.read_with(cx, |w, cx| {
        w.containers
            .read(cx)
            .detail
            .as_ref()
            .map(|d| d.read(cx).id.clone())
    });
    assert_eq!(opened, Some(id), "그 컨테이너의 상세가 열린다");
}

#[gpui_kit::test]
fn right_click_copies_the_name(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_activity(&backend, cx);
    backend.push_event_with("container", "die", &[("name", "web"), ("exitCode", "1")]);
    cx.run_until_parked();
    let key = workspace.read_with(cx, |w, cx| {
        let store = w.containers.read(cx).store.read(cx);
        crate::activity_view::row_key(store.activity.back().expect("기록"))
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(crate::activity_view::activity_row_id(&key), cx);
    })
    .unwrap();
    cx.run_until_parked();
    // 이름 복사가 첫 항목이다.
    cx.update_window(window, |_, window, cx| {
        for key in ["down", "enter"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some("web"));
}
