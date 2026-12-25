//! wslc 프로세스 실행기.
//!
//! - [`Runner::run`]: 끝날 때까지 기다리는 단발 명령.
//! - [`Runner::stream`]: `events`, `logs -f`처럼 오래 도는 명령. 표준 출력을 줄 단위로
//!   [`Stream`]에 흘려보내고, [`Stream`]을 버리면 프로세스를 끝낸다.
//!
//! 모든 자식 프로세스는 [`crate::job`]에 넣어 앱이 강제 종료되어도 남지 않게 한다.

use std::io::{BufRead as _, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::{cancel, diag, job, Error, Result};

/// 단발 명령의 기본 시간 제한. 쉬고 있던 wslc 세션이 깨어나는 시간을 넉넉히 잡았다.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

/// 실행할 프로그램과 전역 옵션.
#[derive(Debug, Clone)]
pub struct Runner {
    program: PathBuf,
    /// 프로그램 앞에 붙는 고정 인자. 예: `--session 2`.
    prefix: Vec<String>,
    /// [`Runner::run`]이 기다리는 최대 시간. 넘으면 프로세스를 끝내고 [`Error::Timeout`].
    timeout: Duration,
    /// 자식 프로세스에 더할 환경 변수. 예: `wsl.exe`가 UTF-8로 쓰게 하는 `WSL_UTF8=1`.
    env: Vec<(String, String)>,
}

impl Runner {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            prefix: Vec::new(),
            timeout: DEFAULT_TIMEOUT,
            env: Vec::new(),
        }
    }

    /// 자식 프로세스에 환경 변수를 더한다(값은 진단 로그에 남지 않는다).
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// 모든 명령 앞에 붙일 인자를 더한다.
    pub fn with_prefix(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.prefix.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// 전역 옵션을 붙인 인자 목록. 의사 콘솔(ConPTY)처럼 이 crate 밖에서 프로세스를 띄울 때 쓴다.
    pub fn args_with_prefix(&self, args: &[&str]) -> Vec<String> {
        self.prefix
            .iter()
            .cloned()
            .chain(args.iter().map(|a| a.to_string()))
            .collect()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.prefix).args(args).stdin(Stdio::null());
        cmd.envs(self.env.iter().map(|(k, v)| (k, v)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // GUI 앱에서 콘솔 창이 깜빡이지 않게 한다.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd
    }

    fn label(&self) -> String {
        self.program
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn log_args<'a>(&'a self, args: &[&'a str]) -> Vec<&'a str> {
        self.prefix
            .iter()
            .map(String::as_str)
            .chain(args.iter().copied())
            .collect()
    }

    /// 새 콘솔 창에서 명령을 띄우고 기다리지 않는다. `exec -it`처럼 사람이 직접 쓰는 창용.
    ///
    /// 이 창은 사용자의 것이므로 앱이 끝나도 닫히지 않게 Job Object에 넣지 않는다.
    ///
    /// `cmd /c start`로 띄운다. 프로세스를 직접 `CREATE_NEW_CONSOLE`로 띄우면 표준 입출력
    /// 핸들이 부모에게서 넘어가 새 창이 아니라 부모의 파이프에 붙는다(실제로 확인함).
    /// `args`는 호출하는 쪽에서 검증한 값이어야 한다(셸을 거치므로).
    pub fn spawn_console(&self, args: &[&str]) -> Result<()> {
        let all: Vec<&str> = self
            .prefix
            .iter()
            .map(String::as_str)
            .chain(args.iter().copied())
            .collect();
        if let Some(bad) = all.iter().find(|a| {
            a.is_empty()
                || a.chars()
                    .any(|c| matches!(c, '"' | '&' | '|' | '<' | '>' | '^' | '%' | ' '))
        }) {
            return Err(Error::Cli {
                code: None,
                message: crate::tr!(
                    "터미널 인자에 쓸 수 없는 글자가 있습니다: {bad:?}",
                    "Terminal argument has a character that isn't allowed: {bad:?}"
                ),
            });
        }
        let mut cmd = Command::new("cmd.exe");
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.raw_arg(console_command_line(
                &self.program.display().to_string(),
                &all,
            ));
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let result = cmd.spawn().map(drop).map_err(Error::from);
        let outcome = match &result {
            Ok(()) => "spawned".to_string(),
            Err(err) => format!("failed {err}"),
        };
        diag::command(
            &self.label(),
            &self.log_args(args),
            &outcome,
            Duration::ZERO,
        );
        result
    }

    /// 명령을 끝까지 실행하고 표준 출력을 돌려준다. 시간 제한은 [`Runner::with_timeout`].
    ///
    /// 0이 아닌 코드로 끝나면 표준 오류(비어 있으면 표준 출력)를 그대로 담은
    /// [`Error::Cli`]를 돌려준다.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        self.run_with_timeout(args, self.timeout)
    }

    /// 표준 입력에 `input`을 넣고 실행한다. 암호처럼 명령 줄에 남기면 안 되는 값용.
    /// `input`은 진단 로그에 기록하지 않는다.
    pub fn run_with_stdin(&self, args: &[&str], input: &str) -> Result<String> {
        let started = Instant::now();
        let result = self
            .run_inner_with(args, self.timeout, Some(input))
            .map(|out| String::from_utf8_lossy(&out).into_owned());
        let outcome = match &result {
            Ok(_) => "exit=0".to_string(),
            Err(err) => format!("failed {err}").chars().take(160).collect(),
        };
        diag::command(
            &self.label(),
            &self.log_args(args),
            &outcome,
            started.elapsed(),
        );
        result
    }

    /// 이 명령에만 다른 시간 제한을 쓴다. 컨테이너 중지처럼 오래 걸릴 수 있는 명령용.
    pub fn run_with_timeout(&self, args: &[&str], timeout: Duration) -> Result<String> {
        self.run_logged(args, timeout)
            .map(|out| String::from_utf8_lossy(&out).into_owned())
    }

    /// [`Runner::run`]과 같되 표준 출력을 바이트 그대로 돌려준다(파일 내용 등 글이 아닐 수 있는 것).
    pub fn run_bytes(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.run_logged(args, self.timeout)
    }

    fn run_logged(&self, args: &[&str], timeout: Duration) -> Result<Vec<u8>> {
        let started = Instant::now();
        let result = self.run_inner_with(args, timeout, None);
        let outcome = match &result {
            Ok(_) => "exit=0".to_string(),
            Err(Error::Cli { code, message }) => format!(
                "exit={} {}",
                code.map_or("?".into(), |c| c.to_string()),
                message.chars().take(160).collect::<String>()
            ),
            Err(err) => format!("failed {err}"),
        };
        diag::command(
            &self.label(),
            &self.log_args(args),
            &outcome,
            started.elapsed(),
        );
        result
    }

    fn run_inner_with(
        &self,
        args: &[&str],
        timeout: Duration,
        input: Option<&str>,
    ) -> Result<Vec<u8>> {
        if cancel::requested() {
            return Err(Error::Cancelled);
        }
        let mut command = self.command(args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        if input.is_some() {
            command.stdin(Stdio::piped());
        }
        let mut child = command.spawn()?;
        job::assign(&child);
        if let Some(input) = input {
            use std::io::Write as _;
            if let Some(mut stdin) = child.stdin.take() {
                // 쓰고 닫아야 상대가 입력 끝을 안다.
                let _ = stdin.write_all(input.as_bytes());
            }
        }

        // 파이프 버퍼가 차서 프로세스가 멈추지 않도록 두 출력을 따로 끝까지 읽는다.
        let read_all = |mut pipe: Box<dyn std::io::Read + Send>| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                buf
            })
        };
        let (stdout, stderr) = take_pipes(&mut child)?;
        let stdout = read_all(Box::new(stdout));
        let stderr = read_all(Box::new(stderr));

        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Timeout {
                    seconds: timeout.as_secs(),
                });
            }
            if cancel::requested() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Cancelled);
            }
            thread::sleep(Duration::from_millis(5));
        };

        let stdout = stdout.join().unwrap_or_default();
        if status.success() {
            return Ok(stdout);
        }
        let stdout = String::from_utf8_lossy(&stdout).into_owned();
        let stderr = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).into_owned();
        let message = if stderr.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        Err(Error::Cli {
            code: status.code(),
            message,
        })
    }

    /// 오래 도는 명령을 시작한다. 표준 출력의 각 줄을 `parse`로 바꿔 흘려보낸다.
    ///
    /// `parse`가 `None`을 돌려준 줄은 건너뛴다(형식이 바뀐 줄 하나 때문에 스트림 전체가
    /// 끊기지 않게 하기 위함이다. 건너뛴 사실은 `parse` 쪽에서 기록한다).
    pub fn stream<T, F>(&self, args: &[&str], parse: F) -> Result<Stream<T>>
    where
        T: Send + 'static,
        F: Fn(&str) -> Option<T> + Send + Sync + 'static,
    {
        self.spawn_stream(args, false, move |_, line| parse(line))
    }

    /// 표준 출력과 표준 오류를 함께 줄 단위로 흘려보낸다. `logs`처럼 컨테이너의 두 출력이
    /// 각각 wslc의 두 출력으로 나오는 명령용. 두 출력 사이의 순서는 줄 단위로만 보장된다.
    pub fn stream_merged<T, F>(&self, args: &[&str], parse: F) -> Result<Stream<T>>
    where
        T: Send + 'static,
        F: Fn(Source, &str) -> Option<T> + Send + Sync + 'static,
    {
        self.spawn_stream(args, true, parse)
    }

    fn spawn_stream<T, F>(&self, args: &[&str], merge_stderr: bool, parse: F) -> Result<Stream<T>>
    where
        T: Send + 'static,
        F: Fn(Source, &str) -> Option<T> + Send + Sync + 'static,
    {
        let parse = Arc::new(parse);
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| {
                diag::command(
                    &self.label(),
                    &self.log_args(args),
                    &format!("failed {err}"),
                    Duration::ZERO,
                );
                Error::from(err)
            })?;
        job::assign(&child);

        let label = format!(
            "{} {}",
            self.label(),
            diag::redact_args(&self.log_args(args)).join(" ")
        );
        diag::info(&format!("stream start pid={} {label}", child.id()));

        let (stdout, stderr) = take_pipes(&mut child)?;
        let pid = child.id();
        let child = Arc::new(Mutex::new(child));
        let (tx, rx) = async_channel::unbounded();

        // 표준 오류: 합치는 경우에는 줄마다 흘려보내고 마지막 몇 줄을 오류 문구로 남긴다.
        // 아니면 버퍼가 차서 프로세스가 멈추지 않도록 따로 읽어 앞부분만 보관한다.
        let stderr_reader = {
            let tx = tx.clone();
            let parse = parse.clone();
            thread::Builder::new()
                .name("wslc-stream-stderr".into())
                .spawn(move || {
                    if !merge_stderr {
                        let mut text = String::new();
                        let _ = BufReader::new(stderr)
                            .take(64 * 1024)
                            .read_to_string(&mut text);
                        return text;
                    }
                    let mut tail: std::collections::VecDeque<String> = Default::default();
                    for line in BufReader::new(stderr).lines() {
                        let Ok(line) = line else { break };
                        let line = line.trim_end_matches('\r');
                        if line.trim().is_empty() {
                            continue;
                        }
                        if tail.len() == 5 {
                            tail.pop_front();
                        }
                        tail.push_back(line.to_string());
                        if let Some(item) = parse(Source::Stderr, line) {
                            if tx.send_blocking(StreamItem::Item(item)).is_err() {
                                break;
                            }
                        }
                    }
                    tail.into_iter().collect::<Vec<_>>().join("\n")
                })
                .map_err(Error::Spawn)?
        };

        let reader_child = child.clone();
        let started = Instant::now();
        thread::Builder::new()
            .name("wslc-stream-stdout".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    // 로그의 들여쓰기(스택 추적 등)를 살리기 위해 앞 공백은 남긴다.
                    let line = line.trim_end_matches('\r');
                    if line.trim().is_empty() {
                        continue;
                    }
                    if let Some(item) = parse(Source::Stdout, line) {
                        if tx.send_blocking(StreamItem::Item(item)).is_err() {
                            // 받는 쪽이 사라졌다. 프로세스는 Stream의 Drop이 끝낸다.
                            return;
                        }
                    }
                }
                let status = wait_child(&reader_child);
                let stderr = stderr_reader.join().unwrap_or_default();
                let end = match status {
                    Some(status) if status.success() => Ok(()),
                    status => Err(Error::Cli {
                        code: status.and_then(|s| s.code()),
                        message: stderr.trim().to_string(),
                    }),
                };
                diag::info(&format!(
                    "stream end pid={pid} {label} -> {} ({} ms)",
                    match &end {
                        Ok(()) => "exit=0".to_string(),
                        Err(Error::Cli { code, message }) => format!(
                            "exit={} {}",
                            code.map_or("?".into(), |c| c.to_string()),
                            message.chars().take(160).collect::<String>()
                        ),
                        Err(err) => format!("{err}").chars().take(160).collect(),
                    },
                    started.elapsed().as_millis()
                ));
                let _ = tx.send_blocking(StreamItem::Ended(end));
            })
            .map_err(Error::Spawn)?;

        Ok(Stream::from_rx(rx, Some(Guard { child, pid })))
    }
}

/// `cmd.exe`에 넘길 명령 줄. 새 콘솔 창에서 `program args`를 실행하고, 실패하면(종료 코드가
/// 0이 아니면) 창을 닫지 않고 기다려 오류 문구를 읽을 수 있게 한다.
///
/// - `start "wslc"`: 첫 따옴표 인자는 창 제목이다.
/// - `cmd /c ""경로" 인자 || pause"`: 바깥 따옴표는 cmd가 벗기고, 경로의 공백은 안쪽 따옴표가 지킨다.
/// - `args`는 이미 검증한 값(따옴표·특수 문자 없음)이어야 한다.
fn console_command_line(program: &str, args: &[&str]) -> String {
    format!(
        "/d /c start \"wslc\" cmd.exe /d /c \"\"{program}\" {} || pause\"",
        args.join(" ")
    )
}

/// 자식이 끝날 때까지 잠깐씩 잠금을 놓으며 기다린다(Drop의 kill과 교착을 피한다).
fn wait_child(child: &Mutex<Child>) -> Option<std::process::ExitStatus> {
    loop {
        {
            let mut child = child.lock().unwrap_or_else(|e| e.into_inner());
            match child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => {}
                Err(_) => return None,
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// 줄이 나온 출력.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Stdout,
    Stderr,
}

/// 스트림에서 나오는 값.
#[derive(Debug)]
pub enum StreamItem<T> {
    Item(T),
    /// 프로세스가 끝났다. 이후로는 값이 오지 않는다.
    Ended(Result<()>),
}

struct Guard {
    child: Arc<Mutex<Child>>,
    pid: u32,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(None) = child.try_wait() {
            let _ = child.kill();
            let _ = child.wait();
            diag::info(&format!("stream stopped pid={}", self.pid));
        }
    }
}

/// 합친 스트림에서 값마다 거치는 함수. `None`이면 그 값을 버린다.
pub type StreamMap<T> = Box<dyn Fn(T) -> Option<T> + Send + Sync>;

/// 값을 받는 곳, 그 값이 거칠 함수, 끝나도 합친 스트림을 끝내지 않는지(덜 중요한 곳).
type Inlet<T> = (
    async_channel::Receiver<StreamItem<T>>,
    Option<StreamMap<T>>,
    bool,
);

/// [`Stream::merge`]에 넣는 스트림 하나.
pub struct MergeSource<T> {
    pub stream: Stream<T>,
    /// 값마다 거칠 함수(`None`이면 그대로).
    pub map: Option<StreamMap<T>>,
    /// 참이면 이 스트림이 끝나도 합친 스트림은 계속된다(끝난 사유는 진단 로그에만).
    pub optional: bool,
}

/// 오래 도는 명령의 출력. 버리면 프로세스를 끝낸다.
pub struct Stream<T> {
    /// 값을 받는 곳. 보통 하나이고, [`Stream::merge`]로 합치면 여럿이다.
    sources: Vec<Inlet<T>>,
    guard: Option<Guard>,
    /// [`Stream::merge`]로 합친 스트림들의 프로세스. 버리면 함께 끝난다.
    merged: Vec<Guard>,
}

impl<T> Stream<T> {
    fn from_rx(rx: async_channel::Receiver<StreamItem<T>>, guard: Option<Guard>) -> Self {
        Stream {
            sources: vec![(rx, None, false)],
            guard,
            merged: Vec::new(),
        }
    }

    /// 프로세스 없이 값을 직접 넣는 스트림. 테스트와 가짜 백엔드용.
    pub fn channel() -> (async_channel::Sender<StreamItem<T>>, Stream<T>) {
        let (tx, rx) = async_channel::unbounded();
        (tx, Stream::from_rx(rx, None))
    }

    /// 여러 스트림을 하나로 합친다. 값마다 그 스트림의 `map`을 거친다(값을 버리려면 `None`).
    /// 꼭 있어야 하는 스트림이 끝나면([`StreamItem::Ended`]) 그 결과를 내보낸다. `optional`인
    /// 스트림이 끝나면 그것만 빠진다. 합친 스트림을 버리면 모두 끝난다.
    /// 스레드를 쓰지 않고 받는 쪽에서 모든 곳을 함께 기다린다.
    pub fn merge(sources: Vec<MergeSource<T>>) -> Stream<T> {
        let mut merged = Stream {
            sources: Vec::new(),
            guard: None,
            merged: Vec::new(),
        };
        for MergeSource {
            stream: mut source,
            mut map,
            optional,
        } in sources
        {
            merged.merged.extend(source.guard.take());
            merged.merged.append(&mut source.merged);
            // 프로세스 스트림은 받는 곳이 하나다. 이미 합친 것을 다시 합치면 안쪽 함수를 그대로 둔다.
            for (rx, inner, inner_optional) in source.sources.drain(..) {
                let map = inner.or_else(|| map.take());
                merged.sources.push((rx, map, optional || inner_optional));
            }
        }
        merged
    }

    fn apply(
        map: &Option<StreamMap<T>>,
        optional: bool,
        item: StreamItem<T>,
    ) -> Option<StreamItem<T>> {
        match (item, map) {
            (StreamItem::Ended(end), _) if optional => {
                if let Err(err) = end {
                    diag::warn(&format!("합친 스트림 하나가 끊김(나머지는 계속): {err}"));
                }
                None
            }
            (StreamItem::Item(value), Some(map)) => map(value).map(StreamItem::Item),
            (item, _) => Some(item),
        }
    }

    /// 다음 값을 기다린다. 보내는 쪽이 모두 사라지면 `None`.
    pub async fn next(&self) -> Option<StreamItem<T>> {
        if let [(rx, None, false)] = self.sources.as_slice() {
            return rx.recv().await.ok();
        }
        use std::future::Future as _;
        use std::task::Poll;
        // 받는 곳마다 기다리는 future를 하나씩 두고 함께 살핀다(깨우기를 놓치지 않게 살려 둔다).
        let mut waits: Vec<_> = self
            .sources
            .iter()
            .map(|(rx, _, _)| Some(Box::pin(rx.recv())))
            .collect();
        std::future::poll_fn(|cx| {
            let mut open = false;
            // 받는 곳과 그 기다림은 같은 차례로 짝지어 있다.
            for ((rx, map, optional), slot) in self.sources.iter().zip(waits.iter_mut()) {
                while let Some(wait) = slot.as_mut() {
                    match wait.as_mut().poll(cx) {
                        Poll::Ready(Ok(item)) => {
                            *slot = Some(Box::pin(rx.recv()));
                            if let Some(item) = Self::apply(map, *optional, item) {
                                return Poll::Ready(Some(item));
                            }
                        }
                        Poll::Ready(Err(_)) => {
                            *slot = None;
                            break;
                        }
                        Poll::Pending => {
                            open = true;
                            break;
                        }
                    }
                }
            }
            if open {
                Poll::Pending
            } else {
                Poll::Ready(None)
            }
        })
        .await
    }

    /// 이미 도착한 값을 기다리지 않고 꺼낸다. 줄이 몰려올 때 한 번에 모아 처리하는 데 쓴다.
    pub fn try_next(&self) -> Option<StreamItem<T>> {
        for (rx, map, optional) in &self.sources {
            while let Ok(item) = rx.try_recv() {
                if let Some(item) = Self::apply(map, *optional, item) {
                    return Some(item);
                }
            }
        }
        None
    }

    /// 블로킹으로 다음 값을 기다린다. UI 스레드에서 부르지 않는다.
    pub fn next_blocking(&self) -> Option<StreamItem<T>> {
        if let [(rx, None, false)] = self.sources.as_slice() {
            return rx.recv_blocking().ok();
        }
        loop {
            if let Some(item) = self.try_next() {
                return Some(item);
            }
            if self
                .sources
                .iter()
                .all(|(rx, _, _)| rx.is_closed() && rx.is_empty())
            {
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// 실행 중인 프로세스 ID. 가짜 스트림이면 `None`.
    pub fn pid(&self) -> Option<u32> {
        self.guard
            .as_ref()
            .or_else(|| self.merged.first())
            .map(|g| g.pid)
    }

    /// 프로세스를 끝낸다. 버리는 것과 같다.
    pub fn stop(&mut self) {
        self.guard.take();
        self.merged.clear();
    }
}
/// 띄운 프로세스의 표준 출력·오류 파이프를 꺼낸다. 둘 다 `Stdio::piped()`로 띄우므로 늘 있지만,
/// 없으면 멈추지 않고 프로세스를 끝낸 뒤 실행 오류로 알린다.
fn take_pipes(child: &mut Child) -> Result<(std::process::ChildStdout, std::process::ChildStderr)> {
    match (child.stdout.take(), child.stderr.take()) {
        (Some(stdout), Some(stderr)) => Ok((stdout, stderr)),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            Err(Error::Spawn(std::io::Error::other(
                "the output pipes of the process are missing",
            )))
        }
    }
}

#[cfg(all(test, windows))]
// clippy의 시험 허용은 `cfg(test)` 하나일 때만 알아본다.
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn cmd() -> Runner {
        Runner::new("cmd.exe").with_prefix(["/d", "/c"])
    }

    #[test]
    fn run_returns_stdout() {
        let out = cmd().run(&["echo hello"]).unwrap();
        assert_eq!(out.trim(), "hello");
    }

    #[test]
    fn run_reports_cli_error_with_exit_code() {
        let err = cmd().run(&["echo boom 1>&2 & exit /b 3"]).unwrap_err();
        match err {
            Error::Cli { code, message } => {
                assert_eq!(code, Some(3));
                assert_eq!(message, "boom");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_cancelled_scope_kills_the_command_or_does_not_start_it() {
        use crate::cancel::{scope, CancelToken};
        let token = CancelToken::new();
        let canceller = token.clone();
        let started = Instant::now();
        let stopper = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            canceller.cancel();
        });
        // 30초 기다리는 명령을 취소하면 곧 끝난다.
        let result = scope(&token, || {
            Runner::new("powershell.exe").run(&["-NoProfile", "-Command", "Start-Sleep 30"])
        });
        stopper.join().unwrap();
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        // 이미 취소된 토큰이면 띄우지 않는다(없는 프로그램이어도 NotInstalled가 아니라 Cancelled).
        let result = scope(&token, || Runner::new("no-such-program.exe").run(&["x"]));
        assert!(matches!(result, Err(Error::Cancelled)));
    }

    #[test]
    fn run_with_stdin_feeds_input_without_logging_it() {
        // findstr는 표준 입력에서 맞는 줄을 찾아 출력한다.
        let out = Runner::new("findstr.exe")
            .run_with_stdin(&["s3"], "no\ns3cret\n")
            .unwrap();
        assert_eq!(out.trim(), "s3cret");
    }

    #[test]
    fn console_command_line_quotes_the_program_and_pauses_on_failure() {
        assert_eq!(
            console_command_line(
                r"C:\Program Files\WSL\wslc.exe",
                &["exec", "--interactive", "--tty", "web", "/bin/sh"]
            ),
            r#"/d /c start "wslc" cmd.exe /d /c ""C:\Program Files\WSL\wslc.exe" exec --interactive --tty web /bin/sh || pause""#
        );
    }

    #[test]
    fn console_rejects_special_characters_before_reaching_cmd() {
        let runner = Runner::new("wslc");
        for bad in ["a&b", "a|b", "x>y", "%PATH%", "has space", "\"q\"", ""] {
            assert!(
                runner.spawn_console(&["exec", bad]).is_err(),
                "{bad:?}는 거부해야 함"
            );
        }
    }

    #[test]
    fn run_times_out_and_kills_the_process() {
        let started = Instant::now();
        let err = Runner::new("ping.exe")
            .with_timeout(Duration::from_millis(500))
            .run(&["-n", "120", "127.0.0.1"])
            .unwrap_err();
        assert!(matches!(err, Error::Timeout { .. }), "{err:?}");
        // 끝까지 가면 약 2분. 다른 테스트와 함께 돌 때 십수 초씩 멈추는 일이 있어(마감 확인이나
        // 끝내기를 기다리는 데서) 한도를 넉넉히 둔다. 끝내지 못했다면 한도를 크게 넘는다.
        assert!(started.elapsed() < Duration::from_secs(60));
    }

    #[test]
    fn missing_program_is_not_installed() {
        let err = Runner::new("definitely-not-a-real-program-xyz")
            .run(&[])
            .unwrap_err();
        assert!(matches!(err, Error::NotInstalled));
    }

    #[test]
    fn stream_yields_lines_then_ends() {
        let stream = cmd()
            .stream(&["echo one& echo.& echo skip& echo two"], |line| {
                (line != "skip").then(|| line.to_string())
            })
            .unwrap();
        let mut lines = Vec::new();
        loop {
            match stream.next_blocking() {
                Some(StreamItem::Item(line)) => lines.push(line),
                Some(StreamItem::Ended(end)) => {
                    assert!(end.is_ok());
                    break;
                }
                None => panic!("stream closed without Ended"),
            }
        }
        assert_eq!(lines, ["one", "two"]);
    }

    #[test]
    fn merged_stream_yields_both_outputs_and_keeps_indentation() {
        let stream = cmd()
            .stream_merged(
                &["echo out1& echo   err1 1>&2& echo out2"],
                |source, line| Some((source, line.to_string())),
            )
            .unwrap();
        let mut items = Vec::new();
        loop {
            match stream.next_blocking() {
                Some(StreamItem::Item(item)) => items.push(item),
                Some(StreamItem::Ended(end)) => {
                    assert!(end.is_ok());
                    break;
                }
                None => panic!("stream closed without Ended"),
            }
        }
        let out: Vec<_> = items
            .iter()
            .filter(|(s, _)| *s == Source::Stdout)
            .map(|(_, l)| l.as_str())
            .collect();
        let err: Vec<_> = items
            .iter()
            .filter(|(s, _)| *s == Source::Stderr)
            .map(|(_, l)| l.trim_end())
            .collect();
        assert_eq!(out, ["out1", "out2"]);
        assert_eq!(err, ["  err1"], "앞 공백은 남아야 함");
    }

    #[test]
    fn stream_failure_carries_stderr() {
        let stream = cmd()
            .stream(&["echo nope 1>&2 & exit /b 2"], |l| Some(l.to_string()))
            .unwrap();
        match stream.next_blocking() {
            Some(StreamItem::Ended(Err(Error::Cli { code, message }))) => {
                assert_eq!(code, Some(2));
                assert_eq!(message, "nope");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    fn process_alive(pid: u32) -> bool {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }

    #[test]
    fn dropping_stream_kills_process() {
        // 약 30초 동안 도는 명령.
        let stream = Runner::new("ping.exe")
            .stream(&["-n", "30", "127.0.0.1"], |l| Some(l.to_string()))
            .unwrap();
        let pid = stream.pid().unwrap();
        assert!(process_alive(pid));
        drop(stream);
        assert!(!process_alive(pid), "스트림을 버리면 프로세스가 끝나야 함");
    }
}
