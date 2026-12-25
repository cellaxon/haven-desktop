//! 앱이 어떤 경로로 설치되었는지(배포 경로)와 그에 따른 데이터 위치.
//!
//! - MSIX 패키지(Store): 실행 중 패키지 정보가 있다. 업데이트는 Store가 한다.
//! - zip: 릴리스 자동화가 `HAVEN_DESKTOP_DIST=zip`으로 빌드한 실행 파일.
//! - 소스 빌드: `cargo install`·`cargo run` 등 그 밖의 모든 빌드.
//!
//! MSIX 앱이 `%APPDATA%` 같은 공용 위치에 새 파일을 쓰면 Windows가 패키지 전용 위치로 몰래 옮긴다
//! (파일 시스템 가상화). 앱 자신은 원래 경로로 읽고 쓸 수 있지만, 탐색기로 "폴더 열기"를 하면 빈 폴더가
//! 보이고, 제거해도 남을 수 있다. 그래서 패키지로 돌 때는 처음부터 패키지 데이터 폴더(`LocalState`)를
//! 쓴다. 이 폴더는 가상화되지 않고, 앱을 제거하면 Windows가 함께 지운다.

use std::path::PathBuf;

/// 앱 폴더 이름(패키지가 아닐 때 `%APPDATA%`·`%LOCALAPPDATA%` 아래).
const APP_DIR: &str = "haven-desktop";
/// 앞선 이름(WSLC Desktop) 때의 폴더 이름. 처음 실행할 때 새 이름으로 옮긴다.
const LEGACY_APP_DIR: &str = "wslc-desktop";
/// 앞선 이름 때의 로그 파일 이름들(지금 것과 돌려 놓은 것). 옮긴 뒤 지운다.
const LEGACY_LOGS: [&str; 2] = ["wslc-desktop.log", "wslc-desktop.old.log"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Channel {
    /// MSIX 패키지. 값은 패키지 패밀리 이름.
    Packaged(String),
    Zip,
    Source,
}

impl Channel {
    /// 지금 실행 중인 앱의 배포 경로.
    pub fn current() -> Channel {
        if let Some(family) = package_family_name() {
            return Channel::Packaged(family);
        }
        Channel::from_build(option_env!("HAVEN_DESKTOP_DIST"))
    }

    fn from_build(dist: Option<&str>) -> Channel {
        match dist {
            Some("zip") => Channel::Zip,
            _ => Channel::Source,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            // 로컬 시험 등록도 여기에 든다. Store 서명 여부는 업데이트 동작과 상관없어 가리지 않는다.
            Channel::Packaged(_) => wslc_core::i18n::tr("MSIX 패키지", "MSIX package"),
            Channel::Zip => "zip",
            Channel::Source => wslc_core::i18n::tr("소스 빌드(cargo)", "Source build (cargo)"),
        }
    }
}

/// 설정·로그를 둘 폴더.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDirs {
    /// 설정 파일이 들어갈 폴더.
    pub config: PathBuf,
    /// 진단 로그가 들어갈 폴더.
    pub logs: PathBuf,
}

impl DataDirs {
    pub fn for_channel(channel: &Channel) -> Option<DataDirs> {
        // 자동 점검 모드는 점검용 폴더만 쓴다(사용자 설정·기록을 건드리지 않게).
        #[cfg(feature = "automation")]
        if let Some(home) = crate::automation::home() {
            return Some(DataDirs {
                config: home.join("config"),
                logs: home.join("logs"),
            });
        }
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
        Self::resolve(channel, local, roaming)
    }

    fn resolve(
        channel: &Channel,
        local: Option<PathBuf>,
        roaming: Option<PathBuf>,
    ) -> Option<DataDirs> {
        match channel {
            Channel::Packaged(family) => {
                let state = local?.join("Packages").join(family).join("LocalState");
                Some(DataDirs {
                    config: state.clone(),
                    logs: state.join("logs"),
                })
            }
            Channel::Zip | Channel::Source => Some(DataDirs {
                config: roaming?.join(APP_DIR),
                logs: local?.join(APP_DIR).join("logs"),
            }),
        }
    }
}

/// 앞선 이름(WSLC Desktop) 때의 설정·로그 폴더를 새 이름으로 옮긴다. 패키지가 아닐 때만, 새 폴더가
/// 아직 없을 때만 한다. 옛 앱이 떠 있어 폴더를 옮기지 못하면 설정 파일들만 복사한다.
/// 돌려주는 글은 진단 로그에 남길 일들이다(로그를 열기 전에 부르므로).
pub fn migrate_legacy_dirs(channel: &Channel) -> Vec<String> {
    if matches!(channel, Channel::Packaged(_)) {
        return Vec::new();
    }
    let mut notes = Vec::new();
    for base in ["APPDATA", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
    {
        if let Some(note) = migrate_dir(&base.join(LEGACY_APP_DIR), &base.join(APP_DIR)) {
            notes.push(note);
        }
    }
    notes
}

fn migrate_dir(old: &std::path::Path, new: &std::path::Path) -> Option<String> {
    if !old.is_dir() {
        return None;
    }
    if new.exists() {
        // 지난번에 옛 앱이 로그를 쥐고 있어 못 옮겼으면 새 폴더가 이미 생겼다. 옛 폴더에 로그만
        // 남았으면(설정은 복사했다) 이제 지운다.
        let only_logs = std::fs::read_dir(old)
            .is_ok_and(|items| items.flatten().all(|e| e.file_name() == "logs"));
        return (only_logs && std::fs::remove_dir_all(old).is_ok())
            .then(|| format!("앞선 이름의 로그 폴더를 지움: {}", old.display()));
    }
    if std::fs::rename(old, new).is_ok() {
        for log in LEGACY_LOGS {
            let _ = std::fs::remove_file(new.join("logs").join(log));
        }
        return Some(format!(
            "앞선 이름의 폴더를 옮김: {} → {}",
            old.display(),
            new.display()
        ));
    }
    // 옛 앱이 로그를 열고 있으면 옮기지 못한다. 설정과 내려받은 파일 목록만 복사한다.
    let mut copied = Vec::new();
    for name in ["settings.json", "downloads.json"] {
        let from = old.join(name);
        if from.is_file()
            && std::fs::create_dir_all(new).is_ok()
            && std::fs::copy(&from, new.join(name)).is_ok()
        {
            copied.push(name);
        }
    }
    (!copied.is_empty()).then(|| {
        format!(
            "앞선 이름의 폴더를 옮기지 못해 복사함: {} → {} ({})",
            old.display(),
            new.display(),
            copied.join(", ")
        )
    })
}

/// MSIX 패키지 안에서 돌면 패키지 패밀리 이름, 아니면 `None`.
#[cfg(windows)]
fn package_family_name() -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;

    let mut len: u32 = 0;
    // 패키지가 아니면 APPMODEL_ERROR_NO_PACKAGE, 패키지면 필요한 길이와 함께 버퍼 부족을 돌려준다.
    let rc = unsafe { GetCurrentPackageFamilyName(&mut len, std::ptr::null_mut()) };
    if rc != ERROR_INSUFFICIENT_BUFFER || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    let rc = unsafe { GetCurrentPackageFamilyName(&mut len, buf.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16(&buf[..end])
        .ok()
        .filter(|s| !s.is_empty())
}

#[cfg(not(windows))]
fn package_family_name() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_do_not_run_inside_a_package() {
        assert_eq!(package_family_name(), None);
    }

    #[test]
    fn build_marker_selects_zip_otherwise_source() {
        assert_eq!(Channel::from_build(Some("zip")), Channel::Zip);
        assert_eq!(Channel::from_build(None), Channel::Source);
        assert_eq!(Channel::from_build(Some("other")), Channel::Source);
    }

    #[test]
    fn packaged_data_lives_in_package_local_state() {
        let dirs = DataDirs::resolve(
            &Channel::Packaged("Fam_abc".into()),
            Some(PathBuf::from(r"C:\L")),
            Some(PathBuf::from(r"C:\R")),
        )
        .unwrap();
        let state = PathBuf::from(r"C:\L\Packages\Fam_abc\LocalState");
        assert_eq!(dirs.config, state);
        assert_eq!(dirs.logs, state.join("logs"));
    }

    #[test]
    fn unpackaged_data_uses_appdata_folders() {
        let dirs = DataDirs::resolve(
            &Channel::Zip,
            Some(PathBuf::from(r"C:\L")),
            Some(PathBuf::from(r"C:\R")),
        )
        .unwrap();
        assert_eq!(dirs.config, PathBuf::from(r"C:\R\haven-desktop"));
        assert_eq!(dirs.logs, PathBuf::from(r"C:\L\haven-desktop\logs"));
        assert_eq!(DataDirs::resolve(&Channel::Source, None, None), None);
    }

    #[test]
    fn legacy_folders_move_to_the_new_name_once() {
        let base =
            std::env::temp_dir().join(format!("haven-desktop-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (old, new) = (base.join(LEGACY_APP_DIR), base.join(APP_DIR));
        std::fs::create_dir_all(old.join("logs")).unwrap();
        std::fs::write(old.join("settings.json"), "{}").unwrap();
        std::fs::write(old.join("logs").join(LEGACY_LOGS[0]), "old log").unwrap();
        std::fs::write(old.join("logs").join(LEGACY_LOGS[1]), "older").unwrap();

        assert!(migrate_dir(&old, &new).is_some());
        assert!(!old.exists());
        assert_eq!(
            std::fs::read_to_string(new.join("settings.json")).unwrap(),
            "{}"
        );
        for log in LEGACY_LOGS {
            assert!(
                !new.join("logs").join(log).exists(),
                "옛 이름의 로그는 지운다"
            );
        }

        // 새 폴더가 이미 있으면 건드리지 않는다.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), "old").unwrap();
        assert!(migrate_dir(&old, &new).is_none());
        assert_eq!(
            std::fs::read_to_string(new.join("settings.json")).unwrap(),
            "{}"
        );
        // 로그만 남은 옛 폴더(지난번에 못 옮김)는 지운다.
        std::fs::remove_file(old.join("settings.json")).unwrap();
        std::fs::create_dir_all(old.join("logs")).unwrap();
        std::fs::write(old.join("logs").join(LEGACY_LOGS[0]), "x").unwrap();
        assert!(migrate_dir(&old, &new).is_some());
        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
