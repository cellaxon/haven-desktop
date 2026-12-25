//! 실제 wslc로 읽기 전용 기능을 한 번씩 확인하는 진단 도구.
//!
//! ```text
//! cargo run -p wslc-core --example smoke -- <컨테이너 ID 또는 이름>
//! ```
//!
//! 목록, inspect, stats, 로그(마지막 20줄을 3초 동안 따라감)를 읽어 요약만 출력한다.
//! 환경 변수 값과 로그 본문은 출력하지 않는다.

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use wslc_core::{Backend, StreamItem, Wslc};

fn main() {
    let Some(target) = std::env::args().nth(1) else {
        eprintln!("사용법: smoke <컨테이너 ID 또는 이름>");
        std::process::exit(2);
    };
    let wslc = Wslc::new();

    let containers = match wslc.list_containers() {
        Ok(list) => {
            println!("list: {}개", list.len());
            list
        }
        Err(err) => {
            println!("list 실패: {err}");
            Vec::new()
        }
    };
    match wslc.list_volumes() {
        Ok(volumes) => {
            for v in volumes {
                let users = containers
                    .iter()
                    .filter(|c| c.volume_names().contains(&v.name))
                    .count();
                println!(
                    "volume: 드라이버={} 익명={} 쓰는 컨테이너 {users}개",
                    v.driver,
                    v.anonymous()
                );
            }
        }
        Err(err) => println!("volume list 실패: {err}"),
    }
    match wslc.list_networks() {
        Ok(networks) => {
            for n in networks {
                let users = containers
                    .iter()
                    .filter(|c| c.network_names().contains(&n.name))
                    .count();
                println!(
                    "network: 기본={} 드라이버={} 연결된 컨테이너 {users}개",
                    n.builtin(),
                    n.driver
                );
            }
        }
        Err(err) => println!("network list 실패: {err}"),
    }
    match wslc.inspect_container(&target) {
        Ok(d) => println!(
            "inspect: {} 상태={} 포트={:?} 환경 변수 {}개",
            d.name,
            d.state.status,
            d.published_ports(),
            d.env_pairs().len()
        ),
        Err(err) => println!("inspect 실패: {err}"),
    }
    match wslc.stats() {
        Ok(stats) => {
            for s in stats {
                println!(
                    "stats: {} cpu={:?} mem={:?} pids={}",
                    s.name,
                    s.cpu_percent(),
                    s.mem_used_bytes(),
                    s.pids
                );
            }
        }
        Err(err) => println!("stats 실패: {err}"),
    }

    let stream = match wslc.logs(&target, 20, true) {
        Ok(stream) => stream,
        Err(err) => {
            println!("logs 실패: {err}");
            return;
        }
    };
    let started = Instant::now();
    let (mut out, mut err, mut stamped) = (0, 0, 0);
    while started.elapsed() < Duration::from_secs(3) {
        match stream.try_next() {
            Some(StreamItem::Item(line)) => {
                if line.stderr {
                    err += 1;
                } else {
                    out += 1;
                }
                if line.timestamp.is_some() {
                    stamped += 1;
                }
            }
            Some(StreamItem::Ended(end)) => {
                println!("logs 끝남: {end:?}");
                break;
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    println!("logs: 표준 출력 {out}줄, 표준 오류 {err}줄, 시각 있음 {stamped}줄");
    let pid = stream.pid();
    drop(stream);
    println!("logs 프로세스 {pid:?} 정리됨");
}
