//! 컨테이너 안 폴더 목록 읽기를 실제 wslc로 확인하는 도구.
//!
//! ```text
//! cargo run -p wslc-core --example list_dir -- <컨테이너> [경로]
//! ```

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use wslc_core::{Backend, Wslc};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(id) = args.next() else {
        eprintln!("사용법: list_dir <컨테이너> [경로]");
        std::process::exit(2);
    };
    let path = args.next().unwrap_or_else(|| "/".into());
    match Wslc::new().list_dir(&id, &path) {
        Ok(entries) => {
            for e in entries {
                println!("{:<10} {:>10} {} {:?}", e.mode, e.size, e.name, e.kind);
            }
        }
        Err(err) => println!("실패: {err}"),
    }
}
