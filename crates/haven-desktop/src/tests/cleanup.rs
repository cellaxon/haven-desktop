//! 사용량 화면의 정리 묶음: 고른 것만, 정해진 순서로, 볼륨은 기본으로 고르지 않음.

use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::cleanup::{cleanup_part_id, Part, CLEANUP_RUN_ID};
use crate::settings::AppSettings;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::usage_view::CLEANUP_OPEN_ID;
use crate::workspace::{Page, Workspace};

fn open_usage(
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
    click(window, Page::Usage.nav_id(), cx);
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

#[gpui_kit::test]
fn defaults_leave_data_alone(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_usage(&backend, cx);
    click(window, CLEANUP_OPEN_ID, cx);
    let view = cx
        .update(|cx| crate::cleanup::last_opened(cx))
        .expect("정리 창");
    let chosen = view.read_with(cx, |v, _| v.chosen.clone());
    assert!(chosen.contains(&Part::StoppedContainers));
    assert!(chosen.contains(&Part::DanglingImages));
    assert!(
        !chosen.contains(&Part::AnonymousVolumes),
        "볼륨은 고르지 않는다"
    );
    assert!(
        !chosen.contains(&Part::UnusedImages),
        "태그 있는 이미지는 고르지 않는다"
    );
    click(window, CLEANUP_RUN_ID, cx);
    assert!(backend.calls().contains(&"prune".to_string()));
    assert!(backend
        .image_calls
        .lock()
        .unwrap()
        .contains(&"image prune all=false".to_string()));
    let resources = backend.resource_calls();
    assert!(
        resources.contains(&"network prune".to_string()),
        "{resources:?}"
    );
    assert!(!resources.iter().any(|c| c.starts_with("volume prune")));
}

#[gpui_kit::test]
fn all_images_and_volumes_only_when_chosen(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_usage(&backend, cx);
    click(window, CLEANUP_OPEN_ID, cx);
    click(window, cleanup_part_id(Part::UnusedImages), cx);
    click(window, cleanup_part_id(Part::AnonymousVolumes), cx);
    click(window, cleanup_part_id(Part::StoppedContainers), cx);
    // 데이터를 지우는 것을 골랐으므로 첫 누름은 확인만.
    click(window, CLEANUP_RUN_ID, cx);
    assert!(backend
        .image_calls
        .lock()
        .unwrap()
        .iter()
        .all(|c| !c.starts_with("image prune")));
    click(window, CLEANUP_RUN_ID, cx);
    assert!(
        !backend.calls().contains(&"prune".to_string()),
        "끈 것은 하지 않는다"
    );
    // 모든 이미지를 고르면 태그 없는 이미지 정리를 따로 하지 않는다.
    assert_eq!(
        backend
            .image_calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("image prune"))
            .collect::<Vec<_>>(),
        ["image prune all=true"]
    );
    assert!(backend
        .resource_calls()
        .contains(&"volume prune all=false".to_string()));
}
