//! `wslc` CLI를 서브프로세스로 호출하는 얇은 래퍼.
//!
//! 원칙:
//! - 구조화된 데이터는 `--format json` 출력만 파싱한다.
//! - CLI 메시지는 현지화되어 있으므로 오류 문구는 해석하지 않고 그대로 전달한다.
//! - 이 crate의 함수는 모두 블로킹이다. UI 스레드에서 직접 부르지 않는다.
//! - 이 crate는 UI 프레임워크에 의존하지 않는다.

pub mod activity;
mod build_spec;
pub mod cancel;
pub mod compose;
pub mod compose_exec;
pub mod diag;
pub mod disk;
pub mod docker;
pub mod endpoints;
pub mod engine;
mod error;
pub mod files;
pub mod health;
pub mod http;
pub mod humanize;
pub mod i18n;
mod job;
pub mod jsonl_log;
mod model;
mod process;
pub mod recreate;
pub mod registry;
mod resources;
mod run_spec;
pub mod session_docker;
pub mod tar_peek;
pub mod transfers;
pub mod wslc_settings;

use std::path::PathBuf;

use serde::Deserialize;

pub use build_spec::{check_server, BuildForm, LoginForm};
pub use error::{Error, ErrorKind, Result};
pub use health::{Health, Version, MIN_SUPPORTED};
pub use model::{
    command_line, display_size, format_bytes, format_nanos, mask_env, parse_labels, parse_percent,
    parse_size, Actor, ClientInfo, Container, ContainerConfig, ContainerDetail, ContainerHealth,
    ContainerState, ContainerStats, Event, HealthLog, HealthState, Healthcheck, HostConfig, Image,
    Info, LogLine, Mount, NetworkEndpoint, NetworkSettings, PortBinding, ServerInfo, SessionInfo,
};
pub use process::{MergeSource, Runner, Source, Stream, StreamItem};
pub use resources::{Network, NetworkForm, Volume, VolumeDriver, VolumeForm, BUILTIN_NETWORKS};
pub use run_spec::{
    check_image_ref, split_command, Advanced, AdvancedForm, FormError, PortMapping, RestartPolicy,
    RunForm, RunSpec, VolumeMapping,
};

/// 의사 콘솔에서 띄울 명령(프로그램과 인자).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// 화면이 쓰는 wslc 조작. 화면 테스트에서 가짜 구현으로 바꿔 끼울 수 있게 trait으로 둔다.
///
/// 모든 메서드는 블로킹이므로 UI 스레드에서 직접 부르지 않는다. `id`는 컨테이너 ID나 이름이다.
pub trait Backend: Send + Sync + 'static {
    /// `wslc --version`의 첫 줄. 예: `wslc 3.0.5.0`.
    fn version(&self) -> Result<String>;
    fn info(&self) -> Result<Info>;
    /// 모든 상태의 컨테이너 목록.
    fn list_containers(&self) -> Result<Vec<Container>>;
    fn start(&self, id: &str) -> Result<()>;
    fn stop(&self, id: &str) -> Result<()>;
    fn restart(&self, id: &str) -> Result<()>;
    /// SIGKILL로 즉시 끝낸다.
    fn kill(&self, id: &str) -> Result<()>;
    /// `volumes`: 익명 볼륨도 지운다. `force`: 실행 중이어도 지운다.
    fn remove(&self, id: &str, volumes: bool, force: bool) -> Result<()>;
    /// 중지된 컨테이너를 모두 지우고 CLI 출력을 그대로 돌려준다.
    fn prune_containers(&self) -> Result<String>;
    fn inspect_container(&self, id: &str) -> Result<ContainerDetail>;
    /// 실시간 이벤트. 스트림을 버리면 구독을 끝낸다.
    fn events(&self) -> Result<Stream<Event>>;
    /// 새 콘솔 창에서 `exec -it <id> <shell>`을 연다. 창은 앱과 따로 산다.
    fn open_terminal(&self, id: &str, shell: &str) -> Result<()>;
    /// 앱 안 터미널이 의사 콘솔로 띄울 `exec -it <id> <shell>` 명령. 띄우지는 않는다.
    fn terminal_command(&self, id: &str, shell: &str) -> Result<TerminalCommand>;
    /// 컨테이너의 주 프로세스에 연결하는 명령(`attach`). 창을 닫아도 컨테이너는 계속 돈다.
    fn attach_command(&self, id: &str) -> Result<TerminalCommand>;
    /// 컨테이너 로그(시각 포함). `tail`줄부터 보내고, `follow`면 계속 따라간다.
    /// 스트림을 버리면 끝난다.
    fn logs(&self, id: &str, tail: usize, follow: bool) -> Result<Stream<LogLine>>;
    /// 실행 중인 모든 컨테이너의 자원 사용량 스냅숏.
    fn stats(&self) -> Result<Vec<ContainerStats>>;

    fn list_images(&self) -> Result<Vec<Image>>;
    /// 이미지를 받는다. 진행 상황을 줄 단위로 보낸다(레이어별 상태). 버리면 중단한다.
    fn pull(&self, reference: &str) -> Result<Stream<String>>;
    /// `force`: 컨테이너가 쓰는 이미지도 지운다.
    fn remove_image(&self, id: &str, force: bool) -> Result<String>;
    /// `all`: 매달린 이미지뿐 아니라 쓰지 않는 이미지를 모두 지운다. CLI 출력을 그대로 돌려준다.
    fn prune_images(&self, all: bool) -> Result<String>;
    fn tag_image(&self, source: &str, target: &str) -> Result<()>;
    /// `image inspect` 원본 JSON(보기 좋게 정리한 것).
    fn inspect_image(&self, reference: &str) -> Result<String>;
    /// 백그라운드로 컨테이너를 만들고 시작한다. 만든 컨테이너 ID를 돌려준다.
    fn run_container(&self, spec: &RunSpec) -> Result<String>;
    /// 이미지를 빌드한다. 진행 상황을 줄 단위로 보낸다. 버리면 중단한다.
    fn build(&self, form: &BuildForm) -> Result<Stream<String>>;
    /// 레지스트리로 올린다. 진행 상황을 줄 단위로 보낸다.
    fn push(&self, reference: &str) -> Result<Stream<String>>;
    /// 이미지를 tar 파일로 저장한다.
    fn save_image(&self, reference: &str, path: &str) -> Result<()>;
    /// tar 파일에서 이미지를 불러온다. CLI 출력(불러온 이미지)을 돌려준다.
    fn load_image(&self, path: &str) -> Result<String>;
    /// 암호는 표준 입력으로 넘긴다. CLI 출력을 돌려준다.
    fn registry_login(&self, form: &LoginForm) -> Result<String>;
    /// `server`가 비면 기본 레지스트리.
    fn registry_logout(&self, server: &str) -> Result<String>;

    fn list_volumes(&self) -> Result<Vec<Volume>>;
    /// 만든 볼륨 이름을 돌려준다.
    fn create_volume(&self, form: &VolumeForm) -> Result<String>;
    fn remove_volume(&self, name: &str) -> Result<()>;
    /// `all`: 익명 볼륨뿐 아니라 쓰지 않는 볼륨을 모두 지운다. CLI 출력을 그대로 돌려준다.
    fn prune_volumes(&self, all: bool) -> Result<String>;
    /// `inspect` 원본 JSON(보기 좋게 정리한 것).
    fn inspect_volume(&self, name: &str) -> Result<String>;

    fn list_networks(&self) -> Result<Vec<Network>>;
    fn create_network(&self, form: &NetworkForm) -> Result<()>;
    fn remove_network(&self, name: &str) -> Result<()>;
    fn prune_networks(&self) -> Result<String>;
    fn inspect_network(&self, name: &str) -> Result<String>;
    fn connect_network(&self, network: &str, container: &str) -> Result<()>;
    fn disconnect_network(&self, network: &str, container: &str) -> Result<()>;
    /// 세션을 끝낸다. 그 세션의 실행 중인 컨테이너가 모두 멈춘다.
    fn terminate_session(&self, name: &str) -> Result<()>;
    /// 기본 세션 안에서 컨테이너 데이터 디스크 사용량을 잰다(`df`). 세션이 꺼져 있으면
    /// 세션을 켜므로 몇 초 걸릴 수 있다.
    fn guest_disk(&self) -> Result<disk::GuestDisk>;
    /// 실행 중인 컨테이너 안 폴더의 항목들. 폴더가 먼저, 이름 순.
    fn list_dir(&self, id: &str, path: &str) -> Result<Vec<files::FileEntry>>;
    /// 컨테이너 안 파일·폴더(`path`)를 Windows 폴더(`host_dir`) 안으로 복사한다.
    fn copy_from_container(&self, id: &str, path: &str, host_dir: &str) -> Result<()>;
    /// 실행 중인 컨테이너 안 파일의 앞 `limit + 1` 바이트까지([`files::head_args`]). 미리 보기용.
    fn read_file_head(&self, _id: &str, _path: &str, _limit: usize) -> Result<Vec<u8>> {
        Err(Error::Cli {
            code: None,
            message: i18n::tr(
                "이 엔진에서는 파일을 미리 볼 수 없습니다.",
                "Files can't be previewed with this engine.",
            )
            .into(),
        })
    }
    /// Windows 파일·폴더(`host_path`)를 컨테이너 안 폴더(`dir`) 안으로 복사한다. 같은 이름이 있으면 덮어쓴다.
    fn copy_to_container(&self, host_path: &str, id: &str, dir: &str) -> Result<()>;
    /// 멈춘 컨테이너의 파일 시스템을 tar 파일(`path`)로 내보낸다. 실행 중이면 wslc가 거절한다.
    /// 실패하면 wslc가 남긴 빈 파일을 지운다.
    fn export_container(&self, id: &str, path: &str) -> Result<()>;
    /// 파일 시스템 tar(`path`)로 이미지를 만든다. `reference`가 있으면 그 이름을 붙인다.
    /// 만든 이미지의 짧은 ID를 돌려준다. 빈 파일은 거절한다(빈 이미지가 만들어진다).
    fn import_image(&self, path: &str, reference: Option<&str>) -> Result<String>;
    /// Compose 실행 단계 하나([compose::Step]의 인자). [compose::allowed_step]이 허용한 명령만
    /// 실행한다. CLI 출력을 돌려준다.
    fn compose_step(&self, args: &[String]) -> Result<String>;
    /// 세션 안의 Docker로 하는 일([session_docker]). [session_docker::allowed]가 허용한 명령만
    /// 실행하고 표준 출력을 돌려준다. 세션에 Docker가 없으면 그렇다고 알리는 오류.
    fn session_docker(&self, args: &[String]) -> Result<String>;
    /// 엔진 자체의 Compose(`docker compose …`). [docker::allowed_compose]가 허용한 꼴만 실행하고
    /// 출력을 돌려준다. wslc에는 없어 기본은 지원하지 않는다는 오류.
    fn native_compose(&self, _args: &[String]) -> Result<String> {
        Err(no_native_compose())
    }
    /// [`Backend::native_compose`]와 같지만 출력(표준 출력·오류)을 줄마다 흘려보낸다. 시간 제한이 없고,
    /// 스트림을 버리면 명령을 끝낸다(오래 걸리는 `up`을 보여 주고 멈출 수 있게).
    fn native_compose_stream(&self, _args: &[String]) -> Result<Stream<String>> {
        Err(no_native_compose())
    }
}

fn no_native_compose() -> Error {
    Error::Cli {
        code: None,
        message: i18n::tr(
            "이 엔진에는 Compose 명령이 없습니다.",
            "This engine has no Compose command.",
        )
        .into(),
    }
}

/// `terminate_session` 인자. `--session`은 전역 옵션이라 `system` 앞에 와야 한다.
pub fn terminate_session_args(name: &str) -> Result<[&str; 5]> {
    Ok([
        "--session",
        check_session_name(name)?,
        "system",
        "session",
        "terminate",
    ])
}

/// 세션 이름. 기본 세션은 `wslc-cli-<Windows 사용자 이름>`이라 한글·공백이 들어갈 수
/// 있으므로 [`check_object_id`]보다 넓게 받는다. 셸을 거치지 않고 인자로 바로 넘기므로
/// 옵션처럼 보이거나 제어 문자가 있는 것만 막는다.
pub fn check_session_name(name: &str) -> Result<&str> {
    let ok =
        !name.trim().is_empty() && !name.starts_with('-') && !name.chars().any(char::is_control);
    if ok {
        Ok(name)
    } else {
        Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "세션 이름으로 쓸 수 없습니다: {name:?}",
                "Not a valid session name: {name:?}"
            ),
        })
    }
}

/// 이 사용자의 wslc 기본 세션 이름(`wslc-cli-<사용자 이름>`). 알 수 없으면 `None`.
pub fn default_session_name() -> Option<String> {
    std::env::var("USERNAME")
        .ok()
        .filter(|u| !u.is_empty())
        .map(|u| format!("wslc-cli-{u}"))
}

/// 컨테이너 중지·재시작·강제 삭제·정리의 시간 제한. 컨테이너마다 중지 대기 시간
/// (`--stop-timeout`)을 길게 잡을 수 있어 기본 제한보다 넉넉히 둔다. 이 시간이 지나면
/// wslc 클라이언트만 끝내므로 서버 쪽 동작은 계속될 수 있다.
pub const LONG_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

/// 큰 파일을 쓰고 읽는 일(이미지 저장·불러오기, 컨테이너 내보내기, 파일 시스템 가져오기)의 한도.
/// 수 GB를 느린 디스크에 쓰면 10분을 넘길 수 있다. 멈춘 것만 끊도록 넉넉히 둔다.
pub const FILE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3 * 60 * 60);

/// `path` 옆의 임시 파일 이름. 다 쓴 뒤에만 `path`로 바꿔, 실패해도 사용자가 고른 파일(덮어쓰려던
/// 원래 파일 포함)을 망가뜨리지 않는다.
fn partial_path(path: &str) -> String {
    format!("{path}.partial")
}

/// `run`이 `partial`에 쓰게 한 뒤 성공하면 `path`로 바꾸고, 실패하면 임시 파일을 지운다.
fn write_via_partial(path: &str, run: impl FnOnce(&str) -> Result<()>) -> Result<()> {
    let partial = partial_path(path);
    let _ = std::fs::remove_file(&partial);
    let result = run(&partial).and_then(|()| {
        std::fs::rename(&partial, path).map_err(|e| Error::Cli {
            code: None,
            message: crate::tr!(
                "다 쓴 파일을 {path}(으)로 옮기지 못했습니다: {e}",
                "Couldn't move the finished file to {path}: {e}"
            ),
        })
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// 터미널에서 띄울 셸 경로. 컨테이너 안의 절대 경로이고 공백이나 따옴표가 없어야 한다.
pub fn check_shell(shell: &str) -> Result<&str> {
    let ok = shell.starts_with('/')
        && shell.len() > 1
        && shell
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'));
    if ok {
        Ok(shell)
    } else {
        Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "셸 경로 형식이 아닙니다: {shell:?} (예: /bin/sh)",
                "Not a valid shell path: {shell:?} (example: /bin/sh)"
            ),
        })
    }
}

/// 인자로 넘길 ID·이름이 옵션으로 해석되지 않는지 확인한다.
///
/// 목록에서 받은 값만 넘기지만, `-`로 시작하는 값이 `--force` 같은 옵션으로
/// 읽히는 일을 막기 위해 한 번 더 거른다. 컨테이너 이름 규칙(`[A-Za-z0-9][A-Za-z0-9_.-]*`)에
/// 맞지 않으면 거부한다.
pub fn check_object_id(id: &str) -> Result<&str> {
    let mut chars = id.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if ok {
        Ok(id)
    } else {
        Err(Error::Cli {
            code: None,
            message: crate::tr!("잘못된 개체 ID: {id:?}", "Invalid object ID: {id:?}"),
        })
    }
}

/// 실제 wslc CLI.
#[derive(Debug, Clone)]
pub struct Wslc {
    runner: Runner,
}

impl Default for Wslc {
    fn default() -> Self {
        Self::new()
    }
}

impl Wslc {
    /// PATH에서 wslc를 찾고, 없으면 WSL 기본 설치 경로를 쓴다.
    pub fn new() -> Self {
        Self {
            runner: Runner::new(locate_wslc()),
        }
    }

    pub fn with_runner(runner: Runner) -> Self {
        Self { runner }
    }

    /// 전역 옵션 `--session`을 지정한다.
    pub fn with_session(self, session: impl Into<String>) -> Self {
        Self {
            runner: self
                .runner
                .with_prefix(["--session".to_string(), session.into()]),
        }
    }

    pub fn runner(&self) -> &Runner {
        &self.runner
    }
}

fn image_ref(reference: &str) -> Result<&str> {
    check_image_ref(reference).map_err(|e| Error::Cli {
        code: None,
        message: e.message,
    })
}

impl Backend for Wslc {
    fn version(&self) -> Result<String> {
        Ok(self
            .runner
            .run(&["--version"])?
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("")
            .to_string())
    }

    fn info(&self) -> Result<Info> {
        let out = self.runner.run(&["info", "--format", "json"])?;
        let text = out.trim();
        serde_json::from_str(text).map_err(|source| {
            diag::warn(&format!("info 파싱 실패: {source}"));
            Error::parse(source, text)
        })
    }

    fn list_containers(&self) -> Result<Vec<Container>> {
        parse_json_lines(
            &self
                .runner
                .run(&["list", "--all", "--no-trunc", "--format", "json"])?,
        )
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
        let mut args = vec!["remove"];
        if volumes {
            args.push("--volumes");
        }
        if force {
            args.push("--force");
        }
        args.push(check_object_id(id)?);
        // --force는 실행 중인 컨테이너를 먼저 멈추므로 중지만큼 걸릴 수 있다.
        self.runner.run_with_timeout(&args, LONG_TIMEOUT).map(drop)
    }

    fn prune_containers(&self) -> Result<String> {
        // --force: 표준 입력이 없으므로 확인 질문을 건너뛴다(앱이 먼저 확인을 받는다).
        Ok(self
            .runner
            .run_with_timeout(&["container", "prune", "--force"], LONG_TIMEOUT)?
            .trim()
            .to_string())
    }

    fn inspect_container(&self, id: &str) -> Result<ContainerDetail> {
        let out = self.runner.run(&[
            "inspect",
            "--type",
            "container",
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
                    // 줄에는 컨테이너 라벨 값이 들어 있으므로 내용은 남기지 않는다.
                    diag::warn(&format!(
                        "events 줄 파싱 실패: {err} ({}바이트)",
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

    fn attach_command(&self, id: &str) -> Result<TerminalCommand> {
        Ok(TerminalCommand {
            program: self.runner.program().to_path_buf(),
            args: self
                .runner
                .args_with_prefix(&["attach", check_object_id(id)?]),
        })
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

    fn logs(&self, id: &str, tail: usize, follow: bool) -> Result<Stream<LogLine>> {
        let tail = tail.to_string();
        let mut args = vec!["logs", "--timestamps", "--tail", &tail];
        if follow {
            args.push("--follow");
        }
        args.push(check_object_id(id)?);
        // 컨테이너의 표준 출력·오류가 각각 wslc의 표준 출력·오류로 나온다.
        // 없는 컨테이너면 표준 오류에 사유를 내고 종료 코드 1로 끝난다(wslc 3.0.5).
        // 그 문구는 줄로도 보이고 스트림 끝의 오류에도 담긴다.
        self.runner.stream_merged(&args, |source, line| {
            Some(LogLine::parse(source == Source::Stderr, line))
        })
    }

    fn stats(&self) -> Result<Vec<ContainerStats>> {
        parse_json_lines(
            &self
                .runner
                .run(&["stats", "--no-trunc", "--format", "json"])?,
        )
    }

    fn list_images(&self) -> Result<Vec<Image>> {
        parse_json_lines(&self.runner.run(&["images", "--format", "json"])?)
    }

    fn pull(&self, reference: &str) -> Result<Stream<String>> {
        // 파이프로 받으면 레이어별 상태가 줄 단위로 나온다(바이트 진행률은 없음).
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
        let args = spec.to_args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        // 이미지가 없으면 받아 오므로 오래 걸릴 수 있다.
        let out = self.runner.run_with_timeout(&args, LONG_TIMEOUT)?;
        Ok(last_line(&out))
    }

    fn build(&self, form: &BuildForm) -> Result<Stream<String>> {
        let args = form.to_args().map_err(form_error)?;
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
            self.runner
                .run_with_timeout(&["save", "--output", partial, reference], FILE_TIMEOUT)
                .map(drop)
        })
    }

    fn load_image(&self, path: &str) -> Result<String> {
        let path = check_file_path(path)?;
        check_load_file(std::path::Path::new(path))?;
        Ok(self
            .runner
            .run_with_timeout(&["load", "--quiet", "--input", path], FILE_TIMEOUT)?
            .trim()
            .to_string())
    }

    fn registry_login(&self, form: &LoginForm) -> Result<String> {
        let args = form.to_args().map_err(form_error)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Ok(self
            .runner
            .run_with_stdin(&args, &form.password)?
            .trim()
            .to_string())
    }

    fn registry_logout(&self, server: &str) -> Result<String> {
        let mut args = vec!["registry", "logout"];
        let server = server.trim();
        if !server.is_empty() {
            args.push(check_server(server).map_err(form_error)?);
        }
        Ok(self.runner.run(&args)?.trim().to_string())
    }

    fn list_volumes(&self) -> Result<Vec<Volume>> {
        parse_json_lines(&self.runner.run(&["volume", "list", "--format", "json"])?)
    }

    fn create_volume(&self, form: &VolumeForm) -> Result<String> {
        let args = form.to_args().map_err(form_error)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Ok(last_line(&self.runner.run(&args)?))
    }

    fn remove_volume(&self, name: &str) -> Result<()> {
        self.runner
            .run(&["volume", "remove", check_object_id(name)?])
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
        parse_json_lines(&self.runner.run(&["network", "list", "--format", "json"])?)
    }

    fn create_network(&self, form: &NetworkForm) -> Result<()> {
        let args = form.to_args().map_err(form_error)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.runner.run(&args).map(drop)
    }

    fn remove_network(&self, name: &str) -> Result<()> {
        self.runner
            .run(&["network", "remove", check_object_id(name)?])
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

    fn terminate_session(&self, name: &str) -> Result<()> {
        self.runner
            .run_with_timeout(&terminate_session_args(name)?, LONG_TIMEOUT)
            .map(drop)
    }

    fn guest_disk(&self) -> Result<disk::GuestDisk> {
        disk::parse_df(&self.runner.run(&[
            "system",
            "session",
            "run",
            "df",
            "-B1",
            disk::GUEST_DATA_PATH,
        ])?)
    }

    fn list_dir(&self, id: &str, path: &str) -> Result<Vec<files::FileEntry>> {
        // 경로는 스크립트 문자열에 넣지 않고 위치 인자로 넘긴다.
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

    fn copy_from_container(&self, id: &str, path: &str, host_dir: &str) -> Result<()> {
        let source = files::container_spec(id, path)?;
        self.runner
            .run_with_timeout(
                &["cp", "--quiet", &source, check_file_path(host_dir)?],
                LONG_TIMEOUT,
            )
            .map(drop)
    }

    fn read_file_head(&self, id: &str, path: &str, limit: usize) -> Result<Vec<u8>> {
        let head = files::head_args(path, limit)?;
        let mut args = vec!["exec", check_object_id(id)?];
        args.extend(head.iter().map(String::as_str));
        self.runner.run_bytes(&args)
    }

    fn compose_step(&self, args: &[String]) -> Result<String> {
        if !compose::allowed_step(args) {
            return Err(Error::Cli {
                code: None,
                message: crate::tr!(
                    "Compose 단계로 쓸 수 없는 명령입니다: {}",
                    "Not allowed as a Compose step: {}",
                    args.first().map(String::as_str).unwrap_or_default()
                ),
            });
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        // run은 이미지를 받아 오느라 오래 걸릴 수 있다.
        Ok(last_line(
            &self.runner.run_with_timeout(&args, LONG_TIMEOUT)?,
        ))
    }
    fn session_docker(&self, args: &[String]) -> Result<String> {
        let args = session_docker::wslc_args(args)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.runner
            .run_with_timeout(&args, LONG_TIMEOUT)
            .map_err(session_docker::explain)
    }

    fn export_container(&self, id: &str, path: &str) -> Result<()> {
        let path = check_file_path(path)?;
        let id = check_object_id(id)?;
        // wslc 3.0.5는 실패해도 0바이트 파일을 남긴다. 임시 파일에 쓰므로 그것도 함께 지워진다.
        write_via_partial(path, |partial| {
            self.runner
                .run_with_timeout(&["export", "--output", partial, id], FILE_TIMEOUT)
                .map(drop)
        })
        .map_err(|err| match err {
            Error::Cli { code, message } if message.contains("WSLC_E_CONTAINER_IS_RUNNING") => {
                Error::Cli {
                    code,
                    message: crate::i18n::tr(
                        "실행 중인 컨테이너는 내보낼 수 없습니다. 먼저 중지하세요.",
                        "A running container can't be exported. Stop it first.",
                    )
                    .into(),
                }
            }
            other => other,
        })
    }

    fn import_image(&self, path: &str, reference: Option<&str>) -> Result<String> {
        let path = check_file_path(path)?;
        check_import_file(std::path::Path::new(path))?;
        let mut args = vec!["import", path];
        if let Some(reference) = reference.map(str::trim).filter(|r| !r.is_empty()) {
            args.push(image_ref(reference)?);
        }
        Ok(last_line(
            &self.runner.run_with_timeout(&args, FILE_TIMEOUT)?,
        ))
    }

    fn copy_to_container(&self, host_path: &str, id: &str, dir: &str) -> Result<()> {
        let target = files::container_spec(id, dir)?;
        self.runner
            .run_with_timeout(
                &["cp", "--quiet", check_file_path(host_path)?, &target],
                LONG_TIMEOUT,
            )
            .map(drop)
    }
}

/// 파일 시스템으로 가져올 수 있는 tar인가. 빈 파일은 빈 이미지가 되고(3.0.5에서 확인), 이미지 묶음은
/// 불러오기로 써야 한다.
pub fn check_import_file(path: &std::path::Path) -> Result<()> {
    let shown = path.display();
    if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        return Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "빈 파일이라 가져오지 않습니다: {shown}",
                "The file is empty, so it isn't imported: {shown}"
            ),
        });
    }
    if tar_peek::tar_kind(path) == Some(tar_peek::TarKind::ImageArchive) {
        return Err(Error::Cli {
            code: None,
            message: crate::i18n::tr(
                "이미지 묶음(이미지 저장으로 만든 tar)입니다. '불러오기'를 쓰세요.",
                "This is an image archive (made with Save). Use Load instead.",
            )
            .into(),
        });
    }
    Ok(())
}

/// 이미지로 불러올 수 있는 tar인가. 파일 시스템 tar(내보내기로 만든 것)는 가져오기로 써야 한다.
pub fn check_load_file(path: &std::path::Path) -> Result<()> {
    if tar_peek::tar_kind(path) == Some(tar_peek::TarKind::Filesystem) {
        return Err(Error::Cli {
            code: None,
            message: crate::i18n::tr(
                "컨테이너 파일 시스템 tar(내보내기로 만든 것)입니다. '가져오기'를 쓰세요.",
                "This is a container filesystem tar (made with Export). Use Import instead.",
            )
            .into(),
        });
    }
    Ok(())
}

/// 파일 경로: 절대 경로이고 옵션처럼 보이지 않아야 한다.
fn check_file_path(path: &str) -> Result<&str> {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || !std::path::Path::new(trimmed).is_absolute()
    {
        return Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "절대 경로가 아닙니다: {path}",
                "Not an absolute path: {path}"
            ),
        });
    }
    Ok(trimmed)
}

/// `inspect --format json`(배열 하나) 출력에서 첫 컨테이너를 읽는다.
fn container_detail_from(out: &str, id: &str) -> Result<ContainerDetail> {
    let text = out.trim();
    let values: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|source| Error::parse(source, text))?;
    let value = values.into_iter().next().ok_or_else(|| Error::Cli {
        code: None,
        message: crate::tr!(
            "컨테이너를 찾을 수 없습니다: {id}",
            "Container not found: {id}"
        ),
    })?;
    ContainerDetail::from_value(value).map_err(|source| {
        diag::warn(&format!("inspect 파싱 실패: {source}"));
        Error::parse(source, text)
    })
}

fn last_line(out: &str) -> String {
    out.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn form_error(e: FormError) -> Error {
    Error::Cli {
        code: None,
        message: e.to_string(),
    }
}

/// CLI가 낸 JSON을 다시 들여 써서 돌려준다. JSON이 아니면 형식 오류.
fn pretty_json(out: &str) -> Result<String> {
    let text = out.trim();
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|source| Error::parse(source, text))?;
    Ok(serde_json::to_string_pretty(&value).unwrap_or_default())
}

/// wslc 경로를 직접 지정하는 환경 변수. 개발 중 다른 빌드를 쓰거나 미설치 상황을 확인할 때 쓴다.
pub const WSLC_PATH_ENV: &str = "HAVEN_DESKTOP_WSLC";
/// 앞선 이름(WSLC Desktop 때). 새 이름이 없을 때만 읽는다.
pub const LEGACY_WSLC_PATH_ENV: &str = "WSLC_DESKTOP_WSLC";

fn locate_wslc() -> PathBuf {
    const EXE: &str = "wslc.exe";
    if let Some(path) = std::env::var_os(WSLC_PATH_ENV)
        .filter(|p| !p.is_empty())
        .or_else(|| std::env::var_os(LEGACY_WSLC_PATH_ENV).filter(|p| !p.is_empty()))
    {
        return PathBuf::from(path);
    }
    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|dir| dir.join(EXE).is_file()))
        .unwrap_or(false);
    if !on_path {
        if let Some(program_files) = std::env::var_os("ProgramFiles") {
            let candidate = PathBuf::from(program_files).join("WSL").join(EXE);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from("wslc")
}

/// 한 줄에 JSON 객체 하나씩인 출력을 파싱한다. 빈 줄은 건너뛴다.
///
/// 한 줄이라도 형식이 맞지 않으면 [`Error::Parse`]. 목록이 일부만 보이는 것보다
/// 형식 변화를 알리는 편이 낫다고 보았다.
pub fn parse_json_lines<T: for<'de> Deserialize<'de>>(output: &str) -> Result<Vec<T>> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            serde_json::from_str(line).map_err(|source| {
                diag::warn(&format!(
                    "JSON 줄 파싱 실패: {source}: {}",
                    line.chars().take(200).collect::<String>()
                ));
                Error::parse(source, line)
            })
        })
        .collect()
}

#[cfg(test)]
// 시험용 가짜 백엔드는 부르지 않을 함수를 unreachable!로 둔다(불리면 시험이 실패해야 한다).
#[allow(clippy::unreachable)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn empty_output_is_empty_list() {
        let list: Vec<Container> = parse_json_lines("\n\n").unwrap();
        assert!(list.is_empty());
    }

    #[test]
    fn bad_line_reports_parse_error() {
        let err = parse_json_lines::<Container>("오류: 세션 없음").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Parse);
    }

    /// 점검 순서와 결과만 확인하는 가짜 백엔드.
    struct Fake {
        version: Mutex<Option<Result<String>>>,
        info: Mutex<Option<Result<Info>>>,
    }

    impl Fake {
        fn new(version: Result<String>, info: Result<Info>) -> Self {
            Self {
                version: Mutex::new(Some(version)),
                info: Mutex::new(Some(info)),
            }
        }
    }

    impl Backend for Fake {
        fn version(&self) -> Result<String> {
            self.version
                .lock()
                .unwrap()
                .take()
                .expect("version은 한 번만")
        }
        fn info(&self) -> Result<Info> {
            self.info.lock().unwrap().take().expect("info는 한 번만")
        }
        fn list_containers(&self) -> Result<Vec<Container>> {
            unreachable!()
        }
        fn start(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn stop(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn restart(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn kill(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn remove(&self, _: &str, _: bool, _: bool) -> Result<()> {
            unreachable!()
        }
        fn prune_containers(&self) -> Result<String> {
            unreachable!()
        }
        fn inspect_container(&self, _: &str) -> Result<ContainerDetail> {
            unreachable!()
        }
        fn events(&self) -> Result<Stream<Event>> {
            unreachable!()
        }
        fn open_terminal(&self, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn attach_command(&self, _: &str) -> Result<TerminalCommand> {
            unreachable!()
        }
        fn terminal_command(&self, _: &str, _: &str) -> Result<TerminalCommand> {
            unreachable!()
        }
        fn logs(&self, _: &str, _: usize, _: bool) -> Result<Stream<LogLine>> {
            unreachable!()
        }
        fn stats(&self) -> Result<Vec<ContainerStats>> {
            unreachable!()
        }
        fn list_images(&self) -> Result<Vec<Image>> {
            unreachable!()
        }
        fn pull(&self, _: &str) -> Result<Stream<String>> {
            unreachable!()
        }
        fn remove_image(&self, _: &str, _: bool) -> Result<String> {
            unreachable!()
        }
        fn prune_images(&self, _: bool) -> Result<String> {
            unreachable!()
        }
        fn tag_image(&self, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn inspect_image(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn run_container(&self, _: &RunSpec) -> Result<String> {
            unreachable!()
        }
        fn build(&self, _: &BuildForm) -> Result<Stream<String>> {
            unreachable!()
        }
        fn push(&self, _: &str) -> Result<Stream<String>> {
            unreachable!()
        }
        fn save_image(&self, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn load_image(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn registry_login(&self, _: &LoginForm) -> Result<String> {
            unreachable!()
        }
        fn registry_logout(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn list_volumes(&self) -> Result<Vec<Volume>> {
            unreachable!()
        }
        fn create_volume(&self, _: &VolumeForm) -> Result<String> {
            unreachable!()
        }
        fn remove_volume(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn prune_volumes(&self, _: bool) -> Result<String> {
            unreachable!()
        }
        fn inspect_volume(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn list_networks(&self) -> Result<Vec<Network>> {
            unreachable!()
        }
        fn create_network(&self, _: &NetworkForm) -> Result<()> {
            unreachable!()
        }
        fn remove_network(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn prune_networks(&self) -> Result<String> {
            unreachable!()
        }
        fn inspect_network(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn connect_network(&self, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn disconnect_network(&self, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn terminate_session(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn guest_disk(&self) -> Result<disk::GuestDisk> {
            unreachable!()
        }
        fn list_dir(&self, _: &str, _: &str) -> Result<Vec<files::FileEntry>> {
            unreachable!()
        }
        fn copy_from_container(&self, _: &str, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn copy_to_container(&self, _: &str, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn export_container(&self, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn import_image(&self, _: &str, _: Option<&str>) -> Result<String> {
            unreachable!()
        }
        fn compose_step(&self, _: &[String]) -> Result<String> {
            unreachable!()
        }
        fn session_docker(&self, _: &[String]) -> Result<String> {
            unreachable!()
        }
    }

    #[test]
    fn empty_files_are_not_imported() {
        // 빈 tar를 가져오면 wslc가 빈 이미지를 만든다(3.0.5에서 확인). wslc를 부르기 전에 거절한다.
        // wslc를 부르지 않도록 검사 함수만 쓴다.
        let path = std::env::temp_dir().join(format!("haven-empty-{}.tar", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        let err = check_import_file(&path).unwrap_err();
        assert!(
            err.to_string().contains("empty") || err.to_string().contains("빈 파일"),
            "{err}"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn session_option_goes_before_system() {
        assert_eq!(
            terminate_session_args("wslc-cli-me").unwrap(),
            ["--session", "wslc-cli-me", "system", "session", "terminate"]
        );
        assert!(terminate_session_args("--help").is_err());
        assert!(terminate_session_args("").is_err());
        assert!(terminate_session_args("  ").is_err());
        assert!(terminate_session_args("a\nb").is_err());
        // 한글·공백이 든 Windows 사용자 이름에서 온 기본 세션.
        assert!(terminate_session_args("wslc-cli-홍길동").is_ok());
        assert!(terminate_session_args("wslc-cli-Kim Lee").is_ok());
    }

    #[test]
    fn shells_must_be_plain_absolute_paths() {
        assert!(check_shell("/bin/sh").is_ok());
        assert!(check_shell("/usr/bin/bash").is_ok());
        assert!(check_shell("sh").is_err());
        assert!(check_shell("/").is_err());
        assert!(check_shell("/bin/sh -c rm").is_err());
        assert!(check_shell("/bin/\"sh\"").is_err());
    }

    #[test]
    fn object_ids_that_look_like_options_are_rejected() {
        assert!(check_object_id("a1b2c3d4e5f6").is_ok());
        assert!(check_object_id("web-app_1.v2").is_ok());
        assert!(check_object_id("--force").is_err());
        assert!(check_object_id("-v").is_err());
        assert!(check_object_id("").is_err());
        assert!(check_object_id("a b").is_err());
        assert!(check_object_id("이름").is_err());
    }

    fn cli(message: &str) -> Error {
        Error::Cli {
            code: Some(1),
            message: message.into(),
        }
    }

    #[test]
    fn health_ready() {
        let fake = Fake::new(Ok("wslc 3.0.5.0".into()), Ok(Info::default()));
        assert!(matches!(
            health::check(&fake),
            Health::Ready {
                version: Version([3, 0, 5, 0]),
                ..
            }
        ));
    }

    #[test]
    fn health_not_installed() {
        let fake = Fake::new(Err(Error::NotInstalled), Ok(Info::default()));
        assert_eq!(health::check(&fake), Health::NotInstalled);
    }

    #[test]
    fn health_unsupported_version_keeps_original_text() {
        let fake = Fake::new(Ok("wslc 2.9.3.0".into()), Ok(Info::default()));
        assert_eq!(
            health::check(&fake),
            Health::Unsupported {
                found: "wslc 2.9.3.0".into()
            }
        );
        let fake = Fake::new(Ok("알 수 없는 출력".into()), Ok(Info::default()));
        assert!(matches!(health::check(&fake), Health::Unsupported { .. }));
    }

    #[test]
    fn health_unavailable_keeps_cli_message() {
        let fake = Fake::new(
            Ok("wslc 3.0.5.0".into()),
            Err(cli("가상 머신 플랫폼을 사용할 수 없습니다.")),
        );
        assert_eq!(
            health::check(&fake),
            Health::Unavailable {
                message: "가상 머신 플랫폼을 사용할 수 없습니다.".into()
            }
        );
    }
}
