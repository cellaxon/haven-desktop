//! Compose 계획을 실제 wslc로 실행해 보는 도구.
//!
//! ```text
//! cargo run -p wslc-core --example compose -- plan <compose.yaml>
//! cargo run -p wslc-core --example compose -- up <compose.yaml>
//! cargo run -p wslc-core --example compose -- down <프로젝트>
//! ```

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::path::Path;

use wslc_core::compose::{self, Existing, LABEL_PROJECT};
use wslc_core::{parse_labels, Backend, Wslc};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(cmd), Some(target)) = (args.first(), args.get(1)) else {
        eprintln!("사용법: compose plan|up <파일> 또는 compose down <프로젝트>");
        std::process::exit(2);
    };
    let wslc = Wslc::new();
    match cmd.as_str() {
        "plan" | "up" => {
            let env: HashMap<String, String> = std::env::vars().collect();
            let plan = match compose::load(Path::new(target), &env) {
                Ok(plan) => plan,
                Err(e) => {
                    println!("읽기 실패: {e}");
                    std::process::exit(1);
                }
            };
            for w in &plan.warnings {
                println!("경고: {w}");
            }
            let existing = Existing {
                networks: wslc
                    .list_networks()
                    .unwrap()
                    .into_iter()
                    .map(|n| n.name)
                    .collect(),
                volumes: wslc
                    .list_volumes()
                    .unwrap()
                    .into_iter()
                    .map(|v| v.name)
                    .collect(),
                images: wslc
                    .list_images()
                    .unwrap()
                    .iter()
                    .map(|i| compose::image_key(&i.reference()))
                    .collect(),
                containers: wslc
                    .list_containers()
                    .unwrap()
                    .iter()
                    .map(|c| {
                        (
                            c.names.clone(),
                            compose::ExistingContainer::from_container(c),
                        )
                    })
                    .collect(),
            };
            let steps = compose::up_steps(&plan, &existing, compose::UpOptions::default())
                .unwrap_or_else(|e| {
                    println!("거부: {e}");
                    std::process::exit(1)
                });
            for step in steps {
                println!(
                    "{:?} {}: wslc {}",
                    step.kind,
                    step.target,
                    step.args.join(" ")
                );
                if cmd == "up" && !step.args.is_empty() {
                    match wslc.compose_step(&step.args) {
                        Ok(out) => println!("  -> ok {out}"),
                        Err(e) => {
                            println!("  -> 실패 {e}");
                            std::process::exit(1);
                        }
                    }
                }
            }
        }
        "down" => {
            let containers: Vec<compose::DownContainer> = wslc
                .list_containers()
                .unwrap()
                .iter()
                .filter(|c| c.labels_map().get(LABEL_PROJECT) == Some(target))
                .map(compose::DownContainer::from_container)
                .collect();
            let networks: Vec<String> = wslc
                .list_networks()
                .unwrap()
                .into_iter()
                .filter(|n| parse_labels(&n.labels).get(LABEL_PROJECT) == Some(target))
                .map(|n| n.name)
                .collect();
            for step in compose::down_steps(
                &containers,
                &networks,
                args.get(2).is_some_and(|a| a == "-v"),
            ) {
                let r = wslc.compose_step(&step.args);
                println!("wslc {} -> {:?}", step.args.join(" "), r.map(|_| "ok"));
            }
        }
        _ => {
            eprintln!("알 수 없는 명령: {cmd}");
            std::process::exit(2);
        }
    }
}
