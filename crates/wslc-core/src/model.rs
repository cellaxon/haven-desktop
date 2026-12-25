//! wslc `--format json` 출력 모델.
//!
//! CLI는 숫자까지 문자열로 내보내는 경우가 많아 필드는 대부분 `String`이다. 모르는 필드는
//! 무시하고 빠진 필드는 기본값으로 둔다(버전이 바뀌어도 최대한 읽기 위함).

use std::collections::BTreeMap;

use serde::Deserialize;

/// `wslc list --format json`의 한 줄.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Container {
    #[serde(rename = "ID")]
    pub id: String,
    pub names: String,
    pub image: String,
    pub command: String,
    pub created_at: String,
    pub running_for: String,
    /// `running`, `exited`, `created` 등.
    pub state: String,
    /// 사람이 읽는 상태 문구. 예: `Exited (255) 2 weeks ago`.
    pub status: String,
    pub ports: String,
    pub networks: String,
    /// `--no-trunc`일 때 바인드 경로(`/mnt/{guid}`)와 볼륨 이름을 쉼표로 이은 것.
    pub mounts: String,
    pub labels: String,
    /// 상태 검사 결과(`healthy`, `unhealthy`, `starting`). 상태 검사가 없으면 빈 값.
    pub health_status: String,
}

/// 컨테이너 상태 검사(HEALTHCHECK) 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContainerHealth {
    /// 시작 직후 유예 시간 동안 검사 중.
    Starting,
    Healthy,
    Unhealthy,
}

impl ContainerHealth {
    /// `healthy` 같은 문자열을 읽는다. 빈 값(상태 검사 없음)이나 모르는 값은 `None`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "starting" => Some(ContainerHealth::Starting),
            "healthy" => Some(ContainerHealth::Healthy),
            "unhealthy" => Some(ContainerHealth::Unhealthy),
            _ => None,
        }
    }
}

impl Container {
    /// 프로세스가 떠 있다(일시 중지 포함). wslc는 일시 중지도 `running`으로 보고하지만 Docker
    /// Engine은 `paused`로 보고한다. 둘 다 멈추기·다시 시작이 되고 시작은 거부하므로 같이 본다.
    pub fn is_running(&self) -> bool {
        self.state.eq_ignore_ascii_case("running") || self.state.eq_ignore_ascii_case("paused")
    }

    /// 일시 중지됨(세션 Docker의 pause). wslc는 상태를 running으로 두고 Status 끝에
    /// `(Paused)`를 붙인다.
    pub fn is_paused(&self) -> bool {
        self.state.eq_ignore_ascii_case("paused") || self.status.ends_with("(Paused)")
    }

    /// 게시한 포트(목록의 `Ports`에서).
    pub fn endpoints(&self) -> Vec<crate::endpoints::Endpoint> {
        crate::endpoints::parse_ports(&self.ports)
    }

    /// 상태 검사 결과. 멈춘 컨테이너는 지난 결과가 남아 있어도 `None`(지금 검사하지 않는다).
    pub fn health(&self) -> Option<ContainerHealth> {
        if !self.is_running() {
            return None;
        }
        ContainerHealth::parse(&self.health_status)
    }

    /// `container prune`이 지우는 상태(만들어졌거나 끝난 것). 일시 정지·재시작 중은 아니다.
    /// 안에서 명령을 돌릴 수 있다(셸, 파일 목록·복사). 일시 중지된 프로세스는 받지 않는다.
    pub fn can_exec(&self) -> bool {
        self.is_running() && !self.is_paused()
    }

    pub fn is_stopped(&self) -> bool {
        ["exited", "created", "dead"]
            .iter()
            .any(|s| self.state.eq_ignore_ascii_case(s))
    }

    /// `labels` 문자열을 키·값으로 나눈다. [`parse_labels`] 참고.
    pub fn labels_map(&self) -> BTreeMap<String, String> {
        parse_labels(&self.labels)
    }

    /// `keys` 중 처음으로 값이 있는 라벨. 컨테이너를 프로젝트별로 묶을 때 쓴다.
    pub fn group(&self, keys: &[String]) -> Option<String> {
        let labels = self.labels_map();
        keys.iter()
            .filter_map(|key| labels.get(key))
            .find(|value| !value.is_empty())
            .cloned()
    }
}

/// `list` 출력의 `Labels` 문자열(`k=v,k2=v2`)을 나눈다.
///
/// 값 안에 JSON이 들어 있는 라벨(예: `com.microsoft.wsl.container.metadata={"V1":{…}}`)이
/// 있으므로, 중괄호·대괄호 안이나 따옴표 안의 쉼표에서는 나누지 않는다. 값에 괄호 없이
/// 쉼표가 들어 있으면 형식상 구분할 수 없어 잘못 나뉜다.
pub fn parse_labels(text: &str) -> BTreeMap<String, String> {
    let mut parts = Vec::new();
    let (mut depth, mut in_quotes, mut escaped, mut start) = (0i32, false, false, 0);
    for (ix, ch) in text.char_indices() {
        if in_quotes {
            match ch {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_quotes = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth = (depth - 1).max(0),
            ',' if depth == 0 => {
                parts.push(&text[start..ix]);
                start = ix + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            Some((key, value)) => (key.trim().to_string(), value.to_string()),
            None => (part.to_string(), String::new()),
        })
        .collect()
}

/// `wslc inspect --type container`의 한 항목. Docker와 비슷하지만 필드가 적다.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ContainerDetail {
    pub id: String,
    pub name: String,
    pub created: String,
    pub image: String,
    pub state: ContainerState,
    /// 재시작 정책이 다시 시작한 횟수. wslc는 3.1.0부터 준다(그 전에는 0).
    pub restart_count: u32,
    pub config: ContainerConfig,
    pub host_config: HostConfig,
    pub mounts: Vec<Mount>,
    /// `"80/tcp": [{"HostIp": "127.0.0.1", "HostPort": "18080"}]`. 게시하지 않은 포트는 `null`.
    pub ports: BTreeMap<String, Option<Vec<PortBinding>>>,
    pub network_settings: NetworkSettings,
    /// 원본 JSON. 화면의 원본 보기용. 환경 변수 값이 들어 있으므로 그대로 보여 주지 않는다.
    #[serde(skip)]
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ContainerState {
    pub status: String,
    pub running: bool,
    pub exit_code: i64,
    pub started_at: String,
    pub finished_at: String,
    /// 상태 검사가 있을 때만 온다.
    pub health: Option<HealthState>,
}

/// `State.Health`: 상태 검사 결과와 최근 기록(wslc 3.0.5는 최근 5개).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct HealthState {
    pub status: String,
    /// 연달아 실패한 횟수.
    pub failing_streak: i64,
    pub log: Vec<HealthLog>,
}

impl HealthState {
    pub fn health(&self) -> Option<ContainerHealth> {
        ContainerHealth::parse(&self.status)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct HealthLog {
    pub start: String,
    pub end: String,
    pub exit_code: i64,
    /// 검사 명령의 출력. 비어 있을 때가 많다.
    pub output: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ContainerConfig {
    pub cmd: Option<serde_json::Value>,
    pub entrypoint: Option<serde_json::Value>,
    /// `KEY=VALUE`. 비밀 값이 들어 있을 수 있다.
    pub env: Option<Vec<String>>,
    pub image: String,
    pub labels: Option<BTreeMap<String, String>>,
    pub user: String,
    pub working_dir: String,
    pub healthcheck: Option<Healthcheck>,
}

/// `Config.Healthcheck`. 시간은 나노초(정하지 않았으면 `null`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Healthcheck {
    /// `["CMD-SHELL", "명령"]`, `["CMD", 인자…]`, `["NONE"]`.
    pub test: Option<Vec<String>>,
    pub interval: Option<i64>,
    pub timeout: Option<i64>,
    pub start_period: Option<i64>,
    pub retries: Option<i64>,
}

impl Healthcheck {
    /// 사람이 읽는 검사 명령. 검사를 끈 경우(`NONE`)나 없으면 `None`.
    pub fn command(&self) -> Option<String> {
        let test = self.test.as_ref()?;
        match test.split_first()? {
            (kind, rest) if kind == "CMD-SHELL" => Some(rest.join(" ")),
            (kind, rest) if kind == "CMD" => Some(rest.join(" ")),
            (kind, _) if kind == "NONE" => None,
            // 종류 표시 없이 온 경우.
            _ => Some(test.join(" ")),
        }
        .filter(|c| !c.trim().is_empty())
    }
}

/// 나노초를 `30s`, `1m30s`처럼 읽기 쉽게. 0이나 음수는 `None`.
pub fn format_nanos(nanos: i64) -> Option<String> {
    if nanos <= 0 {
        return None;
    }
    let ms = nanos / 1_000_000;
    if ms < 1000 {
        return Some(format!("{ms}ms"));
    }
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let mut out = String::new();
    if h > 0 {
        out.push_str(&format!("{h}h"));
    }
    if m > 0 {
        out.push_str(&format!("{m}m"));
    }
    if s > 0 || out.is_empty() {
        out.push_str(&format!("{s}s"));
    }
    Some(out)
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct HostConfig {
    pub restart_policy: Option<serde_json::Value>,
    pub memory: i64,
    pub nano_cpus: i64,
    pub network_mode: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Mount {
    /// `bind`, `volume`, `tmpfs` 등.
    #[serde(rename = "Type")]
    pub kind: String,
    pub name: String,
    pub source: String,
    pub destination: String,
    /// wslc는 `ReadWrite`, Docker는 `RW`로 준다.
    #[serde(alias = "RW")]
    pub read_write: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct PortBinding {
    pub host_ip: String,
    pub host_port: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct NetworkSettings {
    pub networks: BTreeMap<String, NetworkEndpoint>,
    /// Docker는 게시한 포트를 여기(`NetworkSettings.Ports`)에 준다. wslc는 맨 위 `Ports`.
    pub ports: BTreeMap<String, Option<Vec<PortBinding>>>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct NetworkEndpoint {
    #[serde(rename = "IPAddress")]
    pub ip_address: String,
    #[serde(rename = "Gateway")]
    pub gateway: String,
    #[serde(rename = "MacAddress")]
    pub mac_address: String,
    #[serde(rename = "Aliases")]
    pub aliases: Option<Vec<String>>,
}

impl ContainerDetail {
    /// `inspect` 원본 JSON 값 하나에서 만든다.
    pub fn from_value(value: serde_json::Value) -> serde_json::Result<Self> {
        let mut detail: Self = serde_json::from_value(value.clone())?;
        if detail.ports.is_empty() {
            detail.ports = std::mem::take(&mut detail.network_settings.ports);
        }
        detail.raw = value;
        Ok(detail)
    }

    /// 환경 변수를 `(키, 값)`으로 나눈다.
    pub fn env_pairs(&self) -> Vec<(String, String)> {
        self.config
            .env
            .iter()
            .flatten()
            .map(|entry| match entry.split_once('=') {
                Some((key, value)) => (key.to_string(), value.to_string()),
                None => (entry.clone(), String::new()),
            })
            .collect()
    }

    /// 게시된 포트를 `127.0.0.1:18080 → 80/tcp` 형태로.
    pub fn published_ports(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (container_port, bindings) in &self.ports {
            for binding in bindings.iter().flatten() {
                let host = if binding.host_ip.is_empty() {
                    binding.host_port.clone()
                } else if binding.host_ip.contains(':') {
                    format!("[{}]:{}", binding.host_ip, binding.host_port)
                } else {
                    format!("{}:{}", binding.host_ip, binding.host_port)
                };
                out.push(format!("{host} → {container_port}"));
            }
        }
        out
    }

    /// 게시한 포트를 엔드포인트로(`inspect`의 `Ports`에서). 포트 순.
    pub fn endpoints(&self) -> Vec<crate::endpoints::Endpoint> {
        // 목록의 `Ports`와 같은 글로 만들어 같은 규칙(합치기·범위)으로 읽는다.
        let mut parts = Vec::new();
        for (target, bindings) in &self.ports {
            for b in bindings.iter().flatten() {
                parts.push(format!("{}:{}->{target}", b.host_ip, b.host_port));
            }
        }
        crate::endpoints::parse_ports(&parts.join(", "))
    }

    /// 원본 JSON을 보기 좋게. `reveal_env`가 거짓이면 환경 변수 값을 `***`로 가린다.
    pub fn raw_json(&self, reveal_env: bool) -> String {
        let mut value = self.raw.clone();
        if !reveal_env {
            if let Some(env) = value
                .get_mut("Config")
                .and_then(|config| config.get_mut("Env"))
                .and_then(|env| env.as_array_mut())
            {
                for item in env.iter_mut() {
                    if let Some(text) = item.as_str() {
                        *item = serde_json::Value::String(mask_env(text));
                    }
                }
            }
        }
        serde_json::to_string_pretty(&value).unwrap_or_default()
    }
}

/// `wslc logs -t`의 한 줄.
#[derive(Debug, Clone, PartialEq)]
pub struct LogLine {
    /// 컨테이너의 표준 오류에서 왔는지.
    pub stderr: bool,
    /// `2026-11-16T07:16:03.694791000Z` 같은 RFC 3339 시각. `-t` 없이 받았으면 `None`.
    pub timestamp: Option<String>,
    pub text: String,
}

/// 터미널 제어 문자(색 등 ANSI CSI·OSC 시퀀스)를 지운다. 로그를 글자 그대로 보여 주고
/// 검색하기 위해서다. 탭은 남기고 나머지 제어 문자는 지운다.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => match chars.peek() {
                // CSI: ESC [ … 종결 문자(@~ 사이)
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC: ESC ] … BEL 또는 ESC \
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                // 그 밖의 두 글자 시퀀스
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

impl LogLine {
    /// 줄 앞의 시각을 떼어 낸다. 시각처럼 생기지 않았으면 줄 전체를 본문으로 둔다.
    pub fn parse(stderr: bool, line: &str) -> Self {
        if let Some((head, rest)) = line.split_once(' ') {
            let looks_like_time = head.len() >= 20
                && head.as_bytes()[0].is_ascii_digit()
                && head.as_bytes().get(10) == Some(&b'T')
                && head.ends_with('Z');
            if looks_like_time {
                return Self {
                    stderr,
                    timestamp: Some(head.to_string()),
                    text: strip_ansi(rest),
                };
            }
        }
        Self {
            stderr,
            timestamp: None,
            text: strip_ansi(line),
        }
    }
}

/// `wslc stats --format json`의 한 줄(실행 중인 컨테이너 하나의 스냅숏).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ContainerStats {
    #[serde(rename = "ID")]
    pub id: String,
    pub name: String,
    /// 예: `0.03%`
    #[serde(rename = "CPUPerc")]
    pub cpu_perc: String,
    /// 예: `120.9MiB / 15.59GiB`
    pub mem_usage: String,
    pub mem_perc: String,
    #[serde(rename = "NetIO")]
    pub net_io: String,
    #[serde(rename = "BlockIO")]
    pub block_io: String,
    /// 숫자로 오지만(다른 필드는 문자열) 형식이 바뀌어도 읽을 수 있게 값으로 받는다.
    #[serde(rename = "PIDs")]
    pub pids: serde_json::Value,
}

impl ContainerStats {
    pub fn cpu_percent(&self) -> Option<f32> {
        parse_percent(&self.cpu_perc)
    }

    pub fn mem_percent(&self) -> Option<f32> {
        parse_percent(&self.mem_perc)
    }

    /// 사용 중인 메모리(바이트). `120.9MiB / 15.59GiB`의 앞부분.
    pub fn mem_used_bytes(&self) -> Option<u64> {
        parse_size(self.mem_usage.split('/').next()?.trim())
    }
}

/// `12.5%` → 12.5
pub fn parse_percent(text: &str) -> Option<f32> {
    text.trim().trim_end_matches('%').trim().parse().ok()
}

/// `120.9MiB`, `1.11kB`, `0B` 같은 크기를 바이트로. 이진(KiB)과 십진(kB) 단위를 모두 읽는다.
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: f64 = number.parse().ok()?;
    let factor: f64 = match unit.trim() {
        "" | "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((number * factor).round() as u64)
}

/// wslc가 준 크기 글자(`10MB`, `12.3kB`)를 앱의 다른 곳과 같은 꼴(`9.5 MiB`)로. 읽지 못하면 그대로.
pub fn display_size(text: &str) -> String {
    parse_size(text).map_or_else(|| text.to_string(), format_bytes)
}

/// 바이트를 사람이 읽는 크기로. 예: 126812160 → `120.9 MiB`.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    // 1000 이상이면 다음 단위로 넘긴다("1002.0 MiB" 대신 "1.0 GiB").
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        // "750.0 MiB"의 ".0"은 빼서 "1 TiB(기본값)" 같은 표기와 맞춘다.
        let text = format!("{value:.1}");
        let text = text.strip_suffix(".0").unwrap_or(&text);
        format!("{text} {}", UNITS[unit])
    }
}

/// `KEY=VALUE`를 `KEY=***`로 가린다.
pub fn mask_env(entry: &str) -> String {
    match entry.split_once('=') {
        Some((key, _)) => format!("{key}=***"),
        None => entry.to_string(),
    }
}

/// `["java", "-jar", "app.jar"]` 같은 명령 값을 한 줄로. 공백·따옴표 같은 글자가 든 인자는
/// 작은따옴표로 감싸 `sh -c 'echo a; sleep 5'`처럼 인자 경계가 보이게 한다.
pub fn command_line(value: &Option<serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(shell_quote)
                    .unwrap_or_else(|| item.to_string())
            })
            .collect::<Vec<_>>()
            .join(" "),
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// 셸에 그대로 붙여 넣어도 한 인자가 되게 감싼다. 안전한 글자만 있으면 그대로.
fn shell_quote(arg: &str) -> String {
    let safe = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c));
    if safe {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}

/// `wslc images --format json`의 한 줄.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Image {
    /// 12자로 줄인 ID. `rmi`·`tag`에 그대로 쓸 수 있다.
    #[serde(rename = "ID")]
    pub id: String,
    /// 태그가 없으면 `<none>`.
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created_at: String,
    pub created_since: String,
    /// 이 이미지를 쓰는 컨테이너 수(문자열로 온다).
    pub containers: String,
}

impl Image {
    /// `저장소:태그`. 태그가 없으면 ID.
    pub fn reference(&self) -> String {
        if self.repository.is_empty() || self.repository == "<none>" {
            self.id.clone()
        } else if self.tag.is_empty() || self.tag == "<none>" {
            self.repository.clone()
        } else {
            format!("{}:{}", self.repository, self.tag)
        }
    }

    /// 이 이미지를 쓰는 컨테이너 수. 읽을 수 없으면 0.
    pub fn container_count(&self) -> usize {
        self.containers.trim().parse().unwrap_or(0)
    }

    /// 태그가 없는(매달린) 이미지인가.
    pub fn dangling(&self) -> bool {
        self.repository == "<none>" || self.tag == "<none>"
    }
}

/// `wslc events --format json`의 한 줄. Docker 이벤트와 같은 형태다.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Event {
    /// `container`, `image`, `volume`, `network` 등.
    #[serde(rename = "Type")]
    pub kind: String,
    /// `create`, `start`, `die`, `destroy` 등.
    #[serde(rename = "Action")]
    pub action: String,
    #[serde(rename = "Actor")]
    pub actor: Actor,
    /// Unix 시각(초).
    pub time: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Actor {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "Attributes")]
    pub attributes: BTreeMap<String, String>,
}

impl Event {
    pub fn affects_volumes(&self) -> bool {
        self.kind == "volume"
    }

    pub fn affects_networks(&self) -> bool {
        self.kind == "network"
    }

    /// 이미지 목록(이미지 자체나 쓰는 컨테이너 수)이 바뀌었을 수 있는 이벤트인가.
    pub fn affects_images(&self) -> bool {
        match self.kind.as_str() {
            "image" => true,
            "container" => matches!(self.action.as_str(), "create" | "destroy"),
            _ => false,
        }
    }

    /// 컨테이너 목록(상태, 이름 등)이 바뀌었을 수 있는 이벤트인가.
    ///
    /// `exec_*`, `attach`, `resize`, `top`처럼 목록에 드러나지 않는 동작은 제외한다.
    /// 네트워크 연결·끊기는 컨테이너의 `Networks` 칸을 바꾸므로 넣는다.
    pub fn affects_container_list(&self) -> bool {
        if self.kind == "network" {
            return matches!(self.action.as_str(), "connect" | "disconnect");
        }
        if self.kind != "container" {
            return false;
        }
        let action = self.action.split(':').next().unwrap_or_default().trim();
        !(action.starts_with("exec_")
            || matches!(
                action,
                "attach"
                    | "detach"
                    | "resize"
                    | "top"
                    | "archive-path"
                    | "extract-to-dir"
                    | "export"
            ))
    }
}

/// `wslc info --format json`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Info {
    pub client: ClientInfo,
    pub server: ServerInfo,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ClientInfo {
    /// WSL 버전. 예: `3.0.5.0`.
    pub version: String,
    pub kernel_version: String,
    pub windows_version: String,
    /// wslc 사용자 설정 파일 경로.
    pub settings_file: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ServerInfo {
    pub session_manager_version: String,
    pub sessions: Vec<SessionInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SessionInfo {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "CreatorPid")]
    pub creator_pid: i64,
    #[serde(rename = "Name")]
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_json_lines;

    // 실제 `wslc list --all --format json` 출력에서 가져온 형태(값은 축약).
    const CONTAINERS: &str = r#"
{"Command":"\"docker-entrypoint.s…\"","CreatedAt":"2026-10-30 01:45:17 +0900 GMT+9","HealthStatus":"","ID":"b2c3d4e5f6a7","Image":"postgres:16-alpine","Labels":"a=b,meta={\"V1\":{\"Flags\":32}}","LocalVolumes":"1","Mounts":"/mnt/x","Names":"shop-db","Networks":"shop-net","Platform":{"architecture":"amd64","os":"linux"},"Ports":"","RunningFor":"2 weeks ago","Size":"0B","State":"exited","Status":"Exited (255) Less than a second ago"}

{"ID":"a1b2c3d4e5f6","Names":"app","Image":"sha256:1111","State":"running","Status":"Up 3 minutes"}
"#;

    // 실제 `wslc events --format json` 출력(wslc 3.0.5). 검사용 컨테이너를 만들고 지우며 받았다.
    const EVENTS: &str = r#"
{"Action":"create","Actor":{"Attributes":{"driver":"local"},"ID":"999999999999"},"Type":"volume","scope":"local","time":1794809507,"timeNano":1794809507158706400}
{"Action":"create","Actor":{"Attributes":{"image":"postgres:16-alpine","name":"wslc-desktop-probe","wslc-desktop.probe":"1"},"ID":"444444444444"},"Type":"container","from":"postgres:16-alpine","id":"444444444444","scope":"local","status":"create","time":1794809507,"timeNano":1794809507170798200}
{"Action":"connect","Actor":{"Attributes":{"container":"444444444444","name":"bridge","type":"bridge"},"ID":"bbbbbbbbbbbb"},"Type":"network","scope":"local","time":1794809507,"timeNano":1794809507266105100}
{"Action":"die","Actor":{"Attributes":{"execDuration":"0","exitCode":"1","image":"postgres:16-alpine","name":"wslc-desktop-probe"},"ID":"444444444444"},"Type":"container","from":"postgres:16-alpine","id":"444444444444","scope":"local","status":"die","time":1794809507,"timeNano":1794809507675850400}
{"Action":"exec_create: sh -c ls","Actor":{"ID":"444444444444"},"Type":"container","time":1794809508}
"#;

    // 실제 `wslc info --format json` 출력(경로와 이름은 바꿈).
    const INFO: &str = r#"{"Client":{"Direct3DVersion":"1.611.1-81528511","DxCoreVersion":"10.0.26100.1-240331-1435.ge-release","KernelVersion":"6.18.58.1-1","SettingsFile":"C:\\Users\\user\\AppData\\Local\\wslc\\settings.yaml","Version":"3.0.5.0","WindowsVersion":"10.0.19045.7846"},"Server":{"SessionManagerVersion":"3.0.5","Sessions":[{"CreatorPid":42348,"ID":1,"Name":"wslc-cli-user"}]}}"#;

    #[test]
    fn parses_container_lines() {
        let list: Vec<Container> = parse_json_lines(CONTAINERS).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "b2c3d4e5f6a7");
        assert_eq!(list[0].names, "shop-db");
        assert_eq!(list[0].image, "postgres:16-alpine");
        assert_eq!(list[0].created_at, "2026-10-30 01:45:17 +0900 GMT+9");
        assert!(!list[0].is_running());
        assert!(list[1].is_running());
        // 빠진 필드는 빈 문자열.
        assert_eq!(list[1].ports, "");
        // 상태 검사가 없으면 빈 값.
        assert_eq!(list[0].health(), None);
    }

    // 실제 출력(wslc 3.0.5): `--health-cmd "test -f /tmp/ok" --health-interval 2s
    // --health-retries 1`로 띄우고 검사가 실패하게 만든 시험용 컨테이너.
    const HEALTH_LIST: &str = r#"{"HealthStatus":"unhealthy","ID":"333333333333","Names":"wslc-desktop-probe","State":"running","Status":"Up 23 seconds (unhealthy)"}"#;
    const HEALTH_INSPECT: &str = r#"{"Config":{"Healthcheck":{"Interval":2000000000,"Retries":1,"StartPeriod":1000000000,"Test":["CMD-SHELL","test -f /tmp/ok"],"Timeout":null}},
        "State":{"ExitCode":0,"Health":{"FailingStreak":4,"Log":[
          {"End":"2026-11-17T00:30:22.9820739Z","ExitCode":0,"Output":"","Start":"2026-11-17T00:30:22.9411215Z"},
          {"End":"2026-11-17T00:30:25.0352388Z","ExitCode":1,"Output":"","Start":"2026-11-17T00:30:24.9828757Z"}],
          "Status":"unhealthy"},"Running":true,"Status":"running"}}"#;

    #[test]
    fn parses_health_from_list_and_inspect() {
        let list: Vec<Container> = parse_json_lines(HEALTH_LIST).unwrap();
        assert_eq!(list[0].health(), Some(ContainerHealth::Unhealthy));
        // 멈춘 컨테이너는 지난 결과가 남아 있어도 검사 중이 아니다.
        let mut stopped = list[0].clone();
        stopped.state = "exited".into();
        assert_eq!(stopped.health(), None);

        let value: serde_json::Value = serde_json::from_str(HEALTH_INSPECT).unwrap();
        let detail = ContainerDetail::from_value(value).unwrap();
        let health = detail.state.health.unwrap();
        assert_eq!(health.health(), Some(ContainerHealth::Unhealthy));
        assert_eq!(health.failing_streak, 4);
        assert_eq!(health.log.len(), 2);
        assert_eq!(health.log[1].exit_code, 1);
        let check = detail.config.healthcheck.unwrap();
        assert_eq!(check.command().as_deref(), Some("test -f /tmp/ok"));
        assert_eq!(check.interval.and_then(format_nanos).as_deref(), Some("2s"));
        assert_eq!(check.timeout, None);
        assert_eq!(check.retries, Some(1));
    }

    #[test]
    fn health_parsing_and_durations() {
        assert_eq!(
            ContainerHealth::parse("Healthy"),
            Some(ContainerHealth::Healthy)
        );
        assert_eq!(
            ContainerHealth::parse("starting"),
            Some(ContainerHealth::Starting)
        );
        assert_eq!(ContainerHealth::parse(""), None);
        assert_eq!(ContainerHealth::parse("none"), None);
        assert_eq!(format_nanos(90_000_000_000).as_deref(), Some("1m30s"));
        assert_eq!(format_nanos(3_600_000_000_000).as_deref(), Some("1h"));
        assert_eq!(format_nanos(500_000_000).as_deref(), Some("500ms"));
        assert_eq!(format_nanos(0), None);
        let none = Healthcheck {
            test: Some(vec!["NONE".into()]),
            ..Default::default()
        };
        assert_eq!(none.command(), None);
        let cmd = Healthcheck {
            test: Some(vec!["CMD".into(), "curl".into(), "-f".into(), "x".into()]),
            ..Default::default()
        };
        assert_eq!(cmd.command().as_deref(), Some("curl -f x"));
    }

    #[test]
    fn parses_image_lines() {
        let out = r#"{"Containers":"1","CreatedSince":"3 weeks ago","ID":"c3d4e5f6a7b8","Repository":"postgres","Size":"294MB","Tag":"16-alpine"}
{"Containers":"0","ID":"d4e5f6a7b8c9","Repository":"<none>","Size":"10MB","Tag":"<none>"}"#;
        let list: Vec<Image> = parse_json_lines(out).unwrap();
        assert_eq!(list[0].repository, "postgres");
        assert_eq!(list[0].size, "294MB");
        assert_eq!(list[0].reference(), "postgres:16-alpine");
        assert_eq!(list[0].container_count(), 1);
        assert!(!list[0].dangling());
        assert_eq!(list[1].reference(), "d4e5f6a7b8c9");
        assert!(list[1].dangling());
    }

    #[test]
    fn parses_events_and_classifies_them() {
        let events: Vec<Event> = parse_json_lines(EVENTS).unwrap();
        assert_eq!(events.len(), 5);
        assert_eq!(events[1].kind, "container");
        assert_eq!(events[1].action, "create");
        assert_eq!(events[1].actor.id, "444444444444");
        assert_eq!(events[1].actor.attributes["name"], "wslc-desktop-probe");
        assert_eq!(events[1].time, 1_794_809_507);

        let affects: Vec<bool> = events.iter().map(Event::affects_container_list).collect();
        // volume, container create, network connect(Networks 칸이 바뀜), container die, exec_create
        assert_eq!(affects, [false, true, true, true, false]);
    }

    #[test]
    fn parses_labels_with_embedded_json() {
        // 실제 list 출력의 Labels 형태(값은 바꿈).
        let text = r#"com.example.kind=container,com.example.project=shop,com.microsoft.wsl.container.metadata={"V1":{"Flags":0,"Ports":[{"BindingAddress":"127.0.0.1","ContainerPort":80}],"Volumes":[{"HostPath":"C:\\a,b","ReadOnly":true}]}},org.opencontainers.image.version=22.04"#;
        let labels = parse_labels(text);
        assert_eq!(labels.len(), 4, "{labels:?}");
        assert_eq!(labels["com.example.project"], "shop");
        assert_eq!(labels["org.opencontainers.image.version"], "22.04");
        assert!(labels["com.microsoft.wsl.container.metadata"].starts_with(r#"{"V1""#));
        assert!(labels["com.microsoft.wsl.container.metadata"].ends_with("}}"));
    }

    #[test]
    fn parses_empty_and_valueless_labels() {
        assert!(parse_labels("").is_empty());
        let labels = parse_labels("a=,b,c=1");
        assert_eq!(labels["a"], "");
        assert_eq!(labels["b"], "");
        assert_eq!(labels["c"], "1");
    }

    #[test]
    fn group_uses_first_matching_key() {
        let container = Container {
            labels: "com.example.project=batch,com.docker.compose.project=web".into(),
            ..Default::default()
        };
        let keys = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            container.group(&keys(&[
                "com.docker.compose.project",
                "com.example.project"
            ])),
            Some("web".into())
        );
        assert_eq!(
            container.group(&keys(&["missing", "com.example.project"])),
            Some("batch".into())
        );
        assert_eq!(container.group(&keys(&["missing"])), None);
    }

    // 실제 `wslc inspect --type container` 출력의 형태(값은 바꾸고 줄임).
    const INSPECT: &str = r#"[{"Config":{"Cmd":["java","-jar","/app/app.jar"],"Entrypoint":null,"Env":["PATH=/usr/bin","JWT_SECRET=s3cret","EMPTY"],"Healthcheck":null,"Image":"sha256:1111","Labels":{"com.example.project":"web"},"StopTimeout":null,"User":"","WorkingDir":"/app"},"Created":"2026-10-29T17:15:05Z","HostConfig":{"CapAdd":null,"Memory":0,"NanoCpus":0,"NetworkMode":"web-net","RestartPolicy":{"Name":"no"}},"Id":"a1b2c3d4e5f6","Image":"sha256:1111","Labels":{"com.example.project":"web"},"Mounts":[{"Destination":"/data","Name":"","ReadWrite":false,"Source":"C:\\data","Type":"bind"}],"Name":"/shop-api","NetworkSettings":{"Networks":{"web-net":{"Aliases":["app"],"Gateway":"172.18.0.1","IPAddress":"172.18.0.2","MacAddress":"aa:bb"}}},"Ports":{"80/tcp":[{"HostIp":"127.0.0.1","HostPort":"18080"}],"9000/tcp":null},"State":{"ExitCode":255,"FinishedAt":"2026-11-16T04:47:40Z","Health":null,"Running":false,"StartedAt":"2026-10-29T17:15:06Z","Status":"exited"}}]"#;

    #[test]
    fn parses_container_detail() {
        let values: Vec<serde_json::Value> = serde_json::from_str(INSPECT).unwrap();
        let detail = ContainerDetail::from_value(values[0].clone()).unwrap();
        assert_eq!(detail.id, "a1b2c3d4e5f6");
        assert_eq!(detail.name, "/shop-api");
        assert_eq!(detail.state.status, "exited");
        assert_eq!(detail.state.exit_code, 255);
        assert_eq!(command_line(&detail.config.cmd), "java -jar /app/app.jar");
        let quoted = Some(serde_json::json!(["sh", "-c", "echo a; it's", ""]));
        assert_eq!(command_line(&quoted), r"sh -c 'echo a; it'\''s' ''");
        assert_eq!(command_line(&detail.config.entrypoint), "");
        assert_eq!(detail.mounts[0].kind, "bind");
        assert_eq!(detail.published_ports(), ["127.0.0.1:18080 → 80/tcp"]);
        let endpoints = detail.endpoints();
        assert_eq!(endpoints.len(), 1);
        assert_eq!(endpoints[0].address(), "127.0.0.1:18080");
        assert_eq!(endpoints[0].target(), "80/tcp");
        assert_eq!(
            detail.network_settings.networks["web-net"].ip_address,
            "172.18.0.2"
        );
        assert_eq!(
            detail.env_pairs(),
            [
                ("PATH".to_string(), "/usr/bin".to_string()),
                ("JWT_SECRET".to_string(), "s3cret".to_string()),
                ("EMPTY".to_string(), String::new()),
            ]
        );
    }

    // `docker container inspect`의 형태(줄임): 포트는 `NetworkSettings.Ports`, 마운트 모드는 `RW`.
    const DOCKER_INSPECT: &str = r#"[{"Id":"8f1e2d3c4b5a69788796a5b4c3d2e1f0","Name":"/haven-uitest-web","Image":"sha256:aaaaaaaaaa","Config":{"Image":"nginx:1.27-alpine"},"Mounts":[{"Type":"volume","Name":"haven-uitest-vol","Source":"/var/lib/docker/volumes/haven-uitest-vol/_data","Destination":"/usr/share/nginx/html","Mode":"z","RW":true},{"Type":"volume","Name":"ro-vol","Source":"/x","Destination":"/ro","Mode":"ro","RW":false}],"NetworkSettings":{"Networks":{"bridge":{"IPAddress":"172.17.0.2","Gateway":"172.17.0.1","MacAddress":"aa"}},"Ports":{"80/tcp":[{"HostIp":"0.0.0.0","HostPort":"18081"},{"HostIp":"::","HostPort":"18081"}],"443/tcp":null}},"State":{"Status":"running","Running":true}}]"#;

    #[test]
    fn paused_counts_as_running_on_both_engines() {
        let wslc = Container {
            state: "running".into(),
            status: "Up 2 minutes (Paused)".into(),
            ..Default::default()
        };
        let docker = Container {
            state: "paused".into(),
            status: "Up 2 minutes (Paused)".into(),
            ..Default::default()
        };
        for c in [&wslc, &docker] {
            assert!(c.is_running() && c.is_paused() && !c.can_exec(), "{c:?}");
        }
        let exited = Container {
            state: "exited".into(),
            ..Default::default()
        };
        assert!(!exited.is_running() && !exited.is_paused());
    }

    #[test]
    fn parses_docker_ports_and_mount_modes() {
        let values: Vec<serde_json::Value> = serde_json::from_str(DOCKER_INSPECT).unwrap();
        let detail = ContainerDetail::from_value(values[0].clone()).unwrap();
        assert_eq!(
            detail.published_ports(),
            ["0.0.0.0:18081 → 80/tcp", "[::]:18081 → 80/tcp"]
        );
        let endpoints = detail.endpoints();
        assert_eq!(endpoints.len(), 1, "IPv4·IPv6 같은 포트는 하나로 합친다");
        assert_eq!(endpoints[0].host_port, 18081);
        assert_eq!(endpoints[0].target(), "80/tcp");
        assert!(detail.mounts[0].read_write);
        assert!(!detail.mounts[1].read_write);
    }

    #[test]
    fn unpublished_ports_stay_empty() {
        let text = DOCKER_INSPECT.replace(
            r#"[{"HostIp":"0.0.0.0","HostPort":"18081"},{"HostIp":"::","HostPort":"18081"}]"#,
            "null",
        );
        let values: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
        let detail = ContainerDetail::from_value(values[0].clone()).unwrap();
        assert!(detail.published_ports().is_empty());
        assert!(detail.endpoints().is_empty());
    }

    #[test]
    fn raw_json_masks_env_values_unless_revealed() {
        let values: Vec<serde_json::Value> = serde_json::from_str(INSPECT).unwrap();
        let detail = ContainerDetail::from_value(values[0].clone()).unwrap();
        let masked = detail.raw_json(false);
        assert!(!masked.contains("s3cret"));
        assert!(masked.contains("JWT_SECRET=***"));
        assert!(masked.contains("\"EMPTY\""));
        assert!(detail.raw_json(true).contains("JWT_SECRET=s3cret"));
    }

    #[test]
    fn parses_log_lines_with_and_without_timestamps() {
        // 실제 `wslc logs -t` 출력.
        let line = LogLine::parse(
            true,
            "2026-11-16T07:16:03.694791000Z 2026-11-16 07:16:03.694 UTC [1] LOG:  listening",
        );
        assert!(line.stderr);
        assert_eq!(
            line.timestamp.as_deref(),
            Some("2026-11-16T07:16:03.694791000Z")
        );
        assert_eq!(line.text, "2026-11-16 07:16:03.694 UTC [1] LOG:  listening");

        let plain = LogLine::parse(false, "The files belonging to this database");
        assert_eq!(plain.timestamp, None);
        assert_eq!(plain.text, "The files belonging to this database");

        let indented = LogLine::parse(false, "    at com.example.Main(Main.java:10)");
        assert_eq!(indented.text, "    at com.example.Main(Main.java:10)");
    }

    #[test]
    fn strips_terminal_colors_from_log_text() {
        let line = LogLine::parse(
            false,
            "2026-11-16T00:00:00Z \u{1b}[32mINFO\u{1b}[0m started \u{1b}]0;title\u{7}ok\r",
        );
        assert_eq!(line.text, "INFO started ok");
        assert_eq!(strip_ansi("a\tb\u{1b}[1;31mc"), "a\tbc");
        assert_eq!(strip_ansi("끝\u{1b}"), "끝");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn parses_stats() {
        // 실제 `wslc stats --format json` 출력(ID는 줄임).
        let line = r#"{"BlockIO":"62.2MB / 40.3MB","CPUPerc":"0.03%","ID":"555555555555","MemPerc":"0.76%","MemUsage":"120.9MiB / 15.59GiB","Name":"probe","NetIO":"1.11kB / 0B","PIDs":6}"#;
        let stats: Vec<ContainerStats> = parse_json_lines(line).unwrap();
        let s = &stats[0];
        assert_eq!(s.id, "555555555555");
        assert_eq!(s.cpu_percent(), Some(0.03));
        assert_eq!(s.mem_percent(), Some(0.76));
        assert_eq!(s.mem_used_bytes(), Some(126_772_838));
        assert_eq!(s.pids, serde_json::json!(6));
    }

    #[test]
    fn parses_and_formats_sizes() {
        assert_eq!(parse_size("0B"), Some(0));
        assert_eq!(parse_size("1.11kB"), Some(1110));
        assert_eq!(parse_size("2GiB"), Some(2 * 1024 * 1024 * 1024));
        assert_eq!(parse_size("12 MB"), Some(12_000_000));
        assert_eq!(parse_size("??"), None);
        assert_eq!(parse_percent(" 12.5 % "), Some(12.5));
        assert_eq!(parse_percent("--"), None);
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(126_772_838), "120.9 MiB");
        assert_eq!(format_bytes(750 * 1024 * 1024), "750 MiB");
        assert_eq!(format_bytes(1 << 40), "1 TiB");
    }

    #[test]
    fn parses_info() {
        let info: Info = serde_json::from_str(INFO).unwrap();
        assert_eq!(info.client.version, "3.0.5.0");
        assert_eq!(info.server.session_manager_version, "3.0.5");
        assert_eq!(info.server.sessions.len(), 1);
        assert_eq!(info.server.sessions[0].id, 1);
        assert_eq!(info.server.sessions[0].name, "wslc-cli-user");
    }
}
