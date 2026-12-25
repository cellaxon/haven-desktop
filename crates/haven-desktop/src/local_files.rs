//! Windows 쪽 파일 목록: 전송 창의 왼쪽 칸이 쓴다.
//!
//! 폴더는 `None`이 "내 PC"(드라이브 목록), `Some(path)`가 그 폴더다. 목록은 폴더 먼저, 그다음
//! 이름 순(대소문자 무시). 링크·정션은 따라가서 폴더인지 본다. 하나를 읽지 못해도 목록은 보인다.

use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq)]
pub struct LocalEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    /// 수정 시각(유닉스 초). 드라이브나 읽지 못한 항목은 없다.
    pub modified: Option<i64>,
    /// 드라이브(내 PC 목록의 항목).
    pub is_drive: bool,
    /// 정보를 읽지 못했다(권한 없음 등). 흐리게 보이고 올리거나 열지 않는다.
    pub unreadable: bool,
}

/// 폴더 안을 읽는다.
pub fn list(dir: &Path) -> io::Result<Vec<LocalEntry>> {
    let mut entries = Vec::new();
    for item in std::fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        // 링크·정션은 따라간다. 끊긴 링크는 링크 자체의 정보로.
        let meta = std::fs::metadata(&path).or_else(|_| item.metadata());
        let unreadable = meta.is_err();
        let (is_dir, size, modified) = match &meta {
            Ok(m) => (
                m.is_dir(),
                if m.is_dir() { 0 } else { m.len() },
                m.modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64),
            ),
            Err(_) => (false, 0, None),
        };
        entries.push(LocalEntry {
            name,
            path,
            is_dir,
            size,
            modified,
            is_drive: false,
            unreadable,
        });
    }
    sort(&mut entries);
    Ok(entries)
}

pub fn sort(entries: &mut [LocalEntry]) {
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// 내 PC: 있는 드라이브들(`C:\` 등). 드라이브 안을 건드리지 않으므로 빈 CD 드라이브에서도 빠르다.
pub fn drives() -> Vec<LocalEntry> {
    drive_letters()
        .into_iter()
        .map(|letter| {
            let name = format!("{letter}:\\");
            LocalEntry {
                path: PathBuf::from(&name),
                name,
                is_dir: true,
                size: 0,
                modified: None,
                is_drive: true,
                unreadable: false,
            }
        })
        .collect()
}

#[cfg(windows)]
fn drive_letters() -> Vec<char> {
    // SAFETY: 인자가 없고 비트 마스크만 돌려준다.
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .collect()
}

#[cfg(not(windows))]
fn drive_letters() -> Vec<char> {
    Vec::new()
}

/// 위 폴더. 드라이브 맨 위(`C:\`)에서는 내 PC(`None`).
pub fn parent(dir: &Path) -> Option<PathBuf> {
    dir.parent().map(Path::to_path_buf)
}

/// 경로 입력을 폴더로. 빈 칸은 내 PC(`Ok(None)`). `C:`처럼 드라이브만 쓰면 그 드라이브 맨 위.
/// 상대 경로(`Users`, `C:foo`)는 앱의 작업 폴더를 기준으로 읽히므로 받지 않는다(`Err`).
pub fn parse_input(text: &str) -> Result<Option<PathBuf>, ()> {
    let text = text.trim().trim_matches('"');
    if text.is_empty() {
        return Ok(None);
    }
    let mut path = text.replace('/', "\\");
    if path.len() == 2 && path.ends_with(':') {
        path.push('\\');
    }
    let path = PathBuf::from(path);
    if path.is_absolute() {
        Ok(Some(path))
    } else {
        Err(())
    }
}

/// 처음 보일 폴더: 내려받기 폴더, 없으면 사용자 폴더, 그것도 없으면 내 PC.
pub fn default_dir() -> Option<PathBuf> {
    #[cfg(feature = "automation")]
    if let Some(dir) = crate::automation::sample_files_dir() {
        return Some(dir);
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    let downloads = home.join("Downloads");
    if downloads.is_dir() {
        Some(downloads)
    } else if home.is_dir() {
        Some(home)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_come_first_then_names_ignoring_case() {
        let dir = std::env::temp_dir().join(format!(
            "haven-desktop-local-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(dir.join("zeta")).unwrap();
        std::fs::create_dir_all(dir.join("Alpha")).unwrap();
        std::fs::write(dir.join("b.txt"), "12345").unwrap();
        std::fs::write(dir.join("A.log"), "").unwrap();
        let entries = list(&dir).unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "zeta", "A.log", "b.txt"]);
        let b = entries.iter().find(|e| e.name == "b.txt").unwrap();
        assert_eq!(b.size, 5);
        assert!(b.modified.is_some());
        assert_eq!(b.path, dir.join("b.txt"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(list(Path::new(r"Z:\haven-desktop\does-not-exist")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn drive_roots_go_up_to_this_pc() {
        assert_eq!(parent(Path::new(r"C:\")), None);
        assert_eq!(
            parent(Path::new(r"C:\Users\me")),
            Some(PathBuf::from(r"C:\Users"))
        );
        assert!(drives().iter().any(|d| d.name == r"C:\" && d.is_drive));
    }

    #[test]
    fn input_is_normalized() {
        assert_eq!(parse_input("  "), Ok(None));
        assert_eq!(parse_input("d:"), Ok(Some(PathBuf::from(r"d:\"))));
        assert_eq!(
            parse_input("\"C:/work/a b\""),
            Ok(Some(PathBuf::from(r"C:\work\a b")))
        );
        #[cfg(windows)]
        {
            assert_eq!(parse_input("Users"), Err(()));
            assert_eq!(parse_input("C:foo"), Err(()));
            assert!(parse_input(r"\\server\share\x").unwrap().is_some());
        }
    }
}
