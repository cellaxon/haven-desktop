//! wslc와 배포판 Docker Engine을 함께 보이기: 엔진 접두어, 동작이 제 엔진으로 가는지, 기본 네트워크.

use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};
use wslc_core::engine::{qualify, Multi};
use wslc_core::Backend;

use super::fake::*;
use crate::container_list::{ContainerList, ListOptions};
use crate::networks_view::NETWORK_PREFIX;
use crate::resource_table::check_id;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::store::{Action, Store, DEBOUNCE};
use crate::workspace::{Page, Workspace};

const D: &str = "Ubuntu-24.04";

fn engines() -> (Arc<FakeBackend>, Arc<FakeBackend>, Arc<Multi>) {
    let wslc = FakeBackend::with_samples();
    let docker = FakeBackend::with_samples();
    let multi = Arc::new(Multi::new(wslc.clone()));
    multi.set_dockers(vec![(D.into(), docker.clone() as Arc<dyn Backend>)]);
    (wslc, docker, multi)
}

fn mount_list(backend: Arc<Multi>, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Store>) {
    cx.update(gpui_kit::init);
    let (window, view) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            let store = cx.new(|cx| Store::new(backend, POLL, cx));
            cx.new(|cx| ContainerList::new(store, "wslc test", ListOptions::default(), window, cx))
        })
    });
    cx.run_until_parked();
    let store = view.read_with(cx, |view, _| view.store.clone());
    (window, store)
}

fn mount_shell(
    backend: Arc<Multi>,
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
        ShellState::Ready(w) => w.clone(),
        _ => panic!("준비 상태여야 함"),
    });
    (window, workspace)
}

#[gpui_kit::test]
fn docker_containers_sit_beside_wslc_ones_and_actions_reach_their_engine(cx: &mut TestAppContext) {
    let (wslc, docker, multi) = engines();
    let (_window, store) = mount_list(multi, cx);
    let docker_app = qualify(D, APP);
    store.read_with(cx, |store, _| {
        // 두 엔진에 같은 이름·ID가 있어도 섞이지 않는다.
        assert_eq!(store.containers.len(), 6);
        assert!(store.container(APP).is_some());
        assert!(store.container(&docker_app).is_some());
        assert_eq!(store.display_name(APP), "shop-api");
        assert_eq!(store.display_name(&docker_app), "shop-api · Ubuntu-24.04");
    });

    store.update(cx, |store, cx| {
        store.run_action(Action::Start, vec![docker_app.clone()], cx)
    });
    cx.run_until_parked();
    assert!(
        docker.calls().contains(&format!("start {APP}")),
        "Docker 엔진에 접두어 없는 ID로: {:?}",
        docker.calls()
    );
    assert!(!wslc.calls().iter().any(|c| c.starts_with("start")));
    cx.executor().advance_clock(DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(state_of(&store, &docker_app, cx), "running");
    assert_eq!(state_of(&store, APP, cx), "exited");
}

#[gpui_kit::test]
fn repeated_health_results_do_not_reread_the_list(cx: &mut TestAppContext) {
    let (_wslc, docker, multi) = engines();
    docker.set_health(APP, "healthy");
    let (_window, _store) = mount_list(multi, cx);
    let before = docker.list_calls();

    // Docker는 검사할 때마다 결과를 보낸다. 값이 같으면 다시 읽지 않는다.
    docker.push_event("container", "health_status: healthy", APP);
    cx.run_until_parked();
    cx.executor().advance_clock(DEBOUNCE * 2);
    cx.run_until_parked();
    assert_eq!(docker.list_calls(), before);

    docker.set_health(APP, "unhealthy");
    docker.push_event("container", "health_status: unhealthy", APP);
    cx.run_until_parked();
    cx.executor().advance_clock(DEBOUNCE * 2);
    cx.run_until_parked();
    assert_eq!(docker.list_calls(), before + 1);
}

#[gpui_kit::test]
fn docker_built_in_networks_cannot_be_selected(cx: &mut TestAppContext) {
    let (_wslc, _docker, multi) = engines();
    let (window, workspace) = mount_shell(multi, cx);
    cx.update_window(window, |_, w, cx| w.click(Page::Networks.nav_id(), cx))
        .unwrap();
    cx.run_until_parked();
    let bridge = qualify(D, "bridge");
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click(check_id(NETWORK_PREFIX, &bridge), cx)
    })
    .unwrap();
    cx.run_until_parked();
    let found = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.try_find(crate::bulk::bar_id(NETWORK_PREFIX)).is_some()
        })
        .unwrap();
    assert!(!found, "Docker의 bridge도 기본 네트워크라 고를 수 없다");
    let _ = workspace;
}

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click(id, cx)
    })
    .unwrap();
    cx.run_until_parked();
}

fn in_dialog(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.within("dialog").click(id, cx)
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_into(window: AnyWindowHandle, id: &'static str, text: &str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click(id, cx);
        w.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 엔진 전역까지 둔 앱(만들 곳 고르기가 보인다).
fn mount_with_engines(
    multi: Arc<Multi>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.update(|cx| crate::engines::install(multi.clone(), cx));
    mount_shell(multi, cx)
}

#[gpui_kit::test]
fn a_volume_is_created_in_the_chosen_engine(cx: &mut TestAppContext) {
    use crate::volumes_view::{VOLUME_CREATE_ID, VOLUME_NAME_ID, VOLUME_SUBMIT_ID};
    let (wslc, docker, multi) = engines();
    let (window, _) = mount_with_engines(multi, cx);
    click(window, Page::Volumes.nav_id(), cx);
    click(window, VOLUME_CREATE_ID, cx);
    in_dialog(window, crate::engines::choice_id("volume", Some(D)), cx);
    type_into(window, VOLUME_NAME_ID, "cache", cx);
    in_dialog(window, VOLUME_SUBMIT_ID, cx);
    assert!(
        docker
            .resource_calls()
            .iter()
            .any(|c| c.starts_with("volume create") && c.ends_with("cache")),
        "{:?}",
        docker.resource_calls()
    );
    assert!(!wslc
        .resource_calls()
        .iter()
        .any(|c| c.starts_with("volume create")));
}

#[gpui_kit::test]
fn a_pull_goes_to_the_chosen_engine_and_wslc_stays_the_default(cx: &mut TestAppContext) {
    use crate::images_view::{PULL_ID, PULL_INPUT_ID};
    let (wslc, docker, multi) = engines();
    let (window, _) = mount_with_engines(multi, cx);
    click(window, Page::Images.nav_id(), cx);
    type_into(window, PULL_INPUT_ID, "nginx:1.27", cx);
    click(window, PULL_ID, cx);
    assert_eq!(pulls(&wslc), ["pull nginx:1.27"]);
    wslc.finish_pull("nginx:1.27", true);
    cx.run_until_parked();

    click(window, crate::engines::choice_id("images", Some(D)), cx);
    click(window, PULL_ID, cx);
    assert_eq!(pulls(&docker), ["pull nginx:1.27"]);
    assert_eq!(pulls(&wslc).len(), 1);
}

fn pulls(backend: &FakeBackend) -> Vec<String> {
    backend
        .image_calls()
        .into_iter()
        .filter(|c| c.starts_with("pull"))
        .collect()
}

#[gpui_kit::test]
fn a_target_turned_off_later_falls_back_to_wslc(cx: &mut TestAppContext) {
    use crate::images_view::{PULL_ID, PULL_INPUT_ID};
    let (wslc, docker, multi) = engines();
    let (window, workspace) = mount_with_engines(multi, cx);
    click(window, Page::Images.nav_id(), cx);
    // 고른 배포판을 그 뒤 설정에서 끈 것처럼: 켜 둔 목록에 없는 이름.
    let images = workspace.read_with(cx, |w, cx| w.images.read(cx).images.clone());
    images.update(cx, |i, cx| i.set_target(Some("Gone".into()), cx));
    type_into(window, PULL_INPUT_ID, "nginx:1.27", cx);
    click(window, PULL_ID, cx);
    assert_eq!(pulls(&wslc), ["pull nginx:1.27"]);
    assert!(pulls(&docker).is_empty());
}

/// 배포판의 `docker compose`로 올리면 진행 줄이 바로 보이고, 중단하면 명령을 끝낸다.
#[gpui_kit::test]
fn docker_compose_up_shows_progress_and_can_be_stopped(cx: &mut TestAppContext) {
    use crate::compose_view::{ComposeView, RunState};
    let (_wslc, docker, multi) = engines();
    cx.update(|cx| crate::engines::install(multi.clone(), cx));
    let (_window, store) = mount_list(multi, cx);
    let dir = std::env::temp_dir()
        .join(format!(
            "haven-desktop-native-compose-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ))
        .join("shop");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("compose.yaml");
    std::fs::write(&file, "services:\n  web:\n    image: nginx:1.27\n").unwrap();
    let plan = wslc_core::compose::load(&file, &Default::default()).unwrap();
    let view = cx.new(|_| ComposeView::new(store, plan));

    let start = |view: &Entity<ComposeView>, cx: &mut TestAppContext| {
        view.update(cx, |v, cx| {
            v.set_target(Some(D.to_string()), cx);
            v.start(cx);
        });
        cx.run_until_parked();
    };
    start(&view, cx);
    let calls = docker.native_compose_calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].ends_with("up -d"), "{calls:?}");

    // 끝나기 전에 진행 줄이 보인다.
    docker.push_native_compose(" Image nginx:1.27 Pulling");
    docker.push_native_compose(" Container shop-web-1  Creating");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.state, RunState::Running);
        assert_eq!(
            v.native_output.iter().cloned().collect::<Vec<_>>(),
            [
                " Image nginx:1.27 Pulling",
                " Container shop-web-1  Creating"
            ]
        );
    });

    // 중단하면 스트림을 버려(프로세스를 끝내) 다시 시도할 수 있는 상태가 된다.
    view.update(cx, |v, cx| v.stop_native(cx));
    cx.run_until_parked();
    assert!(docker.native_compose_dropped());
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.state, RunState::Refused(m) if m.contains("중단")));
    });

    // 다시 올리면 새로 시작하고, 성공으로 끝난다.
    view.update(cx, |v, cx| v.retry(cx));
    cx.run_until_parked();
    assert_eq!(docker.native_compose_calls.lock().unwrap().len(), 2);
    view.read_with(cx, |v, _| assert!(v.native_output.is_empty()));
    docker.push_native_compose(" Container shop-web-1  Started");
    docker.finish_native_compose(None);
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.state, RunState::Finished);
        assert_eq!(v.native_output.len(), 1);
    });

    // 실패하면 docker compose가 낸 문구를 보인다.
    view.update(cx, |v, cx| {
        v.state = RunState::Preview;
        cx.notify();
    });
    start(&view, cx);
    docker.finish_native_compose(Some("pull access denied for nginx"));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.state, RunState::Refused(m) if m.contains("pull access denied")));
    });
    std::fs::remove_dir_all(dir.parent().unwrap()).ok();
}

/// Docker Engine을 고르면 "무시합니다" 대신 `docker compose`가 적용한다고 알리고, 권한을 넓히는
/// 설정을 따로 보인다. wslc를 고르면 원래 경고만 보인다.
#[gpui_kit::test]
fn compose_preview_says_what_docker_compose_applies(cx: &mut TestAppContext) {
    use crate::compose_view::{
        ComposeView, COMPOSE_ENGINE_NOTE_ID, COMPOSE_WARNINGS_ID, COMPOSE_WIDENING_ID,
    };
    let (_wslc, _docker, multi) = engines();
    cx.update(|cx| crate::engines::install(multi.clone(), cx));
    let (_list, store) = mount_list(multi, cx);
    let open = |text: &str, cx: &mut TestAppContext| {
        let file = std::path::Path::new(r"F:\work\shop\compose.yaml");
        let dir = std::path::Path::new(r"F:\work\shop");
        let plan = wslc_core::compose::parse(text, file, dir, &Default::default()).unwrap();
        let store = store.clone();
        let opened = crate::tests::opened(cx, |cx| {
            gpui_kit::open_window(test_window_options(), cx, |_, cx| {
                cx.new(|_| ComposeView::new(store, plan))
            })
        });
        cx.run_until_parked();
        opened
    };
    // 위에서부터 (안내, 넓히는 설정, 경고)가 보이는지.
    let shown = |window: AnyWindowHandle, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            [
                COMPOSE_ENGINE_NOTE_ID,
                COMPOSE_WIDENING_ID,
                COMPOSE_WARNINGS_ID,
            ]
            .map(|id| window.try_find(id).is_some())
        })
        .unwrap()
    };

    let (window, view) = open(
        "include: extra.yaml\nservices:\n  web:\n    image: nginx:1.27\n    privileged: true\n",
        cx,
    );
    assert_eq!(shown(window, cx), [false, false, true]);
    view.update(cx, |v, cx| v.set_target(Some(D.to_string()), cx));
    // 여기서는 모두 넓히는 설정이라 보통 알림은 없다("무시합니다"가 남아 있지 않다).
    assert_eq!(shown(window, cx), [true, true, false]);

    // 넓히는 설정이 없으면 안내와 보통 알림만.
    let (window, view) = open(
        "services:\n  web:\n    image: nginx:1.27\n    read_only: true\n",
        cx,
    );
    view.update(cx, |v, cx| v.set_target(Some(D.to_string()), cx));
    assert_eq!(shown(window, cx), [true, false, true]);
}
