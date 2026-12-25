//! 진단 로그.
//!
//! 실행한 명령, 종료 코드, 소요 시간을 파일에 남긴다. 환경 변수 값, 빌드 인자 값,
//! 레지스트리 암호는 기록하지 않는다. 명령의 표준 출력도 기록하지 않는다
//! (`inspect` 결과에 환경 변수 값이 들어 있을 수 있다).
//!
//! [`init`]을 부르지 않으면 아무것도 기록하지 않는다(테스트 기본값).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 이 크기를 넘으면 시작할 때 이전 로그를 `.old.log`로 옮긴다.
const ROTATE_BYTES: u64 = 1024 * 1024;

static LOG: Mutex<Option<File>> = Mutex::new(None);

/// 로그 파일을 연다. 디렉터리가 없으면 만든다.
pub fn init(path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if fs::metadata(path)
        .map(|m| m.len() > ROTATE_BYTES)
        .unwrap_or(false)
    {
        let old = path.with_extension("old.log");
        let _ = fs::remove_file(&old);
        fs::rename(path, &old)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    Ok(())
}

/// 한 줄을 기록한다. 로그가 꺼져 있으면 무시한다.
pub fn write(level: &str, message: &str) {
    let mut guard = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = guard.as_mut() {
        // 한 항목이 여러 줄로 쪼개지지 않게 줄바꿈을 바꾼다.
        let message = message.replace(['\r', '\n'], " ⏎ ");
        let _ = writeln!(
            file,
            "{} {level:<5} {message}",
            timestamp(SystemTime::now())
        );
    }
}

/// 패닉을 진단 로그에 남긴다. 배포 빌드는 콘솔 창이 없어 표준 오류로 나간 패닉 문구가
/// 어디에도 남지 않기 때문이다. 이전 훅(기본: 표준 오류 출력)도 그대로 부른다.
///
/// 백트레이스의 함수 이름은 실행 파일 옆에 PDB가 있을 때만 나온다. 배포본에는 PDB를 넣지 않으므로
/// 주소만 남고, 릴리스마다 보관한 PDB로 나중에 풀어 본다.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(문구 없는 패닉)".into());
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "(위치 모름)".into());
        let thread = std::thread::current()
            .name()
            .unwrap_or("이름 없음")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let mut lines = vec![format!(
            "{} {thread} 스레드, {location}: {message}",
            env!("CARGO_PKG_VERSION")
        )];
        lines.extend(
            backtrace
                .lines()
                .take(PANIC_TRACE_LINES)
                .map(|l| format!("  {}", l.trim_end())),
        );
        write_panic(&lines);
        previous(info);
    }));
}

/// 패닉 백트레이스를 몇 줄까지 남길지.
const PANIC_TRACE_LINES: usize = 80;

/// 패닉 중에는 로그 잠금을 기다리지 않는다. 같은 스레드가 [`write`] 안에서 잠금을 쥔 채
/// 패닉했다면 기다리면 영원히 멈춘다.
fn write_panic(lines: &[String]) {
    let mut guard = match LOG.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return,
    };
    if let Some(file) = guard.as_mut() {
        let now = timestamp(SystemTime::now());
        for (i, line) in lines.iter().enumerate() {
            let level = if i == 0 { "PANIC" } else { "TRACE" };
            let _ = writeln!(
                file,
                "{now} {level:<5} {}",
                line.replace(['\r', '\n'], " ⏎ ")
            );
        }
        let _ = file.flush();
    }
}

pub fn info(message: &str) {
    write("INFO", message);
}

pub fn warn(message: &str) {
    write("WARN", message);
}

/// 명령 실행 결과를 기록한다. `outcome`은 `exit=0`, `exit=1 <메시지 앞부분>` 같은 짧은 문구다.
pub fn command(program: &str, args: &[&str], outcome: &str, elapsed: Duration) {
    let args = redact_args(args).join(" ");
    write(
        "CMD",
        &format!("{program} {args} -> {outcome} ({} ms)", elapsed.as_millis()),
    );
}

/// `--env-file`은 파일 이름만(경로 전체는 사용자 폴더 이름 등을 담는다), `--health-cmd`는 통째로
/// 가린다(`mysqladmin -psecret`처럼 암호가 들어가기 쉽다).
fn mask_flag_value(flag: &str, value: &str) -> String {
    if flag == "--health-cmd" {
        return "***".into();
    }
    let name = value.rsplit(['\\', '/']).next().unwrap_or(value);
    format!("…{name}")
}

/// 민감한 인자 값을 가린다.
///
/// - `-e`, `--env`, `--build-arg`: `KEY=***` (키는 남긴다)
/// - `login`의 `-p`, `--password`: `***`
/// - `--env-file`: 파일 이름만(`…app.env`), `--health-cmd`: `***` (`=` 꼴도)
pub fn redact_args(args: &[&str]) -> Vec<String> {
    const KEY_VALUE_FLAGS: [&str; 3] = ["-e", "--env", "--build-arg"];
    let is_login = args.contains(&"login");
    let mask_value = |value: &str| match value.split_once('=') {
        Some((key, _)) => format!("{key}=***"),
        None => value.to_string(),
    };

    let mut out = Vec::with_capacity(args.len());
    let mut iter = args.iter();
    while let Some(&arg) = iter.next() {
        if KEY_VALUE_FLAGS.contains(&arg) {
            out.push(arg.to_string());
            if let Some(&value) = iter.next() {
                out.push(mask_value(value));
            }
        } else if let Some((flag, value)) = arg.split_once('=').filter(|(flag, _)| {
            KEY_VALUE_FLAGS.contains(flag) || (is_login && *flag == "--password")
        }) {
            if flag == "--password" {
                out.push(format!("{flag}=***"));
            } else {
                out.push(format!("{flag}={}", mask_value(value)));
            }
        } else if arg == "--message" && args.contains(&"commit") {
            // 이미지로 만들 때의 설명(아무 글이나 쓸 수 있다).
            out.push(arg.to_string());
            if iter.next().is_some() {
                out.push("***".into());
            }
        } else if arg == "--env-file" || arg == "--health-cmd" {
            out.push(arg.to_string());
            if let Some(&value) = iter.next() {
                out.push(mask_flag_value(arg, value));
            }
        } else if let Some((flag, value)) = arg
            .split_once('=')
            .filter(|(flag, _)| *flag == "--env-file" || *flag == "--health-cmd")
        {
            out.push(format!("{flag}={}", mask_flag_value(flag, value)));
        } else if is_login && (arg == "-p" || arg == "--password") {
            out.push(arg.to_string());
            if iter.next().is_some() {
                out.push("***".into());
            }
        } else {
            out.push(arg.to_string());
        }
    }
    out
}

/// 남에게 보낼 로그 사본에서 가릴 개인 정보.
#[derive(Debug, Clone, Default)]
pub struct Personal {
    /// 사용자 폴더(`C:\Users\이름`). `%USERPROFILE%`로 바꾼다.
    pub profile: Option<String>,
    /// Windows 사용자 이름. 낱말로 나오면 `<user>`로 바꾼다.
    pub user: Option<String>,
    /// 컴퓨터 이름. 낱말로 나오면 `<computer>`로 바꾼다.
    pub computer: Option<String>,
    /// 도메인(회사 등) 이름. 컴퓨터 이름과 다를 때만. `<domain>`으로 바꾼다.
    pub domain: Option<String>,
}

impl Personal {
    /// 지금 사용자의 값(USERPROFILE, USERNAME, COMPUTERNAME, USERDOMAIN).
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let computer = var("COMPUTERNAME");
        let domain = var("USERDOMAIN").filter(|d| {
            computer
                .as_deref()
                .is_none_or(|c| !c.eq_ignore_ascii_case(d))
        });
        Self {
            profile: var("USERPROFILE"),
            user: var("USERNAME"),
            computer,
            domain,
        }
    }

    /// 낱말로 가릴 이름들: (이름, 바꿀 말). 흔한 이름(user, admin 등)이나 세 글자보다 짧은 것은
    /// 다른 낱말·옵션과 겹치므로 낱말로는 가리지 않는다(경로 안의 것은 여전히 가린다).
    fn word_names(&self) -> Vec<(&str, &'static str)> {
        let mut names: Vec<(&str, &'static str)> = [
            (self.computer.as_deref(), COMPUTER),
            (self.domain.as_deref(), DOMAIN),
            (self.user.as_deref(), USER),
        ]
        .into_iter()
        .filter_map(|(name, with)| Some((name?.trim(), with)))
        .filter(|(name, _)| maskable_word(name))
        .collect();
        // 긴 것부터(사용자 이름이 컴퓨터 이름의 일부인 경우: User / USER-PC).
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        names
    }

    /// 사본 머리에 적을 "무엇을 가렸는지".
    pub fn summary(&self) -> String {
        let state = |name: Option<&str>| match name {
            None => "not set",
            Some(n) if maskable_word(n) => "masked",
            Some(_) => "masked in paths only (too short or too common)",
        };
        format!(
            "user folder: {}; user name: {}; computer name: {}; domain: {}. Paths outside the user folder, container, image and registry names are kept.",
            if self.profile.is_some() { "masked" } else { "not set" },
            state(self.user.as_deref()),
            state(self.computer.as_deref()),
            state(self.domain.as_deref()),
        )
    }
}

// 가리는 동안은 글자가 없는 자리표를 쓴다. 다음 단계의 이름 찾기가 바꿔 넣은 말(`<user>`의 "user")에
// 다시 걸리지 않게. 끝에 보이는 말로 바꾼다.
const USER: &str = "\u{E000}";
const COMPUTER: &str = "\u{E001}";
const DOMAIN: &str = "\u{E002}";
const PROFILE: &str = "\u{E003}";
const ORG: &str = "\u{E004}";

/// 낱말로 가려도 되는 이름인가: 세 글자 이상이고 흔한 이름이 아니다.
fn maskable_word(name: &str) -> bool {
    const COMMON: [&str; 12] = [
        "user",
        "users",
        "admin",
        "administrator",
        "owner",
        "guest",
        "docker",
        "root",
        "default",
        "home",
        "public",
        "system",
    ];
    name.chars().count() >= 3 && !COMMON.iter().any(|c| c.eq_ignore_ascii_case(name))
}

/// 사용자 폴더, 사용자·컴퓨터·도메인 이름, 다른 사용자의 폴더(`\Users\누구`, `/home/누구`),
/// OneDrive 회사 폴더 이름을 가린다. 경로는 ASCII 대소문자를 가리지 않는다(Windows와 같다).
pub fn mask_personal(text: &str, personal: &Personal) -> String {
    let mut out = text.to_string();
    if let Some(profile) = personal.profile.as_deref() {
        let profile = profile.trim_end_matches(['\\', '/']);
        if profile.len() > 3 {
            // 백슬래시, 슬래시, JSON처럼 두 겹 백슬래시. 다음 글자가 경로의 끝일 때만(kim ≠ kimberly).
            for form in [
                profile.to_string(),
                profile.replace('\\', "/"),
                profile.replace('\\', "\\\\"),
            ] {
                out = replace_ci(&out, &form, PROFILE, Boundary::PathEnd);
            }
        }
    }
    for (name, with) in personal.word_names() {
        out = replace_ci(&out, name, with, Boundary::Word);
    }
    for marker in [
        "\\users\\",
        "\\\\users\\\\",
        "/users/",
        "/home/",
        "\\home\\",
    ] {
        out = mask_after(&out, marker);
    }
    out = mask_onedrive(&out);
    out.replace(USER, "<user>")
        .replace(COMPUTER, "<computer>")
        .replace(DOMAIN, "<domain>")
        .replace(PROFILE, "%USERPROFILE%")
        .replace(ORG, "<organization>")
}

/// `marker` 바로 뒤의 경로 한 칸을 `<user>`로 바꾼다. Windows 폴더 이름에는 빈칸이 들어갈 수 있어
/// 백슬래시 표시 뒤에서는 빈칸에서 끊지 않는다. 사람이 아닌 기본 폴더(Public 등)는 둔다.
fn mask_after(text: &str, marker: &str) -> String {
    const KEEP: [&str; 5] = [
        "public",
        "default",
        "all users",
        "defaultuser0",
        "default user",
    ];
    let backslash = marker.starts_with('\\');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = find_ci(rest, marker) {
        let start = at + marker.len();
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let mut end = tail.len();
        let mut chars = tail.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            let stop = matches!(
                c,
                '\\' | '/' | '"' | '\'' | '\n' | '\r' | '⏎' | ',' | ';' | ':' | ']' | ')'
            ) || (c == ' '
                // 백슬래시 경로에서는 "Lee Park"처럼 빈칸 뒤에 글자가 오면 이름이 이어진다.
                && (!backslash || !chars.peek().is_some_and(|(_, n)| n.is_alphanumeric())));
            if stop {
                end = i;
                break;
            }
        }
        // 빈칸으로 끝나는 꼬리(문장이 이어짐)는 이름에서 뺀다.
        let segment = tail[..end].trim_end();
        let end = segment.len();
        let keep = segment.is_empty()
            || segment.starts_with(|c: char| ('\u{E000}'..='\u{E004}').contains(&c))
            || KEEP.iter().any(|k| k.eq_ignore_ascii_case(segment));
        out.push_str(if keep { segment } else { USER });
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// `OneDrive - 회사 이름` 폴더의 회사 이름을 가린다.
fn mask_onedrive(text: &str) -> String {
    let marker = "OneDrive - ";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = find_ci(rest, marker) {
        let start = at + marker.len();
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail
            .find(['\\', '/', '"', '\'', '\n', '\r', '⏎'])
            .unwrap_or(tail.len());
        out.push_str(if end == 0 { "" } else { ORG });
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// ASCII 대소문자를 가리지 않고 찾는다(바이트 위치). 첫 바이트로 먼저 거른다.
fn find_ci(text: &str, needle: &str) -> Option<usize> {
    let first = *needle.as_bytes().first()?;
    if needle.len() > text.len() {
        return None;
    }
    let bytes = text.as_bytes();
    (0..=text.len() - needle.len()).find(|&i| {
        bytes[i].eq_ignore_ascii_case(&first)
            && text.is_char_boundary(i)
            && text
                .get(i..i + needle.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(needle))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Boundary {
    /// 앞뒤가 글자·숫자·밑줄이 아닐 때만(낱말).
    Word,
    /// 뒤가 경로의 끝(구분자, 따옴표, 빈칸, 끝)일 때만.
    PathEnd,
}

/// ASCII 대소문자를 가리지 않고 모두 바꾼다. 경계 조건에 맞는 것만.
fn replace_ci(text: &str, needle: &str, with: &str, boundary: Boundary) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let path_end = |c: Option<char>| {
        c.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '~')))
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = find_ci(rest, needle) {
        let end = at + needle.len();
        let before = if at == 0 {
            out.chars().next_back()
        } else {
            rest[..at].chars().next_back()
        };
        let after = rest[end..].chars().next();
        let fits = match boundary {
            Boundary::Word => !word(before) && !word(after),
            Boundary::PathEnd => path_end(after),
        };
        if !fits {
            // 다른 낱말의 일부다. 첫 글자만 넘기고 계속 찾는다.
            let step = rest[at..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&rest[..at + step]);
            rest = &rest[at + step..];
            continue;
        }
        out.push_str(&rest[..at]);
        out.push_str(with);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// 보낼 사본에 넣는 최대 크기(끝부분). 메일·이슈에 붙이기 좋은 크기로.
pub const SHAREABLE_MAX_BYTES: usize = 2 * 1024 * 1024;

/// 보낼 로그 사본을 만든다: 이전 로그(`.old.log`)와 지금 로그를 이어 개인 정보를 가려 `out`에
/// 쓴다. 너무 크면 끝부분만. 맨 위에 무엇을 가렸는지 적는다. 같은 폴더의 임시 파일에 다 쓴 뒤
/// 바꿔 넣으므로 중간에 실패해도 반쯤 쓴 사본이 남지 않는다. 돌려주는 값은 로그 줄 수.
pub fn write_shareable(
    log: &Path,
    out: &Path,
    header: &str,
    personal: &Personal,
) -> io::Result<usize> {
    let mut bytes = Vec::new();
    for path in [log.with_extension("old.log"), log.to_path_buf()] {
        match fs::read(&path) {
            Ok(b) => bytes.extend_from_slice(&b),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let mut note = String::new();
    if bytes.len() > SHAREABLE_MAX_BYTES {
        let cut = bytes.len() - SHAREABLE_MAX_BYTES;
        // 줄 처음부터 시작한다.
        let start = bytes[cut..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(cut, |p| cut + p + 1);
        bytes.drain(..start);
        note = format!(
            "# Only the last {} MB of the log.\n",
            SHAREABLE_MAX_BYTES / 1024 / 1024
        );
    }
    // 잘린 UTF-8(쓰는 도중 등)도 읽는다.
    let masked = mask_personal(&String::from_utf8_lossy(&bytes), personal);
    let tmp = out.with_extension("log.tmp");
    let result = (|| {
        let mut file = File::create(&tmp)?;
        writeln!(file, "{header}")?;
        writeln!(file, "# {}", personal.summary())?;
        file.write_all(note.as_bytes())?;
        if masked.is_empty() {
            writeln!(file, "# The diagnostic log is empty.")?;
        }
        file.write_all(masked.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, out)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map(|()| masked.lines().count())
}
/// UTC 시각을 `2026-11-16T05:31:47.158Z` 형식으로 만든다.
fn timestamp(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        since.subsec_millis()
    )
}

/// 1970-01-01부터의 일수를 그레고리력 날짜로 바꾼다(Howard Hinnant의 알고리즘).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_env_values_but_keeps_keys() {
        let args = [
            "run",
            "-e",
            "DB_PASSWORD=hunter2",
            "--env=TOKEN=abc",
            "--env",
            "PLAIN",
            "nginx",
        ];
        assert_eq!(
            redact_args(&args),
            [
                "run",
                "-e",
                "DB_PASSWORD=***",
                "--env=TOKEN=***",
                "--env",
                "PLAIN",
                "nginx"
            ]
        );
    }

    #[test]
    fn keeps_only_the_env_file_name() {
        assert_eq!(
            redact_args(&["run", "--env-file", r"C:\Users\kim\app\.env", "nginx"]),
            ["run", "--env-file", "….env", "nginx"]
        );
        assert_eq!(
            redact_args(&[
                "run",
                r"--env-file=C:\Users\kim\.env",
                "--health-cmd",
                "mysqladmin -psecret ping",
                "--health-cmd=curl -H 'Authorization: x'",
                "nginx",
            ]),
            [
                "run",
                "--env-file=….env",
                "--health-cmd",
                "***",
                "--health-cmd=***",
                "nginx"
            ]
        );
    }

    #[test]
    fn redacts_build_args() {
        let args = ["build", "--build-arg", "NPM_TOKEN=secret", "."];
        assert_eq!(
            redact_args(&args),
            ["build", "--build-arg", "NPM_TOKEN=***", "."]
        );
    }

    #[test]
    fn redacts_login_password_only_for_login() {
        let login = ["registry", "login", "-u", "me", "-p", "s3cret", "ghcr.io"];
        assert_eq!(
            redact_args(&login),
            ["registry", "login", "-u", "me", "-p", "***", "ghcr.io"]
        );
        let login_eq = ["login", "--password=s3cret"];
        assert_eq!(redact_args(&login_eq), ["login", "--password=***"]);

        // run의 -p는 포트 게시이므로 그대로 둔다.
        let run = ["run", "-p", "8080:80", "nginx"];
        assert_eq!(redact_args(&run), ["run", "-p", "8080:80", "nginx"]);
    }

    /// 전역 로그를 건드리는 테스트끼리 동시에 돌지 않게 한다.
    static GLOBAL_LOG: Mutex<()> = Mutex::new(());

    #[test]
    fn panics_are_written_to_the_log() {
        let _serial = GLOBAL_LOG.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("wslc-diag-panic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("app.log");
        init(&path).unwrap();
        install_panic_hook();
        let result = std::thread::Builder::new()
            .name("panic-test".into())
            .spawn(|| panic!("테스트용 패닉 {}", 42))
            .unwrap()
            .join();
        assert!(result.is_err());
        let text = fs::read_to_string(&path).unwrap();
        let line = text
            .lines()
            .find(|l| l.contains("PANIC") && l.contains("테스트용 패닉 42"))
            .unwrap_or_else(|| panic!("패닉 줄이 없음:\n{text}"));
        assert!(line.contains("panic-test 스레드"));
        assert!(line.contains("diag.rs:"));
        assert!(text.contains("TRACE"), "백트레이스 줄이 있어야 함");
        // 다른 테스트의 기록이 이 파일로 오지 않게 로그를 닫는다.
        *LOG.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    #[test]
    fn panic_logging_never_waits_for_the_log_lock() {
        // 잠금을 쥔 채로 불러도 멈추지 않고 그냥 건너뛴다.
        let _serial = GLOBAL_LOG.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = LOG.lock().unwrap_or_else(|e| e.into_inner());
        write_panic(&["멈추면 안 됨".into()]);
    }

    fn me() -> Personal {
        Personal {
            profile: Some(r"C:\Users\Kim.Dev".into()),
            user: Some("Kim.Dev".into()),
            computer: Some("DESKTOP-7Q2X".into()),
            domain: Some("CONTOSO".into()),
        }
    }

    #[test]
    fn personal_paths_and_names_are_masked() {
        let line = r"폴더를 옮김: c:\users\kim.dev\AppData\Roaming\wslc-desktop → C:\Users\Kim.Dev\AppData";
        assert_eq!(
            mask_personal(line, &me()),
            r"폴더를 옮김: %USERPROFILE%\AppData\Roaming\wslc-desktop → %USERPROFILE%\AppData"
        );
        // 슬래시 꼴, 다른 사용자, Linux 홈, 컴퓨터·도메인 이름.
        assert_eq!(
            mask_personal(
                "cp C:/Users/Kim.Dev/a.txt and D:\\Users\\other\\b /home/kim/c on DESKTOP-7Q2X as CONTOSO\\x",
                &me()
            ),
            "cp %USERPROFILE%/a.txt and D:\\Users\\<user>\\b /home/<user>/c on <computer> as <domain>\\x"
        );
        // 사람 이름이 아닌 기본 폴더.
        for keep in [
            r"C:\Users\Public\x",
            r"C:\Users\Default\x",
            r"C:\Users\All Users\x",
        ] {
            assert_eq!(mask_personal(keep, &me()), keep);
        }
    }

    #[test]
    fn the_profile_matches_only_whole_folders() {
        let p = Personal {
            profile: Some(r"C:\Users\kim".into()),
            ..Default::default()
        };
        assert_eq!(
            mask_personal(r"C:\Users\kimberly\x C:\Users\kim\y C:\Users\kim", &p),
            r"C:\Users\<user>\x %USERPROFILE%\y %USERPROFILE%"
        );
    }

    #[test]
    fn escaped_wsl_spaced_and_onedrive_paths() {
        let p = Personal {
            profile: Some(r"C:\Users\ab".into()),
            ..Default::default()
        };
        // JSON처럼 두 겹 백슬래시.
        assert_eq!(
            mask_personal(r#"{"p":"C:\\Users\\ab\\x","q":"C:\\Users\\other\\y"}"#, &p),
            r#"{"p":"%USERPROFILE%\\x","q":"C:\\Users\\<user>\\y"}"#
        );
        // WSL 경로의 Linux 홈, 빈칸 있는 폴더 이름, 문장이 이어지는 경우.
        assert_eq!(
            mask_personal(
                r"\\wsl.localhost\Ubuntu\home\kimlinux\x C:\Users\Lee Park\y C:\Users\bob → D:\z",
                &p
            ),
            r"\\wsl.localhost\Ubuntu\home\<user>\x C:\Users\<user>\y C:\Users\<user> → D:\z"
        );
        assert_eq!(
            mask_personal(r"%USERPROFILE%\OneDrive - Contoso Ltd\docs", &p),
            r"%USERPROFILE%\OneDrive - <organization>\docs"
        );
    }

    #[test]
    fn common_names_are_masked_only_in_paths() {
        let p = Personal {
            profile: Some(r"C:\Users\User".into()),
            user: Some("User".into()),
            computer: Some("USER-PC".into()),
            ..Default::default()
        };
        assert_eq!(
            mask_personal(
                r"C:\Users\User\x C:\Users\other\y /home/bob/z --user 1000 on USER-PC docker.io",
                &p
            ),
            r"%USERPROFILE%\x C:\Users\<user>\y /home/<user>/z --user 1000 on <computer> docker.io"
        );
        assert!(p.summary().contains("user name: masked in paths only"));
    }

    #[test]
    fn names_are_masked_only_as_whole_words() {
        let p = Personal {
            user: Some("kimdev".into()),
            ..Default::default()
        };
        assert_eq!(
            mask_personal("kimdevops by kimdev, (KIMDEV)", &p),
            "kimdevops by <user>, (<user>)"
        );
        let short = Personal {
            user: Some("li".into()),
            ..Default::default()
        };
        assert_eq!(mask_personal("li list", &short), "li list");
        let ko = Personal {
            user: Some("홍길동".into()),
            ..Default::default()
        };
        assert_eq!(mask_personal("사용자 홍길동 님", &ko), "사용자 <user> 님");
    }

    #[test]
    fn shareable_copy_joins_logs_and_replaces_an_old_copy() {
        let dir = std::env::temp_dir().join(format!("wslc-diag-share-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("app.log");
        let out = dir.join("report.log");
        fs::write(&out, "an older, longer copy that must go away\n".repeat(50)).unwrap();
        let mut old = b"old C:\\Users\\Kim.Dev\\x ".to_vec();
        old.extend_from_slice(&[0xFF, b'\n']); // 잘린 UTF-8
        fs::write(log.with_extension("old.log"), old).unwrap();
        fs::write(&log, "new DESKTOP-7Q2X\n").unwrap();
        let lines = write_shareable(&log, &out, "# header", &me()).unwrap();
        assert_eq!(lines, 2);
        let text = fs::read_to_string(&out).unwrap().replace("\r\n", "\n");
        assert!(
            text.starts_with("# header\n# user folder: masked;"),
            "{text}"
        );
        assert!(
            text.ends_with("old %USERPROFILE%\\x \u{FFFD}\nnew <computer>\n"),
            "{text}"
        );
        assert!(!dir.join("report.log.tmp").exists());
        // 로그가 없으면 비었다고 적는다.
        fs::remove_file(&log).unwrap();
        fs::remove_file(log.with_extension("old.log")).unwrap();
        assert_eq!(write_shareable(&log, &out, "# h", &me()).unwrap(), 0);
        assert!(fs::read_to_string(&out).unwrap().contains("empty"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_big_log_keeps_only_its_end() {
        let dir = std::env::temp_dir().join(format!("wslc-diag-big-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("app.log");
        let line = "2026-11-17T00:00:00.000Z INFO  some line of text\n";
        let mut text = line.repeat(SHAREABLE_MAX_BYTES / line.len() + 100);
        text.push_str("LAST\n");
        fs::write(&log, &text).unwrap();
        let out = dir.join("report.log");
        write_shareable(&log, &out, "# h", &Personal::default()).unwrap();
        let copy = fs::read_to_string(&out).unwrap();
        assert!(copy.len() <= SHAREABLE_MAX_BYTES + 1024);
        assert!(copy.contains("Only the last"));
        assert!(copy.ends_with("LAST\n"));
        // 줄 처음부터.
        let body = copy.lines().find(|l| !l.starts_with('#')).unwrap();
        assert!(body.starts_with("2026-"), "{body}");
        fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn formats_utc_timestamp() {
        let t = UNIX_EPOCH + Duration::from_millis(1_794_809_507_158);
        assert_eq!(timestamp(t), "2026-11-16T06:11:47.158Z");
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        // 윤년의 2월 29일.
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(timestamp(leap), "2000-02-29T00:00:00.000Z");
    }
}
