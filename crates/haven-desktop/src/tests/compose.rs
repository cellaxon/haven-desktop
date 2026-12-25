//! Compose 파일로 올리기·내리기.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::compose_view::COMPOSE_UP_ID;
use crate::container_list::ContainerList;
use crate::container_table::compose_down_id;
use crate::store::Store;

const COMPOSE: &str = r#"
services:
  web:
    image: nginx:1.27
    ports: ["8080:80"]
    depends_on: [db]
  db:
    image: postgres:16-alpine
    volumes: [data:/var/lib/postgresql/data]
volumes:
  data:
"#;

/// 임시 폴더 `shop`에 compose.yaml을 쓴다.
fn write_compose(text: &str) -> PathBuf {
    // 테스트가 나란히 돌므로 테스트마다 다른 폴더(스레드 번호)를 쓴다. 프로젝트 이름은 폴더 이름 shop.
    let dir = std::env::temp_dir()
        .join(format!(
            "haven-desktop-compose-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ))
        .join("shop");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("compose.yaml");
    std::fs::write(&file, text).unwrap();
    file
}

fn open(
    backend: &Arc<FakeBackend>,
    text: &str,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<ContainerList>, Entity<Store>) {
    let (window, view, store) = mount_list(backend.clone(), cx);
    let file = write_compose(text);
    let s = store.clone();
    cx.update_window(window, |_, window, cx| {
        crate::compose_view::open_file(s, file, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    (window, view, store)
}

fn click_in_dialog(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn dialog_open(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    use gpui_kit::component::WindowExt as _;
    cx.update_window(window, |_, window, cx| window.has_active_dialog(cx))
        .unwrap()
}

#[gpui_kit::test]
fn bring_up_creates_resources_then_services_in_order(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = open(&backend, COMPOSE, cx);
    assert!(dialog_open(window, cx), "미리 보기 대화 상자");
    assert!(
        backend.compose_calls.lock().unwrap().is_empty(),
        "누르기 전에는 실행하지 않는다"
    );

    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    let heads: Vec<String> = calls
        .iter()
        .map(|c| c.split_whitespace().take(2).collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(
        heads,
        [
            "network create",
            "volume create",
            "run --detach",
            "run --detach"
        ],
        "{calls:#?}"
    );
    assert!(calls[2].contains("--name shop-db-1"), "db가 먼저");
    assert!(calls[3].contains("--name shop-web-1"));
    assert!(calls[3].contains("--network shop_default --network-alias web"));

    // 목록이 새로 읽혀 프로젝트 묶음에 내리기 버튼이 생긴다.
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(window.try_find(compose_down_id("shop")).is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn bringing_up_again_skips_what_exists(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = open(&backend, COMPOSE, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    backend.compose_calls.lock().unwrap().clear();
    // web만 멈춘 상태에서 다시 올린다.
    backend.set_state_by_name("shop-web-1", "exited");
    backend.volumes.lock().unwrap().push(wslc_core::Volume {
        name: "shop_data".into(),
        ..Default::default()
    });
    let file = write_compose(COMPOSE);
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
        crate::compose_view::open_file(store.clone(), file, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    assert_eq!(
        *backend.compose_calls.lock().unwrap(),
        ["start shop-web-1"],
        "네트워크·볼륨·실행 중인 db는 건너뛰고 멈춘 web만 시작"
    );
}
#[gpui_kit::test]
fn a_failed_step_stops_the_rest(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.compose_fail.lock().unwrap() = Some("shop-db-1".into());
    let (window, _view, _store) = open(&backend, COMPOSE, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(calls.last().unwrap().contains("shop-db-1"), "{calls:#?}");
    assert!(
        !calls.iter().any(|c| c.contains("shop-web-1")),
        "실패 뒤는 실행하지 않는다"
    );

    // 고친 뒤 다시 시도하면 이어서 올린다(대화 상자를 닫지 않고).
    *backend.compose_fail.lock().unwrap() = None;
    click_in_dialog(window, crate::compose_view::COMPOSE_RETRY_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|c| c.contains("--name shop-web-1")),
        "{calls:#?}"
    );
}

#[gpui_kit::test]
fn take_down_keeps_going_after_an_error(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = open(&backend, COMPOSE, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    backend.compose_calls.lock().unwrap().clear();
    *backend.compose_fail.lock().unwrap() = Some("remove shop-web-1".into());
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
        window.render_frame(cx);
        window.click(compose_down_id("shop"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    click_in_dialog(window, "ok", cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        calls.contains(&"remove shop-db-1".to_string()),
        "{calls:#?}"
    );
    assert!(calls.contains(&"network remove shop_default".to_string()));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("notification").is_some(),
            "실패는 모아 알린다"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn take_down_stops_removes_and_drops_project_networks(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    // 사용자가 따로 만든 네트워크는 건드리지 않는다.
    backend.networks.lock().unwrap().push(wslc_core::Network {
        name: "mine".into(),
        ..Default::default()
    });
    let (window, _view, store) = open(&backend, COMPOSE, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    backend.compose_calls.lock().unwrap().clear();
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
        window.render_frame(cx);
        window.click(compose_down_id("shop"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    click_in_dialog(window, "ok", cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(calls.contains(&"stop shop-web-1".to_string()), "{calls:#?}");
    assert!(calls.contains(&"remove shop-db-1".to_string()));
    assert!(calls.contains(&"network remove shop_default".to_string()));
    assert!(!calls.iter().any(|c| c.contains("mine")));
    assert!(
        !calls.iter().any(|c| c.starts_with("volume")),
        "볼륨은 남긴다"
    );
}

#[gpui_kit::test]
fn an_unusable_file_is_reported(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    // image도 build도 없는 서비스.
    let (window, _view, _store) = open(&backend, "services:\n  a:\n    command: x\n", cx);
    assert!(!dialog_open(window, cx));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some());
    })
    .unwrap();
}

const HEALTHY: &str = r#"
services:
  web:
    image: nginx:1.27
    depends_on:
      db:
        condition: service_healthy
      migrate:
        condition: service_completed_successfully
  db:
    image: postgres:16-alpine
    healthcheck:
      test: ["CMD", "pg_isready"]
  migrate:
    image: alpine:3.20
"#;

#[gpui_kit::test]
fn web_starts_after_db_is_healthy_and_migrate_finished(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend
        .health_on_run
        .lock()
        .unwrap()
        .insert("shop-db-1".into(), "healthy".into());
    backend
        .exit_on_run
        .lock()
        .unwrap()
        .insert("shop-migrate-1".into(), "Exited (0) 1 second ago".into());
    let (window, _view, _store) = open(&backend, HEALTHY, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        calls.last().unwrap().contains("--name shop-web-1"),
        "대기를 통과해 web까지 올린다: {calls:#?}"
    );
}

#[gpui_kit::test]
fn an_unhealthy_dependency_stops_the_rest(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend
        .health_on_run
        .lock()
        .unwrap()
        .insert("shop-db-1".into(), "unhealthy".into());
    backend
        .exit_on_run
        .lock()
        .unwrap()
        .insert("shop-migrate-1".into(), "Exited (0) 1 second ago".into());
    let (window, _view, _store) = open(&backend, HEALTHY, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        !calls.iter().any(|c| c.contains("shop-web-1")),
        "db가 비정상이면 web은 띄우지 않는다: {calls:#?}"
    );
    assert!(
        window_has(window, crate::compose_view::COMPOSE_RETRY_ID, cx),
        "실패 뒤 다시 시도할 수 있다"
    );
}

#[gpui_kit::test]
fn a_failed_one_shot_service_stops_the_rest(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend
        .health_on_run
        .lock()
        .unwrap()
        .insert("shop-db-1".into(), "healthy".into());
    backend
        .exit_on_run
        .lock()
        .unwrap()
        .insert("shop-migrate-1".into(), "Exited (1) 1 second ago".into());
    let (window, _view, _store) = open(&backend, HEALTHY, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        !calls.iter().any(|c| c.contains("shop-web-1")),
        "{calls:#?}"
    );
}

#[test]
fn wait_checks_follow_health_and_exit_codes() {
    use std::time::Duration;
    use wslc_core::compose::{check_wait, Wait, WaitCheck, NO_HEALTH_GRACE};
    let c = |health: &str, state: &str, status: &str| wslc_core::Container {
        names: "p-a-1".into(),
        health_status: health.into(),
        state: state.into(),
        status: status.into(),
        ..Default::default()
    };
    let zero = Duration::ZERO;
    let check = |c: wslc_core::Container, wait, elapsed| check_wait(&[c], "p-a-1", wait, elapsed);
    assert_eq!(
        check(c("starting", "running", "Up"), Wait::Healthy, zero),
        WaitCheck::NotYet("starting".into())
    );
    assert_eq!(
        check(c("healthy", "running", "Up"), Wait::Healthy, zero),
        WaitCheck::Ready
    );
    assert!(matches!(
        check(c("unhealthy", "running", "Up"), Wait::Healthy, zero),
        WaitCheck::Failed(_)
    ));
    // 검사가 없으면 잠깐은 기다리고(아직 안 알렸을 수 있다), 그 뒤엔 포기한다.
    assert!(matches!(
        check(c("", "running", "Up"), Wait::Healthy, zero),
        WaitCheck::NotYet(_)
    ));
    assert!(matches!(
        check(c("", "running", "Up"), Wait::Healthy, NO_HEALTH_GRACE),
        WaitCheck::Failed(_)
    ));
    assert!(matches!(
        check(
            c("starting", "exited", "Exited (1) now"),
            Wait::Healthy,
            zero
        ),
        WaitCheck::Failed(_)
    ));
    assert!(matches!(
        check(c("", "created", "Created"), Wait::Completed, zero),
        WaitCheck::NotYet(_)
    ));
    assert_eq!(
        check(c("", "exited", "Exited (0) now"), Wait::Completed, zero),
        WaitCheck::Ready
    );
    assert!(matches!(
        check(c("", "exited", "Exited (2) now"), Wait::Completed, zero),
        WaitCheck::Failed(_)
    ));
    assert!(matches!(
        check_wait(&[], "p-a-1", Wait::Completed, zero),
        WaitCheck::Failed(_)
    ));
}

#[gpui_kit::test]
fn waiting_shows_progress_until_the_dependency_is_healthy(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend
        .health_on_run
        .lock()
        .unwrap()
        .insert("shop-db-1".into(), "starting".into());
    backend
        .exit_on_run
        .lock()
        .unwrap()
        .insert("shop-migrate-1".into(), "Exited (0) 1 second ago".into());
    let (window, _view, _store) = open(&backend, HEALTHY, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    assert!(
        !backend
            .compose_calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.contains("shop-web-1")),
        "아직 starting이면 web을 띄우지 않는다"
    );
    // 정상이 되면 다음 확인에서 넘어간다.
    backend.set_health_by_name("shop-db-1", "healthy");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    assert!(backend
        .compose_calls
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .contains("--name shop-web-1"));
}

#[gpui_kit::test]
fn closing_the_dialog_does_not_leave_the_project_half_up(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend
        .health_on_run
        .lock()
        .unwrap()
        .insert("shop-db-1".into(), "starting".into());
    backend
        .exit_on_run
        .lock()
        .unwrap()
        .insert("shop-migrate-1".into(), "Exited (0) 1 second ago".into());
    let (window, _view, _store) = open(&backend, HEALTHY, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
    })
    .unwrap();
    cx.run_until_parked();
    backend.set_health_by_name("shop-db-1", "healthy");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    assert!(
        backend
            .compose_calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.contains("--name shop-web-1")),
        "닫아도 끝까지 올린다"
    );
    assert!(window_has(window, "notification", cx), "결과를 알린다");
}
const PROFILES: &str = r#"
services:
  web:
    image: nginx:1.27
  adminer:
    image: adminer:4
    profiles: [tools]
"#;

#[gpui_kit::test]
fn a_profile_can_be_turned_on_in_the_preview(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, _store) = open(&backend, PROFILES, cx);
    click_in_dialog(window, "compose-profile-tools", cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|c| c.contains("--name shop-adminer-1")),
        "{calls:#?}"
    );
    assert!(calls.iter().any(|c| c.contains("--name shop-web-1")));
}

#[gpui_kit::test]
fn profiles_are_off_by_default(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, _store) = open(&backend, PROFILES, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(!calls.iter().any(|c| c.contains("adminer")), "{calls:#?}");
}

#[gpui_kit::test]
fn restart_restarts_dependencies_first(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = open(&backend, COMPOSE, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    backend.compose_calls.lock().unwrap().clear();
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
        window.render_frame(cx);
        window.click(crate::container_table::compose_restart_id("shop"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        *backend.compose_calls.lock().unwrap(),
        ["restart shop-db-1", "restart shop-web-1"]
    );
}

fn window_has(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

#[gpui_kit::test]
fn a_profile_that_cannot_be_used_is_turned_back(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let text =
        "services:\n  web:\n    image: nginx:1.27\n  tool:\n    command: x\n    profiles: [tools]\n";
    let (window, _view, _store) = open(&backend, text, cx);
    click_in_dialog(window, "compose-profile-tools", cx);
    assert!(
        window_has(window, crate::compose_view::COMPOSE_PROFILE_ERROR_ID, cx),
        "까닭을 보인다"
    );
    // 계획은 그대로라 올리기는 web만.
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|c| c.contains("--name shop-web-1")),
        "{calls:#?}"
    );
    assert!(!calls.iter().any(|c| c.contains("tool")));
}

#[gpui_kit::test]
fn reopening_turns_on_profiles_of_running_services_only(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let text = "services:\n  web:\n    image: nginx:1.27\n  adminer:\n    image: adminer:4\n    profiles: [tools]\n  bench:\n    image: alpine:3.20\n    profiles: [bench]\n";
    let (window, _view, store) = open(&backend, text, cx);
    click_in_dialog(window, "compose-profile-tools", cx);
    click_in_dialog(window, "compose-profile-bench", cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    // bench는 한 번 돌고 끝났다.
    backend.set_state_by_name("shop-bench-1", "exited");
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    let file = write_compose(text);
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
        crate::compose_view::open_file(store.clone(), file, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    backend.compose_calls.lock().unwrap().clear();
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        !calls.iter().any(|c| c.contains("bench")),
        "끝난 bench의 프로필은 켜지 않는다: {calls:#?}"
    );
}

#[gpui_kit::test]
fn restart_skips_services_that_finished_successfully(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend
        .health_on_run
        .lock()
        .unwrap()
        .insert("shop-db-1".into(), "healthy".into());
    backend
        .exit_on_run
        .lock()
        .unwrap()
        .insert("shop-migrate-1".into(), "Exited (0) 1 second ago".into());
    let (window, _view, store) = open(&backend, HEALTHY, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    backend.compose_calls.lock().unwrap().clear();
    cx.update_window(window, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
        window.render_frame(cx);
        window.click(crate::container_table::compose_restart_id("shop"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert_eq!(calls, ["restart shop-db-1", "restart shop-web-1"]);
    store.read_with(cx, |s, _| assert!(s.busy.is_empty(), "끝나면 버튼을 푼다"));
}

#[gpui_kit::test]
fn a_service_with_build_is_built_before_anything_starts(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let text = "services:\n  web:\n    build: .\n    ports: [\"8080:80\"]\n";
    let (window, _view, _store) = open(&backend, text, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    // 이미지(shop-web)가 없으므로 먼저 빌드한다. 빌드가 끝날 때까지 다른 단계는 기다린다.
    let builds: Vec<String> = backend
        .image_calls()
        .into_iter()
        .filter(|c| c.starts_with("build"))
        .collect();
    assert_eq!(builds.len(), 1, "{builds:?}");
    assert!(builds[0].contains("--tag shop-web"), "{}", builds[0]);
    assert!(backend.compose_calls.lock().unwrap().is_empty());

    backend.push_pull("#5 [2/3] RUN npm ci");
    backend.finish_pull("shop-web", true);
    cx.run_until_parked();
    let calls = backend.compose_calls.lock().unwrap().clone();
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("run --detach") && c.ends_with("shop-web")),
        "{calls:#?}"
    );
}

#[gpui_kit::test]
fn bringing_up_with_wslc_can_be_stopped_while_waiting(cx: &mut TestAppContext) {
    use crate::compose_view::{COMPOSE_RETRY_ID, COMPOSE_STOP_ID};
    let backend = FakeBackend::with_samples();
    backend
        .health_on_run
        .lock()
        .unwrap()
        .insert("shop-db-1".into(), "starting".into());
    backend
        .exit_on_run
        .lock()
        .unwrap()
        .insert("shop-migrate-1".into(), "Exited (0) 1 second ago".into());
    let (window, _view, _store) = open(&backend, HEALTHY, cx);
    click_in_dialog(window, COMPOSE_UP_ID, cx);
    let calls_before = backend.compose_calls.lock().unwrap().len();

    // db가 정상이 되기를 기다리는 동안 중단한다.
    click_in_dialog(window, COMPOSE_STOP_ID, cx);
    backend.set_health_by_name("shop-db-1", "healthy");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(
        backend.compose_calls.lock().unwrap().len(),
        calls_before,
        "중단한 뒤에는 남은 단계를 하지 않는다"
    );
    // 중단 단추는 사라지고 다시 시도할 수 있다(다시 올리면 이미 된 것은 건너뛴다).
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.within("dialog").try_find(COMPOSE_RETRY_ID).is_some());
        assert!(window.within("dialog").try_find(COMPOSE_STOP_ID).is_none());
    })
    .unwrap();
}
