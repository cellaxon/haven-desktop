//! 배포판 Docker Engine 백엔드를 실제로 확인하는 도구. 시험용 `wslc-desktop-probe-docker`
//! 컨테이너만 만들고 끝에 지운다(기존 객체는 건드리지 않는다).
//!
//! ```text
//! cargo run -p wslc-core --example docker_smoke -- <배포판>
//! ```

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use wslc_core::docker::{self, DockerCli};
use wslc_core::{Backend, RunForm};

const NAME: &str = "wslc-desktop-probe-docker";

fn main() {
    let distro = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Ubuntu-24.04".into());
    println!("실행 중인 배포판: {:?}", docker::list_distros(true));
    let status = docker::probe(&distro);
    println!("{distro}: {}", status.describe());
    if !status.is_ready() {
        std::process::exit(1);
    }
    let cli = DockerCli::new(&distro).expect("배포판 이름");
    let ok = run(&cli);
    // 무엇이 실패해도 시험 컨테이너는 지운다.
    let _ = cli.remove(NAME, true, true);
    let left = cli
        .list_containers()
        .map(|l| l.iter().any(|c| c.names == NAME))
        .unwrap_or(true);
    println!(
        "정리: 남은 시험 컨테이너 {}",
        if left { "있음" } else { "없음" }
    );
    if !ok || left {
        std::process::exit(1);
    }
}

fn check<T, E: std::fmt::Display>(what: &str, r: Result<T, E>) -> Option<T> {
    match r {
        Ok(v) => {
            println!("OK   {what}");
            Some(v)
        }
        Err(e) => {
            println!("FAIL {what}: {e}");
            None
        }
    }
}

fn run(cli: &DockerCli) -> bool {
    let dir = std::env::temp_dir().join("haven-docker-smoke");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("host")).unwrap();
    std::fs::write(dir.join("host").join("hello.txt"), "hi from windows\n").unwrap();
    let host = dir.join("host").display().to_string();

    let spec = RunForm {
        image: "debian:bookworm-slim".into(),
        name: NAME.into(),
        volumes: format!("{host}:/host:ro"),
        command: "sleep 300".into(),
        advanced: wslc_core::AdvancedForm {
            labels: "wslc-desktop.probe=1".into(),
            ..Default::default()
        },
        ..Default::default()
    }
    .validate()
    .expect("양식");
    let mut ok = check("run (Windows 폴더 바인드)", cli.run_container(&spec)).is_some();
    ok &= check("version", cli.version()).is_some();
    let list = check("list_containers", cli.list_containers());
    ok &= list
        .as_ref()
        .is_some_and(|l| l.iter().any(|c| c.names == NAME && c.state == "running"));
    ok &= check("inspect", cli.inspect_container(NAME)).is_some();
    ok &= check("stats", cli.stats()).is_some_and(|s| s.iter().any(|x| x.name == NAME));
    let listing = check("list_dir /host", cli.list_dir(NAME, "/host"));
    ok &= listing.is_some_and(|l| l.iter().any(|e| e.name == "hello.txt"));
    ok &= check(
        "copy_to_container",
        cli.copy_to_container(
            &dir.join("host").join("hello.txt").display().to_string(),
            NAME,
            "/tmp",
        ),
    )
    .is_some();
    std::fs::create_dir_all(dir.join("back")).unwrap();
    ok &= check(
        "copy_from_container",
        cli.copy_from_container(
            NAME,
            "/tmp/hello.txt",
            &dir.join("back").display().to_string(),
        ),
    )
    .is_some();
    ok &= std::fs::read_to_string(dir.join("back").join("hello.txt"))
        .is_ok_and(|t| t == "hi from windows\n");
    // 미리 보기: 앞부분만(한도 + 1바이트) 바이트 그대로.
    ok &= check(
        "read_file_head",
        cli.read_file_head(NAME, "/tmp/hello.txt", 2),
    )
    .is_some_and(|b| b == b"hi ");
    ok &= check(
        "session_docker top",
        cli.session_docker(&["top".into(), NAME.into()]),
    )
    .is_some();
    if let Some(logs) = check("logs", cli.logs(NAME, 10, false)) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            if logs.next_blocking().is_none() {
                break;
            }
        }
    }
    ok &= check("stop", cli.stop(NAME)).is_some();
    let tar = dir.join("fs.tar").display().to_string();
    ok &= check("export", cli.export_container(NAME, &tar)).is_some();
    ok &= std::fs::metadata(&tar).is_ok_and(|m| m.len() > 0);
    ok &= compose(cli, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

/// 시험용 Compose 프로젝트를 배포판의 docker compose로 올리고 내린다.
fn compose(cli: &DockerCli, dir: &std::path::Path) -> bool {
    const PROJECT: &str = "wslc-desktop-probe-compose";
    let file = dir.join("compose.yaml");
    std::fs::write(
        &file,
        "services:
  sleeper:
    image: debian:bookworm-slim
    command: sleep 300
    labels:
      wslc-desktop.probe: \"1\"
",
    )
    .unwrap();
    let file = file.display().to_string();
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    // 앱처럼 출력을 줄마다 따라간다(진행 줄이 표준 오류로 나와도 받는지).
    let up = cli
        .native_compose_stream(&s(&["-p", PROJECT, "-f", &file, "up", "-d"]))
        .map(|stream| {
            let mut lines = 0;
            let mut end = None;
            while let Some(item) = stream.next_blocking() {
                match item {
                    wslc_core::StreamItem::Item(line) => {
                        lines += 1;
                        println!("  | {line}");
                    }
                    wslc_core::StreamItem::Ended(result) => {
                        end = Some(result);
                        break;
                    }
                }
            }
            (lines, end)
        });
    let mut ok = match up {
        Ok((lines, Some(Ok(())))) => {
            println!("ok   compose up (출력 {lines}줄)");
            lines > 0
        }
        Ok((_, end)) => {
            println!("FAIL compose up: {end:?}");
            false
        }
        Err(err) => {
            println!("FAIL compose up: {err}");
            false
        }
    };
    let count = |cli: &DockerCli| {
        cli.list_containers()
            .map(|l| {
                l.iter()
                    .filter(|c| {
                        c.labels
                            .contains(&format!("com.docker.compose.project={PROJECT}"))
                    })
                    .count()
            })
            .unwrap_or(99)
    };
    ok &= count(cli) == 1;
    ok &= check(
        "compose down",
        cli.native_compose(&s(&["-p", PROJECT, "down"])),
    )
    .is_some();
    let left = count(cli);
    println!("Compose 시험 프로젝트 남은 컨테이너: {left}");
    ok && left == 0
}
