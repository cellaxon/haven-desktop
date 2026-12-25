//! 이미지 새 버전 확인: 레지스트리 digest와 견주기, 결과별 문구, 받기.

use std::sync::{Arc, Mutex};

use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};
use wslc_core::registry::{Http, HttpResponse, UpdateCheck};

use super::fake::*;
use crate::image_updates::{update_pull_id, RegistryHttp, RowState};
use crate::images_view::UPDATES_ID;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::{Page, Workspace};

/// 저장소별로 정해 둔 digest를 HEAD에 돌려준다(토큰 없이). 받은 요청을 남긴다.
struct FakeRegistry {
    digests: Vec<(&'static str, &'static str)>,
    requests: Mutex<Vec<String>>,
}

impl Http for FakeRegistry {
    fn request(&self, method: &str, url: &str, _: &[(&str, &str)]) -> Result<HttpResponse, String> {
        self.requests
            .lock()
            .unwrap()
            .push(format!("{method} {url}"));
        let found = self.digests.iter().find(|(path, _)| url.contains(path));
        Ok(match found {
            Some((_, digest)) => HttpResponse {
                status: 200,
                headers: [("docker-content-digest".to_string(), digest.to_string())].into(),
                body: String::new(),
            },
            None => HttpResponse {
                status: 404,
                ..Default::default()
            },
        })
    }
}

fn mount(
    backend: Arc<FakeBackend>,
    registry: Arc<FakeRegistry>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(RegistryHttp(registry));
    });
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
    click(window, Page::Images.nav_id(), cx);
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
fn tags_are_compared_with_the_registry_and_new_ones_can_be_pulled(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.repo_digests.lock().unwrap().insert(
        "postgres:16-alpine".into(),
        vec!["postgres@sha256:old".into()],
    );
    let registry = Arc::new(FakeRegistry {
        digests: vec![("library/postgres/manifests/16-alpine", "sha256:new")],
        requests: Mutex::new(Vec::new()),
    });
    let (window, _workspace) = mount(backend.clone(), registry.clone(), cx);
    click(window, UPDATES_ID, cx);
    let view = cx
        .update(|cx| crate::image_updates::last_opened(cx))
        .expect("확인 창");
    let rows = view.read_with(cx, |v, _| v.rows.clone());
    assert_eq!(rows.len(), 1, "태그 없는 이미지는 빼고 확인한다: {rows:?}");
    assert_eq!(rows[0].0, "postgres:16-alpine");
    assert!(
        matches!(rows[0].1, RowState::Done(UpdateCheck::NewVersion { .. })),
        "{rows:?}"
    );
    assert_eq!(
        registry.requests.lock().unwrap().as_slice(),
        ["HEAD https://registry-1.docker.io/v2/library/postgres/manifests/16-alpine"]
    );

    click(window, update_pull_id("postgres:16-alpine"), cx);
    assert!(backend
        .image_calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c == "pull postgres:16-alpine"));
    let state = view.read_with(cx, |v, _| v.rows[0].1.clone());
    assert_eq!(state, RowState::Pulling);
}

#[gpui_kit::test]
fn built_or_loaded_images_are_explained(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let registry = Arc::new(FakeRegistry {
        digests: vec![],
        requests: Mutex::new(Vec::new()),
    });
    let (window, _workspace) = mount(backend, registry.clone(), cx);
    click(window, UPDATES_ID, cx);
    let view = cx
        .update(|cx| crate::image_updates::last_opened(cx))
        .expect("확인 창");
    let rows = view.read_with(cx, |v, _| v.rows.clone());
    assert_eq!(rows[0].1, RowState::Done(UpdateCheck::NotFromRegistry));
    assert!(
        registry.requests.lock().unwrap().is_empty(),
        "받은 기록이 없으면 묻지 않는다"
    );
}

#[gpui_kit::test]
fn a_finished_pull_is_checked_again_and_pull_all_goes_one_by_one(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.images.lock().unwrap().push(wslc_core::Image {
        id: "aaaaaaaaaaaa".into(),
        repository: "nginx".into(),
        tag: "1.27".into(),
        ..Default::default()
    });
    for (reference, repo) in [("postgres:16-alpine", "postgres"), ("nginx:1.27", "nginx")] {
        backend
            .repo_digests
            .lock()
            .unwrap()
            .insert(reference.into(), vec![format!("{repo}@sha256:old")]);
    }
    let registry = Arc::new(FakeRegistry {
        digests: vec![
            ("library/postgres/manifests/16-alpine", "sha256:new"),
            ("library/nginx/manifests/1.27", "sha256:new"),
        ],
        requests: Mutex::new(Vec::new()),
    });
    let (window, _workspace) = mount(backend.clone(), registry, cx);
    click(window, UPDATES_ID, cx);
    let view = cx
        .update(|cx| crate::image_updates::last_opened(cx))
        .expect("확인 창");
    click(window, crate::image_updates::UPDATES_PULL_ALL_ID, cx);
    let states = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, _| {
            v.rows.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>()
        })
    };
    // 받기는 한 번에 하나: 하나는 받는 중, 하나는 기다림.
    assert_eq!(states(cx), [RowState::Pulling, RowState::Queued]);
    // 첫 받기가 끝나면 레지스트리와 같아져 "최신"이 되고, 다음 것을 받기 시작한다.
    backend
        .repo_digests
        .lock()
        .unwrap()
        .insert("nginx:1.27".into(), vec!["nginx@sha256:new".into()]);
    backend.finish_pull("nginx:1.27", true);
    cx.run_until_parked();
    let calls = backend.image_calls.lock().unwrap().clone();
    assert_eq!(
        states(cx),
        [RowState::Done(UpdateCheck::UpToDate), RowState::Pulling],
        "{calls:?}"
    );
    // 실패는 줄에 남고, 다시 받을 수 있다.
    backend.finish_pull("postgres:16-alpine", false);
    cx.run_until_parked();
    assert!(
        matches!(states(cx)[1], RowState::PullFailed(_)),
        "{:?}",
        states(cx)
    );
    click(window, update_pull_id("postgres:16-alpine"), cx);
    assert_eq!(states(cx)[1], RowState::Pulling);
}

/// 받을 것이 둘 있는 확인 창을 연다.
fn two_changed(
    cx: &mut TestAppContext,
) -> (
    Arc<FakeBackend>,
    AnyWindowHandle,
    Entity<Workspace>,
    Entity<crate::image_updates::UpdatesView>,
) {
    let backend = FakeBackend::with_samples();
    backend.images.lock().unwrap().push(wslc_core::Image {
        id: "aaaaaaaaaaaa".into(),
        repository: "nginx".into(),
        tag: "1.27".into(),
        ..Default::default()
    });
    for (reference, repo) in [("postgres:16-alpine", "postgres"), ("nginx:1.27", "nginx")] {
        backend
            .repo_digests
            .lock()
            .unwrap()
            .insert(reference.into(), vec![format!("{repo}@sha256:old")]);
    }
    let registry = Arc::new(FakeRegistry {
        digests: vec![
            ("library/postgres/manifests/16-alpine", "sha256:new"),
            ("library/nginx/manifests/1.27", "sha256:new"),
        ],
        requests: Mutex::new(Vec::new()),
    });
    let (window, workspace) = mount(backend.clone(), registry, cx);
    click(window, UPDATES_ID, cx);
    let view = cx
        .update(|cx| crate::image_updates::last_opened(cx))
        .expect("확인 창");
    (backend, window, workspace, view)
}

fn states_of(
    view: &Entity<crate::image_updates::UpdatesView>,
    cx: &mut TestAppContext,
) -> Vec<RowState> {
    view.read_with(cx, |v, _| v.rows.iter().map(|(_, s)| s.clone()).collect())
}

#[gpui_kit::test]
fn stopping_a_pull_stops_the_queue_and_checks_again(cx: &mut TestAppContext) {
    let (backend, window, workspace, view) = two_changed(cx);
    click(window, crate::image_updates::UPDATES_PULL_ALL_ID, cx);
    assert_eq!(states_of(&view, cx), [RowState::Pulling, RowState::Queued]);
    cx.update_window(window, |_, window, cx| {
        let images = workspace.read(cx).images.clone();
        images.update(cx, |v, cx| v.cancel_job(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    let states = states_of(&view, cx);
    assert!(
        states
            .iter()
            .all(|s| matches!(s, RowState::Done(UpdateCheck::NewVersion { .. }))),
        "멈추면 기다리던 것도 다시 '바뀜'으로: {states:?}"
    );
    let pulls = backend
        .image_calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.starts_with("pull "))
        .count();
    assert_eq!(pulls, 1, "멈춘 뒤 다음 것을 받지 않는다");
}

#[gpui_kit::test]
fn pull_all_waits_for_another_job_and_survives_closing(cx: &mut TestAppContext) {
    let (backend, window, workspace, view) = two_changed(cx);
    // 다른 받기가 먼저 돌고 있다.
    cx.update_window(window, |_, window, cx| {
        let images = workspace.read(cx).images.clone();
        images.update(cx, |v, cx| {
            v.queue_pulls(vec!["alpine:3.20".into()], window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    click(window, crate::image_updates::UPDATES_PULL_ALL_ID, cx);
    assert_eq!(states_of(&view, cx), [RowState::Queued, RowState::Queued]);
    // 확인 창을 닫아도 줄은 이미지 화면에 남는다.
    cx.update_window(window, |_, window, cx| window.close_dialog(cx))
        .unwrap();
    drop(view);
    cx.run_until_parked();
    backend.finish_pull("alpine:3.20", true);
    cx.run_until_parked();
    backend.finish_pull("nginx:1.27", true);
    cx.run_until_parked();
    let calls = backend.image_calls.lock().unwrap().clone();
    for reference in ["alpine:3.20", "nginx:1.27", "postgres:16-alpine"] {
        assert!(
            calls.iter().any(|c| *c == format!("pull {reference}")),
            "{reference}: {calls:?}"
        );
    }
}
