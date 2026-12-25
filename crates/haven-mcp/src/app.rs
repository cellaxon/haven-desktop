//! 앱 자식 프로세스. 표준 입력으로 명령 줄을 보내고 표준 출력에서 같은 `id`의 답 줄을 기다린다.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::server::{AppLink, LaunchOptions};

/// 앱이 첫 화면을 그리고 `ready`를 알릴 때까지 기다리는 시간. 첫 실행은 백엔드 확인이 길다.
const READY_TIMEOUT: Duration = Duration::from_secs(90);
/// 표준 오류에서 남겨 둘 마지막 줄 수(앱이 죽었을 때 보여 준다).
const STDERR_LINES: usize = 40;

pub struct AppProcess {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    stderr: Arc<Mutex<VecDeque<String>>>,
    next_id: u64,
    home: PathBuf,
}

/// 앱 실행 파일: `HAVEN_MCP_APP`이 있으면 그것, 없으면 이 프로그램 옆의 `haven-desktop.exe`.
fn app_exe() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("HAVEN_MCP_APP") {
        return Ok(PathBuf::from(path));
    }
    let me = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe = me.with_file_name(if cfg!(windows) {
        "haven-desktop.exe"
    } else {
        "haven-desktop"
    });
    if exe.exists() {
        Ok(exe)
    } else {
        Err(format!(
            "앱 실행 파일이 없습니다: {}. scripts/mcp-setup.ps1로 빌드하세요.",
            exe.display()
        ))
    }
}

/// 점검용 앱의 설정·로그 폴더. 사용자의 실제 설정을 건드리지 않도록 따로 둔다.
fn automation_home(exe: &std::path::Path) -> PathBuf {
    match std::env::var_os("HAVEN_MCP_HOME") {
        Some(home) => PathBuf::from(home),
        None => exe
            .parent()
            .map(|d| d.join("automation-home"))
            .unwrap_or_else(|| PathBuf::from("automation-home")),
    }
}

pub fn launch(options: &LaunchOptions) -> Result<Box<dyn AppLink>, String> {
    let exe = app_exe()?;
    let home = automation_home(&exe);
    if options.fresh_home && home.exists() {
        std::fs::remove_dir_all(&home).map_err(|e| {
            format!(
                "점검용 설정 폴더를 비우지 못했습니다({}): {e}",
                home.display()
            )
        })?;
    }
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;

    let mut command = Command::new(&exe);
    command
        .arg("--automation")
        .env("HAVEN_AUTOMATION_HOME", &home)
        .env("HAVEN_AUTOMATION_BACKEND", &options.backend)
        .env("HAVEN_AUTOMATION_THEME", &options.theme)
        .env(
            "HAVEN_AUTOMATION_SIZE",
            format!("{}x{}", options.width, options.height),
        )
        .env(
            "HAVEN_AUTOMATION_VISIBLE",
            if options.visible { "1" } else { "0" },
        )
        .env(
            "HAVEN_AUTOMATION_DOCKER_DISTROS",
            options.docker_distros.join(","),
        )
        .env("HAVEN_DESKTOP_LANG", &options.lang)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("앱을 띄우지 못했습니다({}): {e}", exe.display()))?;
    let stdin = child.stdin.take().ok_or("stdin 없음")?;
    let stdout = child.stdout.take().ok_or("stdout 없음")?;
    let stderr = child.stderr.take().ok_or("stderr 없음")?;

    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let tail = Arc::new(Mutex::new(VecDeque::new()));
    {
        let tail = tail.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                        let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
                        if tail.len() == STDERR_LINES {
                            tail.pop_front();
                        }
                        tail.push_back(line);
                    }
                }
            }
        });
    }

    let mut app = AppProcess {
        child,
        stdin,
        lines,
        stderr: tail,
        next_id: 1,
        home,
    };
    app.wait_ready()?;
    Ok(Box::new(app))
}

impl AppProcess {
    fn wait_ready(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + READY_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        if v["event"] == "ready" {
                            return Ok(());
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    let _ = self.child.kill();
                    return Err(format!(
                        "앱이 {}초 안에 준비되지 않았습니다.{}",
                        READY_TIMEOUT.as_secs(),
                        self.stderr_note()
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let code = self.child.wait().ok().and_then(|s| s.code());
                    return Err(format!(
                        "앱이 준비 전에 끝났습니다(종료 코드 {code:?}). `automation` 기능으로 빌드했는지 확인하세요.{}",
                        self.stderr_note()
                    ));
                }
            }
        }
    }

    fn stderr_note(&self) -> String {
        let tail = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        if tail.is_empty() {
            String::new()
        } else {
            format!(
                "\n표준 오류 마지막 줄:\n{}",
                tail.iter().cloned().collect::<Vec<_>>().join("\n")
            )
        }
    }
}

impl AppLink for AppProcess {
    fn request(&mut self, cmd: &str, args: &Value, timeout: Duration) -> Result<Value, String> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return Err(format!("앱이 끝났습니다({status}).{}", self.stderr_note()));
        }
        let id = self.next_id;
        self.next_id += 1;
        let line = json!({ "id": id, "cmd": cmd, "args": args }).to_string();
        writeln!(self.stdin, "{line}")
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("앱에 명령을 보내지 못했습니다: {e}{}", self.stderr_note()))?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    // 앞선 명령이 시간을 넘겨 늦게 온 답은 버린다.
                    if v["id"].as_u64() == Some(id) {
                        return Ok(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(format!(
                        "앱이 {}초 안에 답하지 않았습니다.",
                        timeout.as_secs()
                    ))
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let status = self.child.wait().map(|s| s.to_string()).unwrap_or_default();
                    return Err(format!("앱이 끝났습니다({status}).{}", self.stderr_note()));
                }
            }
        }
    }

    fn status(&mut self) -> String {
        match self.child.try_wait() {
            Ok(None) => format!(
                "실행 중(pid {}). 점검용 설정 폴더: {}",
                self.child.id(),
                self.home.display()
            ),
            Ok(Some(status)) => format!("끝남({status}).{}", self.stderr_note()),
            Err(e) => format!("상태를 알 수 없음: {e}"),
        }
    }

    fn quit(&mut self) {
        // 먼저 정상 종료를 부탁하고, 답이 없으면 끝낸다.
        let _ = self.request("quit", &json!({}), Duration::from_secs(5));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for AppProcess {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
