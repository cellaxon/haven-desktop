//! wslc와 배포판 Docker를 함께 읽어 보는 도구(읽기만 한다).
//!
//! ```text
//! cargo run -p wslc-core --example multi_list -- <배포판>
//! ```

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use wslc_core::docker::DockerCli;
use wslc_core::engine::{self, Multi};
use wslc_core::{Backend, StreamItem, Wslc};

fn main() {
    let distro = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Ubuntu-24.04".into());
    let multi = Multi::new(Arc::new(Wslc::new()));
    multi.set_dockers(vec![(
        distro.clone(),
        Arc::new(DockerCli::new(&distro).expect("배포판 이름")),
    )]);
    let started = Instant::now();
    let containers = multi.list_containers().expect("목록");
    println!(
        "컨테이너 {}개 ({} ms)",
        containers.len(),
        started.elapsed().as_millis()
    );
    for c in containers.iter().take(40) {
        println!(
            "  [{}] {} · {} · {}",
            engine::engine_label(&c.id),
            engine::display(&c.names),
            engine::display(&c.image),
            c.state
        );
    }
    let images = multi.list_images().expect("이미지");
    let volumes = multi.list_volumes().expect("볼륨");
    let networks = multi.list_networks().expect("네트워크");
    let count = |keys: Vec<&str>| {
        let docker = keys
            .iter()
            .filter(|k| engine::distro_of(k).is_some())
            .count();
        (keys.len() - docker, docker)
    };
    println!(
        "이미지 wslc/Docker {:?}, 볼륨 {:?}, 네트워크 {:?}",
        count(images.iter().map(|i| i.id.as_str()).collect()),
        count(volumes.iter().map(|v| v.name.as_str()).collect()),
        count(networks.iter().map(|n| n.name.as_str()).collect()),
    );
    println!(
        "기본 네트워크로 보이는 것: {:?}",
        networks
            .iter()
            .filter(|n| n.builtin())
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>()
    );
    let stats = multi.stats().expect("사용량");
    println!("사용량 {}개", stats.len());
    let events = multi.events().expect("이벤트");
    println!("이벤트 구독 pid={:?}, 3초 동안 받기", events.pid());
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut n = 0;
    while Instant::now() < deadline {
        match events.try_next() {
            Some(StreamItem::Item(e)) => {
                n += 1;
                println!(
                    "  {} {} {}",
                    e.kind,
                    e.action,
                    engine::engine_label(&e.actor.id)
                );
            }
            Some(StreamItem::Ended(end)) => {
                println!("  끝남: {end:?}");
                break;
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    println!("받은 이벤트 {n}개");
    drop(events);
}
