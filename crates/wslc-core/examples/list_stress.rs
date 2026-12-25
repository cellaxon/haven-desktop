//! `events` 구독과 `list`를 동시에 시작했을 때 `list`가 멈추는지 확인하는 진단 도구.
//!
//! ```text
//! cargo run -p wslc-core --example list_stress -- [반복 횟수]
//! ```

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use wslc_core::{Backend, Wslc};

fn main() {
    let rounds: usize = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(20);
    let wslc = Wslc::new();
    let mut hung = 0;
    for i in 1..=rounds {
        let events = wslc.events().expect("events 시작");
        let list = wslc.clone();
        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        thread::spawn(move || {
            let _ = tx.send(list.list_containers().map(|v| v.len()));
        });
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(result) => println!("#{i} list {result:?} {} ms", started.elapsed().as_millis()),
            Err(_) => {
                hung += 1;
                println!("#{i} list HUNG >10s");
            }
        }
        drop(events);
    }
    println!("hung {hung}/{rounds}");
}
