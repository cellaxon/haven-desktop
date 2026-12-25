//! Haven Desktop 자동 점검용 MCP 서버.
//!
//! Claude Desktop·Claude Code가 이 프로그램을 stdio MCP 서버로 띄운다. 이 프로그램은 앱
//! (`haven-desktop.exe --automation`, `automation` 기능으로 빌드한 것)을 자식 프로세스로 띄우고,
//! 표준 입출력의 JSON 줄로 화면 읽기·조작 명령을 주고받는다. 화면 조작(Computer Use)을 쓸 수
//! 없는 곳에서도 스크린샷, 요소 목록, 클릭, 입력으로 앱을 점검할 수 있게 하려는 것이다.
//!
//! 앱을 이 프로그램과 따로 두는 까닭:
//! - 앱이 죽어도 MCP 연결은 남아 무엇이 일어났는지(종료 코드, 표준 오류) 알려 줄 수 있다.
//! - 언어·백엔드·창 크기를 바꿔 다시 띄울 수 있다(언어는 화면을 만들 때 정해진다).
//! - 앱을 끈 동안에는 앱 실행 파일이 잠기지 않아 다시 빌드할 수 있다.
//! - 이 프로그램은 GPUI를 쓰지 않아 빨리 빌드되고 배포 빌드와 섞이지 않는다.

mod app;
mod guide;
mod server;

use std::io::{BufRead, Write};

fn main() {
    let mut server = server::Server::new(Box::new(app::launch));
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_line(&line) {
            // 줄 하나에 메시지 하나(MCP stdio 규약). 쓰지 못하면 상대가 끊은 것이다.
            if writeln!(stdout, "{reply}")
                .and_then(|_| stdout.flush())
                .is_err()
            {
                break;
            }
        }
    }
    server.shutdown();
}
