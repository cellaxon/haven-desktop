//! JSON 줄(한 줄에 기록 하나) 파일로 최근 기록을 남기는 도우미. 활동 기록과 파일 전송 기록이 함께 쓴다.
//!
//! - 읽기: 없으면 빈 목록. 깨진 줄(쓰다 끊긴 줄, UTF-8이 아닌 줄)은 건너뛰고 센다. 메모장이 붙인
//!   BOM은 무시한다. 파일을 읽지 못하면(잠김 등) 오류를 돌려준다. 그때 빈 목록으로 덮어쓰면 기록이
//!   사라지므로 부르는 쪽은 이번에 쓰지 않는다.
//! - 쓰기: 통째로 임시 파일에 쓰고 디스크에 내린 뒤 바꿔 넣는다(전원이 나가도 빈 파일이 남지 않게).
//!   저장마다 부르는 쪽이 번호를 올리고, 이미 더 새로운 번호로 쓴 뒤라면 건너뛴다(늦게 시작한 저장이
//!   먼저 끝나 옛 내용을 덮지 못하게). 번호는 기록을 가진 쪽이 [`SaveGate`]를 하나씩 들고 센다.
//! - 두 프로세스가 같은 파일에 쓰는 것은 막지 않는다(나중에 쓴 쪽이 이긴다). 앱은 하나만 뜬다.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::de::DeserializeOwned;
use serde::Serialize;

/// 읽은 기록과 건너뛴(깨진) 줄 수.
#[derive(Debug)]
pub struct Lines<T> {
    pub entries: VecDeque<T>,
    pub skipped: usize,
}

/// 기록 하나의 저장 순서를 지킨다. 기록을 가진 쪽(앱의 저장소 등)이 저장 번호와 함께 들고 있는다.
#[derive(Debug, Default)]
pub struct SaveGate(Mutex<u64>);

impl SaveGate {
    pub const fn new() -> Self {
        Self(Mutex::new(0))
    }
}

/// 오래된 것부터 읽는다. `max`개를 넘으면 오래된 것을 버린다.
pub fn load<T: DeserializeOwned>(path: &Path, max: usize) -> io::Result<Lines<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(Lines {
                entries: VecDeque::new(),
                skipped: 0,
            })
        }
        Err(e) => return Err(e),
    };
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let mut entries = VecDeque::new();
    let mut skipped = 0;
    for line in bytes.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice(line) {
            Ok(entry) => entries.push_back(entry),
            Err(_) => skipped += 1,
        }
    }
    while entries.len() > max {
        entries.pop_front();
    }
    Ok(Lines { entries, skipped })
}

/// 최근 `max`개를 쓴다. `generation`이 이 기록에 이미 쓴 번호보다 작으면 쓰지 않고 `false`.
pub fn save<T: Serialize>(
    path: &Path,
    entries: &VecDeque<T>,
    max: usize,
    generation: u64,
    gate: &SaveGate,
) -> io::Result<bool> {
    let mut written = gate.0.lock().unwrap_or_else(|e| e.into_inner());
    if generation < *written {
        return Ok(false);
    }
    write(path, entries, max)?;
    *written = generation;
    Ok(true)
}

/// 순서를 따지지 않고 쓴다. 다른 저장과 겹치지 않을 때만(앱을 시작하며 한 번 등) 쓴다.
pub fn write<T: Serialize>(path: &Path, entries: &VecDeque<T>, max: usize) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let skip = entries.len().saturating_sub(max);
    let mut text = Vec::new();
    for entry in entries.iter().skip(skip) {
        serde_json::to_writer(&mut text, entry).map_err(io::Error::other)?;
        text.push(b'\n');
    }
    let tmp = tmp_path(path);
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// `activity.jsonl` → `activity.jsonl.<pid>.tmp`.
fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("wslc-core-jsonl-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn broken_lines_bom_and_bad_bytes_are_handled() {
        let dir = TempDir::new("broken");
        let path = dir.join("broken.jsonl");
        fs::write(&path, b"\xEF\xBB\xBF1\r\n{nope\n\n\xFF\xFE\n2\n").unwrap();
        let loaded: Lines<u32> = load(&path, 10).unwrap();
        assert_eq!(loaded.entries, [1, 2], "BOM 뒤 첫 줄도 읽는다");
        assert_eq!(loaded.skipped, 2, "깨진 줄과 UTF-8이 아닌 줄");
    }

    #[test]
    fn a_missing_file_is_empty_and_old_entries_are_dropped() {
        let dir = TempDir::new("limits");
        let loaded: Lines<u32> = load(&dir.join("missing.jsonl"), 10).unwrap();
        assert!(loaded.entries.is_empty());
        let path = dir.join("many.jsonl");
        let gate = SaveGate::new();
        assert!(save(&path, &(0..5).collect(), 3, 1, &gate).unwrap());
        let loaded: Lines<u32> = load(&path, 2).unwrap();
        assert_eq!(loaded.entries, [3, 4], "쓸 때 3개, 읽을 때 2개만");
    }

    #[test]
    fn saves_replace_the_file_in_order() {
        let dir = TempDir::new("order");
        let path = dir.join("order.jsonl");
        let gate = SaveGate::new();
        assert!(save(&path, &VecDeque::from([1u32]), 10, 1, &gate).unwrap());
        // 있는 파일을 바꿔 넣는다.
        assert!(save(&path, &VecDeque::from([2u32]), 10, 2, &gate).unwrap());
        // 늦게 끝난 옛 저장은 건너뛰고 그렇다고 알린다.
        assert!(!save(&path, &VecDeque::from([9u32]), 10, 1, &gate).unwrap());
        assert_eq!(load::<u32>(&path, 10).unwrap().entries, [2]);
        // 다른 기록은 번호를 따로 센다.
        let other = dir.join("other.jsonl");
        assert!(save(&other, &VecDeque::from([1u32]), 10, 1, &SaveGate::new()).unwrap());
        // 임시 파일이 남지 않는다.
        let leftovers = fs::read_dir(&dir.0)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .to_string_lossy()
                    .ends_with(".tmp")
            })
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn a_failed_write_leaves_no_temp_file() {
        let dir = TempDir::new("fail");
        // 바꿔 넣을 자리에 폴더가 있으면 바꿔 넣기가 실패한다.
        let path = dir.join("taken.jsonl");
        fs::create_dir_all(path.join("inside")).unwrap();
        assert!(write(&path, &VecDeque::from([1u32]), 10).is_err());
        assert!(!tmp_path(&path).exists());
    }
}
