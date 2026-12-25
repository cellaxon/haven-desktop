//! 새 콘솔 창에서 컨테이너 셸을 여는 기능을 실제 wslc로 확인하는 도구.
//!
//! ```text
//! cargo run -p wslc-core --example open_terminal -- <컨테이너> [셸]
//! ```

// 개발자가 손으로 돌리는 점검 도구다. 실패하면 바로 멈추고 이유를 보이는 것이 맞다.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use wslc_core::{Backend, Wslc};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(id) = args.next() else {
        eprintln!("사용법: open_terminal <컨테이너> [셸]");
        std::process::exit(2);
    };
    let shell = args.next().unwrap_or_else(|| "/bin/sh".into());
    match Wslc::new().open_terminal(&id, &shell) {
        Ok(()) => println!("터미널 창을 열었습니다"),
        Err(err) => println!("실패: {err}"),
    }
}
