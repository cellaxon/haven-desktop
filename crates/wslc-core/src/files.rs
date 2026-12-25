//! 컨테이너 안 파일 탐색: 폴더 목록 읽기와 `cp`로 꺼내기·넣기.
//!
//! wslc에는 폴더 목록 명령이 없으므로 `exec <컨테이너> sh -c <스크립트> sh <경로>`로 컨테이너 안의
//! `stat`을 부른다. 경로는 셸 문자열에 끼우지 않고 위치 인자(`$1`)로 넘겨, 경로에 무엇이 있든
//! 명령으로 해석되지 않는다. 셸이나 `stat`이 없는 이미지(distroless 등)에서는 목록을 읽지 못한다.
//!
//! 확인한 동작(wslc 3.0.5): `exec`는 실행 중인 컨테이너에만 된다. `cp`는 멈춘 컨테이너에도 되고,
//! 폴더도 통째로 복사한다. 넣을 때 대상 폴더가 없으면 실패한다.

use crate::{Error, Result};

/// 폴더 목록을 읽는 셸 스크립트.
///
/// 큰 폴더에서도 빠르도록 `stat`은 한 번만 부른다(항목마다 부르면 프로세스를 수백 번 띄운다).
/// 링크만 따로 대상과 폴더 여부를 알아낸다. 출력:
/// - 항목마다 `<종류>|<크기>|<수정 시각(유닉스 초)>|<권한>|<이름>` (이름이 맨 끝이라 `|`가 있어도 된다)
/// - 링크마다 `@L\t<폴더면 d>\t<링크 대상>\t<이름>`
///
/// 글로브가 하나도 맞지 않으면 그 글자 그대로 넘어가 `stat`이 오류를 내므로 오류 출력은 버리고,
/// 끝에서 0으로 끝낸다. 읽기 권한이 없는 폴더는 빈 폴더로 보이지 않게 따로 알린다.
pub const LIST_SCRIPT: &str = r#"cd -- "$1" || exit 2
[ -r . ] || { echo "$1: Permission denied" >&2; exit 3; }
set -- * .[!.]* ..?*
stat -c '%F|%s|%Y|%A|%n' -- "$@" 2>/dev/null
for f do
  if [ -L "$f" ]; then
    d=; [ -d "$f" ] && d=d
    printf '@L\t%s\t%s\t%s\n' "$d" "$(readlink -- "$f")" "$f"
  fi
done
exit 0"#;

/// 링크 줄의 머리. `stat`의 종류 이름은 `@`로 시작하지 않는다.
const LINK_PREFIX: &str = "@L\t";

/// 항목 종류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileKind {
    Dir,
    File,
    /// 심볼릭 링크. `to_dir`이면 폴더를 가리킨다(들어갈 수 있다).
    Link {
        target: String,
        to_dir: bool,
    },
    /// 장치·소켓·파이프 등.
    Other,
}

/// 폴더 안의 항목 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub kind: FileKind,
    pub size: u64,
    /// 수정 시각(유닉스 초).
    pub modified: i64,
    /// `drwxr-xr-x` 같은 권한 문자열.
    pub mode: String,
}

/// 파일 미리 보기로 읽는 최대 바이트. 넘는 파일은 앞부분만 보인다(화면이 한 덩어리로 그린다).
pub const PREVIEW_LIMIT: usize = 256 * 1024;

/// 파일 앞부분을 읽는 `exec` 뒤 인자: `head -c <limit+1> -- <path>`. 셸을 거치지 않고, 한도보다
/// 한 바이트 더 읽어 잘렸는지 안다. 컨테이너 밖으로는 그만큼만 나온다(크기를 미리 몰라도 된다).
pub fn head_args(path: &str, limit: usize) -> Result<Vec<String>> {
    Ok(vec![
        "head".into(),
        "-c".into(),
        (limit + 1).to_string(),
        "--".into(),
        check_container_path(path)?.into(),
    ])
}

/// 미리 보기 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preview {
    /// 글. `truncated`면 한도까지만.
    Text { text: String, truncated: bool },
    /// 글이 아니다(NUL이 있다). 내려받아 알맞은 프로그램으로 연다.
    Binary,
}

/// `head`가 읽은 것을 미리 보기로. 앞 8 KiB에 NUL이 있으면 글이 아닌 것으로 본다(git과 같은 방법).
/// UTF-8이 아닌 바이트는 대체 문자로 보인다.
pub fn preview(bytes: &[u8], limit: usize) -> Preview {
    if bytes.iter().take(8 * 1024).any(|&b| b == 0) {
        return Preview::Binary;
    }
    let truncated = bytes.len() > limit;
    let shown = &bytes[..bytes.len().min(limit)];
    Preview::Text {
        text: String::from_utf8_lossy(shown).into_owned(),
        truncated,
    }
}

impl FileEntry {
    /// 들어갈 수 있는 폴더(폴더를 가리키는 링크 포함).
    pub fn is_dir(&self) -> bool {
        matches!(
            self.kind,
            FileKind::Dir | FileKind::Link { to_dir: true, .. }
        )
    }
}

/// [`LIST_SCRIPT`] 출력을 읽는다. 폴더가 먼저, 그 안에서는 이름 순.
pub fn parse_listing(out: &str) -> Vec<FileEntry> {
    // 링크 정보: 이름 → (폴더인지, 대상).
    let links: std::collections::HashMap<&str, (bool, &str)> = out
        .lines()
        .filter_map(|line| line.strip_prefix(LINK_PREFIX))
        .filter_map(|rest| {
            let mut parts = rest.splitn(3, '\t');
            let dir_flag = parts.next()?;
            let target = parts.next()?;
            let name = parts.next()?;
            Some((name, (dir_flag == "d", target)))
        })
        .collect();
    let mut entries: Vec<FileEntry> = out
        .lines()
        .filter(|line| !line.starts_with(LINK_PREFIX))
        .filter_map(|line| {
            let mut meta = line.splitn(5, '|');
            let kind_text = meta.next()?;
            let size = meta.next()?.parse().unwrap_or(0);
            let modified = meta.next()?.parse().unwrap_or(0);
            let mode = meta.next()?.to_string();
            let name = meta.next()?;
            if name.is_empty() {
                return None;
            }
            let kind = match kind_text {
                "directory" => FileKind::Dir,
                "symbolic link" => {
                    let (to_dir, target) = links.get(name).copied().unwrap_or((false, ""));
                    FileKind::Link {
                        target: target.to_string(),
                        to_dir,
                    }
                }
                k if k.contains("regular") => FileKind::File,
                _ => FileKind::Other,
            };
            Some(FileEntry {
                name: name.to_string(),
                kind,
                size,
                modified,
                mode,
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir()
            .cmp(&a.is_dir())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries
}

/// 컨테이너 안 경로: 절대 경로이고 제어 문자가 없어야 한다.
pub fn check_container_path(path: &str) -> Result<&str> {
    if !path.starts_with('/') || path.chars().any(|c| c.is_control()) {
        return Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "컨테이너 안 경로는 /로 시작해야 합니다: {path:?}",
                "A container path must start with /: {path:?}"
            ),
        });
    }
    Ok(path)
}

/// 유닉스 초를 이 PC의 시간대로 `2026-11-17 09:30`. 바꾸지 못하면 UTC로.
pub fn format_local_time(secs: i64) -> String {
    let (date, time, utc) = local_date_time(secs);
    let suffix = if utc { " UTC" } else { "" };
    format!("{date} {}{suffix}", &time[..5])
}

/// 유닉스 초를 이 PC의 시간대의 날짜(`2026-11-17`)와 시각(`09:30:05`)으로. 시간대로 바꾸지
/// 못하면 UTC이고 세 번째 값이 true.
pub fn local_date_time(secs: i64) -> (String, String, bool) {
    #[cfg(windows)]
    if let Some((y, m, d, h, min, s)) = local_parts_windows(secs) {
        return (
            format!("{y:04}-{m:02}-{d:02}"),
            format!("{h:02}:{min:02}:{s:02}"),
            false,
        );
    }
    let (y, m, d, h, min) = utc_parts(secs);
    let s = secs.rem_euclid(60);
    (
        format!("{y:04}-{m:02}-{d:02}"),
        format!("{h:02}:{min:02}:{s:02}"),
        true,
    )
}

#[cfg(windows)]
fn local_parts_windows(secs: i64) -> Option<(u16, u16, u16, u16, u16, u16)> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // 1601-01-01부터의 100ns 단위.
    let ticks = (secs.checked_add(11_644_473_600)?).checked_mul(10_000_000)? as u64;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
    }
    Some((
        local.wYear,
        local.wMonth,
        local.wDay,
        local.wHour,
        local.wMinute,
        local.wSecond,
    ))
}
/// 유닉스 초 → UTC (연, 월, 일, 시, 분). 날짜 계산은 Howard Hinnant의 civil_from_days.
fn utc_parts(secs: i64) -> (i64, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d, (rem / 3600) as u32, ((rem % 3600) / 60) as u32)
}

/// `2026-11-22T19:29:40.5553066Z`나 `...+09:00` 같은 RFC 3339 시각 → 유닉스 초.
/// 읽을 수 없거나 Docker가 "없음"으로 쓰는 `0001-01-01T00:00:00Z`면 `None`.
pub fn parse_rfc3339(text: &str) -> Option<i64> {
    let text = text.trim();
    let num = |s: &str| -> Option<i64> {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let (date, rest) = text.split_once(['T', 't', ' '])?;
    let mut d = date.splitn(3, '-');
    let (y, m, day) = (num(d.next()?)?, num(d.next()?)?, num(d.next()?)?);
    if y < 1970 || !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    // 끝의 시간대: Z, 또는 +HH:MM / -HH:MM.
    let (clock, offset) = if let Some(clock) = rest.strip_suffix(['Z', 'z']) {
        (clock, 0)
    } else {
        let at = rest.rfind(['+', '-'])?;
        let (clock, zone) = rest.split_at(at);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let (zh, zm) = zone[1..].split_once(':')?;
        (clock, sign * (num(zh)? * 3600 + num(zm)? * 60))
    };
    let clock = clock.split('.').next()?;
    let mut c = clock.splitn(3, ':');
    let (h, min, s) = (num(c.next()?)?, num(c.next()?)?, num(c.next()?)?);
    if h > 23 || min > 59 || s > 60 {
        return None;
    }
    // Howard Hinnant의 days_from_civil.
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + min * 60 + s - offset)
}

/// 폴더 경로에 이름을 붙인다. `/` + `etc` → `/etc`, `/etc` + `hosts` → `/etc/hosts`.
pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// 경로를 정리한다: 겹친 `/`, `.`, `..`을 없애고 끝의 `/`를 뗀다. `/`로 시작하지 않으면 그대로
/// 둬서 [`check_container_path`]가 거부하게 한다.
pub fn normalize(path: &str) -> String {
    if !path.starts_with('/') {
        return path.to_string();
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    format!("/{}", parts.join("/"))
}

/// 내려받으면 안 되는 곳: 커널이 만드는 가상 파일들(`/proc`, `/sys`, `/dev`). 장치 파일을
/// 복사하면 끝없이 읽을 수 있다(`/dev/zero` 등).
pub fn is_virtual_path(path: &str) -> bool {
    ["/proc", "/sys", "/dev"]
        .iter()
        .any(|p| path == *p || path.starts_with(&format!("{p}/")))
}

/// 한 단계 위 폴더. 맨 위(`/`)면 그대로.
pub fn parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(ix) => trimmed[..ix].to_string(),
    }
}

/// Windows 파일 이름에 쓸 수 없는 글자가 있으면 그 글자. `cp`가 이런 이름을 조용히 다른 이름으로
/// 저장하므로(`a:b.txt` → `b.txt`, wslc 3.0.5에서 확인) 내려받기 전에 막는다.
pub fn windows_invalid_char(name: &str) -> Option<char> {
    name.chars()
        .find(|c| matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*') || c.is_control())
}

/// Windows에 그 이름 그대로 저장할 수 없으면 까닭. 쓸 수 없는 글자 말고도, 장치 이름(`nul`,
/// `con.txt` 등)은 파일 대신 장치로 써지고, 끝의 `.`·공백은 Windows가 떼어 내 다른 파일을 덮는다.
pub fn windows_name_problem(name: &str) -> Option<String> {
    use crate::i18n::tr;
    if let Some(c) = windows_invalid_char(name) {
        return Some(crate::tr!(
            "Windows 파일 이름에 쓸 수 없는 글자({c:?})",
            "a character Windows doesn't allow ({c:?})"
        ));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some(
            tr(
                "끝이 점이나 공백(Windows가 떼어 냄)",
                "ends with a dot or space (Windows drops it)",
            )
            .into(),
        );
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        return Some(
            tr(
                "Windows 장치 이름(파일로 저장되지 않음)",
                "a Windows device name (it isn't saved as a file)",
            )
            .into(),
        );
    }
    None
}

/// `cp`의 컨테이너 쪽 인자: `<컨테이너>:<경로>`.
pub fn container_spec(id: &str, path: &str) -> Result<String> {
    Ok(format!(
        "{}:{}",
        crate::check_object_id(id)?,
        check_container_path(path)?
    ))
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn preview_cuts_at_the_limit_and_spots_binary_files() {
        assert_eq!(
            preview(b"hello\n", 10),
            Preview::Text {
                text: "hello\n".into(),
                truncated: false
            }
        );
        assert_eq!(
            preview(b"0123456789AB", 10),
            Preview::Text {
                text: "0123456789".into(),
                truncated: true
            }
        );
        assert_eq!(preview(b"\x7fELF\x02\x01\x00\x00", 10), Preview::Binary);
        // 잘못된 UTF-8은 대체 문자로(멈추지 않는다).
        assert!(
            matches!(preview(b"caf\xe9", 10), Preview::Text { text, .. } if text == "caf\u{fffd}")
        );
    }

    #[test]
    fn head_args_read_one_more_byte_and_reject_relative_paths() {
        assert_eq!(
            head_args("/etc/hosts", 100).unwrap(),
            ["head", "-c", "101", "--", "/etc/hosts"]
        );
        assert!(head_args("-n", 100).is_err());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_rfc3339_times() {
        assert_eq!(super::parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            super::parse_rfc3339("2026-11-22T19:29:40.5553066Z"),
            Some(1_795_375_780)
        );
        assert_eq!(
            super::parse_rfc3339("2026-11-23T04:29:40+09:00"),
            Some(1_795_375_780)
        );
        assert_eq!(
            super::parse_rfc3339("2024-02-29T12:00:00-01:30"),
            Some(1_709_213_400)
        );
        assert_eq!(super::parse_rfc3339("0001-01-01T00:00:00Z"), None);
        assert_eq!(super::parse_rfc3339(""), None);
        assert_eq!(super::parse_rfc3339("yesterday"), None);
    }

    use super::*;

    // 실제 출력(wslc 3.0.5, postgres:16-alpine의 busybox)을 줄였다.
    const LISTING: &str = "regular file|7|1792619520|-rw-r--r--|alpine-release\n\
        directory|4096|1792623429|drwxr-xr-x|apk\n\
        symbolic link|13|1794877079|lrwxrwxrwx|link\n\
        symbolic link|4|1794877079|lrwxrwxrwx|etc-link\n\
        directory|4096|1794877079|drwxr-xr-x|한글 폴더\n\
        regular file|3|1794877079|-rw-rw-rw-|a b.txt\n\
        character special file|0|1|crw-rw-rw-|null\n\
        @L\t\t/etc/hostname\tlink\n\
        @L\td\t/etc\tetc-link\n";

    #[test]
    fn parses_listing_with_dirs_first() {
        let entries = parse_listing(LISTING);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "apk",
                "etc-link",
                "한글 폴더",
                "a b.txt",
                "alpine-release",
                "link",
                "null"
            ]
        );
        let link = entries.iter().find(|e| e.name == "link").unwrap();
        assert_eq!(
            link.kind,
            FileKind::Link {
                target: "/etc/hostname".into(),
                to_dir: false
            }
        );
        assert!(entries
            .iter()
            .find(|e| e.name == "etc-link")
            .unwrap()
            .is_dir());
        let file = entries.iter().find(|e| e.name == "alpine-release").unwrap();
        assert_eq!((file.size, file.modified), (7, 1792619520));
        assert_eq!(file.mode, "-rw-r--r--");
        assert_eq!(
            entries.iter().find(|e| e.name == "null").unwrap().kind,
            FileKind::Other
        );
    }

    #[test]
    fn utc_dates() {
        assert_eq!(utc_parts(0), (1970, 1, 1, 0, 0));
        // 2026-11-17 00:30 UTC
        assert_eq!(utc_parts(1_794_875_400), (2026, 11, 17, 0, 30));
        assert_eq!(utc_parts(951_782_400), (2000, 2, 29, 0, 0));
        assert!(!format_local_time(1_794_875_400).is_empty());
    }

    #[test]
    fn broken_lines_are_skipped() {
        assert!(parse_listing("garbage\n\n").is_empty());
    }

    #[test]
    fn paths() {
        assert_eq!(join("/", "etc"), "/etc");
        assert_eq!(join("/etc", "hosts"), "/etc/hosts");
        assert_eq!(parent("/etc/apk"), "/etc");
        assert_eq!(parent("/etc/"), "/");
        assert_eq!(parent("/"), "/");
        assert!(check_container_path("relative").is_err());
        assert!(check_container_path("/a\nb").is_err());
        assert_eq!(container_spec("web", "/tmp/a b").unwrap(), "web:/tmp/a b");
        assert!(container_spec("--rm", "/tmp").is_err());
        assert_eq!(normalize("///"), "/");
        assert_eq!(normalize("/a/../b//c/./"), "/b/c");
        assert_eq!(normalize("/.."), "/");
        assert_eq!(normalize("etc"), "etc");
        assert!(is_virtual_path("/dev"));
        assert!(is_virtual_path("/proc/1/mem"));
        assert!(!is_virtual_path("/devices"));
        assert_eq!(windows_invalid_char("a:b.txt"), Some(':'));
        assert_eq!(windows_invalid_char("한글 a.txt"), None);
    }

    #[test]
    fn names_windows_cannot_store() {
        for bad in [
            "a:b", "nul", "NUL.txt", "con", "Com1.log", "lpt9", "foo.", "foo ",
        ] {
            assert!(windows_name_problem(bad).is_some(), "{bad}");
        }
        for ok in ["null", "console", "com0", "com10", "a.b", ".bashrc", "한글"] {
            assert!(windows_name_problem(ok).is_none(), "{ok}");
        }
    }
}
