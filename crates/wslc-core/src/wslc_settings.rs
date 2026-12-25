//! wslc 사용자 설정 파일(`%LOCALAPPDATA%\wslc\settings.yaml`)을 읽고 고친다.
//!
//! 공식 문서: <https://learn.microsoft.com/windows/wsl/wsl-container-settings>
//!
//! 사용자가 손으로 고친 파일이므로 통째로 다시 쓰지 않는다. 주석·빈 줄·모르는 키를 그대로
//! 두고, 바꾸려는 키의 줄만 고친다. `wslc settings`가 만드는 틀은 모든 키가 주석
//! (`# cpuCount: default`)으로 들어 있으므로, 그 줄이 있으면 주석을 풀어 값을 넣는다.
//!
//! 값이 `default`이거나 키가 없으면 wslc 기본값을 쓴다. `session.*` 설정은 세션이 시작될 때
//! 읽히므로 바꾼 뒤 세션을 다시 시작해야 적용된다.

use std::path::{Path, PathBuf};

use crate::i18n::tr;

/// 이 앱이 고칠 수 있는 `session.*` 키.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKey {
    CpuCount,
    MemorySize,
    MaxStorageSize,
    IdleTimeout,
    /// 바꾸면 기존 데이터를 옮기지 않고 빈 세션을 새로 만든다. 앱은 읽기만 한다.
    StoragePath,
}

impl SessionKey {
    pub const EDITABLE: [SessionKey; 4] = [
        SessionKey::CpuCount,
        SessionKey::MemorySize,
        SessionKey::MaxStorageSize,
        SessionKey::IdleTimeout,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SessionKey::CpuCount => "cpuCount",
            SessionKey::MemorySize => "memorySize",
            SessionKey::MaxStorageSize => "maxStorageSize",
            SessionKey::IdleTimeout => "idleTimeout",
            SessionKey::StoragePath => "storagePath",
        }
    }

    /// 화면에 보일 wslc 기본값 설명.
    pub fn default_text(self) -> &'static str {
        match self {
            SessionKey::CpuCount => tr("모든 프로세서", "All processors"),
            SessionKey::MemorySize => tr("메모리의 50%", "50% of memory"),
            SessionKey::MaxStorageSize => "1TB",
            SessionKey::IdleTimeout => "30",
            SessionKey::StoragePath => "%LOCALAPPDATA%",
        }
    }

    /// 값을 검사하고 파일에 쓸 꼴로 바꾼다. 빈 값과 `default`는 `None`(기본값 사용).
    pub fn normalize(self, value: &str) -> Result<Option<String>, String> {
        let value = value.trim();
        if value.is_empty() || value.eq_ignore_ascii_case("default") {
            return Ok(None);
        }
        match self {
            SessionKey::CpuCount | SessionKey::IdleTimeout => match value.parse::<u32>() {
                Ok(n) if n > 0 => Ok(Some(n.to_string())),
                _ => Err(crate::tr!(
                    "{}: 1 이상의 정수를 넣으세요.",
                    "{}: Enter a whole number of 1 or more.",
                    self.label()
                )),
            },
            SessionKey::MemorySize | SessionKey::MaxStorageSize => {
                parse_size(value).map_err(|e| format!("{}: {e}", self.label()))?;
                Ok(Some(value.to_string()))
            }
            SessionKey::StoragePath => Err(tr(
                "저장 위치는 이 앱에서 바꾸지 않습니다.",
                "The storage location can't be changed in this app.",
            )
            .into()),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SessionKey::CpuCount => tr("CPU 수", "CPUs"),
            SessionKey::MemorySize => tr("메모리 한도", "Memory limit"),
            SessionKey::MaxStorageSize => tr("디스크 한도", "Disk limit"),
            SessionKey::IdleTimeout => tr("유휴 종료(초)", "Idle timeout (s)"),
            SessionKey::StoragePath => tr("저장 위치", "Storage location"),
        }
    }
}

/// wslc 크기 값(`500GB`, `8g`, `1048576`)을 바이트로. 단위는 1024배수이고 단위가 없으면
/// 바이트, 최소 1MB(문서 기준).
pub fn parse_size(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: u64 = number.parse().map_err(|_| {
        crate::tr!(
            "크기 형식이 아닙니다: {text:?} (예: 500GB)",
            "Not a valid size: {text:?} (example: 500GB)"
        )
    })?;
    let shift = match unit.trim().to_ascii_uppercase().as_str() {
        "" | "B" => 0,
        "K" | "KB" => 10,
        "M" | "MB" => 20,
        "G" | "GB" => 30,
        "T" | "TB" => 40,
        "P" | "PB" => 50,
        _ => {
            return Err(crate::tr!(
                "알 수 없는 단위: {unit:?} (B, KB, MB, GB, TB, PB)",
                "Unknown unit: {unit:?} (B, KB, MB, GB, TB, PB)"
            ))
        }
    };
    let bytes = number
        .checked_mul(1u64 << shift)
        .ok_or_else(|| crate::tr!("값이 너무 큽니다: {text:?}", "Value is too large: {text:?}"))?;
    if bytes < 1 << 20 {
        return Err(tr("1MB 이상이어야 합니다.", "Must be at least 1MB.").into());
    }
    Ok(bytes)
}

/// 설정 파일 위치. 파일은 `wslc settings`를 한 번 실행하기 전에는 없을 수 있다.
pub fn settings_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("wslc").join("settings.yaml"))
}

/// 설정 파일 내용. 없으면 빈 파일로 본다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsText {
    pub text: String,
}

impl SettingsText {
    pub fn read(path: &Path) -> std::io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Self { text }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// `session:` 아래 키의 값. 주석 처리됐거나 `default`면 `None`.
    pub fn get(&self, key: SessionKey) -> Option<String> {
        let lines: Vec<&str> = self.text.lines().collect();
        let (start, end) = session_block(&lines)?;
        lines[start + 1..end].iter().find_map(|line| {
            let (k, v) = key_value(line)?;
            (k == key.name())
                .then(|| unquote(v))
                .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("default"))
        })
    }

    /// 키의 값을 바꾼다. `None`이면 기본값으로 돌린다(줄을 주석 처리).
    /// 다른 줄은 손대지 않는다.
    ///
    /// `session: { cpuCount: 4 }`처럼 한 줄(flow) 형식으로 쓴 파일은 고치지 않는다. 블록을
    /// 하나 더 붙이면 같은 키가 두 번 나와 wslc가 설정 전체를 기본값으로 처리하기 때문이다.
    pub fn set(&mut self, key: SessionKey, value: Option<&str>) -> Result<(), String> {
        if self.text.lines().any(|l| {
            l.strip_prefix("session:").is_some_and(|rest| {
                let rest = rest.trim();
                !rest.is_empty() && !rest.starts_with('#')
            })
        }) {
            return Err(tr(
                "설정 파일의 session 항목이 한 줄 형식이라 고칠 수 없습니다. 설정 파일을 직접 \
                 열어 고치세요.",
                "The session entry in the settings file is on one line (flow style), so it \
                 can't be edited here. Open the settings file and edit it directly.",
            )
            .into());
        }
        let newline = if self.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let had_trailing = self.text.ends_with('\n') || self.text.is_empty();
        let mut lines: Vec<String> = self.text.lines().map(str::to_string).collect();

        let (start, end) =
            match session_block(&lines.iter().map(String::as_str).collect::<Vec<_>>()) {
                Some(block) => block,
                None => {
                    if value.is_none() {
                        return Ok(()); // 블록도 없고 기본값으로 두라는 것: 할 일 없음.
                    }
                    if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                        lines.push(String::new());
                    }
                    lines.push("session:".into());
                    let at = lines.len() - 1;
                    (at, lines.len())
                }
            };

        let indent = lines[start + 1..end]
            .iter()
            .find_map(|l| {
                let body = l.trim_start();
                (!body.is_empty()).then(|| l[..l.len() - body.len()].to_string())
            })
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| "  ".into());

        let active =
            (start + 1..end).find(|&i| key_value(&lines[i]).is_some_and(|(k, _)| k == key.name()));
        let commented = (start + 1..end).find(|&i| commented_key(&lines[i]) == Some(key.name()));

        match (value, active, commented) {
            (Some(v), Some(i), _) => lines[i] = format!("{indent}{}: {v}", key.name()),
            (Some(v), None, Some(i)) => lines[i] = format!("{indent}{}: {v}", key.name()),
            (Some(v), None, None) => {
                lines.insert(start + 1, format!("{indent}{}: {v}", key.name()));
            }
            (None, Some(i), _) => lines[i] = format!("{indent}# {}: default", key.name()),
            (None, None, _) => {}
        }

        let mut text = lines.join(newline);
        if had_trailing {
            text.push_str(newline);
        }
        self.text = text;
        Ok(())
    }

    /// 다른 프로그램이 반쯤 쓴 파일을 읽지 않도록 임시 파일에 쓰고 바꿔 넣는다.
    /// 처음 고칠 때는 원본을 `.bak`으로 남긴다.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let backup = path.with_extension("yaml.bak");
        if path.exists() && !backup.exists() {
            std::fs::copy(path, &backup)?;
        }
        let tmp = path.with_extension("yaml.tmp");
        std::fs::write(&tmp, &self.text)?;
        std::fs::rename(&tmp, path)
    }
}

/// `session:` 블록의 (머리 줄, 끝(다음 최상위 줄 또는 파일 끝)).
fn session_block(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| {
        let t = l.trim_end();
        t == "session:"
            || t.starts_with("session:") && t["session:".len()..].trim_start().starts_with('#')
    })?;
    let end = lines[start + 1..]
        .iter()
        .position(|l| {
            let indented = l.starts_with(' ') || l.starts_with('\t');
            !indented && !l.trim().is_empty() && !l.trim_start().starts_with('#')
        })
        .map(|p| start + 1 + p)
        .unwrap_or(lines.len());
    Some((start, end))
}

/// 들여쓴 `key: value` 줄(주석 아님)의 키와 값. 값 뒤 주석은 뗀다.
fn key_value(line: &str) -> Option<(&str, &str)> {
    let body = line.trim_start();
    if body.starts_with('#') || body.len() == line.len() {
        return None;
    }
    let (key, value) = body.split_once(':')?;
    let value = match value.find(" #") {
        Some(i) => &value[..i],
        None => value,
    };
    Some((key.trim(), value.trim()))
}

/// `# key: ...` 꼴의 주석 줄이면 그 키.
fn commented_key(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('#')?.trim_start();
    let (key, _) = rest.split_once(':')?;
    let key = key.trim();
    (!key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric())).then_some(key)
}

fn unquote(value: &str) -> String {
    let v = value.trim();
    v.strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(v)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `wslc settings`가 만드는 틀(wslc 3.0.5 실행 파일에 든 것, 앞부분).
    const TEMPLATE: &str = r#"# wslc user settings
# https://aka.ms/wslc-settings

session:
  # Number of virtual CPUs allocated to the session (e.g. 4 default: all available CPUs)
  # cpuCount: default

  # Memory limit for the session (e.g. 2GB default: half of available memory)
  # memorySize: default

  # Maximum disk image size (e.g. 500GB default: 1TB)
  # maxStorageSize: default

  # Seconds an idle session VM stays running before it is torn down (default: 30)
  # idleTimeout: default

# Credential storage backend: "wincred" or "file" (default: wincred)
# credentialStore: wincred
"#;

    #[test]
    fn sizes_follow_the_documented_units() {
        assert_eq!(parse_size("500GB").unwrap(), 500 << 30);
        assert_eq!(parse_size("8g").unwrap(), 8 << 30);
        assert_eq!(parse_size("1TB").unwrap(), 1 << 40);
        assert_eq!(parse_size("1048576").unwrap(), 1 << 20);
        assert!(parse_size("1KB").is_err(), "1MB 미만");
        assert!(parse_size("10XB").is_err());
        assert!(parse_size("GB").is_err());
        assert!(parse_size("-5GB").is_err());
    }

    #[test]
    fn normalize_checks_each_key() {
        assert_eq!(SessionKey::CpuCount.normalize(" 4 "), Ok(Some("4".into())));
        assert_eq!(SessionKey::CpuCount.normalize("default"), Ok(None));
        assert_eq!(SessionKey::CpuCount.normalize(""), Ok(None));
        assert!(SessionKey::CpuCount.normalize("0").is_err());
        assert!(SessionKey::IdleTimeout.normalize("abc").is_err());
        assert_eq!(
            SessionKey::MaxStorageSize.normalize("200GB"),
            Ok(Some("200GB".into()))
        );
        assert!(SessionKey::MemorySize.normalize("lots").is_err());
        assert!(SessionKey::StoragePath.normalize("D:\\x").is_err());
    }

    #[test]
    fn template_values_are_defaults() {
        let s = SettingsText {
            text: TEMPLATE.into(),
        };
        for key in SessionKey::EDITABLE {
            assert_eq!(s.get(key), None, "{key:?}");
        }
    }

    #[test]
    fn setting_uncomments_the_template_line_and_keeps_everything_else() {
        let mut s = SettingsText {
            text: TEMPLATE.into(),
        };
        s.set(SessionKey::MaxStorageSize, Some("200GB")).unwrap();
        assert_eq!(s.get(SessionKey::MaxStorageSize).as_deref(), Some("200GB"));
        assert!(s.text.contains("  maxStorageSize: 200GB\n"));
        assert!(!s.text.contains("# maxStorageSize: default"));
        // 설명 주석과 다른 키는 그대로.
        assert!(s
            .text
            .contains("  # Maximum disk image size (e.g. 500GB default: 1TB)\n"));
        assert!(s.text.contains("  # cpuCount: default\n"));
        assert!(s.text.ends_with("# credentialStore: wincred\n"));
        assert_eq!(s.text.lines().count(), TEMPLATE.lines().count());

        // 다시 바꾸면 같은 줄을 고친다.
        s.set(SessionKey::MaxStorageSize, Some("300GB")).unwrap();
        assert_eq!(s.text.matches("maxStorageSize").count(), 1);
        // 기본값으로 돌리면 주석으로 되돌린다.
        s.set(SessionKey::MaxStorageSize, None).unwrap();
        assert_eq!(s.get(SessionKey::MaxStorageSize), None);
        assert!(s.text.contains("  # maxStorageSize: default\n"));
    }

    #[test]
    fn missing_file_gets_a_session_block() {
        let mut s = SettingsText::default();
        s.set(SessionKey::CpuCount, None).unwrap();
        assert_eq!(s.text, "", "기본값으로 두면 파일을 만들 내용이 없음");
        s.set(SessionKey::CpuCount, Some("4")).unwrap();
        s.set(SessionKey::MemorySize, Some("8GB")).unwrap();
        assert_eq!(s.get(SessionKey::CpuCount).as_deref(), Some("4"));
        assert_eq!(s.get(SessionKey::MemorySize).as_deref(), Some("8GB"));
        assert!(s.text.starts_with("session:\n"));
    }

    #[test]
    fn block_ends_at_the_next_top_level_key_and_crlf_is_kept() {
        let text = "session:\r\n    cpuCount: 2 # mine\r\nother:\r\n  cpuCount: 9\r\n";
        let mut s = SettingsText { text: text.into() };
        assert_eq!(s.get(SessionKey::CpuCount).as_deref(), Some("2"));
        s.set(SessionKey::IdleTimeout, Some("60")).unwrap();
        assert_eq!(
            s.text,
            "session:\r\n    idleTimeout: 60\r\n    cpuCount: 2 # mine\r\nother:\r\n  cpuCount: 9\r\n"
        );
        // 다른 블록의 같은 이름 키는 건드리지 않는다.
        s.set(SessionKey::CpuCount, Some("6")).unwrap();
        assert!(s.text.contains("    cpuCount: 6\r\n"));
        assert!(s.text.contains("  cpuCount: 9\r\n"));
    }

    #[test]
    fn flow_style_session_is_not_edited() {
        let text = "session: { cpuCount: 4 }\n";
        let mut s = SettingsText { text: text.into() };
        assert!(s.set(SessionKey::MaxStorageSize, Some("200GB")).is_err());
        assert_eq!(s.text, text, "파일을 그대로 둔다");
        // 블록 머리 뒤의 주석은 블록 형식이다.
        let mut ok = SettingsText {
            text: "session: # mine\n  cpuCount: 2\n".into(),
        };
        ok.set(SessionKey::CpuCount, Some("3")).unwrap();
        assert_eq!(ok.text, "session: # mine\n  cpuCount: 3\n");
    }

    #[test]
    fn quoted_values_are_read() {
        let s = SettingsText {
            text: "session:\n  storagePath: \"D:\\data\"\n".into(),
        };
        assert_eq!(s.get(SessionKey::StoragePath).as_deref(), Some("D:\\data"));
    }

    #[test]
    fn write_keeps_a_backup_of_the_original() {
        let dir = std::env::temp_dir().join(format!("wslc-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.yaml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, TEMPLATE).unwrap();

        let mut s = SettingsText::read(&path).unwrap();
        s.set(SessionKey::CpuCount, Some("2")).unwrap();
        s.write(&path).unwrap();
        s.set(SessionKey::CpuCount, Some("3")).unwrap();
        s.write(&path).unwrap();

        assert_eq!(
            std::fs::read_to_string(path.with_extension("yaml.bak")).unwrap(),
            TEMPLATE
        );
        let now = SettingsText::read(&path).unwrap();
        assert_eq!(now.get(SessionKey::CpuCount).as_deref(), Some("3"));
        assert!(!path.with_extension("yaml.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
