//! 3단계: 이미지 화면(목록, 받기, 삭제, 정리, 태그, 실행).

use std::sync::Arc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::images_view::{
    image_remove_id, image_run_id, image_tag_id, IMAGES_FILTER_ID, IMAGE_PRUNE_ID, PULL_CANCEL_ID,
    PULL_ID, PULL_INPUT_ID, PULL_PROGRESS_ID, SELECTED_BAR_ID, TAG_INPUT_ID, TAG_SUBMIT_ID,
};
use crate::run_form::{
    RUN_ADVANCED_ID, RUN_ENV_ID, RUN_ERROR_ID, RUN_INTERACTIVE_ID, RUN_MEMORY_ID, RUN_NAME_ID,
    RUN_PORTS_ID, RUN_SUBMIT_ID, RUN_TAB_RESOURCES_ID, RUN_VOLUMES_ID,
};
use crate::shell::{AppConfig, Shell, ShellState};
use crate::ui::CONFIRM_OPTION_ID;
use crate::workspace::{Page, Workspace};

const POSTGRES: &str = "c3d4e5f6a7b8";
const DANGLING: &str = "d4e5f6a7b8c9";

fn mount(
    backend: Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.update(gpui_kit::init);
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

fn type_into(window: AnyWindowHandle, id: &'static str, text: &str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.input(text, cx);
    })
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

fn in_dialog(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn open_images(
    backend: &Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    let (window, workspace) = mount(backend.clone(), cx);
    click(window, Page::Images.nav_id(), cx);
    (window, workspace)
}

#[gpui_kit::test]
fn images_are_read_at_startup_and_not_again_on_open(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = mount(backend.clone(), cx);
    // 사이드바 개수를 위해 화면을 열기 전에 한 번 읽는다.
    assert_eq!(backend.image_calls(), ["images"]);

    click(window, Page::Images.nav_id(), cx);
    assert_eq!(backend.image_calls(), ["images"]);
    let count = workspace.read_with(cx, |w, cx| w.image_store.read(cx).items.len());
    assert_eq!(count, 2);
    assert!(has(window, image_run_id(POSTGRES), cx));
}

#[gpui_kit::test]
fn image_events_refresh_the_list(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, _workspace) = open_images(&backend, cx);
    backend.push_event("image", "pull", "nginx:latest");
    cx.run_until_parked();
    let reads = backend
        .image_calls()
        .iter()
        .filter(|c| *c == "images")
        .count();
    assert_eq!(reads, 2);
}

#[gpui_kit::test]
fn pull_shows_progress_then_refreshes(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);

    type_into(window, PULL_INPUT_ID, "nginx:1.27", cx);
    click(window, PULL_ID, cx);
    assert!(backend
        .image_calls()
        .contains(&"pull nginx:1.27".to_string()));
    assert!(has(window, PULL_PROGRESS_ID, cx));

    backend.push_pull("1.27: Pulling from library/nginx");
    backend.push_pull("a1b2c3d4e5f6: Pulling fs layer");
    backend.push_pull("b2c3d4e5f6a7: Pulling fs layer");
    backend.push_pull("a1b2c3d4e5f6: Pull complete");
    cx.run_until_parked();
    let done = workspace.read_with(cx, |w, cx| {
        w.images
            .read(cx)
            .pulling()
            .map(|p| (p.layers.len(), p.completed_layers()))
    });
    assert_eq!(done, Some((2, 1)));

    backend.finish_pull("nginx:1.27", true);
    cx.run_until_parked();
    assert!(!has(window, PULL_PROGRESS_ID, cx));
    assert!(has(window, "notification", cx));
    let refs: Vec<String> = workspace.read_with(cx, |w, cx| {
        w.image_store
            .read(cx)
            .items
            .iter()
            .map(|i| i.reference())
            .collect()
    });
    assert!(refs.contains(&"nginx:1.27".to_string()), "{refs:?}");
}

#[gpui_kit::test]
fn pull_refuses_references_that_look_like_options(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    type_into(window, PULL_INPUT_ID, "--all-tags", cx);
    click(window, PULL_ID, cx);
    assert!(!backend.image_calls().iter().any(|c| c.starts_with("pull")));
    assert!(has(window, "notification", cx));
}

#[gpui_kit::test]
fn cancelling_a_pull_stops_the_process(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    type_into(window, PULL_INPUT_ID, "nginx", cx);
    click(window, PULL_ID, cx);
    assert!(!backend.pull_receiver_dropped());

    click(window, PULL_CANCEL_ID, cx);
    assert!(
        backend.pull_receiver_dropped(),
        "중지하면 스트림을 버려야 함"
    );
    assert!(!has(window, PULL_PROGRESS_ID, cx));
}

#[gpui_kit::test]
fn removing_an_unused_image_does_not_force(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    click(window, image_remove_id(DANGLING), cx);
    assert!(dialog_open(window, cx));
    in_dialog(window, "ok", cx);
    assert!(backend
        .image_calls()
        .contains(&format!("rmi {DANGLING} force=false")));
}

#[gpui_kit::test]
fn removing_an_image_in_use_needs_the_force_option(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    click(window, image_remove_id(POSTGRES), cx);
    in_dialog(window, CONFIRM_OPTION_ID, cx);
    in_dialog(window, "ok", cx);
    // 태그가 있는 이미지는 참조로 지운다.
    assert!(backend
        .image_calls()
        .contains(&"rmi postgres:16-alpine force=true".to_string()));
}

#[gpui_kit::test]
fn prune_only_removes_dangling_images_by_default(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    click(window, IMAGE_PRUNE_ID, cx);
    in_dialog(window, "ok", cx);
    assert!(backend
        .image_calls()
        .contains(&"image prune all=false".to_string()));
}

#[gpui_kit::test]
fn tag_dialog_adds_a_tag(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    click(window, image_tag_id(POSTGRES), cx);
    type_into(window, TAG_INPUT_ID, "myrepo/pg:1", cx);
    in_dialog(window, TAG_SUBMIT_ID, cx);
    assert!(backend
        .image_calls()
        .contains(&"tag postgres:16-alpine myrepo/pg:1".to_string()));
    assert!(!dialog_open(window, cx));
}

#[gpui_kit::test]
fn run_dialog_keeps_open_on_invalid_input_then_runs(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_images(&backend, cx);
    click(window, image_run_id(POSTGRES), cx);
    assert!(dialog_open(window, cx));

    // 옵션처럼 보이는 이름은 거부하고 대화 상자를 닫지 않는다.
    type_into(window, RUN_NAME_ID, "-bad", cx);
    in_dialog(window, RUN_SUBMIT_ID, cx);
    assert!(dialog_open(window, cx));
    assert!(has(window, RUN_ERROR_ID, cx));
    assert!(backend.runs.lock().unwrap().is_empty());

    // 고치고 다시 실행.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(RUN_NAME_ID, cx);
        for _ in 0..4 {
            window.press("backspace", cx);
        }
        window.input("web1", cx);
    })
    .unwrap();
    cx.run_until_parked();
    in_dialog(window, RUN_SUBMIT_ID, cx);
    assert!(!dialog_open(window, cx));

    let runs = backend.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].image, "postgres:16-alpine");
    assert_eq!(runs[0].name.as_deref(), Some("web1"));
    // 컨테이너 목록도 다시 읽어 새 컨테이너가 보인다.
    let names: Vec<String> = workspace.read_with(cx, |w, cx| {
        w.containers
            .read(cx)
            .store
            .read(cx)
            .containers
            .iter()
            .map(|c| c.names.clone())
            .collect()
    });
    assert!(names.contains(&"web1".to_string()), "{names:?}");
}

#[gpui_kit::test]
fn run_dialog_offers_the_restart_policies_wslc_accepts(cx: &mut TestAppContext) {
    use wslc_core::{RestartPolicy, Version};
    let unless_stopped = crate::run_form::restart_id(RestartPolicy::UnlessStopped);
    let on_failure = crate::run_form::restart_id(RestartPolicy::OnFailure(0));

    // 3.1.0 전의 wslc는 안 함과 항상만 받는다.
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    cx.update(|cx| crate::shell::set_wslc_version(Version([3, 0, 5, 0]), cx));
    click(window, image_run_id(POSTGRES), cx);
    assert!(has(
        window,
        crate::run_form::restart_id(RestartPolicy::Always),
        cx
    ));
    assert!(!has(window, unless_stopped, cx));
    assert!(!has(window, on_failure, cx));
    cx.update_window(window, |_, window, cx| window.close_all_dialogs(cx))
        .unwrap();
    cx.run_until_parked();

    cx.update(|cx| crate::shell::set_wslc_version(Version([3, 1, 0, 0]), cx));
    click(window, image_run_id(POSTGRES), cx);
    assert!(has(window, on_failure, cx));
    in_dialog(window, unless_stopped, cx);
    in_dialog(window, RUN_SUBMIT_ID, cx);
    let runs = backend.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].restart, RestartPolicy::UnlessStopped);
}

#[gpui_kit::test]
fn run_dialog_multiline_fields_can_be_targeted_by_id(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    click(window, image_run_id(POSTGRES), cx);
    type_into(window, RUN_PORTS_ID, "18080:80", cx);
    type_into(window, RUN_ENV_ID, "TZ=UTC", cx);
    type_into(window, RUN_VOLUMES_ID, "data:/data", cx);
    in_dialog(window, RUN_SUBMIT_ID, cx);
    let runs = backend.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].ports.len(), 1);
    assert_eq!(runs[0].env, ["TZ=UTC"]);
    assert_eq!(runs[0].volumes.len(), 1);
}

#[gpui_kit::test]
fn run_dialog_passes_advanced_options(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    click(window, image_run_id(POSTGRES), cx);
    // 기본 탭에서는 자원·네트워크 / 고급 칸이 숨어 있다가 탭을 고르면 보인다.
    assert!(!has(window, RUN_MEMORY_ID, cx));
    in_dialog(window, RUN_TAB_RESOURCES_ID, cx);
    assert!(has(window, RUN_MEMORY_ID, cx));
    in_dialog(window, RUN_ADVANCED_ID, cx);
    assert!(has(window, RUN_INTERACTIVE_ID, cx));
    in_dialog(window, RUN_TAB_RESOURCES_ID, cx);

    // 틀린 값은 거부하고 닫지 않는다.
    type_into(window, RUN_MEMORY_ID, "lots", cx);
    in_dialog(window, RUN_SUBMIT_ID, cx);
    assert!(dialog_open(window, cx));
    assert!(has(window, RUN_ERROR_ID, cx));

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(RUN_MEMORY_ID, cx);
        for _ in 0..4 {
            window.press("backspace", cx);
        }
        window.input("512M", cx);
    })
    .unwrap();
    cx.run_until_parked();
    in_dialog(window, RUN_SUBMIT_ID, cx);
    assert!(!dialog_open(window, cx));
    let runs = backend.runs.lock().unwrap().clone();
    assert_eq!(runs[0].advanced.memory.as_deref(), Some("512m"));
}

/// 사이드바의 이미지·볼륨·네트워크 개수는 화면을 열지 않아도 주기적으로 맞춰진다.
/// 이벤트가 빠져도(예: 실시간 연결이 놓친 변화) 다음 주기에 다시 읽는다.
#[gpui_kit::test]
fn sidebar_resource_counts_are_read_at_startup_and_refreshed_periodically(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (_window, workspace) = mount(backend.clone(), cx);
    let reads = |backend: &FakeBackend| {
        let calls = backend.resource_calls();
        (
            backend
                .image_calls()
                .iter()
                .filter(|c| *c == "images")
                .count(),
            calls.iter().filter(|c| *c == "volume ls").count(),
            calls.iter().filter(|c| *c == "network ls").count(),
        )
    };
    assert_eq!(reads(&backend), (1, 1, 1));
    workspace.read_with(cx, |w, cx| {
        assert!(w.image_store.read(cx).loaded);
        assert!(w.volume_store.read(cx).loaded);
        assert!(w.network_store.read(cx).loaded);
    });

    cx.executor().advance_clock(crate::store::FRESHEN_INTERVAL);
    cx.run_until_parked();
    assert_eq!(reads(&backend), (2, 2, 2));
}

#[gpui_kit::test]
fn images_filter_narrows_rows(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_images(&backend, cx);
    assert!(has(window, image_remove_id(POSTGRES), cx));
    assert!(has(window, image_remove_id(DANGLING), cx));

    // 첫 줄(태그 없는 이미지)을 고른 뒤 postgres로 거르면 선택 막대도 함께 사라진다.
    click(window, ("table-cell", 1u64), cx);
    assert!(has(window, SELECTED_BAR_ID, cx));

    type_into(window, IMAGES_FILTER_ID, "postgres", cx);
    assert!(has(window, image_remove_id(POSTGRES), cx));
    assert!(!has(window, image_remove_id(DANGLING), cx));
    assert!(!has(window, SELECTED_BAR_ID, cx));
}
