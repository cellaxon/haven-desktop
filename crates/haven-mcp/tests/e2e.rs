//! 실제 MCP 서버와 점검용 앱을 끝까지 돌린다. 평소 테스트에서는 돌지 않는다.
//!
//! 앱을 `automation` 기능으로 같은 target 폴더에 빌드한 뒤 돌린다:
//! `scripts/mcp-setup.ps1 -NoDesktop` 다음
//! `$env:CARGO_TARGET_DIR='target/automation'; cargo test -p haven-mcp -- --ignored --nocapture`
//! 본보기 백엔드(fake)로 화면 밖 창을 띄우므로 wslc·Docker를 건드리지 않는다.

// 통합 시험이다. 실패하면 바로 멈추는 것이 맞다(도우미 함수는 #[test] 밖이라 따로 허용한다).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Mcp {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_haven-mcp"))
            .env("HAVEN_MCP_HOME", std::env::temp_dir().join("haven-mcp-e2e"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("haven-mcp 띄우기");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next: 1,
        }
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        let mut reply = String::new();
        self.stdout.read_line(&mut reply).unwrap();
        let reply: Value = serde_json::from_str(&reply).expect("JSON 답");
        assert_eq!(reply["id"], id);
        reply["result"].clone()
    }

    /// 도구를 부르고 첫 글 내용을 돌려준다. 실패면 멈춘다.
    fn tool(&mut self, name: &str, args: Value) -> Value {
        let result = self.rpc("tools/call", json!({ "name": name, "arguments": args }));
        assert_eq!(
            result["isError"], false,
            "{name} {args} 실패: {}",
            result["content"][0]["text"]
        );
        result
    }

    fn text(&mut self, name: &str, args: Value) -> String {
        self.tool(name, args)["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[test]
#[ignore = "automation 기능으로 빌드한 앱이 필요하다"]
fn drive_the_app_with_sample_data() {
    let mut mcp = Mcp::start();
    let init = mcp.rpc("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "e2e", "version": "0" } }));
    assert_eq!(init["serverInfo"]["name"], "haven-desktop");

    let launched = mcp.text(
        "launch",
        json!({ "visible": false, "fresh_settings": true, "lang": "en", "width": 1100, "height": 700 }),
    );
    assert!(launched.contains("backend=fake"), "{launched}");

    // 스크린샷은 논리 픽셀 크기의 PNG.
    let shot = mcp.tool("screenshot", json!({}));
    let image = shot["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "image")
        .expect("이미지 내용");
    assert_eq!(image["mimeType"], "image/png");
    assert!(image["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    let info = shot["content"][0]["text"].as_str().unwrap();
    assert!(info.starts_with("1100x700 PNG"), "{info}");

    // 사이드바 단추로 이미지 화면을 열고, 요소 목록에서 받기 입력란을 본다.
    mcp.text("click", json!({ "id": "nav-images" }));
    let snapshot = mcp.text("snapshot", json!({}));
    assert!(snapshot.contains("nav-images"), "{snapshot}");
    assert!(snapshot.contains("pull-input"), "{snapshot}");

    // 입력란에 글자를 넣으면 값으로 보인다.
    mcp.text(
        "type_text",
        json!({ "id": "pull-input", "text": "alpine:3.20" }),
    );
    let snapshot = mcp.text("snapshot", json!({ "text": false }));
    assert!(snapshot.contains("alpine:3.20"), "{snapshot}");

    // 없는 ID는 클릭하지 않고 오류로.
    let missing = mcp.rpc(
        "tools/call",
        json!({ "name": "click", "arguments": { "id": "no-such-element" } }),
    );
    assert_eq!(missing["isError"], true);

    // 화면 이동, 좁은 창, 테마.
    mcp.text("navigate", json!({ "page": "usage" }));
    let resized = mcp.text("resize", json!({ "width": 998, "height": 700 }));
    assert!(resized.contains("998"), "{resized}");
    mcp.text("set_theme", json!({ "theme": "dark" }));
    let windows = mcp.text("windows", json!({}));
    assert!(windows.contains("(main)"), "{windows}");

    assert_eq!(mcp.text("quit", json!({})), "quit");
    let status = mcp.text("status", json!({}));
    assert!(status.contains("not running"), "{status}");
}
