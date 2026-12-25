//! 새 wslc 버전이 나오면 돌려 보는 점검 도구. 앱이 기대는 출력 형식과 동작을 실제 wslc로 확인한다.
//!
//! ```text
//! cargo run -p wslc-core --example wslc_check
//! ```
//!
//! 시험용 객체만 만든다: 컨테이너 `wslc-desktop-probe-check`, 볼륨 `…-vol`, 네트워크 `…-net`
//! (라벨 `wslc-desktop.probe=1`). 이미지는 이미 있는 `alpine:3.20`을 쓰고 받지 않는다(없으면 멈춘다).
//! 끝에 모두 지우고 남은 것이 없는지 확인한다. 하나라도 실패하면 종료 코드 1.

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use wslc_core::{
    AdvancedForm, Backend, NetworkForm, RunForm, StreamItem, VolumeDriver, VolumeForm, Wslc,
};

const NAME: &str = "wslc-desktop-probe-check";
const VOLUME: &str = "wslc-desktop-probe-check-vol";
const NETWORK: &str = "wslc-desktop-probe-check-net";
const IMAGE: &str = "alpine:3.20";

struct Report {
    failed: usize,
}

impl Report {
    fn check<T, E: std::fmt::Display>(&mut self, what: &str, r: Result<T, E>) -> Option<T> {
        match r {
            Ok(v) => {
                println!("OK   {what}");
                Some(v)
            }
            Err(e) => {
                println!("FAIL {what}: {e}");
                self.failed += 1;
                None
            }
        }
    }

    fn expect(&mut self, what: &str, ok: bool) {
        self.check(what, if ok { Ok(()) } else { Err("기대와 다름") });
    }
}

fn main() {
    let wslc = Wslc::new();
    let mut r = Report { failed: 0 };

    // 1. 읽기만 하는 명령의 형식.
    if let Some(v) = r.check("version", wslc.version()) {
        println!("     {v}");
    }
    r.check("info", wslc.info());
    let images = r.check("images", wslc.list_images()).unwrap_or_default();
    r.check("list", wslc.list_containers());
    r.check("volume list", wslc.list_volumes());
    r.check("network list", wslc.list_networks());
    r.check("stats", wslc.stats());
    if !images.iter().any(|i| i.reference() == IMAGE) {
        println!("FAIL {IMAGE} 이미지가 없어 나머지를 건너뜁니다(받지 않습니다).");
        std::process::exit(1);
    }
    // 앞선 점검이 남긴 것이 있으면 멈춘다(사용자 것과 이름이 겹칠 일은 없지만 확인).
    let before = leftovers(&wslc);
    if !before.is_empty() {
        println!("FAIL 앞선 점검이 남긴 시험 객체가 있습니다: {before:?}");
        std::process::exit(1);
    }

    // 2. 시험 객체를 만들고 실시간 이벤트를 받는다.
    let events = r.check("events 구독", wslc.events());
    r.check(
        "volume create",
        wslc.create_volume(&VolumeForm {
            name: VOLUME.into(),
            driver: VolumeDriver::Guest,
            size: String::new(),
        }),
    );
    r.check(
        "network create",
        wslc.create_network(&NetworkForm {
            name: NETWORK.into(),
            ..Default::default()
        }),
    );
    let spec = RunForm {
        image: IMAGE.into(),
        name: NAME.into(),
        volumes: format!("{VOLUME}:/data"),
        command: "sh -c \"echo probe-ok; sleep 300\"".into(),
        advanced: AdvancedForm {
            network: NETWORK.into(),
            labels: "wslc-desktop.probe=1".into(),
            ..Default::default()
        },
        ..Default::default()
    }
    .validate()
    .expect("양식");
    r.check("run", wslc.run_container(&spec));

    if let Some(events) = &events {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut started = false;
        while Instant::now() < deadline && !started {
            match events.try_next() {
                Some(StreamItem::Item(e)) => {
                    started = e.kind == "container"
                        && e.action == "start"
                        && e.actor.attributes.get("name").map(String::as_str) == Some(NAME);
                }
                Some(StreamItem::Ended(end)) => {
                    println!("     events 끝남: {end:?}");
                    break;
                }
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        r.expect("events: 시작 이벤트", started);
    }
    drop(events);

    // 3. 만든 컨테이너로 상세·로그·파일·세션 Docker.
    if let Some(detail) = r.check("inspect", wslc.inspect_container(NAME)) {
        r.expect("inspect: 실행 중", detail.state.running);
        r.expect(
            "inspect: 볼륨 마운트",
            detail.mounts.iter().any(|m| m.name == VOLUME),
        );
        r.expect(
            "inspect: 네트워크",
            detail.network_settings.networks.contains_key(NETWORK),
        );
    }
    let listed = wslc
        .list_containers()
        .ok()
        .and_then(|l| l.into_iter().find(|c| c.names == NAME));
    r.expect(
        "list: 시험 컨테이너와 라벨",
        listed
            .as_ref()
            .is_some_and(|c| c.labels.contains("wslc-desktop.probe=1")),
    );
    if let Some(logs) = r.check("logs", wslc.logs(NAME, 20, false)) {
        let mut seen = false;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match logs.next_blocking() {
                Some(StreamItem::Item(line)) => seen |= line.text.contains("probe-ok"),
                _ => break,
            }
        }
        r.expect("logs: 출력 줄", seen);
    }
    if let Some(l) = r.check("list_dir /", wslc.list_dir(NAME, "/")) {
        r.expect("list_dir: 항목", !l.is_empty());
    }
    let dir = std::env::temp_dir().join("haven-wslc-check");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("back")).unwrap();
    let file = dir.join("hello.txt");
    std::fs::write(&file, "hi\n").unwrap();
    r.check(
        "cp (보내기)",
        wslc.copy_to_container(&file.display().to_string(), NAME, "/tmp"),
    );
    r.check(
        "cp (받기)",
        wslc.copy_from_container(
            NAME,
            "/tmp/hello.txt",
            &dir.join("back").display().to_string(),
        ),
    );
    r.expect(
        "cp: 내용",
        std::fs::read_to_string(dir.join("back").join("hello.txt")).is_ok_and(|t| t == "hi\n"),
    );
    // 미리 보기: 파일 앞부분만 바이트 그대로 읽고, 실행 파일은 글이 아닌 것으로 본다.
    r.expect(
        "head: 내용",
        wslc.read_file_head(NAME, "/tmp/hello.txt", 1024)
            .is_ok_and(|b| {
                b == b"hi
"
            }),
    );
    r.expect(
        "head: 한도 + 1바이트까지",
        wslc.read_file_head(NAME, "/tmp/hello.txt", 1)
            .is_ok_and(|b| b == b"hi"),
    );
    r.expect(
        "head: 실행 파일은 글이 아님",
        wslc.read_file_head(NAME, "/bin/busybox", 4096)
            .is_ok_and(|b| {
                wslc_core::files::preview(&b, 4096) == wslc_core::files::Preview::Binary
            }),
    );
    r.expect(
        "head: 없는 파일은 오류",
        wslc.read_file_head(NAME, "/tmp/no-such-file", 1024)
            .is_err(),
    );
    // 큰 파일 보내기를 도중에 취소하면 곧 끝나고, 세션은 계속 쓸 수 있다(앱의 전송 취소).
    let big = dir.join("big.bin");
    std::fs::File::create(&big)
        .and_then(|f| f.set_len(1 << 30))
        .unwrap();
    let token = wslc_core::cancel::CancelToken::new();
    let canceller = {
        let token = token.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            token.cancel();
        })
    };
    let started = Instant::now();
    let result = wslc_core::cancel::scope(&token, || {
        wslc.copy_to_container(&big.display().to_string(), NAME, "/tmp")
    });
    canceller.join().unwrap();
    let took = started.elapsed();
    println!("     취소까지 {} ms", took.as_millis());
    r.expect(
        "cp 취소: Cancelled로 끝남",
        matches!(result, Err(wslc_core::Error::Cancelled)),
    );
    r.expect("cp 취소: 곧 끝남", took < Duration::from_secs(10));
    r.check("cp 취소 뒤: list_dir", wslc.list_dir(NAME, "/tmp"));
    let _ = std::fs::remove_file(&big);
    r.check(
        "세션 Docker top",
        wslc.session_docker(&["top".into(), NAME.into()]),
    );
    r.check("stop", wslc.stop(NAME));
    let tar = dir.join("fs.tar").display().to_string();
    r.check("export", wslc.export_container(NAME, &tar));
    r.expect(
        "export: 파일",
        std::fs::metadata(&tar).is_ok_and(|m| m.len() > 0),
    );

    // 4. 정리.
    r.check("remove", wslc.remove(NAME, true, true));
    r.check("volume remove", wslc.remove_volume(VOLUME));
    r.check("network remove", wslc.remove_network(NETWORK));
    let _ = std::fs::remove_dir_all(&dir);
    let left = leftovers(&wslc);
    r.expect("정리: 남은 시험 객체 없음", left.is_empty());
    if !left.is_empty() {
        println!("     남은 것: {left:?}");
    }

    println!(
        "{}",
        if r.failed == 0 {
            "모두 통과".to_string()
        } else {
            format!("실패 {}개", r.failed)
        }
    );
    std::process::exit(if r.failed == 0 { 0 } else { 1 });
}

/// 이 도구가 만드는 이름의 객체 중 남아 있는 것.
fn leftovers(wslc: &Wslc) -> Vec<String> {
    let mut left = Vec::new();
    if let Ok(list) = wslc.list_containers() {
        left.extend(list.into_iter().map(|c| c.names).filter(|n| n == NAME));
    }
    if let Ok(list) = wslc.list_volumes() {
        left.extend(list.into_iter().map(|v| v.name).filter(|n| n == VOLUME));
    }
    if let Ok(list) = wslc.list_networks() {
        left.extend(list.into_iter().map(|n| n.name).filter(|n| n == NETWORK));
    }
    left
}
