//! `wslc run` 명세: 화면 양식에서 받은 값을 검증하고 인자로 바꾼다.
//!
//! 인자는 셸을 거치지 않고 배열로 넘긴다. wslc는 이미지 이름 뒤의 인자를 자기 옵션으로
//! 읽지 않고 컨테이너 명령으로 넘기므로(3.0.5에서 확인), 이미지 이름과 옵션 값만 거르면 된다.

use std::fmt;

use crate::i18n::tr;

/// 재시작 정책(`--restart`). wslc 3.0.5는 `no`와 `always`만 받는다(`on-failure`,
/// `unless-stopped`는 거부한다, 2026-11-20 확인). 3.1.0부터는 Docker처럼 모두 받는다
/// ([`crate::Version::supports_full_restart`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RestartPolicy {
    #[default]
    No,
    Always,
    /// 사용자가 멈추기 전까지 다시 시작한다.
    UnlessStopped,
    /// 0이 아닌 코드로 끝났을 때만. 값은 다시 시작할 최대 횟수(0이면 제한 없음).
    OnFailure(u32),
}

impl RestartPolicy {
    /// `--restart`에 넘길 값.
    pub fn as_arg(self) -> String {
        match self {
            RestartPolicy::No => "no".into(),
            RestartPolicy::Always => "always".into(),
            RestartPolicy::UnlessStopped => "unless-stopped".into(),
            RestartPolicy::OnFailure(0) => "on-failure".into(),
            RestartPolicy::OnFailure(max) => format!("on-failure:{max}"),
        }
    }

    /// `always`, `on-failure:3` 같은 값을 읽는다. 모르는 값이면 `None`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "no" => Some(RestartPolicy::No),
            "always" => Some(RestartPolicy::Always),
            "unless-stopped" => Some(RestartPolicy::UnlessStopped),
            "on-failure" => Some(RestartPolicy::OnFailure(0)),
            _ => text
                .strip_prefix("on-failure:")?
                .parse()
                .ok()
                .map(RestartPolicy::OnFailure),
        }
    }

    /// `inspect`의 `HostConfig.RestartPolicy`(`{"Name": "on-failure", "MaximumRetryCount": 3}`).
    pub fn from_inspect(value: &serde_json::Value) -> Self {
        match Self::parse(value["Name"].as_str().unwrap_or_default()) {
            Some(RestartPolicy::OnFailure(_)) => RestartPolicy::OnFailure(
                value["MaximumRetryCount"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0),
            ),
            Some(policy) => policy,
            None => RestartPolicy::No,
        }
    }

    /// `on-failure`와 `unless-stopped`를 모르는 wslc(3.1.0 전)도 받는 정책인가.
    pub fn is_basic(self) -> bool {
        matches!(self, RestartPolicy::No | RestartPolicy::Always)
    }
}

/// 포트 게시 `[ip:]host:container[/proto]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortMapping {
    pub host_ip: Option<String>,
    pub host_port: u16,
    pub container_port: u16,
    pub protocol: Option<String>,
}

impl fmt::Display for PortMapping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(ip) = &self.host_ip {
            write!(f, "{ip}:")?;
        }
        write!(f, "{}:{}", self.host_port, self.container_port)?;
        if let Some(proto) = &self.protocol {
            write!(f, "/{proto}")?;
        }
        Ok(())
    }
}

/// 볼륨 연결 `source:/target[:ro|rw]`. source는 Windows 경로(`C:\data`)나 볼륨 이름.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeMapping {
    pub source: String,
    pub target: String,
    pub read_only: bool,
}

impl fmt::Display for VolumeMapping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.source, self.target)?;
        if self.read_only {
            write!(f, ":ro")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunSpec {
    pub image: String,
    pub name: Option<String>,
    pub ports: Vec<PortMapping>,
    pub volumes: Vec<VolumeMapping>,
    /// `KEY=VALUE` 또는 `KEY`(호스트 값 사용).
    pub env: Vec<String>,
    pub restart: RestartPolicy,
    /// 끝나면 지운다(`--rm`). 재시작 정책과 함께 쓸 수 없다.
    pub remove_on_exit: bool,
    /// 이미지 기본 명령 대신 실행할 명령.
    pub command: Vec<String>,
    /// 고급 옵션(Docker 사용자가 자주 쓰는 것).
    pub advanced: Advanced,
}

/// 실행 양식의 고급 옵션. 비어 있으면 넘기지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Advanced {
    pub network: Option<String>,
    pub network_alias: Option<String>,
    /// `512m`, `1g` 같은 값(소문자로 맞춤).
    pub memory: Option<String>,
    pub cpus: Option<String>,
    pub workdir: Option<String>,
    pub user: Option<String>,
    pub entrypoint: Option<String>,
    pub hostname: Option<String>,
    pub env_file: Option<String>,
    /// `KEY=VALUE`.
    pub labels: Vec<String>,
    pub health_cmd: Option<String>,
    pub health_interval: Option<String>,
    /// `--gpus all`.
    pub gpus: bool,
    /// `--interactive --tty`: 나중에 연결(attach)해 입력할 수 있게.
    pub interactive: bool,
    /// 양식에 없는 옵션을 그대로(이미지 앞에 둔다). 예: `--shm-size 1g --cap-add NET_ADMIN`
    pub extra: Vec<String>,
}

/// 양식에서 받은 글. 여러 값은 한 줄에 하나씩.
#[derive(Debug, Clone, Default)]
pub struct RunForm {
    pub image: String,
    pub name: String,
    pub ports: String,
    pub volumes: String,
    pub env: String,
    pub restart: RestartPolicy,
    pub remove_on_exit: bool,
    pub command: String,
    pub advanced: AdvancedForm,
}

/// 고급 옵션 칸의 글.
#[derive(Debug, Clone, Default)]
pub struct AdvancedForm {
    pub network: String,
    pub network_alias: String,
    pub memory: String,
    pub cpus: String,
    pub workdir: String,
    pub user: String,
    pub entrypoint: String,
    pub hostname: String,
    pub env_file: String,
    pub labels: String,
    pub health_cmd: String,
    pub health_interval: String,
    pub gpus: bool,
    pub interactive: bool,
    pub extra: String,
}

/// 검증 실패. 어느 칸이 왜 틀렸는지.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormError {
    pub field: &'static str,
    pub message: String,
}

impl fmt::Display for FormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

fn err(field: &'static str, message: impl Into<String>) -> FormError {
    FormError {
        field,
        message: message.into(),
    }
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty())
}

/// 이미지 참조가 옵션처럼 보이거나 공백이 있으면 거부한다.
pub fn check_image_ref(image: &str) -> Result<&str, FormError> {
    let image = image.trim();
    if image.is_empty() {
        return Err(err(
            tr("이미지", "Image"),
            tr("이미지를 입력하세요.", "Enter an image."),
        ));
    }
    if image.starts_with('-') || image.chars().any(char::is_whitespace) {
        return Err(err(
            tr("이미지", "Image"),
            crate::tr!(
                "이미지 이름 형식이 아닙니다: {image}",
                "Not a valid image name: {image}"
            ),
        ));
    }
    Ok(image)
}

fn parse_port(text: &str) -> Result<PortMapping, FormError> {
    let bad = || {
        err(
            tr("포트", "Ports"),
            crate::tr!(
                "'{text}'은(는) 호스트:컨테이너 형식이 아닙니다. 예: 8080:80",
                "'{text}' isn't in host:container form. Example: 8080:80"
            ),
        )
    };
    let (body, protocol) = match text.rsplit_once('/') {
        Some((body, proto)) if matches!(proto, "tcp" | "udp") => (body, Some(proto.to_string())),
        Some(_) => return Err(bad()),
        None => (text, None),
    };
    let parts: Vec<&str> = body.split(':').collect();
    let (host_ip, host, container) = match parts.as_slice() {
        [host, container] => (None, *host, *container),
        [ip, host, container] if !ip.is_empty() => (Some(ip.to_string()), *host, *container),
        _ => return Err(bad()),
    };
    let port = |p: &str| p.parse::<u16>().ok().filter(|&n| n > 0);
    Ok(PortMapping {
        host_ip,
        host_port: port(host).ok_or_else(bad)?,
        container_port: port(container).ok_or_else(bad)?,
        protocol,
    })
}

fn parse_volume(text: &str) -> Result<VolumeMapping, FormError> {
    let bad = || {
        err(
            tr("볼륨", "Volumes"),
            crate::tr!(
                "'{text}'은(는) 원본:/대상 형식이 아닙니다. 예: C:\\data:/data",
                "'{text}' isn't in source:/target form. Example: C:\\data:/data"
            ),
        )
    };
    let (body, read_only) = if let Some(body) = text.strip_suffix(":ro") {
        (body, true)
    } else if let Some(body) = text.strip_suffix(":rw") {
        (body, false)
    } else {
        (text, false)
    };
    // Windows 경로에도 ':'가 있으므로, 대상은 '/'로 시작하는 마지막 ":/" 뒤로 본다.
    let split = body.rfind(":/").ok_or_else(bad)?;
    let (source, target) = (&body[..split], &body[split + 1..]);
    if source.is_empty() || source.starts_with('-') || target.len() < 2 {
        return Err(bad());
    }
    Ok(VolumeMapping {
        source: source.to_string(),
        target: target.to_string(),
        read_only,
    })
}

fn check_env(entry: &str) -> Result<String, FormError> {
    let key = entry.split_once('=').map_or(entry, |(k, _)| k);
    let mut chars = key.chars();
    let ok = chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric());
    if ok {
        Ok(entry.to_string())
    } else {
        Err(err(
            tr("환경 변수", "Environment variables"),
            crate::tr!(
                "'{key}'은(는) 변수 이름으로 쓸 수 없습니다.",
                "'{key}' can't be used as a variable name."
            ),
        ))
    }
}

/// 따옴표를 지원하는 간단한 명령 줄 나누기. `sh -c "echo hi"` → [sh, -c, echo hi]
pub fn split_command(text: &str) -> Result<Vec<String>, FormError> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    for ch in text.trim().chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                has_token = true;
            }
            None if ch.is_whitespace() => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            None => {
                current.push(ch);
                has_token = true;
            }
        }
    }
    if quote.is_some() {
        return Err(err(
            tr("명령", "Command"),
            tr("따옴표가 닫히지 않았습니다.", "A quote isn't closed."),
        ));
    }
    if has_token {
        args.push(current);
    }
    Ok(args)
}

fn optional(text: &str) -> Option<&str> {
    Some(text.trim()).filter(|t| !t.is_empty())
}

/// 옵션 값이 다음 옵션으로 읽히지 않게(`-`로 시작), 한 줄 한 낱말인지 본다.
fn word(field: &'static str, text: &str) -> Result<Option<String>, FormError> {
    let Some(value) = optional(text) else {
        return Ok(None);
    };
    if value.starts_with('-') || value.chars().any(char::is_whitespace) {
        return Err(err(
            field,
            crate::tr!(
                "'{value}'은(는) 쓸 수 없는 값입니다(공백이나 맨 앞의 -).",
                "'{value}' can't be used (spaces or a leading -)."
            ),
        ));
    }
    Ok(Some(value.to_string()))
}

/// `512m`, `1.5g`, `1GB` 같은 크기. 단위(k·m·g)를 꼭 붙인다: 단위 없는 수는 바이트라 너무 작다.
fn check_memory(text: &str) -> Result<Option<String>, FormError> {
    let Some(value) = optional(text) else {
        return Ok(None);
    };
    let lower = value.to_ascii_lowercase().replace(' ', "");
    let lower = lower
        .strip_suffix('b')
        .filter(|s| s.ends_with(['k', 'm', 'g']))
        .unwrap_or(&lower)
        .to_string();
    let digits = lower.trim_end_matches(['k', 'm', 'g']);
    let unit_len = lower.len() - digits.len();
    let ok = unit_len == 1
        && !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.parse::<f64>().is_ok_and(|n| n > 0.0);
    if ok {
        Ok(Some(lower))
    } else {
        Err(err(
            tr("메모리 제한", "Memory limit"),
            crate::tr!(
                "'{value}'은(는) 크기 형식이 아닙니다. 예: 512m, 2g",
                "'{value}' isn't a size. Example: 512m, 2g"
            ),
        ))
    }
}

fn check_cpus(text: &str) -> Result<Option<String>, FormError> {
    let Some(value) = optional(text) else {
        return Ok(None);
    };
    if value.parse::<f64>().is_ok_and(|n| n > 0.0 && n.is_finite()) {
        Ok(Some(value.to_string()))
    } else {
        Err(err(
            tr("CPU 수", "CPUs"),
            crate::tr!(
                "'{value}'은(는) 0보다 큰 수가 아닙니다. 예: 0.5, 2",
                "'{value}' isn't a number above 0. Example: 0.5, 2"
            ),
        ))
    }
}

/// `30s`, `1m30s`, `500ms` 같은 시간.
fn check_duration(field: &'static str, text: &str) -> Result<Option<String>, FormError> {
    let Some(value) = optional(text) else {
        return Ok(None);
    };
    let mut rest = value;
    let mut ok = !rest.is_empty();
    while ok && !rest.is_empty() {
        let digits = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')
                .len();
        if digits == 0 {
            ok = false;
            break;
        }
        rest = &rest[digits..];
        let unit = ["ms", "s", "m", "h"]
            .into_iter()
            .find(|u| rest.starts_with(u));
        match unit {
            Some(u) => rest = &rest[u.len()..],
            None => ok = false,
        }
    }
    if ok {
        Ok(Some(value.to_string()))
    } else {
        Err(err(
            field,
            crate::tr!(
                "'{value}'은(는) 시간 형식이 아닙니다. 예: 30s, 1m30s, 1.5s",
                "'{value}' isn't a duration. Example: 30s, 1m30s, 1.5s"
            ),
        ))
    }
}

fn check_label(entry: &str) -> Result<String, FormError> {
    let key = entry.split_once('=').map_or(entry, |(k, _)| k).trim();
    if key.is_empty() || key.starts_with('-') || key.chars().any(char::is_whitespace) {
        return Err(err(
            tr("라벨", "Labels"),
            crate::tr!(
                "'{entry}'은(는) 이름=값 형식이 아닙니다.",
                "'{entry}' isn't in name=value form."
            ),
        ));
    }
    Ok(entry.to_string())
}

/// 값을 받는 `wslc run` 옵션(3.0.5 도움말). 이 뒤의 낱말은 값이다.
const VALUE_OPTIONS: &[&str] = &[
    "--cap-add",
    "--cap-drop",
    "--cidfile",
    "--cpus",
    "--dns",
    "--dns-option",
    "--dns-search",
    "--domainname",
    "--entrypoint",
    "-e",
    "--env",
    "--env-file",
    "--gpus",
    "--health-cmd",
    "--health-interval",
    "--health-retries",
    "--health-start-period",
    "--health-timeout",
    "-h",
    "--hostname",
    "--ip",
    "-l",
    "--label",
    "-m",
    "--memory",
    "--mount",
    "--name",
    "--network",
    "--network-alias",
    "-p",
    "--publish",
    "--pull",
    "--restart",
    "--shm-size",
    "--stop-signal",
    "--stop-timeout",
    "--tmpfs",
    "--ulimit",
    "-u",
    "--user",
    "-v",
    "--volume",
    "-w",
    "--workdir",
];
/// 값 없이 켜는 옵션.
const FLAG_OPTIONS: &[&str] = &[
    "-d",
    "--detach",
    "-i",
    "--interactive",
    "--no-healthcheck",
    "-P",
    "--publish-all",
    "--rm",
    "-t",
    "--tty",
];

/// 양식에 칸이 있는 옵션 → 그 칸 이름. 추가 옵션에 적으면 그 칸을 쓰라고 한다(겹치면 wslc가
/// 거부하거나 한쪽이 이긴다).
fn field_for(option: &str) -> Option<&'static str> {
    Some(match option {
        "-d" | "--detach" => tr(
            "(항상 백그라운드로 실행합니다)",
            "(always runs in the background)",
        ),
        "--name" => tr("컨테이너 이름", "Container name"),
        "--rm" => tr("끝나면 컨테이너 삭제", "Remove container when it exits"),
        "--restart" => tr("재시작 정책", "Restart policy"),
        "-p" | "--publish" => tr("포트", "Ports"),
        "-v" | "--volume" => tr("볼륨", "Volumes"),
        "-e" | "--env" => tr("환경 변수", "Environment variables"),
        "--network" => tr("네트워크", "Network"),
        "--network-alias" => tr("네트워크 별칭", "Network alias"),
        "-m" | "--memory" => tr("메모리 제한", "Memory limit"),
        "--cpus" => tr("CPU 수", "CPUs"),
        "-w" | "--workdir" => tr("작업 폴더", "Working folder"),
        "-u" | "--user" => tr("사용자", "User"),
        "--entrypoint" => tr("진입점", "Entrypoint"),
        "-h" | "--hostname" => tr("호스트 이름", "Host name"),
        "--env-file" => tr("env 파일", "Env file"),
        "-l" | "--label" => tr("라벨", "Labels"),
        "--health-cmd" => tr("상태 검사 명령", "Health check command"),
        "--health-interval" => tr("상태 검사 간격", "Health check interval"),
        "--gpus" => tr("GPU 모두 쓰기", "Use all GPUs"),
        "-i" | "--interactive" | "-t" | "--tty" => {
            tr("입력과 터미널 열어 두기", "Keep input and a terminal open")
        }
        _ => return None,
    })
}

/// 추가 옵션 낱말들을 검사한다. 값을 받는 옵션 뒤에는 값이 꼭 있어야 하고(없으면 이미지가 값으로
/// 먹힌다), 옵션이 아닌 맨 낱말은 받지 않는다(이미지로 읽힌다). 모르는 옵션은 값을 받는지 알 수
/// 없어 거부한다.
fn check_extra(tokens: &[String]) -> Result<(), FormError> {
    let field = tr("추가 옵션", "Extra options");
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i].as_str();
        let (name, inline_value) = match token.split_once('=') {
            Some((name, _)) if name.starts_with("--") => (name, true),
            _ => (token, false),
        };
        if !name.starts_with('-') {
            return Err(err(
                field,
                crate::tr!(
                    "'{token}'은(는) 옵션이 아닙니다. 이미지와 명령은 다른 칸에 적습니다.",
                    "'{token}' isn't an option. The image and command have their own fields."
                ),
            ));
        }
        if let Some(own) = field_for(name) {
            return Err(err(
                field,
                crate::tr!(
                    "{name}은(는) '{own}' 칸을 쓰세요.",
                    "Use the '{own}' field for {name}."
                ),
            ));
        }
        if VALUE_OPTIONS.contains(&name) {
            if !inline_value {
                let value = tokens.get(i + 1);
                if value.is_none_or(|v| v.starts_with('-')) {
                    return Err(err(
                        field,
                        crate::tr!(
                            "{name} 뒤에 값이 없습니다.",
                            "{name} needs a value after it."
                        ),
                    ));
                }
                i += 1;
            }
        } else if !FLAG_OPTIONS.contains(&name) || inline_value {
            return Err(err(
                field,
                crate::tr!(
                    "{name}은(는) 모르는 옵션입니다(wslc run --help 참고).",
                    "{name} isn't a known option (see wslc run --help)."
                ),
            ));
        }
        i += 1;
    }
    Ok(())
}

impl AdvancedForm {
    /// 값이 있는 고급 옵션 수(접힌 채로도 무엇이 켜져 있는지 보이게).
    pub fn count(&self) -> usize {
        let texts = [
            &self.network,
            &self.network_alias,
            &self.memory,
            &self.cpus,
            &self.workdir,
            &self.user,
            &self.entrypoint,
            &self.hostname,
            &self.env_file,
            &self.labels,
            &self.health_cmd,
            &self.health_interval,
            &self.extra,
        ];
        texts.iter().filter(|v| !v.trim().is_empty()).count()
            + usize::from(self.gpus)
            + usize::from(self.interactive)
    }

    pub fn validate(&self) -> Result<Advanced, FormError> {
        let network = word(tr("네트워크", "Network"), &self.network)?;
        let network_alias = word(tr("네트워크 별칭", "Network alias"), &self.network_alias)?;
        if network_alias.is_some() && network.is_none() {
            return Err(err(
                tr("네트워크 별칭", "Network alias"),
                tr(
                    "별칭은 네트워크를 고를 때만 쓸 수 있습니다.",
                    "An alias needs a network.",
                ),
            ));
        }
        let workdir = optional(&self.workdir).map(str::to_string);
        if workdir.as_deref().is_some_and(|w| !w.starts_with('/')) {
            return Err(err(
                tr("작업 폴더", "Working folder"),
                tr(
                    "컨테이너 안의 경로라 /로 시작해야 합니다.",
                    "It's a path inside the container, so it starts with /.",
                ),
            ));
        }
        let env_file = match optional(&self.env_file) {
            Some(path) if path.starts_with('-') => {
                return Err(err(
                    tr("env 파일", "Env file"),
                    tr("파일 경로가 아닙니다.", "Not a file path."),
                ))
            }
            other => other.map(str::to_string),
        };
        let extra = split_command(&self.extra)
            .map_err(|e| err(tr("추가 옵션", "Extra options"), e.message))?;
        check_extra(&extra)?;
        let health_cmd = optional(&self.health_cmd).map(str::to_string);
        if health_cmd.as_deref().is_some_and(|c| c.starts_with('-')) {
            return Err(err(
                tr("상태 검사 명령", "Health check command"),
                tr(
                    "-로 시작할 수 없습니다(옵션으로 읽힙니다).",
                    "It can't start with - (it would be read as an option).",
                ),
            ));
        }
        Ok(Advanced {
            network,
            network_alias,
            memory: check_memory(&self.memory)?,
            cpus: check_cpus(&self.cpus)?,
            workdir,
            user: word(tr("사용자", "User"), &self.user)?,
            entrypoint: word(tr("진입점", "Entrypoint"), &self.entrypoint)?,
            hostname: word(tr("호스트 이름", "Host name"), &self.hostname)?,
            env_file,
            labels: lines(&self.labels)
                .map(check_label)
                .collect::<Result<_, _>>()?,
            health_cmd,
            health_interval: check_duration(
                tr("상태 검사 간격", "Health check interval"),
                &self.health_interval,
            )?,
            gpus: self.gpus,
            interactive: self.interactive,
            extra,
        })
    }
}

impl Advanced {
    fn push_args(&self, args: &mut Vec<String>) {
        let mut pair = |flag: &str, value: &Option<String>| {
            if let Some(v) = value {
                args.extend([flag.to_string(), v.clone()]);
            }
        };
        pair("--network", &self.network);
        pair("--network-alias", &self.network_alias);
        pair("--memory", &self.memory);
        pair("--cpus", &self.cpus);
        pair("--workdir", &self.workdir);
        pair("--user", &self.user);
        pair("--entrypoint", &self.entrypoint);
        pair("--hostname", &self.hostname);
        pair("--env-file", &self.env_file);
        pair("--health-cmd", &self.health_cmd);
        pair("--health-interval", &self.health_interval);
        for label in &self.labels {
            args.extend(["--label".to_string(), label.clone()]);
        }
        if self.gpus {
            args.extend(["--gpus".to_string(), "all".to_string()]);
        }
        if self.interactive {
            args.extend(["--interactive".to_string(), "--tty".to_string()]);
        }
        args.extend(self.extra.iter().cloned());
    }
}

impl RunForm {
    /// 칸마다 검증해 실행 명세로 바꾼다. 처음 만난 오류를 돌려준다.
    pub fn validate(&self) -> Result<RunSpec, FormError> {
        let image = check_image_ref(&self.image)?.to_string();
        let name = match self.name.trim() {
            "" => None,
            name => {
                crate::check_object_id(name).map_err(|_| {
                    err(
                        tr("이름", "Name"),
                        tr(
                            "영문자·숫자로 시작하고 영문자·숫자·_ . -만 쓸 수 있습니다.",
                            "Must start with a letter or digit and use only letters, digits, _ . -",
                        ),
                    )
                })?;
                Some(name.to_string())
            }
        };
        if self.remove_on_exit && self.restart != RestartPolicy::No {
            return Err(err(
                tr("재시작", "Restart"),
                tr(
                    "끝나면 삭제를 켜면 재시작 정책을 쓸 수 없습니다.",
                    "A restart policy can't be used with remove on exit.",
                ),
            ));
        }
        Ok(RunSpec {
            image,
            name,
            ports: lines(&self.ports)
                .map(parse_port)
                .collect::<Result<_, _>>()?,
            volumes: lines(&self.volumes)
                .map(parse_volume)
                .collect::<Result<_, _>>()?,
            env: lines(&self.env).map(check_env).collect::<Result<_, _>>()?,
            restart: self.restart,
            remove_on_exit: self.remove_on_exit,
            command: split_command(&self.command)?,
            advanced: self.advanced.validate()?,
        })
    }
}

impl RunSpec {
    /// `wslc run -d …` 인자. 항상 백그라운드로 실행한다.
    pub fn to_args(&self) -> Vec<String> {
        let mut args = vec!["run".to_string(), "--detach".to_string()];
        if let Some(name) = &self.name {
            args.extend(["--name".to_string(), name.clone()]);
        }
        for port in &self.ports {
            args.extend(["--publish".to_string(), port.to_string()]);
        }
        for volume in &self.volumes {
            args.extend(["--volume".to_string(), volume.to_string()]);
        }
        for env in &self.env {
            args.extend(["--env".to_string(), env.clone()]);
        }
        if self.restart != RestartPolicy::No {
            args.extend(["--restart".to_string(), self.restart.as_arg()]);
        }
        if self.remove_on_exit {
            args.push("--rm".to_string());
        }
        self.advanced.push_args(&mut args);
        args.push(self.image.clone());
        args.extend(self.command.iter().cloned());
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_policies_read_and_write_the_docker_form() {
        for text in [
            "no",
            "always",
            "unless-stopped",
            "on-failure",
            "on-failure:3",
        ] {
            assert_eq!(RestartPolicy::parse(text).unwrap().as_arg(), text);
        }
        for text in ["", "sometimes", "on-failure:", "on-failure:-1", "always:3"] {
            assert_eq!(RestartPolicy::parse(text), None, "{text}");
        }
        let inspect = |v: serde_json::Value| RestartPolicy::from_inspect(&v);
        assert_eq!(
            inspect(serde_json::json!({"Name": "on-failure", "MaximumRetryCount": 3})),
            RestartPolicy::OnFailure(3)
        );
        assert_eq!(
            inspect(serde_json::json!({"Name": "unless-stopped", "MaximumRetryCount": 0})),
            RestartPolicy::UnlessStopped
        );
        // Docker는 정책이 없으면 빈 이름을 주기도 한다.
        assert_eq!(inspect(serde_json::json!({"Name": ""})), RestartPolicy::No);
        assert_eq!(inspect(serde_json::Value::Null), RestartPolicy::No);
    }

    fn form(image: &str) -> RunForm {
        RunForm {
            image: image.into(),
            ..Default::default()
        }
    }

    #[test]
    fn builds_args_in_a_safe_order() {
        let spec = RunForm {
            image: "nginx:1.27".into(),
            name: "web".into(),
            ports: "8080:80\n127.0.0.1:8443:443/tcp\n".into(),
            volumes: "C:\\site:/usr/share/nginx/html:ro\nlogs:/var/log/nginx".into(),
            env: "TZ=Asia/Seoul\nDEBUG".into(),
            restart: RestartPolicy::Always,
            remove_on_exit: false,
            command: r#"nginx -g "daemon off;""#.into(),
            advanced: AdvancedForm::default(),
        }
        .validate()
        .unwrap();
        assert_eq!(
            spec.to_args(),
            [
                "run",
                "--detach",
                "--name",
                "web",
                "--publish",
                "8080:80",
                "--publish",
                "127.0.0.1:8443:443/tcp",
                "--volume",
                "C:\\site:/usr/share/nginx/html:ro",
                "--volume",
                "logs:/var/log/nginx",
                "--env",
                "TZ=Asia/Seoul",
                "--env",
                "DEBUG",
                "--restart",
                "always",
                "nginx:1.27",
                "nginx",
                "-g",
                "daemon off;",
            ]
        );
    }

    #[test]
    fn minimal_form_only_needs_an_image() {
        let spec = form("postgres:16-alpine").validate().unwrap();
        assert_eq!(spec.to_args(), ["run", "--detach", "postgres:16-alpine"]);
    }

    #[test]
    fn rejects_bad_fields_with_the_field_name() {
        let field = |f: RunForm| f.validate().unwrap_err().field;
        assert_eq!(field(form("")), "이미지");
        assert_eq!(field(form("--privileged")), "이미지");
        assert_eq!(field(form("my image")), "이미지");
        assert_eq!(
            field(RunForm {
                name: "-x".into(),
                ..form("a")
            }),
            "이름"
        );
        for port in [
            "80",
            "a:80",
            "8080:0",
            "70000:80",
            "8080:80/sctp",
            ":8080:80",
        ] {
            assert_eq!(
                field(RunForm {
                    ports: port.into(),
                    ..form("a")
                }),
                "포트",
                "{port}"
            );
        }
        for volume in ["C:\\data", "data:relative", ":/x", "-v:/x"] {
            assert_eq!(
                field(RunForm {
                    volumes: volume.into(),
                    ..form("a")
                }),
                "볼륨",
                "{volume}"
            );
        }
        assert_eq!(
            field(RunForm {
                env: "1BAD=x".into(),
                ..form("a")
            }),
            "환경 변수"
        );
        assert_eq!(
            field(RunForm {
                command: "sh -c \"unterminated".into(),
                ..form("a")
            }),
            "명령"
        );
        assert_eq!(
            field(RunForm {
                remove_on_exit: true,
                restart: RestartPolicy::Always,
                ..form("a")
            }),
            "재시작"
        );
    }

    #[test]
    fn advanced_options_go_before_the_image() {
        let spec = RunForm {
            advanced: AdvancedForm {
                network: "shop".into(),
                network_alias: "db".into(),
                memory: "1G".into(),
                cpus: "1.5".into(),
                workdir: "/app".into(),
                user: "1000:1000".into(),
                entrypoint: "/bin/sh".into(),
                hostname: "db1".into(),
                env_file: r"C:\app\.env".into(),
                labels: "team=web\n".into(),
                health_cmd: "pg_isready -U postgres".into(),
                health_interval: "1m30s".into(),
                gpus: true,
                interactive: true,
                extra: "--shm-size 1g --cap-add NET_ADMIN".into(),
            },
            command: "-c 'echo hi'".into(),
            ..form("postgres:16")
        }
        .validate()
        .unwrap();
        let args = spec.to_args();
        let image = args.iter().position(|a| a == "postgres:16").unwrap();
        assert_eq!(
            &args[2..image],
            [
                "--network",
                "shop",
                "--network-alias",
                "db",
                "--memory",
                "1g",
                "--cpus",
                "1.5",
                "--workdir",
                "/app",
                "--user",
                "1000:1000",
                "--entrypoint",
                "/bin/sh",
                "--hostname",
                "db1",
                "--env-file",
                r"C:\app\.env",
                "--health-cmd",
                "pg_isready -U postgres",
                "--health-interval",
                "1m30s",
                "--label",
                "team=web",
                "--gpus",
                "all",
                "--interactive",
                "--tty",
                "--shm-size",
                "1g",
                "--cap-add",
                "NET_ADMIN",
            ]
        );
        assert_eq!(&args[image + 1..], ["-c", "echo hi"]);
    }

    #[test]
    fn rejects_bad_advanced_values() {
        let field = |a: AdvancedForm| {
            RunForm {
                advanced: a,
                ..form("a")
            }
            .validate()
            .unwrap_err()
            .field
        };
        let a = AdvancedForm::default;
        assert_eq!(
            field(AdvancedForm {
                memory: "lots".into(),
                ..a()
            }),
            "메모리 제한"
        );
        assert_eq!(
            field(AdvancedForm {
                memory: "1gg".into(),
                ..a()
            }),
            "메모리 제한"
        );
        assert_eq!(
            field(AdvancedForm {
                cpus: "0".into(),
                ..a()
            }),
            "CPU 수"
        );
        assert_eq!(
            field(AdvancedForm {
                workdir: "app".into(),
                ..a()
            }),
            "작업 폴더"
        );
        assert_eq!(
            field(AdvancedForm {
                user: "-u".into(),
                ..a()
            }),
            "사용자"
        );
        assert_eq!(
            field(AdvancedForm {
                entrypoint: "sh -c".into(),
                ..a()
            }),
            "진입점"
        );
        assert_eq!(
            field(AdvancedForm {
                network_alias: "db".into(),
                ..a()
            }),
            "네트워크 별칭"
        );
        assert_eq!(
            field(AdvancedForm {
                health_interval: "30".into(),
                ..a()
            }),
            "상태 검사 간격"
        );
        assert_eq!(
            field(AdvancedForm {
                labels: "=x".into(),
                ..a()
            }),
            "라벨"
        );
        assert_eq!(
            field(AdvancedForm {
                extra: "nginx".into(),
                ..a()
            }),
            "추가 옵션"
        );
        // 맞는 값.
        for memory in ["512m", "512M", "1.5g", "1GB", "1kb"] {
            assert!(
                RunForm {
                    advanced: AdvancedForm {
                        memory: memory.into(),
                        ..a()
                    },
                    ..form("a")
                }
                .validate()
                .is_ok(),
                "{memory}"
            );
        }
    }

    #[test]
    fn extra_options_and_stricter_values() {
        let field = |a: AdvancedForm| {
            RunForm {
                advanced: a,
                ..form("a")
            }
            .validate()
            .unwrap_err()
            .field
        };
        let ok = |a: AdvancedForm| {
            RunForm {
                advanced: a,
                ..form("a")
            }
            .validate()
            .is_ok()
        };
        let a = AdvancedForm::default;
        for memory in ["inf", "1e3m", "1024"] {
            let f = field(AdvancedForm {
                memory: memory.into(),
                ..a()
            });
            assert_eq!(f, "메모리 제한", "{memory}");
        }
        let f = field(AdvancedForm {
            health_cmd: "-x".into(),
            ..a()
        });
        assert_eq!(f, "상태 검사 명령");
        // 추가 옵션: 맨 낱말, 값 없는 끝, 칸이 있는 옵션, 모르는 옵션.
        for extra in [
            "nginx",
            "--shm-size",
            "--shm-size --rm",
            "--rm nginx",
            "--name x",
            "-d",
            "-it",
            "--privileged",
            "--rm=1",
        ] {
            let f = field(AdvancedForm {
                extra: extra.into(),
                ..a()
            });
            assert_eq!(f, "추가 옵션", "{extra}");
        }
        for extra in [
            "--shm-size 1g --cap-add NET_ADMIN",
            "--shm-size=1g",
            "-P --no-healthcheck",
        ] {
            assert!(
                ok(AdvancedForm {
                    extra: extra.into(),
                    ..a()
                }),
                "{extra}"
            );
        }
        // 공백 있는 작업 폴더(인자는 배열이라 괜찮다), 소수 시간.
        assert!(ok(AdvancedForm {
            workdir: "/my app".into(),
            health_interval: "1.5s".into(),
            ..a()
        }));
        assert_eq!(
            AdvancedForm {
                memory: "1g".into(),
                gpus: true,
                ..a()
            }
            .count(),
            2
        );
    }

    #[test]
    fn env_values_may_contain_equals_and_spaces() {
        let spec = RunForm {
            env: "JAVA_OPTS=-Xmx1g -Dkey=value".into(),
            ..form("a")
        }
        .validate()
        .unwrap();
        assert_eq!(spec.env, ["JAVA_OPTS=-Xmx1g -Dkey=value"]);
    }

    #[test]
    fn splits_commands_with_quotes() {
        assert_eq!(split_command("").unwrap(), Vec::<String>::new());
        assert_eq!(split_command("  a  b ").unwrap(), ["a", "b"]);
        assert_eq!(
            split_command("sh -c 'echo hi'").unwrap(),
            ["sh", "-c", "echo hi"]
        );
        assert_eq!(split_command(r#"echo """#).unwrap(), ["echo", ""]);
    }
}
