//! 큰 목록에서 화면 시간을 잰다. 손으로만 돌린다:
//! `cargo test -p haven-desktop large_app -- --ignored --nocapture`
//!
//! 테스트 빌드(앱 crate는 최적화하지 않음)라 실제 앱보다 느리게 나온다. 한 프레임이 눈에 띄게
//! 걸리는(수백 ms) 곳을 찾는 데 쓴다.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{test::TestWindowExt as _, AppContext as _, TestAppContext};
use wslc_core::engine::Multi;
use wslc_core::{Backend, Container, Image, Network, Volume};

use super::fake::*;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::Page;

/// 컨테이너 `n`개(프로젝트 `n/10`개, 절반 실행 중)와 이미지·볼륨·네트워크.
fn filled(prefix: &str, n: usize) -> Arc<FakeBackend> {
    let backend = FakeBackend::empty();
    *backend.containers.lock().unwrap() = (0..n)
        .map(|i| Container {
            id: format!("{prefix}{i:011x}"),
            names: format!("{prefix}-proj{}-svc{i}", i / 10),
            image: format!("example/{prefix}-image-{}:1.{}", i % 40, i % 7),
            state: if i % 2 == 0 { "running" } else { "exited" }.into(),
            status: if i % 2 == 0 {
                "Up 3 hours".into()
            } else {
                "Exited (0) 2 days ago".into()
            },
            ports: if i % 5 == 0 {
                format!("127.0.0.1:{}->80/tcp", 20000 + i)
            } else {
                String::new()
            },
            labels: format!("com.docker.compose.project={prefix}-proj{}", i / 10),
            networks: format!("{prefix}-net{}", i % 25),
            mounts: format!("{prefix}-vol{}", i % 100),
            health_status: if i % 3 == 0 {
                "healthy".into()
            } else {
                String::new()
            },
            ..Default::default()
        })
        .collect();
    *backend.images.lock().unwrap() = (0..200)
        .map(|i| Image {
            id: format!("{prefix}{i:011x}"),
            repository: format!("example/{prefix}-image-{}", i % 40),
            tag: format!("1.{}", i % 7),
            size: "120MB".into(),
            created_since: "2 weeks ago".into(),
            containers: (i % 3).to_string(),
            ..Default::default()
        })
        .collect();
    *backend.volumes.lock().unwrap() = (0..200)
        .map(|i| Volume {
            name: format!("{prefix}-vol{i}"),
            driver: "guest".into(),
            ..Default::default()
        })
        .collect();
    *backend.networks.lock().unwrap() = (0..50)
        .map(|i| Network {
            id: format!("{prefix}n{i:010x}"),
            name: format!("{prefix}-net{i}"),
            driver: "bridge".into(),
            ..Default::default()
        })
        .collect();
    backend
}

#[gpui_kit::test]
#[ignore = "큰 목록에서 시간을 잰다"]
fn large_app_timings(cx: &mut TestAppContext) {
    let wslc = filled("w", 300);
    let docker = filled("d", 200);
    let multi = Arc::new(Multi::new(wslc.clone()));
    multi.set_dockers(vec![(
        "Ubuntu-24.04".into(),
        docker.clone() as Arc<dyn Backend>,
    )]);
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::engines::install(multi.clone(), cx));
    let started = Instant::now();
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(multi, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    println!("열기·첫 목록: {:?}", started.elapsed());
    let workspace = shell.read_with(cx, |shell, _| match &shell.state {
        ShellState::Ready(w) => w.clone(),
        _ => panic!("준비 상태여야 함"),
    });

    let frame = |cx: &mut TestAppContext| -> Duration {
        let started = Instant::now();
        cx.update_window(window, |_, w, cx| w.render_frame(cx))
            .unwrap();
        started.elapsed()
    };
    let mut worst = Duration::ZERO;
    let mut note = |what: &str, d: Duration| {
        println!("{what}: {d:?}");
        worst = worst.max(d);
    };
    note("컨테이너(500개, 묶음 50개) 그리기", frame(cx));
    note("다시 그리기", frame(cx));

    // 이벤트로 목록이 바뀐 것처럼: 상태 하나 바꾸고 다시 읽기.
    wslc.set_state("w00000000001", "running");
    let store = workspace.read_with(cx, |w, cx| w.containers.read(cx).store.clone());
    let started = Instant::now();
    store.update(cx, |s, cx| s.refresh(cx));
    cx.run_until_parked();
    note(
        "목록 다시 읽고 표 다시 만들기",
        started.elapsed() + frame(cx),
    );

    // 찾기 칸에 글자를 하나씩 넣을 때.
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click(crate::container_list::FILTER_ID, cx);
    })
    .unwrap();
    for ch in ["s", "v", "c", "1"] {
        let started = Instant::now();
        cx.update_window(window, |_, w, cx| w.input(ch, cx))
            .unwrap();
        cx.run_until_parked();
        note(&format!("찾기 '{ch}' 입력"), started.elapsed() + frame(cx));
    }

    // 활동 기록 500개.
    store.update(cx, |s, cx| {
        use wslc_core::activity::{Activity, ActivityKind};
        for i in 0..500i64 {
            let kind = if i % 4 == 0 {
                ActivityKind::Exited
            } else {
                ActivityKind::Started
            };
            let mut a = Activity::new(
                1_794_931_000 + i * 7,
                kind,
                format!("w-proj{}-svc{i}", i / 10),
            );
            a.code = (i % 4 == 0).then_some(1);
            s.record_activity(a, cx);
        }
    });
    for page in [
        Page::Images,
        Page::Volumes,
        Page::Networks,
        Page::Ports,
        Page::Activity,
        Page::Containers,
    ] {
        let started = Instant::now();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(page.nav_id(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        note(
            &format!("{} 화면 열기", page.nav_id()),
            started.elapsed() + frame(cx),
        );
        note(&format!("{} 다시 그리기", page.nav_id()), frame(cx));
    }
    println!("가장 오래 걸린 것: {worst:?}");
    assert!(
        worst < Duration::from_secs(2),
        "한 동작이 2초를 넘었다(테스트 빌드 기준)"
    );
}
