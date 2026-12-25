//! Compose 파일(docker-compose.yml)을 읽어 wslc 명령 계획으로 바꾼다.
//!
//! wslc에는 Compose가 없으므로 앱이 파일을 해석해 `network create`, `volume create`, `run`으로
//! 푼다. 컨테이너에는 Docker Compose와 같은 라벨(`com.docker.compose.project` 등)을 붙여, 목록에서
//! 프로젝트별로 묶이고 나중에 프로젝트 단위로 내릴 수 있게 한다.
//!
//! 확인한 wslc 동작(3.0.5): `--network-alias`로 같은 네트워크 안에서 서비스 이름으로 찾을 수 있고,
//! `--env-file`과 Windows 경로 바인드(`-v F:\dir:/data`)를 받는다. `build`가 있는 서비스는 `wslc build`로
//! 이미지를 먼저 만든다.
//!
//! 지원하지 않는 키는 적용하지 않고 경고로 알린다(무엇이 빠졌는지 사용자가 알도록). 배포판의
//! `docker compose`로 올릴 때는 이 계획 대신 파일이 그대로 쓰여 그런 키도 적용된다. 그때 보일 알림은
//! [`DockerNotices`]에 따로 모은다.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde_yaml_ng::{Mapping, Value};

use crate::i18n::tr;
use crate::run_spec::RestartPolicy;

/// Docker Compose와 같은 라벨 이름.
pub const LABEL_PROJECT: &str = "com.docker.compose.project";
pub const LABEL_SERVICE: &str = "com.docker.compose.service";
pub const LABEL_WORKING_DIR: &str = "com.docker.compose.project.working_dir";
pub const LABEL_CONFIG_FILES: &str = "com.docker.compose.project.config_files";
pub const LABEL_NETWORK: &str = "com.docker.compose.network";
pub const LABEL_VOLUME: &str = "com.docker.compose.volume";
/// 이 서비스가 기대는 서비스들(쉼표로 이음). 내릴 때 기대는 쪽을 먼저 멈추는 데 쓴다.
pub const LABEL_DEPENDS_ON: &str = "com.docker.compose.depends_on";

/// 읽은 Compose 프로젝트와 실행 계획.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposePlan {
    pub project: String,
    /// Compose 파일 경로(절대).
    pub file: PathBuf,
    pub networks: Vec<NetworkPlan>,
    pub volumes: Vec<VolumePlan>,
    /// 시작 순서(`depends_on`을 따른 것).
    pub services: Vec<ServicePlan>,
    /// 지원하지 않아 빼거나 바꾼 것들.
    pub warnings: Vec<String>,
    /// 배포판의 `docker compose`로 올릴 때 `warnings` 대신 보일 것.
    pub docker: DockerNotices,
    /// 파일에 있는 프로필 → 그 프로필의 서비스들. 켜지 않은 프로필의 서비스는 `services`에 없다.
    pub profiles: BTreeMap<String, Vec<String>>,
    /// 이번에 켠 프로필.
    pub active_profiles: Vec<String>,
}

/// 배포판의 `docker compose`로 올릴 때 알릴 것. `docker compose`가 파일을 직접 읽으므로 앱이 모르는
/// 키도 적용된다. 분류는 Haven for VS Code의 `src/extension/compose.ts`와 맞춘다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DockerNotices {
    pub warnings: Vec<String>,
    /// 컨테이너의 권한이나 접근 범위를 넓히는 설정(`서비스 web: privileged: true`).
    pub widening: Vec<String>,
}

/// 다른 서비스를 기다리는 조건(`depends_on`의 `condition`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// `service_healthy`: 상태 검사가 healthy가 될 때까지.
    Healthy,
    /// `service_completed_successfully`: 끝나고(exited) 종료 코드가 0일 때까지.
    Completed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkPlan {
    /// 실제 네트워크 이름.
    pub name: String,
    /// 이미 있어야 하는 외부 네트워크(만들지 않는다).
    pub external: bool,
    /// `network create` 인자(외부면 비어 있음).
    pub create_args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VolumePlan {
    pub name: String,
    pub external: bool,
    pub create_args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServicePlan {
    pub service: String,
    pub container: String,
    pub image: String,
    /// `run --detach …` 인자 전체.
    pub run_args: Vec<String>,
    /// 첫 네트워크 밖에 더 붙일 것: `network connect …` 인자.
    pub connect_args: Vec<Vec<String>>,
    pub depends_on: Vec<String>,
    /// 시작하기 전에 기다릴 서비스와 조건(`service_started`는 순서만 지키면 되므로 없다).
    pub waits: Vec<(String, Wait)>,
    /// 이 서비스가 상태 검사를 정의하는가(Compose 파일에서. 이미지의 HEALTHCHECK는 모른다).
    pub has_healthcheck: bool,
    /// 붙은 프로필(없으면 늘 켜짐).
    pub profiles: Vec<String>,
    /// 화면에 보일 포트(`8080:80`).
    pub ports: Vec<String>,
    /// 붙는 네트워크(실제 이름, 첫 것이 run의 --network).
    pub networks: Vec<String>,
    /// Windows 쪽 바인드 원본. 남이 준 파일이면 어떤 폴더가 열리는지 보여 준다.
    pub binds: Vec<String>,
    /// `docker compose`가 여는 바인드 원본. `/`나 `~`로 시작하면 배포판의 경로이므로 적힌 그대로 둔다.
    pub docker_binds: Vec<String>,
    /// 주의할 설정(호스트 네트워크, cap_add 등).
    pub notes: Vec<String>,
    /// `build:`가 있으면 이미지를 만드는 양식(태그는 `image`).
    pub build: Option<crate::BuildForm>,
    /// `pull_policy: build`: 올릴 때마다 빌드하고 컨테이너를 새로 만든다.
    pub always_build: bool,
}

/// 읽기 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeError(pub String);

impl std::fmt::Display for ComposeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn error(message: String) -> ComposeError {
    ComposeError(message)
}

/// 파일을 읽을 때 고르는 것.
#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    /// 켤 프로필(그 프로필이 붙은 서비스도 넣는다). `None`이면 `COMPOSE_PROFILES`를 따른다.
    pub profiles: Option<Vec<String>>,
    /// wslc가 재시작 정책 `on-failure`와 `unless-stopped`도 받는가
    /// ([`crate::Version::supports_full_restart`]). 아니면 바꾸거나 빼고 알린다.
    pub full_restart: bool,
}

/// Compose 파일을 읽는다. `env`는 변수 치환에 쓸 환경 변수(보통 프로세스 환경). 같은 폴더의
/// `.env`도 읽고, 둘 다 있으면 `env`가 앞선다(Docker Compose와 같다).
pub fn load(file: &Path, env: &HashMap<String, String>) -> Result<ComposePlan, ComposeError> {
    load_with(file, env, &LoadOptions::default())
}

/// [`load`]와 같고, 프로필과 wslc가 받는 재시작 정책을 정한다.
pub fn load_with(
    file: &Path,
    env: &HashMap<String, String>,
    options: &LoadOptions,
) -> Result<ComposePlan, ComposeError> {
    let text = std::fs::read_to_string(file).map_err(|e| {
        error(crate::tr!(
            "Compose 파일을 읽지 못했습니다: {e}",
            "Couldn't read the Compose file: {e}"
        ))
    })?;
    let dir = file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut vars = read_dotenv(&dir.join(".env"));
    let dotenv_profiles = vars
        .get("COMPOSE_PROFILES")
        .map(|p| p.trim().to_string())
        .unwrap_or_default();
    vars.extend(env.iter().map(|(k, v)| (k.clone(), v.clone())));
    let profiles: Vec<String> = match &options.profiles {
        Some(profiles) => profiles.clone(),
        // `COMPOSE_PROFILES`(환경 또는 .env)에 적힌 프로필은 처음부터 켠다.
        None => vars
            .get("COMPOSE_PROFILES")
            .map(|p| {
                p.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
    };
    let mut plan = parse_with(&text, file, &dir, &vars, &profiles, options.full_restart)?;
    // `docker compose`는 --profile이 하나도 없으면 .env의 COMPOSE_PROFILES를 켠다.
    if plan.active_profiles.is_empty() && !dotenv_profiles.is_empty() {
        plan.docker.widening.push(crate::tr!(
            ".env의 COMPOSE_PROFILES: {dotenv_profiles} (여기서 모두 꺼도 이 프로필의 서비스가 함께 올라갑니다)",
            "COMPOSE_PROFILES in .env: {dotenv_profiles} (services in these profiles are brought up even if you turn them all off here)"
        ));
    }
    Ok(plan)
}

/// `.env` 파일(`KEY=VALUE`, `#` 주석, 따옴표)을 읽는다. 없으면 빈 것.
pub fn read_dotenv(path: &Path) -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    parse_dotenv(&text)
}

pub fn parse_dotenv(text: &str) -> HashMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (k, v) = l.split_once('=')?;
            let v = v.trim();
            let v = if (v.starts_with('"') && v.ends_with('"') && v.len() >= 2)
                || (v.starts_with('\'') && v.ends_with('\'') && v.len() >= 2)
            {
                &v[1..v.len() - 1]
            } else {
                // 따옴표 없는 값의 줄 끝 주석.
                v.split(" #").next().unwrap_or(v).trim()
            };
            Some((k.trim().to_string(), v.to_string()))
        })
        .collect()
}

/// `${VAR}`, `${VAR:-기본}`, `${VAR-기본}`, `${VAR:?오류}`, `$VAR`, `$$`(문자 `$`)를 바꾼다.
/// 값이 없는 변수는 빈 글자로 두고 `missing`에 이름을 남긴다.
pub fn interpolate(
    text: &str,
    vars: &HashMap<String, String>,
    missing: &mut Vec<String>,
) -> Result<String, ComposeError> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('$') => {
                chars.next();
                out.push('$');
            }
            Some('{') => {
                chars.next();
                // 기본값 안의 변수(`${A:-${B}}`)도 있으므로 괄호 깊이를 센다.
                let mut inner = String::new();
                let mut closed = false;
                let mut depth = 0;
                for c in chars.by_ref() {
                    match c {
                        '{' => depth += 1,
                        '}' if depth == 0 => {
                            closed = true;
                            break;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                    inner.push(c);
                }
                if !closed {
                    return Err(error(crate::tr!(
                        "닫히지 않은 변수: ${{{inner}",
                        "Unclosed variable: ${{{inner}"
                    )));
                }
                out.push_str(&expand(&inner, vars, missing)?);
            }
            Some(c) if c.is_ascii_alphabetic() || *c == '_' => {
                let mut name = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        name.push(c);
                        chars.next();
                    } else {
                        break;
                    }
                }
                match vars.get(&name) {
                    Some(v) => out.push_str(v),
                    None => missing.push(name),
                }
            }
            _ => out.push('$'),
        }
    }
    Ok(out)
}

fn expand(
    inner: &str,
    vars: &HashMap<String, String>,
    missing: &mut Vec<String>,
) -> Result<String, ComposeError> {
    // 연산자: ":-", "-", ":?", "?", ":+", "+".
    let ops = [":-", ":?", ":+", "-", "?", "+"];
    let found = ops
        .iter()
        .filter_map(|op| inner.find(op).map(|ix| (ix, *op)))
        .min_by_key(|(ix, op)| (*ix, std::cmp::Reverse(op.len())));
    let (name, op, arg) = match found {
        Some((ix, op)) => (&inner[..ix], op, &inner[ix + op.len()..]),
        None => (inner, "", ""),
    };
    let value = vars.get(name);
    let empty = value.is_none_or(|v| v.is_empty());
    Ok(match op {
        ":-" if empty => interpolate(arg, vars, missing)?,
        "-" if value.is_none() => interpolate(arg, vars, missing)?,
        ":?" if empty => {
            return Err(error(crate::tr!(
                "필요한 변수 {name}이(가) 없습니다: {arg}",
                "Required variable {name} is missing: {arg}"
            )))
        }
        "?" if value.is_none() => {
            return Err(error(crate::tr!(
                "필요한 변수 {name}이(가) 없습니다: {arg}",
                "Required variable {name} is missing: {arg}"
            )))
        }
        ":+" => {
            if empty {
                String::new()
            } else {
                interpolate(arg, vars, missing)?
            }
        }
        "+" => {
            if value.is_none() {
                String::new()
            } else {
                interpolate(arg, vars, missing)?
            }
        }
        _ => match value {
            Some(v) => v.clone(),
            None => {
                missing.push(name.to_string());
                String::new()
            }
        },
    })
}

/// 트리 안의 모든 글자 값에 변수 치환을 한다(키는 그대로).
fn interpolate_tree(
    value: &mut Value,
    vars: &HashMap<String, String>,
    missing: &mut Vec<String>,
) -> Result<(), ComposeError> {
    match value {
        Value::String(s) => *s = interpolate(s, vars, missing)?,
        Value::Sequence(items) => {
            for item in items {
                interpolate_tree(item, vars, missing)?;
            }
        }
        Value::Mapping(map) => {
            for (_, v) in map.iter_mut() {
                interpolate_tree(v, vars, missing)?;
            }
        }
        Value::Tagged(t) => interpolate_tree(&mut t.value, vars, missing)?,
        _ => {}
    }
    Ok(())
}

/// 프로젝트 이름 규칙(Docker Compose와 같음): 소문자·숫자·`-`·`_`, 글자나 숫자로 시작.
pub fn normalize_project_name(raw: &str) -> String {
    let name: String = raw
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    name.trim_start_matches(['-', '_']).to_string()
}

fn as_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn get<'a>(map: &'a Mapping, key: &str) -> Option<&'a Value> {
    map.get(Value::String(key.to_string()))
}

/// 글자 하나 또는 글자 목록.
fn string_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Sequence(items)) => items.iter().filter_map(as_str).collect(),
        Some(v) => as_str(v).into_iter().collect(),
        None => Vec::new(),
    }
}

/// `KEY=VALUE` 목록 또는 `KEY: VALUE` 맵을 `KEY=VALUE` 목록으로. 값이 비어 있으면(`KEY:`) `KEY`만.
fn key_values(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Mapping(map)) => map
            .iter()
            .filter_map(|(k, v)| {
                let k = as_str(k)?;
                Some(match v {
                    Value::Null => k,
                    v => format!("{k}={}", as_str(v).unwrap_or_default()),
                })
            })
            .collect(),
        Some(Value::Sequence(items)) => items.iter().filter_map(as_str).collect(),
        _ => Vec::new(),
    }
}

/// Compose 파일 폴더 기준으로 호스트 경로를 절대 경로로. `~`는 사용자 폴더.
fn resolve_host_path(dir: &Path, raw: &str) -> String {
    // 드라이브 없는 `/…`(예: /var/run/docker.sock)는 Linux 경로다. Windows 경로로 바꾸지 않고 둔다
    // (부르는 쪽이 경고한다).
    if raw.starts_with('/') {
        return raw.to_string();
    }
    let path = if let Some(rest) = raw.strip_prefix("~") {
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join(rest.trim_start_matches(['/', '\\']))
    } else {
        let p = PathBuf::from(raw);
        if p.is_absolute() {
            p
        } else {
            dir.join(p)
        }
    };
    // `..`와 `.`을 정리한다(폴더가 아직 없어도).
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c.as_os_str()),
        }
    }
    out.display().to_string()
}

/// 호스트 경로로 보이는가(바인드 마운트). 아니면 이름 있는 볼륨.
fn looks_like_host_path(src: &str) -> bool {
    src.starts_with('.')
        || src.starts_with('/')
        || src.starts_with('~')
        || src.starts_with('\\')
        || is_drive_path(src)
}

fn is_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// 짧은 볼륨 표기(`src:dst[:mode]`)를 나눈다. Windows 드라이브 문자(`C:\…`)의 `:`는 나누지 않는다.
fn split_volume(spec: &str) -> Vec<String> {
    let (head, rest) = if is_drive_path(spec) {
        (&spec[..2], &spec[2..])
    } else {
        ("", spec)
    };
    let mut parts: Vec<String> = rest.split(':').map(str::to_string).collect();
    if let Some(first) = parts.first_mut() {
        *first = format!("{head}{first}");
    }
    parts
}

struct Ctx<'a> {
    project: &'a str,
    dir: &'a Path,
    /// Compose 안 이름 → 실제 이름.
    volume_names: &'a HashMap<String, String>,
    network_names: &'a HashMap<String, String>,
    /// 치환에 쓴 변수(값 없는 `environment` 항목을 채울 때도 쓴다).
    vars: &'a HashMap<String, String>,
    warnings: &'a mut Vec<String>,
    docker: &'a mut DockerNotices,
    /// 이번에 올릴 서비스(꺼진 프로필의 것은 빠진다). `required: false` 의존을 거르는 데 쓴다.
    available: &'a HashSet<String>,
    /// [`LoadOptions::full_restart`].
    full_restart: bool,
}

fn add_once(list: &mut Vec<String>, message: String) {
    if !list.contains(&message) {
        list.push(message);
    }
}

/// 미리 보기가 읽지 않지만 `docker compose`는 적용하는 키의 알림.
fn applied_by_docker(ko: String, en: String) -> String {
    crate::tr!(
        "{ko}는 이 미리 보기에는 나오지 않지만 Docker Compose가 적용합니다.",
        "{en} isn't shown in this preview, but Docker Compose applies it."
    )
}

/// 값이 켜져 있는가(비었거나 `false`면 아니다. 변수로 채우면 글자 "false"가 된다).
fn is_set(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Sequence(items) => !items.is_empty(),
        v => as_str(v).as_deref() != Some("false"),
    }
}

/// `key: 값`. 값이 글자나 글자 목록이 아니면 이름만.
fn shown_setting(key: &str, value: &Value) -> String {
    let text: String = string_list(Some(value))
        .join(", ")
        .chars()
        .take(200)
        .collect();
    if text.is_empty() {
        key.to_string()
    } else {
        format!("{key}: {text}")
    }
}

/// 서비스 키 하나가 컨테이너의 권한이나 접근 범위를 넓히면 화면에 보일 글.
fn widening_setting(key: &str, value: &Value) -> Option<String> {
    if !is_set(value) {
        return None;
    }
    let shown = || Some(shown_setting(key, value));
    match key {
        "privileged"
        | "cap_add"
        | "devices"
        | "device_cgroup_rules"
        | "gpus"
        | "volumes_from"
        | "extends"
        | "provider"
        | "use_api_socket"
        | "post_start"
        | "pre_stop"
        | "credential_spec" => shown(),
        // 호스트나 다른 컨테이너의 것을 함께 쓸 때만.
        "network_mode" | "pid" | "ipc" | "uts" | "cgroup" | "userns_mode" => {
            let text = as_str(value)?;
            let shared =
                text == "host" || text.starts_with("container:") || text.starts_with("service:");
            shared.then(shown).flatten()
        }
        "security_opt" => string_list(Some(value))
            .iter()
            .any(|o| !o.starts_with("no-new-privileges"))
            .then(shown)
            .flatten(),
        "deploy" => {
            let devices = value
                .as_mapping()
                .and_then(|m| get(m, "resources")?.as_mapping())
                .and_then(|m| get(m, "reservations")?.as_mapping())
                .and_then(|m| get(m, "devices"))?;
            is_set(devices).then(|| "deploy.resources.reservations.devices".to_string())
        }
        _ => None,
    }
}

/// [`widening_setting`]과 같고, `build:` 안의 키.
fn widening_build_setting(key: &str, value: &Value) -> Option<String> {
    if !is_set(value) {
        return None;
    }
    match key {
        "network" => {
            (as_str(value).as_deref() == Some("host")).then(|| "build.network: host".to_string())
        }
        "privileged" | "entitlements" | "ssh" | "secrets" => {
            Some(shown_setting(&format!("build.{key}"), value))
        }
        _ => None,
    }
}

impl Ctx<'_> {
    /// wslc로 올릴 때만 맞는 경고. `docker compose`로 올릴 때도 알릴 것이 있으면
    /// [`Ctx::warn_docker`]를 함께 부른다.
    fn warn(&mut self, message: String) {
        add_once(self.warnings, message);
    }

    fn warn_docker(&mut self, message: String) {
        add_once(&mut self.docker.warnings, message);
    }

    fn widen(&mut self, service: &str, setting: &str) {
        add_once(
            &mut self.docker.widening,
            crate::tr!(
                "서비스 {service}: {setting}",
                "Service {service}: {setting}"
            ),
        );
    }

    /// 바인드 마운트 원본을 절대 경로로. Linux 경로(`/…`)는 Windows에 없을 수 있어 경고한다.
    fn bind_source(
        &mut self,
        service: &str,
        raw: &str,
        binds: &mut Vec<String>,
        docker_binds: &mut Vec<String>,
    ) -> String {
        let resolved = resolve_host_path(self.dir, raw);
        if raw.starts_with(['/', '~']) {
            docker_binds.push(raw.to_string());
            let opens = crate::tr!(
                "배포판의 {raw}을(를) 컨테이너에 엽니다",
                "opens the distribution's {raw} to the container"
            );
            self.widen(service, &opens);
        } else {
            docker_binds.push(resolved.clone());
            if is_drive_path(raw) {
                self.warn_docker(crate::tr!(
                    "서비스 {service}: 배포판의 Docker Compose는 Windows 경로 {raw}을(를) 그 폴더로 읽지 못합니다. 상대 경로나 /mnt/… 경로로 적어 주세요.",
                    "Service {service}: Docker Compose in a distribution doesn't read the Windows path {raw} as that folder. Use a relative path or a /mnt/… path."
                ));
            }
        }
        if raw.starts_with('/') {
            self.warn(crate::tr!(
                "서비스 {service}의 바인드 원본 {raw}은(는) Linux 경로라 Windows에 없을 수 있습니다.",
                "Service {service}: bind source {raw} is a Linux path and may not exist on Windows."
            ));
        }
        binds.push(resolved.clone());
        resolved
    }
}

/// 옵션처럼 보이는 값(`-`로 시작)은 wslc가 옵션으로 읽으므로 받지 않는다.
fn check_not_option(what: &str, value: &str) -> Result<(), ComposeError> {
    if value.starts_with('-') {
        return Err(error(crate::tr!(
            "{what}이(가) -로 시작할 수 없습니다: {value}",
            "{what} can't start with -: {value}"
        )));
    }
    Ok(())
}

/// 셸 한 낱말로 감싼다(작은따옴표, 안의 작은따옴표는 `'\''`).
fn shell_quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c))
    {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// 쉼표가 든 라벨 값은 따옴표로 감싼다. wslc 목록은 라벨을 쉼표로 이어 보여 주므로, 그대로 두면
/// 읽을 때 값이 잘린다(경로에 쉼표가 있는 경우 등). [`label_value`]로 되돌린다.
fn encode_label_value(value: &str) -> String {
    if value.contains(',') || value.starts_with('"') {
        serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
    } else {
        value.to_string()
    }
}

/// [`encode_label_value`]로 감싼 값을 되돌린다.
pub fn label_value(raw: &str) -> String {
    if raw.starts_with('"') {
        serde_json::from_str(raw).unwrap_or_else(|_| raw.to_string())
    } else {
        raw.to_string()
    }
}

/// 읽은 글을 해석한다(테스트와 [`load`]가 쓴다). 프로필은 켜지 않는다.
pub fn parse(
    text: &str,
    file: &Path,
    dir: &Path,
    vars: &HashMap<String, String>,
) -> Result<ComposePlan, ComposeError> {
    parse_with(text, file, dir, vars, &[], false)
}

/// [`parse`]와 같고, `active` 프로필을 켜고 wslc가 받는 재시작 정책을 정한다.
fn parse_with(
    text: &str,
    file: &Path,
    dir: &Path,
    vars: &HashMap<String, String>,
    active: &[String],
    full_restart: bool,
) -> Result<ComposePlan, ComposeError> {
    let mut root: Value = serde_yaml_ng::from_str(text).map_err(|e| {
        error(crate::tr!(
            "YAML 형식이 아닙니다: {e}",
            "Not valid YAML: {e}"
        ))
    })?;
    // `<<: *defaults` 병합 키를 푼다.
    root.apply_merge().map_err(|e| error(e.to_string()))?;
    let mut missing = Vec::new();
    interpolate_tree(&mut root, vars, &mut missing)?;
    let Value::Mapping(root) = root else {
        return Err(error(
            tr(
                "Compose 파일의 맨 위가 맵이 아닙니다.",
                "The top of the Compose file isn't a map.",
            )
            .into(),
        ));
    };

    let mut warnings = Vec::new();
    let mut docker = DockerNotices::default();
    missing.sort();
    missing.dedup();
    if !missing.is_empty() {
        let names = missing.join(", ");
        let message = crate::tr!(
            "값이 없는 변수를 빈 글자로 바꿨습니다: {names}",
            "These variables had no value and became empty: {names}"
        );
        docker.warnings.push(message.clone());
        warnings.push(message);
    }

    let raw_project = get(&root, "name")
        .and_then(as_str)
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "project".into());
    let project = normalize_project_name(&raw_project);
    if project.is_empty() {
        return Err(error(crate::tr!(
            "프로젝트 이름으로 쓸 수 없습니다: {raw_project}",
            "Can't use this as a project name: {raw_project}"
        )));
    }

    for key in ["secrets", "configs", "include"] {
        let Some(value) = get(&root, key) else {
            continue;
        };
        warnings.push(crate::tr!(
            "최상위 '{key}'는 지원하지 않아 무시합니다.",
            "Top-level '{key}' isn't supported and is ignored."
        ));
        if key == "include" {
            let one = std::slice::from_ref(value);
            let files = value
                .as_sequence()
                .map_or(one, Vec::as_slice)
                .iter()
                .flat_map(|item| match item.as_mapping() {
                    Some(map) => string_list(get(map, "path")),
                    None => string_list(Some(item)),
                })
                .collect::<Vec<_>>()
                .join(", ");
            docker.widening.push(crate::tr!(
                "include: {files} (이 파일의 서비스와 폴더는 이 미리 보기에 나오지 않지만 Docker Compose가 적용합니다)",
                "include: {files} (its services and folders aren't shown in this preview, but Docker Compose applies them)"
            ));
        } else {
            docker.warnings.push(applied_by_docker(
                format!("최상위 '{key}'"),
                format!("Top-level '{key}'"),
            ));
        }
    }

    let labels_base = |extra: (&str, &str)| -> Vec<String> {
        vec![
            "--label".into(),
            format!("{LABEL_PROJECT}={project}"),
            "--label".into(),
            format!("{}={}", extra.0, extra.1),
        ]
    };

    // ── 최상위 볼륨 ──
    let mut volumes = Vec::new();
    let mut volume_names = HashMap::new();
    if let Some(Value::Mapping(map)) = get(&root, "volumes") {
        for (key, def) in map {
            let Some(key) = as_str(key) else { continue };
            let def = def.as_mapping();
            let external = def
                .and_then(|d| get(d, "external"))
                .is_some_and(|e| e.as_bool().unwrap_or(true));
            let name = def
                .and_then(|d| get(d, "name"))
                .and_then(as_str)
                .unwrap_or_else(|| {
                    if external {
                        key.clone()
                    } else {
                        format!("{project}_{key}")
                    }
                });
            let create_args = if external {
                Vec::new()
            } else {
                let mut args = vec!["volume".into(), "create".into()];
                args.extend(labels_base((LABEL_VOLUME, &key)));
                args.push(name.clone());
                args
            };
            check_not_option("volume name", &name)?;
            // 볼륨이 배포판의 폴더나 장치를 가리킬 수 있다(`driver_opts: { o: bind, device: /srv }`).
            if let Some(device) = def
                .and_then(|d| get(d, "driver_opts")?.as_mapping())
                .and_then(|o| get(o, "device"))
                .and_then(as_str)
            {
                docker.widening.push(crate::tr!(
                    "볼륨 {key}: driver_opts.device: {device}",
                    "Volume {key}: driver_opts.device: {device}"
                ));
            }
            volume_names.insert(key, name.clone());
            volumes.push(VolumePlan {
                name,
                external,
                create_args,
            });
        }
    }

    // ── 최상위 네트워크 ──
    let mut networks = Vec::new();
    let mut network_names = HashMap::new();
    let mut declared_default = false;
    if let Some(Value::Mapping(map)) = get(&root, "networks") {
        for (key, def) in map {
            let Some(key) = as_str(key) else { continue };
            declared_default |= key == "default";
            let def = def.as_mapping();
            let external = def
                .and_then(|d| get(d, "external"))
                .is_some_and(|e| e.as_bool().unwrap_or(true));
            let name = def
                .and_then(|d| get(d, "name"))
                .and_then(as_str)
                .unwrap_or_else(|| {
                    if external {
                        key.clone()
                    } else {
                        format!("{project}_{key}")
                    }
                });
            let create_args = if external {
                Vec::new()
            } else {
                let mut args = vec!["network".into(), "create".into()];
                args.extend(labels_base((LABEL_NETWORK, &key)));
                if def
                    .and_then(|d| get(d, "internal"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    args.push("--internal".into());
                }
                args.push(name.clone());
                args
            };
            check_not_option("network name", &name)?;
            network_names.insert(key, name.clone());
            networks.push(NetworkPlan {
                name,
                external,
                create_args,
            });
        }
    }
    if !declared_default {
        let name = format!("{project}_default");
        network_names.insert("default".into(), name.clone());
    }

    // ── 서비스 ──
    let Some(Value::Mapping(services_map)) = get(&root, "services") else {
        return Err(error(
            tr("'services'가 없습니다.", "There's no 'services' section.").into(),
        ));
    };
    let mut services = BTreeMap::new();
    let mut uses_default = false;
    let mut profiles: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut defs: Vec<(String, &Mapping, Vec<String>)> = Vec::new();
    for (name, def) in services_map {
        let Some(name) = as_str(name) else { continue };
        let Some(def) = def.as_mapping() else {
            return Err(error(crate::tr!(
                "서비스 {name}의 설정이 맵이 아닙니다.",
                "Service {name} isn't a map."
            )));
        };
        let service_profiles = string_list(get(def, "profiles"));
        for p in &service_profiles {
            profiles.entry(p.clone()).or_default().push(name.clone());
        }
        defs.push((name, def, service_profiles));
    }
    // 올릴 서비스: 프로필이 없거나 켠 프로필에 있는 것. 그것들이 (꼭) 기대는 서비스는 프로필이
    // 꺼져 있어도 함께 올린다(Compose가 대상 서비스의 의존을 켜는 것과 같다). 사용자에게 알린다.
    let mut available: HashSet<String> = defs
        .iter()
        .filter(|(_, _, p)| p.is_empty() || p.iter().any(|p| active.contains(p)))
        .map(|(n, _, _)| n.clone())
        .collect();
    loop {
        let mut pulled = Vec::new();
        for (name, def, _) in &defs {
            if !available.contains(name) {
                continue;
            }
            for (dep, required) in dependency_names(def) {
                let in_file = defs.iter().any(|(n, _, _)| *n == dep);
                if required && in_file && !available.contains(&dep) {
                    pulled.push((dep, name.clone()));
                }
            }
        }
        if pulled.is_empty() {
            break;
        }
        for (dep, by) in pulled {
            if available.insert(dep.clone()) {
                let p = defs
                    .iter()
                    .find(|(n, _, _)| *n == dep)
                    .map(|(_, _, p)| p.join(", "))
                    .unwrap_or_default();
                let message = crate::tr!(
                    "{dep}은(는) 꺼진 프로필({p})에 있지만 {by}이(가) 기대고 있어 함께 올립니다.",
                    "{dep} is in a profile that's off ({p}), but {by} depends on it, so it's brought up too."
                );
                docker.warnings.push(message.clone());
                warnings.push(message);
            }
        }
    }
    {
        let mut ctx = Ctx {
            project: &project,
            dir,
            volume_names: &volume_names,
            network_names: &network_names,
            vars,
            warnings: &mut warnings,
            docker: &mut docker,
            available: &available,
            full_restart,
        };
        for (name, def, service_profiles) in defs {
            if !available.contains(&name) {
                continue;
            }
            let (mut plan, default_net) = service_plan(&name, def, file, &mut ctx)?;
            plan.profiles = service_profiles;
            uses_default |= default_net;
            services.insert(name, plan);
        }
    }
    if services.is_empty() {
        return Err(error(
            tr("실행할 서비스가 없습니다.", "There are no services to run.").into(),
        ));
    }
    if uses_default && !declared_default {
        // 기본 네트워크 이름은 위에서 늘 넣어 둔다. 없으면 엉뚱한 이름을 만들지 않고 알린다.
        let Some(name) = network_names.get("default").cloned() else {
            return Err(error(
                tr(
                    "기본 네트워크 이름을 정하지 못했습니다.",
                    "Couldn't decide the name of the default network.",
                )
                .into(),
            ));
        };
        let mut args = vec!["network".into(), "create".into()];
        args.extend(labels_base((LABEL_NETWORK, "default")));
        args.push(name.clone());
        networks.insert(
            0,
            NetworkPlan {
                name,
                external: false,
                create_args: args,
            },
        );
    }

    let services = order_services(services, &mut warnings, &mut docker)?;
    let mut active_profiles: Vec<String> = active
        .iter()
        .filter(|p| profiles.contains_key(*p))
        .cloned()
        .collect();
    active_profiles.sort();
    active_profiles.dedup();
    Ok(ComposePlan {
        project,
        file: file.to_path_buf(),
        networks,
        volumes,
        services,
        warnings,
        docker,
        profiles,
        active_profiles,
    })
}

/// 서비스 정의의 `depends_on` 이름과 꼭 있어야 하는지(`required`, 기본 true).
fn dependency_names(def: &Mapping) -> Vec<(String, bool)> {
    match get(def, "depends_on") {
        Some(Value::Mapping(map)) => map
            .iter()
            .filter_map(|(dep, cond)| {
                let required = cond
                    .as_mapping()
                    .and_then(|c| get(c, "required"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                Some((as_str(dep)?, required))
            })
            .collect(),
        other => string_list(other).into_iter().map(|d| (d, true)).collect(),
    }
}

/// 의존 순서로 늘어놓는다. 없는 서비스에 기대거나 순환이 있으면 오류. healthy를 기다리는데 기대는
/// 서비스에 상태 검사가 없으면 경고한다(이미지에 HEALTHCHECK가 있을 수도 있어 막지는 않는다).
fn order_services(
    mut services: BTreeMap<String, ServicePlan>,
    warnings: &mut Vec<String>,
    docker: &mut DockerNotices,
) -> Result<Vec<ServicePlan>, ComposeError> {
    for plan in services.values() {
        for (dep, wait) in &plan.waits {
            if *wait == Wait::Healthy && services.get(dep).is_some_and(|d| !d.has_healthcheck) {
                let message = crate::tr!(
                    "{}은(는) {dep}이(가) 정상(healthy)이 되기를 기다리지만 {dep}에 healthcheck가 없습니다. 이미지에도 없으면 기다리다 실패합니다.",
                    "{} waits for {dep} to be healthy, but {dep} has no healthcheck. If the image has none either, the wait fails.",
                    plan.service
                );
                docker.warnings.push(message.clone());
                warnings.push(message);
            }
        }
        for dep in &plan.depends_on {
            if !services.contains_key(dep) {
                return Err(error(crate::tr!(
                    "{}이(가) 기대는 서비스 {dep}이(가) 없습니다.",
                    "{} depends on {dep}, which doesn't exist.",
                    plan.service
                )));
            }
        }
    }
    let mut ordered = Vec::new();
    let mut done = HashSet::new();
    while !services.is_empty() {
        let ready: Vec<String> = services
            .iter()
            .filter(|(_, p)| p.depends_on.iter().all(|d| done.contains(d)))
            .map(|(n, _)| n.clone())
            .collect();
        if ready.is_empty() {
            let names = services.keys().cloned().collect::<Vec<_>>().join(", ");
            return Err(error(crate::tr!(
                "depends_on이 순환합니다: {names}",
                "depends_on has a cycle: {names}"
            )));
        }
        for name in ready {
            if let Some(plan) = services.remove(&name) {
                done.insert(name);
                ordered.push(plan);
            }
        }
    }
    Ok(ordered)
}

/// 서비스 하나의 `run` 인자. 두 번째 값은 기본 네트워크를 쓰는지.
fn service_plan(
    name: &str,
    def: &Mapping,
    file: &Path,
    ctx: &mut Ctx,
) -> Result<(ServicePlan, bool), ComposeError> {
    let project = ctx.project;
    let build = match get(def, "build") {
        Some(b) => Some(build_form(name, b, ctx)?),
        None => None,
    };
    let image = match (get(def, "image").and_then(as_str), &build) {
        (Some(image), _) => image,
        // image 없이 build만 있으면 Compose처럼 `<프로젝트>-<서비스>`로 이름 짓는다.
        (None, Some(_)) => format!("{project}-{}", name.to_ascii_lowercase()),
        (None, None) => {
            return Err(error(crate::tr!(
                "서비스 {name}에 image가 없습니다.",
                "Service {name} has no image."
            )))
        }
    };
    let build = build.map(|form| crate::BuildForm {
        tag: image.clone(),
        ..form
    });
    let mut build_notes = Vec::new();
    if let Some(form) = &build {
        if !Path::new(&form.context).starts_with(ctx.dir) {
            build_notes.push(crate::tr!(
                "빌드 폴더가 Compose 파일 폴더 밖입니다: {}",
                "The build folder is outside the Compose file's folder: {}",
                form.context
            ));
        }
        if !form.dockerfile.is_empty() && !Path::new(&form.dockerfile).starts_with(&form.context) {
            build_notes.push(crate::tr!(
                "Dockerfile이 빌드 폴더 밖입니다: {}",
                "The Dockerfile is outside the build folder: {}",
                form.dockerfile
            ));
        }
    }
    let container = get(def, "container_name")
        .and_then(as_str)
        .unwrap_or_else(|| format!("{project}-{name}-1"));
    check_not_option("image", &image)?;
    check_not_option("container_name", &container)?;
    // 미리 보기에 보일 Windows 폴더 바인드와 주의할 설정.
    let mut binds = Vec::new();
    let mut docker_binds = Vec::new();
    let mut notes = Vec::new();

    let mut args: Vec<String> = vec![
        "run".into(),
        "--detach".into(),
        "--name".into(),
        container.clone(),
    ];
    let push = |args: &mut Vec<String>, flag: &str, value: String| {
        args.push(flag.into());
        args.push(value);
    };

    // 라벨: Compose 표준 + 사용자 것.
    push(&mut args, "--label", format!("{LABEL_PROJECT}={project}"));
    push(&mut args, "--label", format!("{LABEL_SERVICE}={name}"));
    push(
        &mut args,
        "--label",
        format!(
            "{LABEL_WORKING_DIR}={}",
            encode_label_value(&ctx.dir.display().to_string())
        ),
    );
    push(
        &mut args,
        "--label",
        format!(
            "{LABEL_CONFIG_FILES}={}",
            encode_label_value(&file.display().to_string())
        ),
    );
    push(
        &mut args,
        "--label",
        "com.docker.compose.container-number=1".into(),
    );
    let mut waits = Vec::new();
    let mut depends_on: Vec<String> = Vec::new();
    for (dep, required) in dependency_names(def) {
        // `required: false`인 의존은 이번에 올리지 않으면(없거나 꺼진 프로필) 없는 셈 친다.
        if !required && !ctx.available.contains(&dep) {
            continue;
        }
        let condition = match get(def, "depends_on") {
            Some(Value::Mapping(map)) => map
                .iter()
                .find(|(k, _)| as_str(k).as_deref() == Some(dep.as_str()))
                .and_then(|(_, c)| c.as_mapping())
                .and_then(|c| get(c, "condition"))
                .and_then(as_str)
                .unwrap_or_default(),
            _ => String::new(),
        };
        match condition.as_str() {
            "service_healthy" => waits.push((dep.clone(), Wait::Healthy)),
            "service_completed_successfully" => waits.push((dep.clone(), Wait::Completed)),
            "" | "service_started" => {}
            other => {
                ctx.warn(crate::tr!(
                    "서비스 {name}: depends_on의 condition '{other}'을(를) 몰라 시작 순서만 지킵니다.",
                    "Service {name}: unknown depends_on condition '{other}'; only the start order is kept."
                ));
                ctx.warn_docker(crate::tr!(
                    "서비스 {name}: depends_on의 condition '{other}'을(를) 모릅니다. Docker Compose가 거부할 수 있습니다.",
                    "Service {name}: unknown depends_on condition '{other}'. Docker Compose may reject it."
                ));
            }
        }
        depends_on.push(dep);
    }
    if !depends_on.is_empty() {
        push(
            &mut args,
            "--label",
            // JSON 배열로 남긴다. 쉼표로 이으면 목록의 라벨 구분과 섞여 첫 것만 읽힌다.
            format!(
                "{LABEL_DEPENDS_ON}={}",
                serde_json::to_string(&depends_on).unwrap_or_default()
            ),
        );
    }
    for label in key_values(get(def, "labels")) {
        push(&mut args, "--label", label);
    }

    // 환경 변수.
    for file in string_list_or_paths(get(def, "env_file")) {
        let (path, required) = file;
        let resolved = resolve_host_path(ctx.dir, &path);
        if !Path::new(&resolved).exists() {
            if required {
                return Err(error(crate::tr!(
                    "서비스 {name}의 env_file이 없습니다: {resolved}",
                    "Service {name}: env_file not found: {resolved}"
                )));
            }
            continue;
        }
        push(&mut args, "--env-file", resolved);
    }
    for env in key_values(get(def, "environment")) {
        if env.contains('=') {
            push(&mut args, "--env", env);
        } else if let Some(value) = ctx.vars.get(&env) {
            // 값 없는 항목(`KEY`)은 Compose처럼 .env·환경에서 채우고, 없으면 뺀다.
            push(&mut args, "--env", format!("{env}={value}"));
        }
    }

    // 포트.
    let mut ports = Vec::new();
    if let Some(Value::Sequence(items)) = get(def, "ports") {
        for item in items {
            let spec = match item {
                Value::Mapping(m) => {
                    let target = get(m, "target").and_then(as_str).unwrap_or_default();
                    let published = get(m, "published").and_then(as_str);
                    let host_ip = get(m, "host_ip").and_then(as_str);
                    let protocol = get(m, "protocol").and_then(as_str);
                    let mut s = String::new();
                    if let Some(ip) = host_ip {
                        s.push_str(&format!("{ip}:"));
                    }
                    if let Some(p) = published {
                        s.push_str(&format!("{p}:"));
                    }
                    s.push_str(&target);
                    if let Some(proto) = protocol {
                        s.push_str(&format!("/{proto}"));
                    }
                    s
                }
                v => as_str(v).unwrap_or_default(),
            };
            if !spec.is_empty() {
                ports.push(spec.clone());
                push(&mut args, "--publish", spec);
            }
        }
    }

    // 볼륨.
    if let Some(Value::Sequence(items)) = get(def, "volumes") {
        for item in items {
            match item {
                Value::Mapping(m) => {
                    let kind = get(m, "type")
                        .and_then(as_str)
                        .unwrap_or_else(|| "volume".into());
                    let target = get(m, "target").and_then(as_str).unwrap_or_default();
                    let source = get(m, "source").and_then(as_str);
                    let read_only = get(m, "read_only")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let suffix = if read_only { ":ro" } else { "" };
                    match kind.as_str() {
                        "bind" => {
                            let Some(source) = source.filter(|s| !s.is_empty()) else {
                                return Err(error(crate::tr!(
                                    "서비스 {name}의 bind 볼륨에 source가 없습니다.",
                                    "Service {name}: a bind volume has no source."
                                )));
                            };
                            let src = ctx.bind_source(name, &source, &mut binds, &mut docker_binds);
                            push(&mut args, "--volume", format!("{src}:{target}{suffix}"));
                        }
                        "tmpfs" => push(&mut args, "--tmpfs", target),
                        _ => match source {
                            Some(src) => {
                                let real = volume_name(&src, ctx)?;
                                push(&mut args, "--volume", format!("{real}:{target}{suffix}"));
                            }
                            None => push(&mut args, "--volume", target),
                        },
                    }
                }
                v => {
                    let Some(spec) = as_str(v) else { continue };
                    let parts = split_volume(&spec);
                    match parts.as_slice() {
                        [target] => push(&mut args, "--volume", target.clone()),
                        [src, rest @ ..] => {
                            let rest = rest.join(":");
                            if looks_like_host_path(src) {
                                let src = ctx.bind_source(name, src, &mut binds, &mut docker_binds);
                                push(&mut args, "--volume", format!("{src}:{rest}"));
                            } else {
                                let real = volume_name(src, ctx)?;
                                push(&mut args, "--volume", format!("{real}:{rest}"));
                            }
                        }
                        [] => {}
                    }
                }
            }
        }
    }
    for t in string_list(get(def, "tmpfs")) {
        push(&mut args, "--tmpfs", t);
    }

    // 네트워크.
    let mut connect_args = Vec::new();
    let mut networks_joined = Vec::new();
    let mut uses_default = false;
    let network_mode = get(def, "network_mode").and_then(as_str);
    match network_mode.as_deref() {
        Some("host") | Some("none") | Some("bridge") => {
            if network_mode.as_deref() == Some("host") {
                notes.push(tr("호스트 네트워크", "host network").to_string());
            }
            push(
                &mut args,
                "--network",
                network_mode.clone().unwrap_or_default(),
            );
        }
        Some(other) => {
            ctx.warn(crate::tr!(
                "서비스 {name}의 network_mode '{other}'는 지원하지 않아 기본 네트워크에 붙입니다.",
                "Service {name}: network_mode '{other}' isn't supported; the default network is used."
            ));
            // 다른 컨테이너의 네트워크를 쓰는 것은 아래에서 범위를 넓히는 설정으로 따로 알린다.
            if widening_setting("network_mode", &Value::String(other.to_string())).is_none() {
                ctx.warn_docker(applied_by_docker(
                    format!("서비스 {name}의 network_mode '{other}'"),
                    format!("Service {name}: network_mode '{other}'"),
                ));
            }
            uses_default = true;
        }
        None => {}
    }
    if network_mode.is_none() || uses_default {
        // (이름, 별칭들)
        let mut joins: Vec<(String, Vec<String>)> = match get(def, "networks") {
            Some(Value::Sequence(items)) => items
                .iter()
                .filter_map(as_str)
                .map(|n| (n, Vec::new()))
                .collect(),
            Some(Value::Mapping(map)) => map
                .iter()
                .filter_map(|(k, v)| {
                    let k = as_str(k)?;
                    let aliases = v
                        .as_mapping()
                        .map(|m| string_list(get(m, "aliases")))
                        .unwrap_or_default();
                    Some((k, aliases))
                })
                .collect(),
            _ => Vec::new(),
        };
        if joins.is_empty() {
            joins.push(("default".into(), Vec::new()));
        }
        for (i, (key, aliases)) in joins.into_iter().enumerate() {
            let Some(real) = ctx.network_names.get(&key).cloned() else {
                return Err(error(crate::tr!(
                    "서비스 {name}이(가) 쓰는 네트워크 {key}이(가) 최상위 networks에 없습니다.",
                    "Service {name} uses network {key}, which isn't under top-level networks."
                )));
            };
            if key == "default" {
                uses_default = true;
            }
            // 서비스 이름으로 찾을 수 있게 별칭을 늘 붙인다(Compose와 같다).
            let mut all_aliases = vec![name.to_string()];
            all_aliases.extend(aliases);
            for alias in &all_aliases {
                check_not_option("alias", alias)?;
            }
            networks_joined.push(real.clone());
            if i == 0 {
                push(&mut args, "--network", real);
                for alias in all_aliases {
                    push(&mut args, "--network-alias", alias);
                }
            } else {
                let mut c = vec!["network".to_string(), "connect".to_string()];
                for alias in all_aliases {
                    c.push("--network-alias".into());
                    c.push(alias);
                }
                c.push(real);
                c.push(container.clone());
                connect_args.push(c);
            }
        }
    }

    // 그 밖의 실행 설정.
    // wslc는 3.1.0 전까지 재시작 정책으로 no와 always만 받는다.
    if let Some(restart) = get(def, "restart").and_then(as_str) {
        match RestartPolicy::parse(restart.trim_matches('"')) {
            Some(RestartPolicy::No) => {}
            Some(policy) if policy.is_basic() || ctx.full_restart => {
                push(&mut args, "--restart", policy.as_arg());
            }
            Some(RestartPolicy::UnlessStopped) => {
                ctx.warn(crate::tr!(
                    "서비스 {name}의 restart: unless-stopped는 wslc 3.1.0부터 쓸 수 있어 always로 씁니다.",
                    "Service {name}: restart: unless-stopped needs wslc 3.1.0 or later, so always is used."
                ));
                push(&mut args, "--restart", "always".into());
            }
            Some(_) => ctx.warn(crate::tr!(
                "서비스 {name}의 restart: {restart}는 wslc 3.1.0부터 쓸 수 있어 무시합니다.",
                "Service {name}: restart: {restart} needs wslc 3.1.0 or later; ignored."
            )),
            None => {
                ctx.warn(crate::tr!(
                    "서비스 {name}의 restart: {restart}는 모르는 값이라 무시합니다.",
                    "Service {name}: restart: {restart} isn't a known value; ignored."
                ));
                ctx.warn_docker(crate::tr!(
                    "서비스 {name}의 restart: {restart}는 모르는 값입니다. Docker Compose가 거부할 수 있습니다.",
                    "Service {name}: restart: {restart} isn't a known value. Docker Compose may reject it."
                ));
            }
        }
    }
    for (key, flag) in [
        ("working_dir", "--workdir"),
        ("user", "--user"),
        ("hostname", "--hostname"),
        ("domainname", "--domainname"),
        ("mem_limit", "--memory"),
        ("cpus", "--cpus"),
        ("shm_size", "--shm-size"),
        ("stop_signal", "--stop-signal"),
    ] {
        if let Some(v) = get(def, key).and_then(as_str) {
            push(&mut args, flag, v);
        }
    }
    // pull_policy: wslc의 --pull은 always·missing·never만 받는다. build는 늘 빌드한다는 뜻이다.
    let mut always_build = false;
    if let Some(v) = get(def, "pull_policy").and_then(as_str) {
        match v.as_str() {
            "always" | "missing" | "never" => push(&mut args, "--pull", v.clone()),
            "if_not_present" => push(&mut args, "--pull", "missing".into()),
            "build" if build.is_some() => always_build = true,
            _ => {
                ctx.warn(crate::tr!(
                    "서비스 {name}의 pull_policy '{v}'는 지원하지 않아 무시합니다.",
                    "Service {name}: pull_policy '{v}' isn't supported and is ignored."
                ));
                ctx.warn_docker(applied_by_docker(
                    format!("서비스 {name}의 pull_policy '{v}'"),
                    format!("Service {name}: pull_policy '{v}'"),
                ));
            }
        }
    }
    if let Some(v) = get(def, "stop_grace_period").and_then(as_str) {
        match parse_duration_secs(&v) {
            Some(secs) => push(&mut args, "--stop-timeout", secs.to_string()),
            None => {
                ctx.warn(crate::tr!(
                    "서비스 {name}의 stop_grace_period '{v}'를 읽지 못해 무시합니다.",
                    "Service {name}: couldn't read stop_grace_period '{v}'; ignored."
                ));
                ctx.warn_docker(crate::tr!(
                    "서비스 {name}의 stop_grace_period '{v}'를 읽지 못했습니다. Docker Compose가 거부할 수 있습니다.",
                    "Service {name}: couldn't read stop_grace_period '{v}'. Docker Compose may reject it."
                ));
            }
        }
    }
    for (key, flag) in [
        ("cap_add", "--cap-add"),
        ("cap_drop", "--cap-drop"),
        ("dns", "--dns"),
        ("dns_search", "--dns-search"),
        ("dns_opt", "--dns-option"),
    ] {
        for v in string_list(get(def, key)) {
            if key == "cap_add" {
                notes.push(format!("cap_add {v}"));
            }
            push(&mut args, flag, v);
        }
    }
    if get(def, "tty").and_then(Value::as_bool) == Some(true) {
        args.push("--tty".into());
    }
    if get(def, "stdin_open").and_then(Value::as_bool) == Some(true) {
        args.push("--interactive".into());
    }
    if let Some(Value::Mapping(map)) = get(def, "ulimits") {
        for (k, v) in map {
            let Some(k) = as_str(k) else { continue };
            let value = match v {
                Value::Mapping(m) => {
                    let soft = get(m, "soft").and_then(as_str).unwrap_or_default();
                    let hard = get(m, "hard").and_then(as_str).unwrap_or_default();
                    format!("{soft}:{hard}")
                }
                v => as_str(v).unwrap_or_default(),
            };
            push(&mut args, "--ulimit", format!("{k}={value}"));
        }
    }

    // 상태 검사.
    let mut has_healthcheck = false;
    if let Some(Value::Mapping(hc)) = get(def, "healthcheck") {
        let disabled = get(hc, "disable").and_then(Value::as_bool) == Some(true);
        let test: Vec<String> = string_list(get(hc, "test"));
        let none = test.first().map(String::as_str) == Some("NONE");
        if disabled || none {
            args.push("--no-healthcheck".into());
        } else {
            // --health-cmd는 셸 문자열이다. CMD 꼴은 낱말마다 따옴표로 감싸 뜻을 지킨다.
            let cmd = match test.split_first() {
                Some((kind, rest)) if kind == "CMD-SHELL" => rest.join(" "),
                Some((kind, rest)) if kind == "CMD" => rest
                    .iter()
                    .map(|w| shell_quote(w))
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => test.join(" "),
            };
            if !cmd.is_empty() {
                has_healthcheck = true;
                push(&mut args, "--health-cmd", cmd);
            }
            for (key, flag) in [
                ("interval", "--health-interval"),
                ("timeout", "--health-timeout"),
                ("retries", "--health-retries"),
                ("start_period", "--health-start-period"),
            ] {
                if let Some(v) = get(hc, key).and_then(as_str) {
                    push(&mut args, flag, v);
                }
            }
        }
    }

    // 다루는 키 밖의 것은 모두 경고한다(빠진 것을 사용자가 알도록). `x-`로 시작하는 확장은 조용히 넘긴다.
    const SUPPORTED: &[&str] = &[
        "image",
        "build",
        "container_name",
        "labels",
        "depends_on",
        "env_file",
        "environment",
        "ports",
        "volumes",
        "tmpfs",
        "network_mode",
        "networks",
        "restart",
        "working_dir",
        "user",
        "hostname",
        "domainname",
        "mem_limit",
        "cpus",
        "shm_size",
        "stop_signal",
        "pull_policy",
        "stop_grace_period",
        "cap_add",
        "cap_drop",
        "dns",
        "dns_search",
        "dns_opt",
        "tty",
        "stdin_open",
        "ulimits",
        "healthcheck",
        "entrypoint",
        "command",
        "profiles",
        "expose",
    ];
    for (key, value) in def {
        let Some(key) = as_str(key).filter(|k| !k.starts_with("x-")) else {
            continue;
        };
        let widening = widening_setting(&key, value);
        if let Some(setting) = &widening {
            ctx.widen(name, setting);
        }
        if SUPPORTED.contains(&key.as_str()) {
            continue;
        }
        ctx.warn(crate::tr!(
            "서비스 {name}의 '{key}'는 지원하지 않아 무시합니다.",
            "Service {name}: '{key}' isn't supported and is ignored."
        ));
        if widening.is_none() {
            ctx.warn_docker(applied_by_docker(
                format!("서비스 {name}의 '{key}'"),
                format!("Service {name}: '{key}'"),
            ));
        }
    }
    // 진입점과 명령. wslc의 --entrypoint는 실행 파일 하나만 받으므로 나머지는 명령 앞에 붙인다.
    let entrypoint = command_list(get(def, "entrypoint"));
    let mut command = command_list(get(def, "command"));
    // `entrypoint: ""`나 `[]`는 이미지의 진입점을 지운다는 뜻(Compose와 같다).
    if get(def, "entrypoint").is_some() && entrypoint.is_empty() {
        push(&mut args, "--entrypoint", String::new());
    }
    if let Some((exe, rest)) = entrypoint.split_first() {
        push(&mut args, "--entrypoint", exe.clone());
        let mut full = rest.to_vec();
        full.append(&mut command);
        command = full;
    }
    args.push(image.clone());
    args.extend(command);

    notes.extend(build_notes);
    Ok((
        ServicePlan {
            service: name.to_string(),
            container,
            image,
            run_args: args,
            connect_args,
            networks: networks_joined,
            depends_on,
            waits,
            has_healthcheck,
            profiles: Vec::new(),
            ports,
            binds,
            docker_binds,
            notes,
            build,
            always_build,
        },
        uses_default,
    ))
}

/// `build:`(글자면 컨텍스트 폴더, 맵이면 context·dockerfile·args·target)를 빌드 양식으로.
/// 컨텍스트는 Compose 파일 폴더 기준, dockerfile은 컨텍스트 기준이다(Compose와 같다).
fn build_form(name: &str, value: &Value, ctx: &mut Ctx) -> Result<crate::BuildForm, ComposeError> {
    let (context, map) = match value {
        Value::Mapping(map) => (
            get(map, "context")
                .and_then(as_str)
                .unwrap_or_else(|| ".".into()),
            Some(map),
        ),
        v => (as_str(v).unwrap_or_else(|| ".".into()), None),
    };
    if context.contains("://") || context.starts_with("git@") {
        return Err(error(crate::tr!(
            "서비스 {name}의 build 컨텍스트가 원격 주소입니다. 폴더만 지원합니다: {context}",
            "Service {name}: the build context is a remote address. Only folders are supported: {context}"
        )));
    }
    let context = resolve_host_path(ctx.dir, &context);
    if context.starts_with('/') {
        return Err(error(crate::tr!(
            "서비스 {name}의 build 컨텍스트가 Linux 경로입니다. Windows 폴더를 적어 주세요: {context}",
            "Service {name}: the build context is a Linux path. Use a Windows folder: {context}"
        )));
    }
    let mut form = crate::BuildForm {
        context: context.clone(),
        ..Default::default()
    };
    if let Some(map) = map {
        if let Some(file) = get(map, "dockerfile").and_then(as_str) {
            form.dockerfile = resolve_host_path(Path::new(&context), &file);
        }
        // 값이 없는 인자(`KEY:` 또는 `- KEY`)는 변수에서 채운다. 없으면 넘기지 않는다(Compose와 같다).
        let mut lines = Vec::new();
        for entry in key_values(get(map, "args")) {
            match entry.split_once('=') {
                Some(_) => lines.push(entry),
                None => {
                    if let Some(v) = ctx.vars.get(&entry) {
                        lines.push(format!("{entry}={v}"));
                    }
                }
            }
        }
        form.build_args = lines.join("\n");
        if let Some(target) = get(map, "target").and_then(as_str) {
            form.target = target;
        }
        // 변수로 채우면 글자 "true"가 된다.
        let yes = |key: &str| {
            get(map, key)
                .and_then(as_str)
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        };
        form.no_cache = yes("no_cache");
        form.pull = yes("pull");
        // 이것들은 무시하면 엉뚱한 것을 빌드한다.
        for key in ["dockerfile_inline", "additional_contexts"] {
            if get(map, key).is_some() {
                return Err(error(crate::tr!(
                    "서비스 {name}의 build '{key}'는 지원하지 않습니다.",
                    "Service {name}: build '{key}' isn't supported."
                )));
            }
        }
        const BUILD_KEYS: &[&str] = &[
            "context",
            "dockerfile",
            "args",
            "target",
            "no_cache",
            "pull",
        ];
        for (key, value) in map {
            let Some(key) = as_str(key) else { continue };
            if key.starts_with("x-") || BUILD_KEYS.contains(&key.as_str()) {
                continue;
            }
            match widening_build_setting(&key, value) {
                Some(setting) => ctx.widen(name, &setting),
                None => ctx.warn_docker(applied_by_docker(
                    format!("서비스 {name}의 build '{key}'"),
                    format!("Service {name}: build '{key}'"),
                )),
            }
            ctx.warn(crate::tr!(
                "서비스 {name}의 build '{key}'는 지원하지 않아 무시합니다.",
                "Service {name}: build '{key}' isn't supported and is ignored."
            ));
        }
    }
    Ok(form)
}

/// 이미지 이름을 비교하기 좋게: Docker Hub 접두사(`docker.io/`, `library/`)를 떼고, 태그가
/// 없으면 `:latest`.
pub fn image_key(reference: &str) -> String {
    let mut name = reference;
    for prefix in ["docker.io/", "index.docker.io/", "registry-1.docker.io/"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = rest;
            break;
        }
    }
    let name = name.strip_prefix("library/").unwrap_or(name);
    let last = name.rsplit('/').next().unwrap_or(name);
    if last.contains(':') || last.contains('@') {
        name.to_string()
    } else {
        format!("{name}:latest")
    }
}

/// `env_file`: 글자, 글자 목록, `{path, required}` 목록. (경로, 꼭 있어야 하는지).
fn string_list_or_paths(v: Option<&Value>) -> Vec<(String, bool)> {
    match v {
        Some(Value::Sequence(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::Mapping(m) => Some((
                    get(m, "path").and_then(as_str)?,
                    get(m, "required").and_then(Value::as_bool).unwrap_or(true),
                )),
                v => as_str(v).map(|p| (p, true)),
            })
            .collect(),
        Some(v) => as_str(v).map(|p| vec![(p, true)]).unwrap_or_default(),
        None => Vec::new(),
    }
}

/// 명령: 글자면 셸처럼 나누고(따옴표 존중), 목록이면 그대로.
fn command_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Sequence(items)) => items.iter().filter_map(as_str).collect(),
        Some(v) => as_str(v)
            .map(|s| crate::split_command(&s).unwrap_or_else(|_| vec![s]))
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

/// 이름 있는 볼륨의 실제 이름. 최상위 volumes에 없으면 오류(Compose와 같다).
fn volume_name(src: &str, ctx: &mut Ctx) -> Result<String, ComposeError> {
    ctx.volume_names.get(src).cloned().ok_or_else(|| {
        error(crate::tr!(
            "볼륨 {src}이(가) 최상위 volumes에 없습니다.",
            "Volume {src} isn't under top-level volumes."
        ))
    })
}

/// `1m30s`, `10s`, `500ms`, `1h` 같은 기간을 초로(올림). 숫자만 있으면 초.
pub fn parse_duration_secs(text: &str) -> Option<u64> {
    let text = text.trim();
    if let Ok(n) = text.parse::<u64>() {
        return Some(n);
    }
    let mut total_ms: u64 = 0;
    let mut num = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let mut unit = c.to_string();
        while let Some(&n) = chars.peek() {
            if n.is_ascii_alphabetic() {
                unit.push(n);
                chars.next();
            } else {
                break;
            }
        }
        let value: f64 = num.parse().ok()?;
        num.clear();
        let ms = match unit.as_str() {
            "h" => value * 3_600_000.0,
            "m" => value * 60_000.0,
            "s" => value * 1000.0,
            "ms" => value,
            "us" | "µs" => value / 1000.0,
            _ => return None,
        };
        total_ms += ms as u64;
    }
    if !num.is_empty() {
        return None;
    }
    Some(total_ms.div_ceil(1000))
}

// ── 실행 ──────────────────────────────────────────────

/// 실행 전에 알아 둔 지금 상태.
#[derive(Debug, Clone, Default)]
pub struct Existing {
    pub networks: HashSet<String>,
    pub volumes: HashSet<String>,
    /// 있는 이미지(`image_key`로 맞춘 이름).
    pub images: HashSet<String>,
    /// 컨테이너 이름 → 상태.
    pub containers: HashMap<String, ExistingContainer>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExistingContainer {
    pub running: bool,
    /// Compose 라벨(없으면 Compose로 띄운 것이 아님).
    pub project: Option<String>,
    pub service: Option<String>,
    /// 붙어 있는 네트워크.
    pub networks: Vec<String>,
}

impl ExistingContainer {
    pub fn from_container(c: &crate::Container) -> Self {
        let labels = c.labels_map();
        Self {
            running: c.is_running(),
            project: labels.get(LABEL_PROJECT).cloned(),
            service: labels.get(LABEL_SERVICE).cloned(),
            networks: c
                .networks
                .split(',')
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .collect(),
        }
    }
}
/// 실행 단계 하나와 그 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepKind {
    /// 이미지 빌드(args는 `build …` 전체). 앱이 빌드 진행을 줄 단위로 받으며 실행한다.
    Build,
    CreateNetwork,
    CreateVolume,
    /// 새로 만들어 시작.
    Run,
    /// 멈춰 있던 것을 시작.
    Start,
    /// 이미 있다(만들거나 시작하지 않음).
    Skip,
    Connect,
    /// 다른 서비스가 healthy가 되기를 기다림(args는 그 컨테이너 이름 하나, wslc를 부르지 않는다).
    WaitHealthy,
    /// 다른 서비스가 성공으로 끝나기를 기다림(args는 그 컨테이너 이름 하나).
    WaitCompleted,
    /// 다시 시작(묶음의 다시 시작).
    Restart,
    /// 내리기: 멈춤, 지움, 네트워크 지움.
    Stop,
    Remove,
    RemoveNetwork,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    /// 무엇에 대한 단계인지(네트워크·볼륨·서비스 이름).
    pub target: String,
    /// 실행할 wslc 인자. `Skip`이면 비어 있음.
    pub args: Vec<String>,
}

/// 계획과 지금 상태로 실행할 단계를 만든다. 외부 네트워크·볼륨이 없으면 오류.
/// 올리기 선택.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpOptions {
    /// `build:`가 있는 서비스의 이미지를 있어도 다시 빌드한다(`up --build`). 그 서비스의 컨테이너는
    /// 새 이미지로 다시 만든다.
    pub rebuild: bool,
}

pub fn up_steps(
    plan: &ComposePlan,
    existing: &Existing,
    options: UpOptions,
) -> Result<Vec<Step>, ComposeError> {
    let mut steps = Vec::new();
    // 빌드가 먼저다(Compose처럼 무엇을 시작하기 전에). 같은 이미지는 한 번만.
    let mut rebuilt: HashSet<String> = HashSet::new();
    let mut built_images: HashSet<String> = HashSet::new();
    for svc in &plan.services {
        let Some(form) = &svc.build else { continue };
        let key = image_key(&svc.image);
        let missing = !existing.images.contains(&key);
        let forced = options.rebuild || svc.always_build;
        if !(missing || forced) {
            continue;
        }
        if forced {
            rebuilt.insert(svc.service.clone());
        }
        if !built_images.insert(key) {
            continue;
        }
        let args = form.to_args().map_err(|e| {
            error(crate::tr!(
                "서비스 {}의 build를 쓸 수 없습니다: {e}",
                "Service {}: can't use build: {e}",
                svc.service
            ))
        })?;
        steps.push(Step {
            kind: StepKind::Build,
            target: svc.service.clone(),
            args,
        });
    }
    for net in &plan.networks {
        if existing.networks.contains(&net.name) {
            continue;
        }
        if net.external {
            return Err(error(crate::tr!(
                "외부 네트워크 {}이(가) 없습니다. 먼저 만들어 주세요.",
                "External network {} doesn't exist. Create it first.",
                net.name
            )));
        }
        steps.push(Step {
            kind: StepKind::CreateNetwork,
            target: net.name.clone(),
            args: net.create_args.clone(),
        });
    }
    for vol in &plan.volumes {
        if existing.volumes.contains(&vol.name) {
            continue;
        }
        if vol.external {
            return Err(error(crate::tr!(
                "외부 볼륨 {}이(가) 없습니다. 먼저 만들어 주세요.",
                "External volume {} doesn't exist. Create it first.",
                vol.name
            )));
        }
        steps.push(Step {
            kind: StepKind::CreateVolume,
            target: vol.name.clone(),
            args: vol.create_args.clone(),
        });
    }
    let mut waited: HashSet<(String, bool)> = HashSet::new();
    for svc in &plan.services {
        // 기다릴 서비스가 있으면 이 서비스를 시작하기 전에 기다린다(같은 대기는 한 번만).
        for (dep, wait) in &svc.waits {
            let Some(dep_plan) = plan.services.iter().find(|s| &s.service == dep) else {
                continue;
            };
            if !waited.insert((dep.clone(), *wait == Wait::Healthy)) {
                continue;
            }
            steps.push(Step {
                kind: match wait {
                    Wait::Healthy => StepKind::WaitHealthy,
                    Wait::Completed => StepKind::WaitCompleted,
                },
                target: dep.clone(),
                // [컨테이너, 기다릴 초]. wslc 명령이 아니라 앱이 목록을 보며 기다린다.
                args: vec![
                    dep_plan.container.clone(),
                    wait_timeout_secs(&dep_plan.run_args).to_string(),
                ],
            });
        }
        let found = existing.containers.get(&svc.container);
        // 다시 빌드한 서비스는 있던 컨테이너를 지우고 새 이미지로 만든다(이 프로젝트의 것일 때만).
        let recreate = rebuilt.contains(&svc.service)
            && found.is_some_and(|f| {
                f.project.as_deref() == Some(plan.project.as_str())
                    && f.service.as_deref() == Some(svc.service.as_str())
            });
        if recreate {
            if found.is_some_and(|f| f.running) {
                steps.push(Step {
                    kind: StepKind::Stop,
                    target: svc.service.clone(),
                    args: vec!["stop".into(), svc.container.clone()],
                });
            }
            steps.push(Step {
                kind: StepKind::Remove,
                target: svc.service.clone(),
                args: vec!["remove".into(), svc.container.clone()],
            });
        }
        let found = if recreate { None } else { found };
        let connected: &[String] = match found {
            Some(found) => {
                // 같은 이름이 다른 프로젝트(또는 Compose 밖)의 것이면 건드리지 않고 멈춘다.
                if found.project.as_deref() != Some(plan.project.as_str())
                    || found.service.as_deref() != Some(svc.service.as_str())
                {
                    return Err(error(crate::tr!(
                        "같은 이름의 컨테이너 {}이(가) 이미 있지만 이 프로젝트의 {} 서비스가 아닙니다. 그 컨테이너를 지우거나 container_name을 바꿔 주세요.",
                        "A container named {} already exists but isn't this project's {} service. Remove it or change container_name.",
                        svc.container,
                        svc.service
                    )));
                }
                steps.push(if found.running {
                    Step {
                        kind: StepKind::Skip,
                        target: svc.service.clone(),
                        args: Vec::new(),
                    }
                } else {
                    Step {
                        kind: StepKind::Start,
                        target: svc.service.clone(),
                        args: vec!["start".into(), svc.container.clone()],
                    }
                });
                &found.networks
            }
            None => {
                steps.push(Step {
                    kind: StepKind::Run,
                    target: svc.service.clone(),
                    args: svc.run_args.clone(),
                });
                &[]
            }
        };
        // 두 번째부터의 네트워크는 붙어 있지 않을 때만 연결한다(지난번 연결이 실패했어도 다시 시도).
        for c in &svc.connect_args {
            // `network connect <네트워크> <컨테이너>`: 끝에서 두 번째가 네트워크다.
            let Some(network) = c.iter().rev().nth(1) else {
                continue;
            };
            if connected.iter().any(|n| n == network) {
                continue;
            }
            steps.push(Step {
                kind: StepKind::Connect,
                target: svc.service.clone(),
                args: c.clone(),
            });
        }
    }
    Ok(steps)
}

/// 내릴 컨테이너 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownContainer {
    pub name: String,
    pub running: bool,
    /// 서비스 이름과 그 서비스가 기대는 서비스들(라벨에서).
    pub service: String,
    pub depends_on: Vec<String>,
}

impl DownContainer {
    /// 목록의 컨테이너에서 만든다(Compose 라벨을 읽는다).
    pub fn from_container(c: &crate::Container) -> Self {
        let labels = c.labels_map();
        Self {
            name: c.names.clone(),
            running: c.is_running(),
            service: labels.get(LABEL_SERVICE).cloned().unwrap_or_default(),
            // JSON 배열(`["db","cache"]`). 옛 꼴(쉼표)도 읽는다.
            depends_on: labels
                .get(LABEL_DEPENDS_ON)
                .map(|d| {
                    serde_json::from_str::<Vec<String>>(d).unwrap_or_else(|_| {
                        d.split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                })
                .unwrap_or_default(),
        }
    }
}

/// 프로젝트를 내리는 단계: 다른 서비스가 기대는 것은 나중에 멈추고 지운 뒤(Compose와 같은 순서),
/// 프로젝트 네트워크를 지운다. 이름 있는 볼륨(데이터)은 남긴다. `remove_anonymous_volumes`면
/// 컨테이너가 만든 익명 볼륨도 함께 지운다(`remove --volumes`).
pub fn down_steps(
    containers: &[DownContainer],
    networks: &[String],
    remove_anonymous_volumes: bool,
) -> Vec<Step> {
    // 남은 것 중 아무도 기대지 않는 것부터.
    let mut left: Vec<&DownContainer> = containers.iter().collect();
    let mut ordered = Vec::new();
    while !left.is_empty() {
        let needed: HashSet<&str> = left
            .iter()
            .flat_map(|c| c.depends_on.iter().map(String::as_str))
            .collect();
        let (free, rest): (Vec<_>, Vec<_>) = left
            .into_iter()
            .partition(|c| c.service.is_empty() || !needed.contains(c.service.as_str()));
        if free.is_empty() {
            // 순환이면 남은 순서대로.
            ordered.extend(rest);
            break;
        }
        ordered.extend(free);
        left = rest;
    }
    let mut steps = Vec::new();
    for c in ordered {
        if c.running {
            steps.push(Step {
                kind: StepKind::Stop,
                target: c.name.clone(),
                args: vec!["stop".into(), c.name.clone()],
            });
        }
        let mut args = vec!["remove".to_string()];
        if remove_anonymous_volumes {
            args.push("--volumes".into());
        }
        args.push(c.name.clone());
        steps.push(Step {
            kind: StepKind::Remove,
            target: c.name.clone(),
            args,
        });
    }
    for net in networks {
        steps.push(Step {
            kind: StepKind::RemoveNetwork,
            target: net.clone(),
            args: vec!["network".into(), "remove".into(), net.clone()],
        });
    }
    steps
}
/// 묶음을 다시 시작하는 단계: 기대는 서비스부터(내리기의 반대 순서) 하나씩 `restart`.
pub fn restart_steps(containers: &[DownContainer]) -> Vec<Step> {
    let mut steps: Vec<Step> = down_steps(containers, &[], false)
        .into_iter()
        .filter(|s| s.kind == StepKind::Remove)
        .map(|s| Step {
            kind: StepKind::Restart,
            args: vec!["restart".into(), s.target.clone()],
            target: s.target,
        })
        .collect();
    steps.reverse();
    steps
}

/// 기다리기 단계의 한 번 확인 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitCheck {
    Ready,
    /// 아직. 지금 상태(화면에 보일 짧은 글, 예: "starting").
    NotYet(String),
    Failed(String),
}

/// 상태 검사 결과가 이만큼 비어 있으면 검사가 없다고 본다. wslc는 검사가 있으면 시작하자마자
/// `starting`을 알린다(3.0.5에서 확인).
pub const NO_HEALTH_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// 컨테이너 목록으로 기다리기 조건을 한 번 확인한다. healthy 대기는 비정상이 되거나 멈추면, 완료
/// 대기는 0이 아닌 코드로 끝나면 바로 실패한다. 한도(timeout)는 부르는 쪽이 본다.
pub fn check_wait(
    list: &[crate::Container],
    container: &str,
    wait: Wait,
    elapsed: std::time::Duration,
) -> WaitCheck {
    let Some(c) = list.iter().find(|c| c.names == container) else {
        return WaitCheck::Failed(crate::tr!(
            "{container} 컨테이너가 없습니다.",
            "Container {container} doesn't exist."
        ));
    };
    match wait {
        Wait::Healthy => match c.health() {
            Some(crate::ContainerHealth::Healthy) => WaitCheck::Ready,
            Some(crate::ContainerHealth::Unhealthy) => WaitCheck::Failed(crate::tr!(
                "{container}이(가) 비정상(unhealthy)이 되었습니다.",
                "{container} became unhealthy."
            )),
            _ if !c.is_running() => WaitCheck::Failed(crate::tr!(
                "{container}이(가) 정상(healthy)이 되기 전에 멈췄습니다.",
                "{container} stopped before it became healthy."
            )),
            None if elapsed >= NO_HEALTH_GRACE => WaitCheck::Failed(crate::tr!(
                "{container}에 상태 검사가 없어 정상(healthy)이 될 수 없습니다.",
                "{container} has no health check, so it can't become healthy."
            )),
            _ => WaitCheck::NotYet(if c.health_status.is_empty() {
                c.state.clone()
            } else {
                c.health_status.clone()
            }),
        },
        Wait::Completed => {
            if c.is_running() || c.state.eq_ignore_ascii_case("created") {
                return WaitCheck::NotYet(c.state.clone());
            }
            match exit_code(&c.status) {
                Some(0) => WaitCheck::Ready,
                Some(code) => WaitCheck::Failed(crate::tr!(
                    "{container}이(가) 코드 {code}로 끝났습니다.",
                    "{container} exited with code {code}."
                )),
                None => WaitCheck::Failed(crate::tr!(
                    "{container}의 종료 코드를 알 수 없습니다({}).",
                    "Couldn't read the exit code of {container} ({}).",
                    c.status
                )),
            }
        }
    }
}

/// 기다리기 한도(초): 상태 검사 설정으로 셈한다. start_period + (interval + timeout) × (retries + 1)에
/// 여유 30초. 짧은 설정이어도 5분은 기다린다. 값이 없으면 Docker 기본값(30s, 30s, 3, 0s).
pub fn wait_timeout_secs(run_args: &[String]) -> u64 {
    // 깃발 바로 뒤의 값.
    let raw = |flag: &str| {
        run_args.windows(2).find_map(|w| match w {
            [f, value] if f == flag => Some(value.as_str()),
            _ => None,
        })
    };
    let value = |flag: &str| raw(flag).and_then(parse_duration_secs);
    let interval = value("--health-interval").unwrap_or(30);
    let timeout = value("--health-timeout").unwrap_or(30);
    let start = value("--health-start-period").unwrap_or(0);
    let retries = raw("--health-retries")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(3);
    (start + (interval + timeout) * (retries + 1) + 30).max(300)
}

/// Exited (0) 2 seconds ago → 0.
pub fn exit_code(status: &str) -> Option<i32> {
    let start = status.find('(')? + 1;
    let end = start + status[start..].find(')')?;
    status[start..end].trim().parse().ok()
}

/// 단계 인자로 허용하는 wslc 명령. [crate::Backend::compose_step]이 이것만 실행한다.
pub fn allowed_step(args: &[String]) -> bool {
    match args {
        [cmd, ..]
            if cmd == "run"
                || cmd == "start"
                || cmd == "stop"
                || cmd == "remove"
                || cmd == "restart" =>
        {
            true
        }
        [a, b, ..] if a == "network" && (b == "create" || b == "connect" || b == "remove") => true,
        [a, b, ..] if a == "volume" && b == "create" => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 문서의 예시 파일은 경고 없이 읽혀야 한다(docs/compose-examples).
    #[test]
    fn documented_examples_load_without_warnings() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/compose-examples");
        let env = vars(&[("POSTGRES_PASSWORD", "example")]);
        for file in ["postgres.yaml", "web-db.yaml", "redis.yaml"] {
            let plan = load(&dir.join(file), &env).unwrap_or_else(|e| panic!("{file}: {}", e.0));
            assert!(plan.warnings.is_empty(), "{file}: {:?}", plan.warnings);
            assert!(!plan.services.is_empty(), "{file}");
        }
        let options = LoadOptions {
            profiles: Some(vec!["tools".into()]),
            ..Default::default()
        };
        let plan = load_with(&dir.join("web-db.yaml"), &env, &options).unwrap();
        assert_eq!(plan.services.len(), 3);
    }

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn plan(text: &str) -> ComposePlan {
        parse(
            text,
            Path::new(r"F:\work\shop\compose.yaml"),
            Path::new(r"F:\work\shop"),
            &vars(&[("TAG", "16"), ("PASS", "s3cret"), ("FROM_ENV", "v")]),
        )
        .unwrap()
    }

    const SAMPLE: &str = r#"
x-common: &common
  restart: unless-stopped
  labels:
    team: web

services:
  web:
    <<: *common
    image: nginx:${TAG:-latest}
    ports: ["8080:80", "127.0.0.1:8443:443/tcp"]
    volumes:
      - ./site:/usr/share/nginx/html:ro
      - logs:/var/log/nginx
    depends_on:
      db:
        condition: service_healthy
    networks: [front, back]
    environment:
      MODE: prod
      EMPTY:
  db:
    image: postgres:${TAG}-alpine
    environment:
      - POSTGRES_PASSWORD=${PASS}
    volumes:
      - data:/var/lib/postgresql/data
    networks:
      back:
        aliases: [database]
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U postgres"]
      interval: 5s
      retries: 5
    command: postgres -c 'max_connections=50'

volumes:
  data:
  logs:
    name: shop-logs

networks:
  front:
  back:
    internal: true
"#;

    #[test]
    fn plans_services_in_dependency_order_with_compose_labels() {
        let p = plan(SAMPLE);
        assert_eq!(p.project, "shop");
        let names: Vec<_> = p.services.iter().map(|s| s.service.as_str()).collect();
        assert_eq!(names, ["db", "web"]);
        let web = &p.services[1];
        assert_eq!(web.container, "shop-web-1");
        assert_eq!(web.image, "nginx:16");
        let a = &web.run_args;
        assert!(a
            .windows(2)
            .any(|w| w == ["--label", "com.docker.compose.project=shop"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["--label", "com.docker.compose.service=web"]));
        assert!(
            a.windows(2).any(|w| w == ["--label", "team=web"]),
            "병합 키"
        );
        // wslc는 unless-stopped를 받지 않아 always로 바꾸고 알린다.
        assert!(a.windows(2).any(|w| w == ["--restart", "always"]));
        assert!(p.warnings.iter().any(|w| w.contains("unless-stopped")));
        assert!(a
            .windows(2)
            .any(|w| w == ["--publish", "127.0.0.1:8443:443/tcp"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["--volume", r"F:\work\shop\site:/usr/share/nginx/html:ro"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["--volume", "shop-logs:/var/log/nginx"]));
        assert!(a.windows(2).any(|w| w == ["--env", "MODE=prod"]));
        assert!(
            !a.iter().any(|x| x.starts_with("EMPTY")),
            "값 없는 변수는 빼고 넘긴다"
        );
        // 첫 네트워크는 run에서, 다음 것은 connect로. 서비스 이름이 별칭.
        assert!(a.windows(2).any(|w| w == ["--network", "shop_front"]));
        assert!(a.windows(2).any(|w| w == ["--network-alias", "web"]));
        assert_eq!(
            web.connect_args,
            [vec![
                "network",
                "connect",
                "--network-alias",
                "web",
                "shop_back",
                "shop-web-1"
            ]]
        );
        assert_eq!(a.last().unwrap(), "nginx:16");
    }

    #[test]
    fn db_service_details() {
        let p = plan(SAMPLE);
        let db = &p.services[0];
        let a = &db.run_args;
        assert!(a
            .windows(2)
            .any(|w| w == ["--env", "POSTGRES_PASSWORD=s3cret"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["--volume", "shop_data:/var/lib/postgresql/data"]));
        assert!(a.windows(2).any(|w| w == ["--network-alias", "database"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["--health-cmd", "pg_isready -U postgres"]));
        assert!(a.windows(2).any(|w| w == ["--health-interval", "5s"]));
        // 명령은 셸처럼 나눈다.
        let tail: Vec<_> = a
            .iter()
            .skip_while(|x| *x != "postgres:16-alpine")
            .collect();
        assert_eq!(
            tail,
            ["postgres:16-alpine", "postgres", "-c", "max_connections=50"]
        );
    }

    #[test]
    fn networks_and_volumes_are_planned() {
        let p = plan(SAMPLE);
        let nets: Vec<_> = p.networks.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(
            nets,
            ["shop_front", "shop_back"],
            "기본 네트워크는 쓰는 서비스가 없어 만들지 않는다"
        );
        assert!(p.networks[1]
            .create_args
            .contains(&"--internal".to_string()));
        let vols: Vec<_> = p.volumes.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(vols, ["shop_data", "shop-logs"]);
        assert!(p.volumes[0]
            .create_args
            .windows(2)
            .any(|w| w == ["--label", "com.docker.compose.project=shop"]));
    }

    #[test]
    fn default_network_and_unsupported_keys() {
        let p = plan(
            "name: My App\nservices:\n  a:\n    image: busybox\n    privileged: true\n    build: .\n  b:\n    image: busybox\n    profiles: [debug]\n",
        );
        assert_eq!(p.project, "myapp");
        assert_eq!(p.networks[0].name, "myapp_default");
        assert_eq!(p.services.len(), 1, "프로필 서비스는 건너뜀");
        assert!(p.warnings.iter().any(|w| w.contains("privileged")));
        // build는 이제 지원한다(경고 없음).
        assert!(!p.warnings.iter().any(|w| w.contains("build")));
    }

    #[test]
    fn errors_are_explained() {
        let bad = |t: &str| {
            parse(
                t,
                Path::new(r"F:\x\c.yml"),
                Path::new(r"F:\x"),
                &HashMap::new(),
            )
            .unwrap_err()
        };
        assert!(bad("services:\n  a:\n    command: x\n").0.contains("image"));
        assert!(
            bad("services:\n  a:\n    build: https://github.com/x/y.git\n")
                .0
                .contains("build")
        );
        assert!(bad("services:\n  a:\n    image: x\n    depends_on: [b]\n")
            .0
            .contains("b"));
        assert!(bad(
            "services:\n  a:\n    image: x\n    depends_on: [b]\n  b:\n    image: x\n    depends_on: [a]\n"
        )
        .0
        .contains("depends_on"));
        assert!(
            bad("services:\n  a:\n    image: x\n    volumes: [nope:/d]\n")
                .0
                .contains("nope")
        );
        assert!(bad("services: [").0.contains("YAML"));
        assert!(bad("services:\n  a:\n    image: ${REQ:?set it}\n")
            .0
            .contains("REQ"));
    }

    #[test]
    fn interpolation_forms() {
        let v = vars(&[("A", "1"), ("E", "")]);
        let mut m = Vec::new();
        assert_eq!(interpolate("x$A-${A}", &v, &mut m).unwrap(), "x1-1");
        assert_eq!(
            interpolate("${E:-d}|${E-d}|${N-d}", &v, &mut m).unwrap(),
            "d||d"
        );
        assert_eq!(
            interpolate("${A:+set}|${N:+set}", &v, &mut m).unwrap(),
            "set|"
        );
        assert_eq!(interpolate("$$HOME ${N}", &v, &mut m).unwrap(), "$HOME ");
        assert_eq!(m, ["N"]);
    }

    #[test]
    fn dotenv_and_paths() {
        let env = parse_dotenv("# c\nA=1\nexport B=\"two words\"\nC='x' \nD=v # note\n");
        assert_eq!(env["A"], "1");
        assert_eq!(env["B"], "two words");
        assert_eq!(env["C"], "x");
        assert_eq!(env["D"], "v");
        assert_eq!(
            split_volume(r"C:\data:/data:ro"),
            [r"C:\data", "/data", "ro"]
        );
        assert_eq!(
            resolve_host_path(Path::new(r"F:\a\b"), "../c/./d"),
            r"F:\a\c\d"
        );
        assert_eq!(parse_duration_secs("1m30s"), Some(90));
        assert_eq!(parse_duration_secs("500ms"), Some(1));
        assert_eq!(parse_duration_secs("10"), Some(10));
        assert_eq!(parse_duration_secs("abc"), None);
    }

    #[test]
    fn up_steps_reuse_what_exists() {
        let p = plan(SAMPLE);
        let mut existing = Existing::default();
        existing.networks.insert("shop_front".into());
        existing.volumes.insert("shop_data".into());
        let mine = |svc: &str, running: bool, nets: &[&str]| ExistingContainer {
            running,
            project: Some("shop".into()),
            service: Some(svc.into()),
            networks: nets.iter().map(|n| n.to_string()).collect(),
        };
        existing
            .containers
            .insert("shop-db-1".into(), mine("db", true, &["shop_back"]));
        let steps = up_steps(&p, &existing, UpOptions::default()).unwrap();
        let kinds: Vec<_> = steps.iter().map(|s| (&s.kind, s.target.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (&StepKind::CreateNetwork, "shop_back"),
                (&StepKind::CreateVolume, "shop-logs"),
                (&StepKind::Skip, "db"),
                // 이미 떠 있어도 healthy 조건은 확인하고 넘어간다.
                (&StepKind::WaitHealthy, "db"),
                (&StepKind::Run, "web"),
                (&StepKind::Connect, "web"),
            ]
        );
        assert!(steps.iter().all(|s| s.args.is_empty()
                // 대기 단계는 wslc 명령이 아니라 앱이 직접 상태를 살핀다.
                || matches!(s.kind, StepKind::WaitHealthy | StepKind::WaitCompleted)
                || allowed_step(&s.args)));
        // 멈춰 있으면 시작만. 두 번째 네트워크가 안 붙어 있으면(지난 연결 실패) 다시 연결한다.
        existing
            .containers
            .insert("shop-web-1".into(), mine("web", false, &["shop_front"]));
        let steps = up_steps(&p, &existing, UpOptions::default()).unwrap();
        let tail: Vec<_> = steps
            .iter()
            .rev()
            .take(2)
            .map(|s| s.args.join(" "))
            .collect();
        assert_eq!(
            tail,
            [
                "network connect --network-alias web shop_back shop-web-1",
                "start shop-web-1"
            ]
        );
        existing.containers.insert(
            "shop-web-1".into(),
            mine("web", true, &["shop_front", "shop_back"]),
        );
        let steps = up_steps(&p, &existing, UpOptions::default()).unwrap();
        assert_eq!(steps.last().unwrap().kind, StepKind::Skip);

        // 같은 이름이 다른 프로젝트 것이면 멈춘다.
        let mut other = mine("db", true, &[]);
        other.project = Some("elsewhere".into());
        existing.containers.insert("shop-db-1".into(), other);
        let err = up_steps(&p, &existing, UpOptions::default()).unwrap_err();
        assert!(err.0.contains("shop-db-1"), "{}", err.0);
    }

    #[test]
    fn review_fixes_for_translation() {
        let p = plan(
            "services:\n  a:\n    image: busybox\n    entrypoint: \"\"\n    environment: [FROM_ENV, NOT_SET]\n    healthcheck:\n      test: [\"CMD\", \"sh\", \"-c\", \"curl -f http://x || exit 1\"]\n    read_only: true\n    volumes: [/var/run/docker.sock:/var/run/docker.sock]\n    depends_on: [b, c]\n  b:\n    image: busybox\n  c:\n    image: busybox\n",
        );
        let a = p.services.iter().find(|s| s.service == "a").unwrap();
        let args = &a.run_args;
        assert!(
            args.windows(2).any(|w| w == ["--entrypoint", ""]),
            "진입점 지우기"
        );
        assert!(
            !args.iter().any(|x| x.starts_with("NOT_SET")),
            "값 없는 변수는 뺀다"
        );
        assert!(args
            .windows(2)
            .any(|w| w == ["--health-cmd", "sh -c 'curl -f http://x || exit 1'"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--volume", "/var/run/docker.sock:/var/run/docker.sock"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--label", r#"com.docker.compose.depends_on=["b","c"]"#]));
        assert!(p.warnings.iter().any(|w| w.contains("read_only")));
        assert!(p.warnings.iter().any(|w| w.contains("docker.sock")));
        // 라벨로 남긴 의존 목록을 다시 읽는다(목록 출력은 라벨을 쉼표로 잇는다).
        let label =
            format!(r#"{LABEL_SERVICE}=a,{LABEL_DEPENDS_ON}=["b","c"],{LABEL_PROJECT}=shop"#);
        let c = crate::Container {
            names: "shop-a-1".into(),
            labels: label,
            ..Default::default()
        };
        assert_eq!(DownContainer::from_container(&c).depends_on, ["b", "c"]);
        // 쉼표가 든 경로는 감싸 두었다가 되돌린다.
        let encoded = encode_label_value(r"F:\a,b\compose.yaml");
        let labels = crate::parse_labels(&format!("{LABEL_CONFIG_FILES}={encoded},x=y"));
        assert_eq!(
            label_value(&labels[LABEL_CONFIG_FILES]),
            r"F:\a,b\compose.yaml"
        );
        // 옵션처럼 보이는 이름은 받지 않는다.
        let bad = parse(
            "services:\n  a:\n    image: \"--privileged\"\n",
            Path::new(r"F:\p\c.yml"),
            Path::new(r"F:\p"),
            &HashMap::new(),
        );
        assert!(bad.is_err());
        let mut m = Vec::new();
        assert_eq!(
            interpolate("${A:-${B}}x", &vars(&[("B", "b")]), &mut m).unwrap(),
            "bx"
        );
    }

    #[test]
    fn external_resources_must_exist() {
        let p = parse(
            "services:\n  a:\n    image: x\n    networks: [ext]\nnetworks:\n  ext:\n    external: true\n",
            Path::new(r"F:\p\c.yml"),
            Path::new(r"F:\p"),
            &HashMap::new(),
        )
        .unwrap();
        assert!(up_steps(&p, &Existing::default(), UpOptions::default()).is_err());
        let mut e = Existing::default();
        e.networks.insert("ext".into());
        assert!(up_steps(&p, &e, UpOptions::default()).is_ok());
    }

    #[test]
    fn down_stops_dependents_first_then_removes_networks() {
        let c = |name: &str, svc: &str, running: bool, deps: &[&str]| DownContainer {
            name: name.into(),
            running,
            service: svc.into(),
            depends_on: deps.iter().map(|d| d.to_string()).collect(),
        };
        // 목록 순서가 db 먼저여도 web(db에 기댐)을 먼저 내린다.
        let steps = down_steps(
            &[
                c("p-db-1", "db", true, &[]),
                c("p-web-1", "web", false, &["db"]),
            ],
            &["p_default".into()],
            false,
        );
        let args: Vec<_> = steps.iter().map(|s| s.args.join(" ")).collect();
        assert_eq!(
            args,
            [
                "remove p-web-1",
                "stop p-db-1",
                "remove p-db-1",
                "network remove p_default"
            ]
        );
        assert!(steps.iter().all(|s| allowed_step(&s.args)));
        let steps = down_steps(&[c("x", "", false, &[])], &[], true);
        assert_eq!(steps[0].args, ["remove", "--volumes", "x"]);
        assert!(!allowed_step(&["exec".into(), "x".into()]));
        assert!(!allowed_step(&["volume".into(), "remove".into()]));
    }

    #[test]
    fn restart_goes_dependencies_first() {
        let c = |name: &str, svc: &str, deps: &[&str]| DownContainer {
            name: name.into(),
            running: true,
            service: svc.into(),
            depends_on: deps.iter().map(|d| d.to_string()).collect(),
        };
        let steps = restart_steps(&[c("p-web-1", "web", &["db"]), c("p-db-1", "db", &[])]);
        let args: Vec<_> = steps.iter().map(|s| s.args.join(" ")).collect();
        assert_eq!(args, ["restart p-db-1", "restart p-web-1"]);
        assert!(steps.iter().all(|s| allowed_step(&s.args)));
    }

    #[test]
    fn build_makes_a_form_and_names_the_image() {
        let p = plan(
            "name: shop\nservices:\n  web:\n    build: ./web\n  api:\n    image: shop/api:2\n    build:\n      context: api\n      dockerfile: docker/Dockerfile.prod\n      target: prod\n      args:\n        VERSION: \"2\"\n        PASS:\n        MISSING:\n      ssh: [default]\n",
        );
        let web = p.services.iter().find(|s| s.service == "web").unwrap();
        // image가 없으면 <프로젝트>-<서비스>.
        assert_eq!(web.image, "shop-web");
        let form = web.build.as_ref().unwrap();
        assert_eq!(form.context, r"F:\work\shop\web");
        assert_eq!(form.tag, "shop-web");
        let api = p.services.iter().find(|s| s.service == "api").unwrap();
        let form = api.build.as_ref().unwrap();
        assert_eq!(form.tag, "shop/api:2");
        // dockerfile은 컨텍스트 기준.
        assert_eq!(form.dockerfile, r"F:\work\shop\api\docker\Dockerfile.prod");
        assert_eq!(form.target, "prod");
        // 값 없는 인자는 변수에서 채우고, 변수에도 없으면 넘기지 않는다.
        assert_eq!(form.build_args, "VERSION=2\nPASS=s3cret");
        assert!(p.warnings.iter().any(|w| w.contains("ssh")));
    }

    #[test]
    fn build_steps_come_first_and_only_when_needed() {
        let p = plan(
            "name: shop\nservices:\n  web:\n    build: .\n  worker:\n    image: shop-web\n    build: .\n  db:\n    image: postgres\n",
        );
        let kinds = |steps: &[Step]| -> Vec<String> {
            steps
                .iter()
                .filter(|s| s.kind != StepKind::CreateNetwork)
                .map(|s| format!("{:?} {}", s.kind, s.target))
                .collect()
        };
        // 이미지가 없으면 먼저 빌드한다. 같은 이미지는 한 번만.
        let steps = up_steps(&p, &Existing::default(), UpOptions::default()).unwrap();
        assert_eq!(kinds(&steps)[0], "Build web");
        assert_eq!(
            steps.iter().filter(|s| s.kind == StepKind::Build).count(),
            1
        );
        assert_eq!(steps[0].args[0], "build");

        // 이미지가 있고 컨테이너가 실행 중이면 빌드하지 않는다.
        let running = ExistingContainer {
            running: true,
            project: Some("shop".into()),
            service: Some("web".into()),
            networks: vec!["shop_default".into()],
        };
        let mut e = Existing {
            networks: ["shop_default".to_string()].into(),
            images: [image_key("shop-web")].into(),
            ..Default::default()
        };
        e.containers.insert("shop-web-1".into(), running);
        let steps = up_steps(&p, &e, UpOptions::default()).unwrap();
        assert!(!steps.iter().any(|s| s.kind == StepKind::Build));
        assert!(kinds(&steps).contains(&"Skip web".to_string()));

        // 다시 빌드를 고르면 빌드하고, 있던 컨테이너는 멈추고 지운 뒤 새로 만든다.
        let steps = up_steps(&p, &e, UpOptions { rebuild: true }).unwrap();
        let k = kinds(&steps);
        assert_eq!(k[0], "Build web");
        let at = |s: &str| k.iter().position(|x| x == s).unwrap();
        assert!(
            at("Stop web") < at("Remove web") && at("Remove web") < at("Run web"),
            "{k:?}"
        );
        // build가 없는 서비스(db)는 다시 만들지 않는다.
        assert!(!k.iter().any(|x| x == "Remove db"));
    }

    #[test]
    fn build_details_from_review() {
        // pull_policy: build는 --pull로 넘기지 않고 늘 빌드한다. if_not_present는 missing.
        let p = plan(
            "name: shop\nservices:\n  web:\n    build: .\n    pull_policy: build\n  db:\n    image: postgres\n    pull_policy: if_not_present\n",
        );
        let web = p.services.iter().find(|s| s.service == "web").unwrap();
        assert!(web.always_build);
        assert!(!web.run_args.iter().any(|a| a == "--pull"));
        let db = p.services.iter().find(|s| s.service == "db").unwrap();
        let at = db.run_args.iter().position(|a| a == "--pull").unwrap();
        assert_eq!(db.run_args[at + 1], "missing");
        let e = Existing {
            images: [image_key("shop-web")].into(),
            ..Default::default()
        };
        let steps = up_steps(&p, &e, UpOptions::default()).unwrap();
        assert_eq!(steps[0].kind, StepKind::Build, "이미지가 있어도 빌드");

        // 빌드 폴더·Dockerfile이 밖이면 미리 보기에 알린다.
        let p = plan(
            "services:\n  a:\n    build:\n      context: ../other\n      dockerfile: ../../secret/Dockerfile\n",
        );
        let notes = &p.services[0].notes;
        assert!(
            notes.iter().any(|n| n.contains("Compose 파일 폴더 밖")),
            "{notes:?}"
        );
        assert!(notes.iter().any(|n| n.contains("Dockerfile")), "{notes:?}");

        // 무시하면 엉뚱한 것을 빌드하는 키와 Linux 경로는 읽기 오류.
        let bad = |t: &str| {
            parse(
                t,
                Path::new(r"F:\x\c.yml"),
                Path::new(r"F:\x"),
                &HashMap::new(),
            )
            .unwrap_err()
        };
        bad("services:\n  a:\n    build:\n      dockerfile_inline: FROM x\n");
        bad("services:\n  a:\n    build: /srv/app\n");

        // 멈춘 컨테이너를 다시 빌드하면 멈추기 없이 지우고 만든다. 다른 프로젝트의 같은 이름은 건드리지 않는다.
        let p = plan("name: shop\nservices:\n  web:\n    build: .\n");
        let mut e = Existing::default();
        e.containers.insert(
            "shop-web-1".into(),
            ExistingContainer {
                running: false,
                project: Some("shop".into()),
                service: Some("web".into()),
                networks: Vec::new(),
            },
        );
        let steps = up_steps(&p, &e, UpOptions { rebuild: true }).unwrap();
        assert!(!steps.iter().any(|s| s.kind == StepKind::Stop));
        assert!(steps.iter().any(|s| s.kind == StepKind::Remove));
        e.containers.get_mut("shop-web-1").unwrap().project = Some("other".into());
        assert!(up_steps(&p, &e, UpOptions { rebuild: true }).is_err());
    }

    #[test]
    fn image_keys_add_latest() {
        assert_eq!(image_key("nginx"), "nginx:latest");
        assert_eq!(image_key("nginx:1.27"), "nginx:1.27");
        assert_eq!(image_key("localhost:5000/app"), "localhost:5000/app:latest");
        assert_eq!(image_key("app@sha256:abc"), "app@sha256:abc");
        assert_eq!(image_key("docker.io/library/nginx"), "nginx:latest");
        assert_eq!(image_key("docker.io/me/app:2"), "me/app:2");
    }

    #[test]
    fn healthy_conditions_add_wait_steps() {
        let p = plan(
            "name: shop\nservices:\n  web:\n    image: x\n    depends_on:\n      db:\n        condition: service_healthy\n      init:\n        condition: service_completed_successfully\n      cache:\n        condition: service_started\n  api:\n    image: x\n    depends_on:\n      db:\n        condition: service_healthy\n  db:\n    image: postgres\n    healthcheck:\n      test: [\"CMD\", \"pg_isready\"]\n  init:\n    image: x\n  cache:\n    image: redis\n",
        );
        let web = p.services.iter().find(|s| s.service == "web").unwrap();
        assert_eq!(
            web.waits,
            [
                ("db".to_string(), Wait::Healthy),
                ("init".to_string(), Wait::Completed)
            ]
        );
        assert!(
            p.services
                .iter()
                .find(|s| s.service == "db")
                .unwrap()
                .has_healthcheck
        );
        let steps = up_steps(&p, &Existing::default(), UpOptions::default()).unwrap();
        let kinds: Vec<_> = steps
            .iter()
            .filter(|s| s.kind != StepKind::CreateNetwork)
            .map(|s| format!("{:?} {}", s.kind, s.target))
            .collect();
        // db·init을 먼저 띄우고, web 앞에서 기다린다. 같은 대기(db healthy)는 한 번만.
        let wait_db = kinds.iter().position(|k| k == "WaitHealthy db").unwrap();
        assert_eq!(kinds.iter().filter(|k| *k == "WaitHealthy db").count(), 1);
        assert!(kinds.iter().position(|k| k == "Run db").unwrap() < wait_db);
        let first_waiter = kinds
            .iter()
            .position(|k| k == "Run web" || k == "Run api")
            .unwrap();
        assert!(wait_db < first_waiter);
        assert!(kinds.contains(&"WaitCompleted init".to_string()));
        let wait = steps
            .iter()
            .find(|s| s.kind == StepKind::WaitHealthy)
            .unwrap();
        assert_eq!(wait.args[0], "shop-db-1");
    }

    #[test]
    fn waiting_for_a_service_without_healthcheck_warns() {
        let p = plan(
            "services:\n  web:\n    image: x\n    depends_on:\n      db:\n        condition: service_healthy\n  db:\n    image: x\n",
        );
        assert!(
            p.warnings.iter().any(|w| w.contains("healthcheck")),
            "{:?}",
            p.warnings
        );
    }

    #[test]
    fn restart_policies_follow_what_wslc_accepts() {
        let text = "services:\n  a:\n    image: x\n    restart: unless-stopped\n  b:\n    image: x\n    restart: on-failure:3\n  c:\n    image: x\n    restart: \"no\"\n  d:\n    image: x\n    restart: sometimes\n";
        let restarts = |full: bool| {
            let p = parse_with(
                text,
                Path::new(r"F:\work\shop\compose.yaml"),
                Path::new(r"F:\work\shop"),
                &vars(&[]),
                &[],
                full,
            )
            .unwrap();
            let args: Vec<Option<String>> = p
                .services
                .iter()
                .map(|s| {
                    let i = s.run_args.iter().position(|a| a == "--restart")?;
                    s.run_args.get(i + 1).cloned()
                })
                .collect();
            (args, p.warnings)
        };
        // 3.1.0부터는 파일에 적힌 그대로 쓰고, 모르는 값만 알린다.
        let (args, warnings) = restarts(true);
        assert_eq!(
            args,
            [
                Some("unless-stopped".to_string()),
                Some("on-failure:3".to_string()),
                None,
                None
            ]
        );
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("sometimes"));
        // 그 전에는 wslc가 거부할 값을 넘기지 않는다.
        let (args, warnings) = restarts(false);
        assert_eq!(args, [Some("always".to_string()), None, None, None]);
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn profiles_are_listed_and_can_be_turned_on() {
        let text = "services:\n  web:\n    image: x\n  debug:\n    image: x\n    profiles: [tools]\n  admin:\n    image: x\n    profiles: [tools, ops]\n";
        let off = plan(text);
        let names: Vec<_> = off.services.iter().map(|s| s.service.as_str()).collect();
        assert_eq!(names, ["web"]);
        assert_eq!(off.profiles["tools"], ["debug", "admin"]);
        assert_eq!(off.profiles["ops"], ["admin"]);
        assert!(off.active_profiles.is_empty());
        let on = parse_with(
            text,
            Path::new(r"F:\work\shop\compose.yaml"),
            Path::new(r"F:\work\shop"),
            &vars(&[]),
            &["ops".into(), "nope".into()],
            false,
        )
        .unwrap();
        let names: Vec<_> = on.services.iter().map(|s| s.service.as_str()).collect();
        assert_eq!(names, ["admin", "web"]);
        assert_eq!(on.active_profiles, ["ops"]);
        assert_eq!(
            on.services
                .iter()
                .find(|s| s.service == "admin")
                .unwrap()
                .profiles,
            ["tools", "ops"]
        );
    }

    #[test]
    fn a_dependency_in_an_off_profile_is_brought_up_with_a_warning() {
        let p = plan(
            "services:\n  web:\n    image: x\n    depends_on: [debug]\n  debug:\n    image: x\n    profiles: [tools]\n",
        );
        let names: Vec<_> = p.services.iter().map(|s| s.service.as_str()).collect();
        assert_eq!(names, ["debug", "web"]);
        assert!(
            p.warnings.iter().any(|w| w.contains("tools")),
            "{:?}",
            p.warnings
        );
        assert!(p.active_profiles.is_empty(), "프로필 전체를 켜지는 않는다");
    }

    #[test]
    fn optional_dependencies_that_are_not_brought_up_are_dropped() {
        let p = plan(
            "services:\n  web:\n    image: x\n    depends_on:\n      debug:\n        condition: service_healthy\n        required: false\n      gone:\n        required: false\n  debug:\n    image: x\n    profiles: [tools]\n",
        );
        let web = &p.services[0];
        assert_eq!(p.services.len(), 1);
        assert!(web.depends_on.is_empty() && web.waits.is_empty());
    }

    #[test]
    fn unknown_conditions_warn_and_keep_the_order() {
        let p = plan(
            "services:\n  web:\n    image: x\n    depends_on:\n      db:\n        condition: service_healty\n  db:\n    image: x\n",
        );
        assert!(p.warnings.iter().any(|w| w.contains("service_healty")));
        let web = p.services.iter().find(|s| s.service == "web").unwrap();
        assert_eq!(web.depends_on, ["db"]);
        assert!(web.waits.is_empty());
    }

    #[test]
    fn compose_profiles_variable_turns_profiles_on() {
        let dir = std::env::temp_dir().join(format!("wslc-core-profiles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("compose.yaml");
        std::fs::write(
            &file,
            "services:\n  web:\n    image: x\n  debug:\n    image: x\n    profiles: [tools]\n",
        )
        .unwrap();
        std::fs::write(dir.join(".env"), "COMPOSE_PROFILES=tools\n").unwrap();
        let p = load(&file, &HashMap::new()).unwrap();
        assert_eq!(p.active_profiles, ["tools"]);
        assert_eq!(p.services.len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 앱이 읽지 않는 키도 `docker compose`는 적용한다. 그때는 "무시합니다"라고 하면 안 된다.
    #[test]
    fn docker_notices_say_the_left_out_keys_are_applied() {
        let p = plan(
            "secrets:\n  s:\n    file: ./s\nconfigs: {}\nservices:\n  a:\n    image: x\n    read_only: true\n    pull_policy: daily\n    restart: unless-stopped\n    security_opt: [no-new-privileges:true]\n    build:\n      context: .\n      cache_from: [y]\n",
        );
        let count = |list: &[String], key: &str, end: &str| {
            list.iter()
                .filter(|w| w.contains(key) && w.ends_with(end))
                .count()
        };
        for key in [
            "secrets",
            "configs",
            "read_only",
            "daily",
            "cache_from",
            "security_opt",
        ] {
            assert_eq!(count(&p.warnings, key, "무시합니다."), 1, "{key}");
            assert_eq!(count(&p.docker.warnings, key, "적용합니다."), 1, "{key}");
        }
        assert!(!p.docker.warnings.iter().any(|w| w.contains("무시")));
        // wslc 버전 때문에 바꾸는 재시작 정책은 Docker Compose에는 해당하지 않는다.
        assert!(p.warnings.iter().any(|w| w.contains("unless-stopped")));
        assert!(!p
            .docker
            .warnings
            .iter()
            .any(|w| w.contains("unless-stopped")));
        assert!(p.docker.widening.is_empty(), "{:?}", p.docker.widening);
    }

    #[test]
    fn docker_notices_name_the_settings_that_widen_access() {
        let p = plan(
            r#"
include:
  - extra.yaml
  - path: [b.yaml, c.yaml]
volumes:
  root:
    driver_opts: { type: none, o: bind, device: /srv }
services:
  a:
    image: x
    privileged: true
    cap_add: [SYS_ADMIN, NET_ADMIN]
    devices: ["/dev/kvm:/dev/kvm"]
    pid: host
    ipc: host
    network_mode: host
    security_opt: [seccomp:unconfined]
    extends: { file: base.yaml, service: base }
    volumes: [/etc:/host, "~/keys:/keys", ./data:/data]
    deploy:
      resources:
        reservations:
          devices: [{ capabilities: [gpu] }]
    build:
      context: .
      network: host
      ssh: [default]
  b:
    image: x
    network_mode: service:a
    privileged: false
    ipc: private
    cap_add: []
"#,
        );
        let widening = &p.docker.widening;
        assert!(widening
            .iter()
            .any(|w| w.starts_with("include: extra.yaml, b.yaml, c.yaml (")));
        assert!(widening.contains(&"볼륨 root: driver_opts.device: /srv".to_string()));
        for setting in [
            "privileged: true",
            "cap_add: SYS_ADMIN, NET_ADMIN",
            "devices: /dev/kvm:/dev/kvm",
            "pid: host",
            "ipc: host",
            "network_mode: host",
            "security_opt: seccomp:unconfined",
            "extends",
            "deploy.resources.reservations.devices",
            "build.network: host",
            "build.ssh: default",
            "배포판의 /etc을(를) 컨테이너에 엽니다",
            "배포판의 ~/keys을(를) 컨테이너에 엽니다",
        ] {
            assert!(
                widening.contains(&format!("서비스 a: {setting}")),
                "{setting}: {widening:?}"
            );
        }
        let b: Vec<_> = widening
            .iter()
            .filter(|w| w.starts_with("서비스 b:"))
            .collect();
        assert_eq!(b, ["서비스 b: network_mode: service:a"]);
        // 넓히는 설정은 따로 눈에 띄게 보이므로 보통 알림에는 겹쳐 적지 않는다.
        for key in [
            "privileged",
            "network_mode",
            "extends",
            "'network'",
            "include",
        ] {
            assert!(
                !p.docker
                    .warnings
                    .iter()
                    .any(|w| w.contains(key) && !w.contains("서비스 b의 'privileged'")),
                "{key}: {:?}",
                p.docker.warnings
            );
        }
        // 배포판의 경로는 Windows 폴더로 바꾸지 않고 적힌 그대로.
        let a = p.services.iter().find(|s| s.service == "a").unwrap();
        assert_eq!(a.docker_binds, ["/etc", "~/keys", r"F:\work\shop\data"]);
    }

    #[test]
    fn docker_notices_warn_about_windows_paths_and_profiles_in_dotenv() {
        let p = plan("services:\n  a:\n    image: x\n    volumes: ['F:\\site:/site']\n");
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert_eq!(p.docker.warnings.len(), 1);
        assert!(p.docker.warnings[0].contains(r"F:\site"));

        let dir = std::env::temp_dir().join(format!("wslc-core-dotenv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("compose.yaml");
        std::fs::write(
            &file,
            "services:\n  a:\n    image: x\n  t:\n    image: x\n    profiles: [tools]\n  o:\n    image: x\n    profiles: [ops]\n",
        )
        .unwrap();
        std::fs::write(dir.join(".env"), "COMPOSE_PROFILES=tools\n").unwrap();
        let widening = |profiles: Option<Vec<String>>| {
            let options = LoadOptions {
                profiles,
                ..Default::default()
            };
            load_with(&file, &HashMap::new(), &options)
                .unwrap()
                .docker
                .widening
        };
        assert!(widening(None).is_empty());
        assert!(widening(Some(vec!["ops".into()])).is_empty());
        let off = widening(Some(Vec::new()));
        assert_eq!(off.len(), 1);
        assert!(off[0].contains("tools"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn wait_timeout_follows_the_healthcheck() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(wait_timeout_secs(&[]), 300, "기본값으로도 최소 5분");
        assert_eq!(
            wait_timeout_secs(&args(&[
                "--health-interval",
                "1m",
                "--health-timeout",
                "10s",
                "--health-retries",
                "5",
                "--health-start-period",
                "2m"
            ])),
            120 + 70 * 6 + 30
        );
    }
    #[test]
    fn exit_codes_from_status() {
        assert_eq!(exit_code("Exited (0) 2 seconds ago"), Some(0));
        assert_eq!(exit_code("Exited (137) About a minute ago"), Some(137));
        assert_eq!(exit_code("Up 3 minutes"), None);
    }
}
