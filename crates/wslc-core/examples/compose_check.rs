//! 앱의 wslc Compose(단계 계획과 실행 규칙)를 실제 wslc로 확인하는 점검 도구. 앱과 같은
//! [`wslc_core::compose_exec`]로 올리고 내린다.
//!
//! ```text
//! cargo run -p wslc-core --example compose_check
//! ```
//!
//! 시험용 프로젝트 `wslc-desktop-probe-compose`만 만든다(컨테이너 셋과 기본 네트워크). 이미지는
//! 이미 있는 `alpine:3.20`을 쓰고 받지 않는다(없으면 멈춘다). 확인하는 것:
//!
//! - 상태 검사가 있는 서비스가 정상(healthy)이 될 때까지, 한 번 도는 서비스가 성공으로 끝날
//!   때까지 기다린 뒤 그 서비스에 기대는 서비스를 띄운다.
//! - 다시 올리면 이미 실행 중인 서비스는 새로 만들지 않는다.
//! - 내리면 프로젝트의 컨테이너와 네트워크가 남지 않는다.
//!
//! 무엇이 실패해도 끝에 프로젝트를 내린다. 하나라도 실패하면 종료 코드 1.

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use wslc_core::compose::{self, StepKind, UpOptions, LABEL_PROJECT};
use wslc_core::compose_exec::{self, Progress};
use wslc_core::{Backend, Wslc};

const PROJECT: &str = "wslc-desktop-probe-compose";
const IMAGE: &str = "alpine:3.20";
const POLL: Duration = Duration::from_secs(1);

const COMPOSE: &str = r#"
services:
  db:
    image: alpine:3.20
    command: ["sleep", "300"]
    healthcheck:
      test: ["CMD", "true"]
      interval: 1s
      timeout: 1s
      retries: 3
  init:
    image: alpine:3.20
    command: ["true"]
  web:
    image: alpine:3.20
    command: ["sleep", "300"]
    depends_on:
      db:
        condition: service_healthy
      init:
        condition: service_completed_successfully
"#;

struct Report {
    failed: usize,
}

impl Report {
    fn expect(&mut self, what: &str, ok: bool) {
        if ok {
            println!("OK   {what}");
        } else {
            println!("FAIL {what}");
            self.failed += 1;
        }
    }
}

fn main() {
    let wslc = Wslc::new();
    let mut r = Report { failed: 0 };
    let images = wslc.list_images().expect("이미지 목록");
    if !images.iter().any(|i| i.reference() == IMAGE) {
        println!("FAIL {IMAGE} 이미지가 없어 멈춥니다(받지 않습니다).");
        std::process::exit(1);
    }
    let before = leftovers(&wslc);
    if !before.is_empty() {
        println!("FAIL 앞선 점검이 남긴 것이 있습니다: {before:?}");
        std::process::exit(1);
    }

    // 프로젝트 이름은 폴더 이름에서 온다.
    let dir = std::env::temp_dir()
        .join("haven-compose-check")
        .join(PROJECT);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("compose.yaml");
    std::fs::write(&file, COMPOSE).unwrap();
    let plan = compose::load(&file, &Default::default()).expect("Compose 파일");
    r.expect("계획: 프로젝트 이름", plan.project == PROJECT);

    run(&wslc, &plan, &mut r);

    // 정리: 무엇이 실패했어도 내린다.
    let down = compose_exec::down_blocking(&wslc, PROJECT, true);
    if let Err(err) = &down {
        println!("     내리기 오류: {err}");
    }
    r.expect("내리기", down.is_ok());
    let left = leftovers(&wslc);
    r.expect("내린 뒤: 남은 컨테이너·네트워크 없음", left.is_empty());
    if !left.is_empty() {
        println!("     남은 것: {left:?}");
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());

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

fn run(wslc: &Wslc, plan: &compose::ComposePlan, r: &mut Report) {
    // 1. 처음 올리기: 기다리기 단계를 거쳐 모두 성공.
    let up = compose_exec::up_blocking(wslc, plan, UpOptions::default(), POLL, &mut print);
    let Ok((steps, results)) = up else {
        println!("FAIL 올리기: {}", up.err().unwrap_or_default());
        r.failed += 1;
        return;
    };
    for (step, result) in steps.iter().zip(&results) {
        if let Err(err) = result {
            println!("     {} 실패: {err}", compose_exec::step_label(step));
        }
    }
    r.expect(
        "올리기: 모든 단계 성공",
        results.len() == steps.len() && results.iter().all(Result::is_ok),
    );
    r.expect(
        "올리기: healthy 기다리기와 완료 기다리기를 거침",
        steps.iter().any(|s| s.kind == StepKind::WaitHealthy)
            && steps.iter().any(|s| s.kind == StepKind::WaitCompleted),
    );
    let running = |name: &str| {
        wslc.list_containers()
            .map(|l| l.iter().any(|c| c.names == name && c.is_running()))
            .unwrap_or(false)
    };
    r.expect("올리기: web 실행 중", running(&format!("{PROJECT}-web-1")));

    // 2. 다시 올리기: 실행 중인 db·web은 새로 만들지 않는다.
    let again = compose_exec::up_blocking(wslc, plan, UpOptions::default(), POLL, &mut print);
    match again {
        Ok((steps, results)) => {
            r.expect(
                "다시 올리기: 모든 단계 성공",
                results.iter().all(Result::is_ok),
            );
            let recreated: Vec<_> = steps
                .iter()
                .filter(|s| s.kind == StepKind::Run && (s.target == "db" || s.target == "web"))
                .map(|s| s.target.clone())
                .collect();
            r.expect(
                "다시 올리기: 실행 중인 서비스는 건너뜀",
                recreated.is_empty(),
            );
            if !recreated.is_empty() {
                println!("     다시 만든 것: {recreated:?}");
            }
        }
        Err(err) => {
            println!("FAIL 다시 올리기: {err}");
            r.failed += 1;
        }
    }
}

fn print(progress: Progress) {
    match progress {
        Progress::Started(ix) => println!("  [{ix}] 시작"),
        Progress::Detail(ix, detail) => println!("  [{ix}] {detail}"),
        Progress::Finished(ix, Ok(())) => println!("  [{ix}] 끝"),
        Progress::Finished(ix, Err(err)) => println!("  [{ix}] 실패: {err}"),
    }
}

/// 시험 프로젝트 라벨이 붙은 컨테이너와 네트워크.
fn leftovers(wslc: &Wslc) -> Vec<String> {
    let mut left = Vec::new();
    if let Ok(list) = wslc.list_containers() {
        left.extend(
            list.iter()
                .filter(|c| c.labels_map().get(LABEL_PROJECT).map(String::as_str) == Some(PROJECT))
                .map(|c| c.names.clone()),
        );
    }
    if let Ok(list) = wslc.list_networks() {
        left.extend(
            list.into_iter()
                .filter(|n| {
                    wslc_core::parse_labels(&n.labels)
                        .get(LABEL_PROJECT)
                        .map(String::as_str)
                        == Some(PROJECT)
                })
                .map(|n| n.name),
        );
    }
    left
}
