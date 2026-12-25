//! WSL 배포판 안의 Docker Engine을 docker CLI로 다루는 백엔드.
//!
//! `wsl.exe -d <배포판> --exec docker …`로 실행한다(셸을 거치지 않아 인자가 그대로 넘어간다).
//! docker의 `--format json` 출력은 wslc와 필드 이름이 같아 같은 모델로 읽는다. 다른 점:
//!
//! - 명령 이름: wslc의 `list`·`remove`는 docker에서 `container ls`·`rm`이다.
//! - Windows 경로는 배포판 경로(`/mnt/c/…`)로 바꿔 넘긴다(`cp`, `save`, `load`, `build` 등).
//! - wslc 세션 전용 기능(세션 끝내기, 세션 디스크)은 없다. 세션 Docker로 하던 일
//!   ([`crate::session_docker`])은 이 엔진에서 바로 docker 명령으로 한다.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use crate::i18n::tr;
use crate::{
    check_file_path, check_import_file, check_load_file, check_object_id, check_shell,
    container_detail_from, disk, files, form_error, image_ref, last_line, parse_json_lines,
    pretty_json, write_via_partial, Backend, BuildForm, Container, ContainerDetail, ContainerStats,
    Error, Event, Image, Info, LogLine, LoginForm, Network, NetworkForm, Result, RunSpec, Runner,
    Source, Stream, TerminalCommand, Volume, VolumeDriver, VolumeForm, FILE_TIMEOUT, LONG_TIMEOUT,
};

/// 배포판 확인(`docker version`)의 시간 제한. 멈춰 있던 배포판이 켜지는 시간을 포함한다.
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// Docker Desktop이 만드는 배포판. 대상이 아니므로 찾기에서 뺀다.
const DOCKER_DESKTOP_DISTROS: [&str; 2] = ["docker-desktop", "docker-desktop-data"];

/// `wsl.exe` 경로. 시스템 폴더의 것을 먼저 쓴다.
fn wsl_exe() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join("wsl.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("wsl.exe"))
}

/// 배포판 이름: 글자·숫자·`.`·`_`·`-`만, `-`로 시작하지 않는다(wsl.exe 옵션으로 읽히지 않게).
pub fn check_distro(name: &str) -> Result<&str> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(name)
    } else {
        Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "배포판 이름으로 쓸 수 없습니다: {name}",
                "Not a valid distribution name: {name}"
            ),
        })
    }
}

/// 설치된 WSL 배포판 이름(Docker Desktop 것 제외). `running_only`면 실행 중인 것만.
/// 배포판을 켜지 않는다.
pub fn list_distros(running_only: bool) -> Result<Vec<String>> {
    let runner = Runner::new(wsl_exe())
        .with_env("WSL_UTF8", "1")
        .with_timeout(PROBE_TIMEOUT);
    let mut args = vec!["--list", "--quiet"];
    if running_only {
        args.push("--running");
    }
    Ok(parse_distro_list(&runner.run(&args)?))
}

fn parse_distro_list(out: &str) -> Vec<String> {
    out.lines()
        // WSL_UTF8을 모르는 오래된 wsl.exe는 UTF-16으로 쓴다. 그때 남는 NUL을 지운다.
        .map(|line| line.replace('\0', "").trim().to_string())
        .filter(|line| !line.is_empty())
        .filter(|line| !DOCKER_DESKTOP_DISTROS.contains(&line.as_str()))
        .filter(|line| check_distro(line).is_ok())
        .collect()
}

/// 배포판의 Docker 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerStatus {
    /// 쓸 수 있다. 서버(Engine) 버전.
    Ready { version: String },
    /// 배포판에 docker 명령이 없다.
    NotInstalled,
    /// docker는 있지만 기본 사용자가 소켓에 접근할 수 없다(docker 그룹이 아님).
    NoPermission,
    /// docker 명령은 있지만 데몬이 돌지 않는다.
    DaemonDown,
    /// 그 밖의 실패. CLI가 낸 문구.
    Failed(String),
}

impl DockerStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, DockerStatus::Ready { .. })
    }

    /// 화면에 보일 설명.
    pub fn describe(&self) -> String {
        match self {
            DockerStatus::Ready { version } => crate::tr!(
                "Docker Engine {version}",
                "Docker Engine {version}"
            ),
            DockerStatus::NotInstalled => tr(
                "Docker Engine이 설치되어 있지 않습니다.",
                "Docker Engine isn't installed.",
            )
            .into(),
            DockerStatus::NoPermission => tr(
                "기본 사용자가 Docker에 접근할 수 없습니다. 배포판에서 `sudo usermod -aG docker $USER`를 실행한 뒤 배포판을 다시 시작하세요.",
                "The default user can't reach Docker. In the distribution, run `sudo usermod -aG docker $USER` and restart the distribution.",
            )
            .into(),
            DockerStatus::DaemonDown => tr(
                "Docker 데몬이 실행 중이 아닙니다. 배포판에서 `sudo service docker start`로 시작하세요.",
                "The Docker daemon isn't running. Start it in the distribution with `sudo service docker start`.",
            )
            .into(),
            DockerStatus::Failed(message) => message.clone(),
        }
    }
}

/// `docker version` 실패 문구를 상태로 나눈다.
fn classify_failure(message: &str) -> DockerStatus {
    let lower = message.to_ascii_lowercase();
    if lower.contains("execvpe(docker)") || lower.contains("docker: not found") {
        DockerStatus::NotInstalled
    } else if lower.contains("permission denied") {
        DockerStatus::NoPermission
    } else if lower.contains("cannot connect to the docker daemon")
        || lower.contains("is the docker daemon running")
    {
        DockerStatus::DaemonDown
    } else {
        DockerStatus::Failed(message.trim().to_string())
    }
}

/// 배포판의 Docker를 확인한다. 배포판이 멈춰 있으면 켠다(몇 초 걸릴 수 있다).
pub fn probe(distro: &str) -> DockerStatus {
    match DockerCli::new(distro) {
        Ok(cli) => match cli.server_version() {
            Ok(version) if !version.is_empty() => DockerStatus::Ready { version },
            Ok(_) => DockerStatus::DaemonDown,
            Err(Error::Cli { message, .. }) => classify_failure(&message),
            Err(err) => DockerStatus::Failed(err.to_string()),
        },
        Err(err) => DockerStatus::Failed(err.to_string()),
    }
}

/// 한 배포판의 Docker Engine.
#[derive(Debug)]
pub struct DockerCli {
    distro: String,
    runner: Runner,
    /// 배포판의 Windows 드라이브 연결 위치(보통 `/mnt/`). 처음 쓸 때 묻고, 알아낸 것만 기억한다
    /// (배포판이 켜지는 중이라 실패했으면 다음에 다시 묻는다).
    mount_root: Mutex<Option<String>>,
}

impl DockerCli {
    pub fn new(distro: &str) -> Result<Self> {
        let distro = check_distro(distro)?.to_string();
        // wsl.exe 자신의 오류(배포판 없음 등)도 UTF-8로 받는다.
        let runner = Runner::new(wsl_exe())
            .with_env("WSL_UTF8", "1")
            .with_prefix([
                "-d".to_string(),
                distro.clone(),
                "--exec".to_string(),
                "docker".to_string(),
            ]);
        Ok(Self {
            distro,
            runner,
            mount_root: Mutex::new(None),
        })
    }

    pub fn distro(&self) -> &str {
        &self.distro
    }

    fn server_version(&self) -> Result<String> {
        Ok(self
            .runner
            .run_with_timeout(
                &["version", "--format", "{{.Server.Version}}"],
                PROBE_TIMEOUT,
            )?
            .trim()
            .to_string())
    }

    fn mount_root(&self) -> Result<String> {
        if let Some(root) = self
            .mount_root
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Ok(root);
        }
        let runner = Runner::new(wsl_exe())
            .with_env("WSL_UTF8", "1")
            .with_prefix(["-d".to_string(), self.distro.clone(), "--exec".to_string()]);
        let found = runner
            .run_with_timeout(&["wslpath", "-u", "C:\\"], PROBE_TIMEOUT)
            .map_err(|e| e.to_string())
            .and_then(|out| mount_root_from(out.trim()).ok_or(out));
        if let Ok(root) = &found {
            *self.mount_root.lock().unwrap_or_else(|e| e.into_inner()) = Some(root.clone());
        }
        found.map_err(|message| Error::Cli {
            code: None,
            message: crate::tr!(
                "배포판에서 Windows 드라이브 위치를 알 수 없습니다: {message}",
                "Couldn't find where the distribution mounts Windows drives: {message}"
            ),
        })
    }

    /// Windows 절대 경로를 배포판 경로로 바꾼다. 예: `C:\a b\x.tar` → `/mnt/c/a b/x.tar`.
    pub fn linux_path(&self, path: &str) -> Result<String> {
        // 같은 배포판 안의 파일(\\wsl.localhost\<배포판>\… 또는 \\wsl$\…)은 그 안의 경로로.
        if let Some(inside) = wsl_unc_inside(path.trim(), &self.distro) {
            return Ok(inside);
        }
        let path = check_file_path(path)?;
        to_linux_path(&self.mount_root()?, path).ok_or_else(|| Error::Cli {
            code: None,
            message: crate::tr!(
                "드라이브 문자로 시작하는 경로만 쓸 수 있습니다: {path}",
                "Only paths that start with a drive letter can be used: {path}"
            ),
        })
    }

    /// wslc 모양 인자를 docker 인자로 바꾼다(명령 이름, 경로, 볼륨 드라이버).
    fn dockerize(&self, args: &[String]) -> Result<Vec<String>> {
        let mut out: Vec<String> = Vec::with_capacity(args.len());
        let mut iter = args.iter().peekable();
        match args.first().map(String::as_str) {
            Some("remove") => {
                out.push("rm".into());
                iter.next();
            }
            Some("registry") => {
                iter.next();
            }
            _ => {}
        }
        let is_volume_create = args.len() >= 2 && args[0] == "volume" && args[1] == "create";
        let is_build = args.first().is_some_and(|a| a == "build");
        let is_run = args.first().is_some_and(|a| a == "run");
        while let Some(arg) = iter.next() {
            if is_run && out.len() > 1 && !arg.starts_with('-') {
                // 옵션이 아닌 첫 인자가 이미지다. 그 뒤는 컨테이너 명령이므로 그대로 둔다.
                out.push(arg.clone());
                out.extend(iter.by_ref().cloned());
                break;
            }
            match arg.as_str() {
                "--volume" | "-v" => {
                    out.push(arg.clone());
                    if let Some(value) = iter.next() {
                        out.push(self.volume_spec(value)?);
                    }
                }
                "--env-file" => {
                    out.push(arg.clone());
                    if let Some(value) = iter.next() {
                        out.push(self.linux_path(value)?);
                    }
                }
                "--file" if is_build => {
                    out.push(arg.clone());
                    if let Some(value) = iter.next() {
                        out.push(self.linux_path(value)?);
                    }
                }
                "--driver" if is_volume_create => match iter.next().map(String::as_str) {
                    Some(d) if d == VolumeDriver::Guest.as_arg() => {}
                    Some(other) => {
                        return Err(Error::Cli {
                            code: None,
                            message: crate::tr!(
                                "Docker Engine에서는 '{other}' 볼륨을 만들 수 없습니다.",
                                "Docker Engine can't create a '{other}' volume."
                            ),
                        })
                    }
                    None => {}
                },
                // `--volume=값`·`--env-file=값`처럼 붙여 쓴 꼴(양식의 기타 옵션).
                flag if flag.starts_with("--volume=") || flag.starts_with("-v=") => {
                    let (name, value) = flag.split_once('=').unwrap_or((flag, ""));
                    out.push(format!("{name}={}", self.volume_spec(value)?));
                }
                flag if flag.starts_with("--env-file=") => {
                    let value = &flag["--env-file=".len()..];
                    out.push(format!("--env-file={}", self.linux_path(value)?));
                }
                "--mount" if is_run => {
                    out.push(arg.clone());
                    if let Some(value) = iter.next() {
                        out.push(self.mount_spec(value)?);
                    }
                }
                flag if flag.starts_with("--mount=") => {
                    out.push(format!(
                        "--mount={}",
                        self.mount_spec(&flag["--mount=".len()..])?
                    ));
                }
                flag if is_run && takes_value(flag) => {
                    out.push(arg.clone());
                    out.extend(iter.next().cloned());
                }
                _ => out.push(arg.clone()),
            }
        }
        if is_build {
            // 마지막 인자가 빌드 컨텍스트(폴더)다.
            if let Some(context) = out.last_mut() {
                *context = self.linux_path(context)?;
            }
        }
        Ok(out)
    }

    /// `--volume` 값의 호스트 쪽이 Windows 경로면 배포판 경로로 바꾼다. 이름 있는 볼륨은 그대로.
    fn volume_spec(&self, value: &str) -> Result<String> {
        match split_windows_host(value) {
            Some((host, rest)) => Ok(format!("{}{rest}", self.linux_path(host)?)),
            None => Ok(value.to_string()),
        }
    }

    /// `--mount type=bind,source=C:\x,target=/y`의 `source`/`src`가 Windows 경로면 바꾼다.
    fn mount_spec(&self, value: &str) -> Result<String> {
        value
            .split(',')
            .map(|part| match part.split_once('=') {
                Some((key, path))
                    if matches!(key, "source" | "src")
                        && split_windows_host(&format!("{path}:")).is_some() =>
                {
                    Ok(format!("{key}={}", self.linux_path(path)?))
                }
                _ => Ok(part.to_string()),
            })
            .collect::<Result<Vec<_>>>()
            .map(|parts| parts.join(","))
    }

    /// `docker compose` 인자. [`allowed_compose`]가 허용한 꼴만 받고 `-f` 파일은 배포판 경로로 바꾼다.
    fn compose_args(&self, args: &[String]) -> Result<Vec<String>> {
        if !allowed_compose(args) {
            return Err(Error::Cli {
                code: None,
                message: crate::tr!(
                    "쓸 수 없는 docker compose 명령입니다: {}",
                    "Not an allowed docker compose command: {}",
                    args.join(" ")
                ),
            });
        }
        let mut full = vec!["compose".to_string()];
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            full.push(arg.clone());
            if arg == "-f" {
                if let Some(file) = iter.next() {
                    full.push(self.linux_path(file)?);
                }
            }
        }
        Ok(full)
    }

    fn run_owned(&self, args: &[String], timeout: Duration) -> Result<String> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.runner.run_with_timeout(&args, timeout)
    }

    fn unsupported(what: &str) -> Error {
        Error::Cli {
            code: None,
            message: crate::tr!(
                "Docker Engine에는 없는 기능입니다: {what}",
                "Not available with Docker Engine: {what}"
            ),
        }
    }
}

/// `run`의 옵션이 값을 하나 받는가. `--name=x`처럼 붙은 꼴과 켜고 끄는 옵션은 값을 받지 않는다.
fn takes_value(flag: &str) -> bool {
    const SWITCHES: [&str; 14] = [
        "-P",
        "--publish-all",
        "--detach",
        "-d",
        "--rm",
        "--interactive",
        "-i",
        "--tty",
        "-t",
        "-it",
        "--init",
        "--privileged",
        "--read-only",
        "--no-healthcheck",
    ];
    flag.starts_with('-') && !flag.contains('=') && !SWITCHES.contains(&flag)
}

/// `docker compose`로 허용하는 꼴. 프로젝트 이름은 Compose 규칙(소문자·숫자·`_`·`-`)만.
///
/// - `-p <프로젝트> -f <파일> [--profile <이름>]… up -d [--build]`
/// - `-p <프로젝트> down [--volumes]`
pub fn allowed_compose(args: &[String]) -> bool {
    let project_ok = |p: &str| {
        !p.is_empty()
            && p.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
            && p.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
    };
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["-p", project, "down"] | ["-p", project, "down", "--volumes"] => project_ok(project),
        ["-p", project, "-f", file, rest @ ..] => {
            if !project_ok(project) || file.starts_with('-') {
                return false;
            }
            let mut rest = rest;
            while let ["--profile", name, tail @ ..] = rest {
                if name.starts_with('-') || name.is_empty() {
                    return false;
                }
                rest = tail;
            }
            matches!(rest, ["up", "-d"] | ["up", "-d", "--build"])
        }
        _ => false,
    }
}

/// `wslpath -u C:\` 출력(`/mnt/c/`)에서 드라이브들의 부모(`/mnt/`)를 얻는다.
fn mount_root_from(out: &str) -> Option<String> {
    let out = out.trim().trim_end_matches('/');
    let root = out.strip_suffix('c').or_else(|| out.strip_suffix('C'))?;
    root.ends_with('/').then(|| root.to_string())
}

/// `\\wsl.localhost\<배포판>\home\u` → `/home/u`. 다른 배포판이거나 그 꼴이 아니면 `None`.
fn wsl_unc_inside(path: &str, distro: &str) -> Option<String> {
    let normalized = path.replace('/', "\\");
    let rest = ["\\\\wsl.localhost\\", "\\\\wsl$\\"]
        .iter()
        .find_map(|prefix| {
            normalized
                .get(..prefix.len())
                .filter(|head| head.eq_ignore_ascii_case(prefix))
                .map(|_| &normalized[prefix.len()..])
        })?;
    let (name, inside) = rest.split_once('\\').unwrap_or((rest, ""));
    if !name.eq_ignore_ascii_case(distro) {
        return None;
    }
    Some(format!(
        "/{}",
        inside.replace('\\', "/").trim_start_matches('/')
    ))
}

/// `C:\x\y` → `{root}c/x/y`. 드라이브 문자로 시작하지 않으면 `None`.
fn to_linux_path(root: &str, path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    let rest = path[2..].replace('\\', "/");
    let rest = rest.trim_matches('/');
    Some(if rest.is_empty() {
        format!("{root}{drive}")
    } else {
        format!("{root}{drive}/{rest}")
    })
}

/// `C:\site:/usr/share/html:ro` → (`C:\site`, `:/usr/share/html:ro`). 호스트가 Windows 경로가
/// 아니면(이름 있는 볼륨 등) `None`.
fn split_windows_host(value: &str) -> Option<(&str, &str)> {
    let bytes = value.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return None;
    }
    let end = value[2..].find(':').map(|i| i + 2)?;
    Some((&value[..end], &value[end..]))
}

/// docker는 상태 검사가 없으면 `none`을 낸다. wslc처럼 빈 값으로 맞춘다.
fn normalize_container(mut c: Container) -> Container {
    if c.health_status == "none" {
        c.health_status.clear();
    }
    c
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

impl Backend for DockerCli {
    fn version(&self) -> Result<String> {
        Ok(format!("docker {}", self.server_version()?))
    }

    fn info(&self) -> Result<Info> {
        let mut info = Info::default();
        info.client.version = self.server_version()?;
        Ok(info)
    }

    fn list_containers(&self) -> Result<Vec<Container>> {
        let out =
            self.runner
                .run(&["container", "ls", "--all", "--no-trunc", "--format", "json"])?;
        Ok(parse_json_lines::<Container>(&out)?
            .into_iter()
            .map(normalize_container)
            .collect())
    }

    fn start(&self, id: &str) -> Result<()> {
        self.runner.run(&["start", check_object_id(id)?]).map(drop)
    }

    fn stop(&self, id: &str) -> Result<()> {
        self.runner
            .run_with_timeout(&["stop", check_object_id(id)?], LONG_TIMEOUT)
            .map(drop)
    }

    fn restart(&self, id: &str) -> Result<()> {
        self.runner
            .run_with_timeout(&["restart", check_object_id(id)?], LONG_TIMEOUT)
            .map(drop)
    }

    fn kill(&self, id: &str) -> Result<()> {
        self.runner.run(&["kill", check_object_id(id)?]).map(drop)
    }

    fn remove(&self, id: &str, volumes: bool, force: bool) -> Result<()> {
        let mut args = vec!["rm"];
        if volumes {
            args.push("--volumes");
        }
        if force {
            args.push("--force");
        }
        args.push(check_object_id(id)?);
        self.runner.run_with_timeout(&args, LONG_TIMEOUT).map(drop)
    }

    fn prune_containers(&self) -> Result<String> {
        Ok(self
            .runner
            .run_with_timeout(&["container", "prune", "--force"], LONG_TIMEOUT)?
            .trim()
            .to_string())
    }

    fn inspect_container(&self, id: &str) -> Result<ContainerDetail> {
        let out = self.runner.run(&[
            "container",
            "inspect",
            "--format",
            "json",
            check_object_id(id)?,
        ])?;
        container_detail_from(&out, id)
    }

    fn events(&self) -> Result<Stream<Event>> {
        self.runner.stream(&["events", "--format", "json"], |line| {
            serde_json::from_str(line)
                .map_err(|err| {
                    crate::diag::warn(&format!(
                        "docker events 줄 파싱 실패: {err} ({}바이트)",
                        line.len()
                    ))
                })
                .ok()
        })
    }

    fn open_terminal(&self, id: &str, shell: &str) -> Result<()> {
        let shell = check_shell(shell)?;
        self.runner.spawn_console(&[
            "exec",
            "--interactive",
            "--tty",
            check_object_id(id)?,
            shell,
        ])
    }

    fn terminal_command(&self, id: &str, shell: &str) -> Result<TerminalCommand> {
        let shell = check_shell(shell)?;
        Ok(TerminalCommand {
            program: self.runner.program().to_path_buf(),
            args: self.runner.args_with_prefix(&[
                "exec",
                "--interactive",
                "--tty",
                check_object_id(id)?,
                shell,
            ]),
        })
    }

    fn attach_command(&self, id: &str) -> Result<TerminalCommand> {
        Ok(TerminalCommand {
            program: self.runner.program().to_path_buf(),
            args: self
                .runner
                .args_with_prefix(&["attach", check_object_id(id)?]),
        })
    }

    fn logs(&self, id: &str, tail: usize, follow: bool) -> Result<Stream<LogLine>> {
        let tail = tail.to_string();
        let mut args = vec!["logs", "--timestamps", "--tail", &tail];
        if follow {
            args.push("--follow");
        }
        args.push(check_object_id(id)?);
        self.runner.stream_merged(&args, |source, line| {
            Some(LogLine::parse(source == Source::Stderr, line))
        })
    }

    fn stats(&self) -> Result<Vec<ContainerStats>> {
        parse_json_lines(&self.runner.run(&[
            "stats",
            "--no-stream",
            "--no-trunc",
            "--format",
            "json",
        ])?)
    }

    fn list_images(&self) -> Result<Vec<Image>> {
        parse_json_lines(&self.runner.run(&["images", "--format", "json"])?)
    }

    fn pull(&self, reference: &str) -> Result<Stream<String>> {
        self.runner
            .stream_merged(&["pull", image_ref(reference)?], |_, line| {
                Some(line.trim().to_string())
            })
    }

    fn remove_image(&self, id: &str, force: bool) -> Result<String> {
        let mut args = vec!["rmi"];
        if force {
            args.push("--force");
        }
        args.push(image_ref(id)?);
        Ok(self.runner.run(&args)?.trim().to_string())
    }

    fn prune_images(&self, all: bool) -> Result<String> {
        let mut args = vec!["image", "prune", "--force"];
        if all {
            args.push("--all");
        }
        Ok(self
            .runner
            .run_with_timeout(&args, LONG_TIMEOUT)?
            .trim()
            .to_string())
    }

    fn tag_image(&self, source: &str, target: &str) -> Result<()> {
        self.runner
            .run(&["tag", image_ref(source)?, image_ref(target)?])
            .map(drop)
    }

    fn inspect_image(&self, reference: &str) -> Result<String> {
        pretty_json(
            &self
                .runner
                .run(&["image", "inspect", image_ref(reference)?])?,
        )
    }

    fn run_container(&self, spec: &RunSpec) -> Result<String> {
        image_ref(&spec.image)?;
        let args = self.dockerize(&spec.to_args())?;
        Ok(last_line(&self.run_owned(&args, LONG_TIMEOUT)?))
    }

    fn build(&self, form: &BuildForm) -> Result<Stream<String>> {
        let args = self.dockerize(&form.to_args().map_err(form_error)?)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.runner
            .stream_merged(&args, |_, line| Some(line.trim_end().to_string()))
    }

    fn push(&self, reference: &str) -> Result<Stream<String>> {
        self.runner
            .stream_merged(&["push", image_ref(reference)?], |_, line| {
                Some(line.trim().to_string())
            })
    }

    fn save_image(&self, reference: &str, path: &str) -> Result<()> {
        let path = check_file_path(path)?;
        let reference = image_ref(reference)?;
        write_via_partial(path, |partial| {
            let target = self.linux_path(partial)?;
            self.runner
                .run_with_timeout(&["save", "--output", &target, reference], FILE_TIMEOUT)
                .map(drop)
        })
    }

    fn load_image(&self, path: &str) -> Result<String> {
        let path = check_file_path(path)?;
        check_load_file(std::path::Path::new(path))?;
        let source = self.linux_path(path)?;
        Ok(self
            .runner
            .run_with_timeout(&["load", "--quiet", "--input", &source], FILE_TIMEOUT)?
            .trim()
            .to_string())
    }

    fn registry_login(&self, form: &LoginForm) -> Result<String> {
        let args = self.dockerize(&form.to_args().map_err(form_error)?)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Ok(self
            .runner
            .run_with_stdin(&args, &form.password)?
            .trim()
            .to_string())
    }

    fn registry_logout(&self, server: &str) -> Result<String> {
        let mut args = vec!["logout"];
        let server = server.trim();
        if !server.is_empty() {
            args.push(crate::check_server(server).map_err(form_error)?);
        }
        Ok(self.runner.run(&args)?.trim().to_string())
    }

    fn list_volumes(&self) -> Result<Vec<Volume>> {
        parse_json_lines(&self.runner.run(&["volume", "ls", "--format", "json"])?)
    }

    fn create_volume(&self, form: &VolumeForm) -> Result<String> {
        let args = self.dockerize(&form.to_args().map_err(form_error)?)?;
        Ok(last_line(
            &self.run_owned(&args, crate::process::DEFAULT_TIMEOUT)?,
        ))
    }

    fn remove_volume(&self, name: &str) -> Result<()> {
        self.runner
            .run(&["volume", "rm", check_object_id(name)?])
            .map(drop)
    }

    fn prune_volumes(&self, all: bool) -> Result<String> {
        let mut args = vec!["volume", "prune", "--force"];
        if all {
            args.push("--all");
        }
        Ok(self
            .runner
            .run_with_timeout(&args, LONG_TIMEOUT)?
            .trim()
            .to_string())
    }

    fn inspect_volume(&self, name: &str) -> Result<String> {
        pretty_json(
            &self
                .runner
                .run(&["volume", "inspect", check_object_id(name)?])?,
        )
    }

    fn list_networks(&self) -> Result<Vec<Network>> {
        parse_json_lines(&self.runner.run(&["network", "ls", "--format", "json"])?)
    }

    fn create_network(&self, form: &NetworkForm) -> Result<()> {
        let args = form.to_args().map_err(form_error)?;
        self.run_owned(&args, crate::process::DEFAULT_TIMEOUT)
            .map(drop)
    }

    fn remove_network(&self, name: &str) -> Result<()> {
        self.runner
            .run(&["network", "rm", check_object_id(name)?])
            .map(drop)
    }

    fn prune_networks(&self) -> Result<String> {
        Ok(self
            .runner
            .run(&["network", "prune", "--force"])?
            .trim()
            .to_string())
    }

    fn inspect_network(&self, name: &str) -> Result<String> {
        pretty_json(
            &self
                .runner
                .run(&["network", "inspect", check_object_id(name)?])?,
        )
    }

    fn connect_network(&self, network: &str, container: &str) -> Result<()> {
        self.runner
            .run(&[
                "network",
                "connect",
                check_object_id(network)?,
                check_object_id(container)?,
            ])
            .map(drop)
    }

    fn disconnect_network(&self, network: &str, container: &str) -> Result<()> {
        self.runner
            .run(&[
                "network",
                "disconnect",
                check_object_id(network)?,
                check_object_id(container)?,
            ])
            .map(drop)
    }

    fn terminate_session(&self, _name: &str) -> Result<()> {
        Err(Self::unsupported(tr("세션 끝내기", "end session")))
    }

    fn guest_disk(&self) -> Result<disk::GuestDisk> {
        Err(Self::unsupported(tr("세션 디스크", "session disk")))
    }

    fn list_dir(&self, id: &str, path: &str) -> Result<Vec<files::FileEntry>> {
        let out = self.runner.run(&[
            "exec",
            check_object_id(id)?,
            "sh",
            "-c",
            files::LIST_SCRIPT,
            "sh",
            files::check_container_path(path)?,
        ])?;
        Ok(files::parse_listing(&out))
    }

    fn read_file_head(&self, id: &str, path: &str, limit: usize) -> Result<Vec<u8>> {
        let head = files::head_args(path, limit)?;
        let mut args = vec!["exec", check_object_id(id)?];
        args.extend(head.iter().map(String::as_str));
        self.runner.run_bytes(&args)
    }

    fn copy_from_container(&self, id: &str, path: &str, host_dir: &str) -> Result<()> {
        let source = files::container_spec(id, path)?;
        let target = self.linux_path(host_dir)?;
        self.runner
            .run_with_timeout(&["cp", "--quiet", &source, &target], LONG_TIMEOUT)
            .map(drop)
    }

    fn copy_to_container(&self, host_path: &str, id: &str, dir: &str) -> Result<()> {
        let source = self.linux_path(host_path)?;
        let target = files::container_spec(id, dir)?;
        self.runner
            .run_with_timeout(&["cp", "--quiet", &source, &target], LONG_TIMEOUT)
            .map(drop)
    }

    fn export_container(&self, id: &str, path: &str) -> Result<()> {
        let path = check_file_path(path)?;
        let id = check_object_id(id)?;
        write_via_partial(path, |partial| {
            let target = self.linux_path(partial)?;
            self.runner
                .run_with_timeout(&["export", "--output", &target, id], FILE_TIMEOUT)
                .map(drop)
        })
    }

    fn import_image(&self, path: &str, reference: Option<&str>) -> Result<String> {
        let path = check_file_path(path)?;
        check_import_file(std::path::Path::new(path))?;
        let mut args = owned(&["import", &self.linux_path(path)?]);
        if let Some(reference) = reference.map(str::trim).filter(|r| !r.is_empty()) {
            args.push(image_ref(reference)?.to_string());
        }
        Ok(last_line(&self.run_owned(&args, FILE_TIMEOUT)?))
    }

    fn compose_step(&self, args: &[String]) -> Result<String> {
        if !crate::compose::allowed_step(args) {
            return Err(Error::Cli {
                code: None,
                message: crate::tr!(
                    "Compose 단계로 쓸 수 없는 명령입니다: {}",
                    "Not allowed as a Compose step: {}",
                    args.first().map(String::as_str).unwrap_or_default()
                ),
            });
        }
        let args = self.dockerize(args)?;
        Ok(last_line(&self.run_owned(&args, LONG_TIMEOUT)?))
    }

    fn native_compose(&self, args: &[String]) -> Result<String> {
        // 이미지를 받고 빌드하느라 오래 걸릴 수 있다. 진행 줄은 표준 오류로 나오므로 함께 돌려준다.
        self.run_owned(&self.compose_args(args)?, LONG_TIMEOUT)
    }

    fn native_compose_stream(&self, args: &[String]) -> Result<Stream<String>> {
        let full = self.compose_args(args)?;
        let full: Vec<&str> = full.iter().map(String::as_str).collect();
        // 진행 줄(받기·만들기·시작)은 표준 오류로 나온다. 시간 제한 없이 따라가고, 버리면 끝낸다.
        self.runner
            .stream_merged(&full, |_, line| Some(line.trim_end().to_string()))
    }

    fn session_docker(&self, args: &[String]) -> Result<String> {
        if !crate::session_docker::allowed(args) {
            return Err(Error::Cli {
                code: None,
                message: crate::tr!(
                    "쓸 수 없는 docker 명령입니다: {}",
                    "Not an allowed docker command: {}",
                    args.first().map(String::as_str).unwrap_or_default()
                ),
            });
        }
        self.run_owned(args, LONG_TIMEOUT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        owned(v)
    }

    fn cli() -> DockerCli {
        let cli = DockerCli::new("Ubuntu-24.04").unwrap();
        *cli.mount_root.lock().unwrap() = Some("/mnt/".into());
        cli
    }

    #[test]
    fn distro_names_are_checked() {
        assert!(check_distro("Ubuntu-24.04").is_ok());
        assert!(check_distro("my_distro.1").is_ok());
        for bad in ["", "-d", "a b", "a;b", "a/b"] {
            assert!(check_distro(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn distro_list_skips_docker_desktop_and_utf16_nuls() {
        let out = "Ubuntu\r\nMy-Distro01\r\ndocker-desktop\r\n\r\nU\0b\0u\0n\0t\0u\0-\x002\x004\0.\x000\x004\0\r\n";
        assert_eq!(
            parse_distro_list(out),
            ["Ubuntu", "My-Distro01", "Ubuntu-24.04"]
        );
    }

    #[test]
    fn failures_are_classified() {
        assert_eq!(
            classify_failure("<3>WSL (397 - Relay) ERROR: CreateProcessCommon:881: execvpe(docker) failed: No such file or directory"),
            DockerStatus::NotInstalled
        );
        assert_eq!(
            classify_failure("permission denied while trying to connect to the docker API at unix:///var/run/docker.sock"),
            DockerStatus::NoPermission
        );
        assert_eq!(
            classify_failure("Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?"),
            DockerStatus::DaemonDown
        );
        assert!(matches!(classify_failure("other"), DockerStatus::Failed(m) if m == "other"));
    }

    #[test]
    fn windows_paths_become_distro_paths() {
        assert_eq!(mount_root_from("/mnt/c/\n").as_deref(), Some("/mnt/"));
        assert_eq!(mount_root_from("/c/").as_deref(), Some("/"));
        assert_eq!(mount_root_from("weird"), None);
        assert_eq!(
            to_linux_path("/mnt/", "D:\\work\\a b\\x.tar").as_deref(),
            Some("/mnt/d/work/a b/x.tar")
        );
        assert_eq!(to_linux_path("/mnt/", "C:\\").as_deref(), Some("/mnt/c"));
        assert_eq!(to_linux_path("/mnt/", "\\\\server\\share"), None);
        let cli = cli();
        assert_eq!(cli.linux_path("C:/Users/x").unwrap(), "/mnt/c/Users/x");
        assert!(cli.linux_path("relative\\x").is_err());
    }

    #[test]
    fn volume_specs_convert_only_windows_hosts() {
        assert_eq!(
            split_windows_host("C:\\site:/usr/share/html:ro"),
            Some(("C:\\site", ":/usr/share/html:ro"))
        );
        assert_eq!(split_windows_host("logs:/var/log"), None);
        assert_eq!(split_windows_host("/abs:/x"), None);
        let cli = cli();
        assert_eq!(
            cli.volume_spec("D:\\data\\pg:/var/lib/postgresql/data")
                .unwrap(),
            "/mnt/d/data/pg:/var/lib/postgresql/data"
        );
        assert_eq!(cli.volume_spec("pgdata:/data").unwrap(), "pgdata:/data");
    }

    #[test]
    fn wslc_shaped_args_become_docker_args() {
        let cli = cli();
        assert_eq!(
            cli.dockerize(&s(&["remove", "--force", "web"])).unwrap(),
            s(&["rm", "--force", "web"])
        );
        assert_eq!(
            cli.dockerize(&s(&[
                "registry",
                "login",
                "--username",
                "u",
                "--password-stdin",
                "ghcr.io"
            ]))
            .unwrap(),
            s(&["login", "--username", "u", "--password-stdin", "ghcr.io"])
        );
        assert_eq!(
            cli.dockerize(&s(&["volume", "create", "--driver", "guest", "data"]))
                .unwrap(),
            s(&["volume", "create", "data"])
        );
        assert!(cli
            .dockerize(&s(&[
                "volume",
                "create",
                "--driver",
                "vhd",
                "--opt",
                "SizeBytes=1",
                "v"
            ]))
            .is_err());
        assert_eq!(
            cli.dockerize(&s(&[
                "run",
                "--detach",
                "--volume",
                "C:\\site:/html:ro",
                "--env-file",
                "C:\\a.env",
                "nginx"
            ]))
            .unwrap(),
            s(&[
                "run",
                "--detach",
                "--volume",
                "/mnt/c/site:/html:ro",
                "--env-file",
                "/mnt/c/a.env",
                "nginx"
            ])
        );
        assert_eq!(
            cli.dockerize(&s(&[
                "build",
                "--progress",
                "plain",
                "--file",
                "C:\\app\\Dockerfile",
                "C:\\app"
            ]))
            .unwrap(),
            s(&[
                "build",
                "--progress",
                "plain",
                "--file",
                "/mnt/c/app/Dockerfile",
                "/mnt/c/app"
            ])
        );
    }

    #[test]
    fn wsl_share_paths_of_the_same_distro_map_inside() {
        let cli = cli();
        assert_eq!(
            cli.linux_path(r"\\wsl.localhost\Ubuntu-24.04\home\u\app\compose.yaml")
                .unwrap(),
            "/home/u/app/compose.yaml"
        );
        assert_eq!(cli.linux_path(r"\\wsl$\ubuntu-24.04\srv").unwrap(), "/srv");
        assert!(cli.linux_path(r"\\wsl.localhost\Debian\home").is_err());
    }

    #[test]
    fn only_known_compose_shapes_are_allowed() {
        let ok = |v: &[&str]| allowed_compose(&s(v));
        assert!(ok(&["-p", "blog", "down"]));
        assert!(ok(&["-p", "blog", "down", "--volumes"]));
        assert!(ok(&["-p", "blog", "-f", r"C:\a\compose.yaml", "up", "-d"]));
        assert!(ok(&[
            "-p",
            "blog",
            "-f",
            r"C:\a.yaml",
            "--profile",
            "debug",
            "up",
            "-d",
            "--build"
        ]));
        assert!(!ok(&["-p", "Blog", "down"]));
        assert!(!ok(&["-p", "-x", "down"]));
        assert!(!ok(&["-p", "blog", "rm", "-f"]));
        assert!(!ok(&["-p", "blog", "-f", "-x", "up", "-d"]));
        assert!(!ok(&["-p", "blog", "-f", "a.yaml", "up"]));
        assert!(!ok(&[
            "-p",
            "blog",
            "-f",
            "a.yaml",
            "--profile",
            "--x",
            "up",
            "-d"
        ]));
    }

    #[test]
    fn joined_and_mount_forms_are_translated_too() {
        let cli = cli();
        assert_eq!(
            cli.dockerize(&s(&[
                "run",
                "-P",
                r"--volume=C:\site:/html",
                r"--env-file=D:\a.env",
                "--mount",
                r"type=bind,source=C:\data,target=/data",
                r"--mount=type=bind,src=E:\x,dst=/x,readonly",
                "--mount",
                "type=volume,source=pgdata,target=/db",
                "app:1",
            ]))
            .unwrap(),
            s(&[
                "run",
                "-P",
                "--volume=/mnt/c/site:/html",
                "--env-file=/mnt/d/a.env",
                "--mount",
                "type=bind,source=/mnt/c/data,target=/data",
                "--mount=type=bind,src=/mnt/e/x,dst=/x,readonly",
                "--mount",
                "type=volume,source=pgdata,target=/db",
                "app:1",
            ])
        );
    }

    #[test]
    fn run_command_after_the_image_is_left_alone() {
        let cli = cli();
        assert_eq!(
            cli.dockerize(&s(&[
                "run",
                "--detach",
                "--name",
                "--volume",
                "--label",
                "a=b",
                "--rm",
                "app:1",
                "tool",
                "--volume",
                r"C:\x:/y",
                "--env-file",
                r"C:\e"
            ]))
            .unwrap(),
            s(&[
                "run",
                "--detach",
                "--name",
                "--volume",
                "--label",
                "a=b",
                "--rm",
                "app:1",
                "tool",
                "--volume",
                r"C:\x:/y",
                "--env-file",
                r"C:\e"
            ])
        );
    }

    // 실제 `docker container ls --all --no-trunc --format json`(Docker Engine 29.9.3) 한 줄.
    const PS: &str = r#"{"Command":"\"sleep 600\"","CreatedAt":"2026-11-22 00:11:10 +0900 KST","HealthStatus":"none","ID":"2222222222222222222222222222222222222222222222222222222222222222","Image":"debian:bookworm-slim","Labels":"wslc-desktop.probe=1","LocalVolumes":"0","Mounts":"","Names":"wslc-desktop-probe","Networks":"bridge","Platform":{"architecture":"amd64","os":"linux"},"Ports":"127.0.0.1:18080-\u003e80/tcp","RunningFor":"2 seconds ago","Size":"0B","State":"running","Status":"Up 1 second"}"#;

    #[test]
    fn docker_list_output_reads_into_the_shared_model() {
        let list: Vec<Container> = parse_json_lines(PS).unwrap();
        let c = normalize_container(list.into_iter().next().unwrap());
        assert_eq!(c.names, "wslc-desktop-probe");
        assert_eq!(c.state, "running");
        assert_eq!(c.ports, "127.0.0.1:18080->80/tcp");
        assert_eq!(c.health_status, "");
        let stats: Vec<ContainerStats> = parse_json_lines(r#"{"BlockIO":"69.6kB / 0B","CPUPerc":"0.00%","Container":"wslc-desktop-probe","ID":"222222222222","MemPerc":"0.00%","MemUsage":"424KiB / 15.59GiB","Name":"wslc-desktop-probe","NetIO":"736B / 126B","PIDs":"1"}"#).unwrap();
        assert_eq!(stats[0].mem_usage, "424KiB / 15.59GiB");
        let volumes: Vec<Volume> = parse_json_lines(r#"{"Availability":"N/A","Driver":"local","Group":"N/A","Labels":"com.docker.volume.anonymous=","Links":"N/A","Mountpoint":"/var/lib/docker/volumes/4444/_data","Name":"4444","Scope":"local","Size":"N/A","Status":"N/A"}"#).unwrap();
        assert!(volumes[0].anonymous());
        let networks: Vec<Network> = parse_json_lines(r#"{"CreatedAt":"2026-11-20 17:32:12.8281361 +0900 KST","Driver":"bridge","ID":"333333333333","IPv4":"true","IPv6":"false","Internal":"false","Labels":"","Name":"bridge","Scope":"local"}"#).unwrap();
        assert!(networks[0].builtin());
        let events: Vec<Event> = parse_json_lines(r#"{"Type":"container","Action":"kill","Actor":{"ID":"22222222","Attributes":{"image":"debian:bookworm-slim","name":"wslc-desktop-probe","signal":"15"}},"scope":"local","time":1795273890,"timeNano":1795273890958686598}"#).unwrap();
        assert_eq!(events[0].action, "kill");
    }
}
