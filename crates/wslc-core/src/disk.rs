//! 세션 디스크(`storage.vhdx`)의 크기와 사용량.
//!
//! wslc 세션의 이미지·컨테이너·볼륨은 세션마다 하나의 가상 디스크
//! `<storagePath>\wslc\sessions\<세션>\storage.vhdx`에 들어 있다(기본 `storagePath`는
//! `%LOCALAPPDATA%`). 이 파일은 쓰는 만큼 커지지만, 안에서 지워도 Windows 쪽 크기는 줄지 않는다.
//! 그래서 두 값을 함께 본다.
//! - Windows 쪽: 파일 크기와 실제로 디스크에서 차지하는 크기, 드라이브 남은 공간.
//! - 세션 안: `df`로 본 컨테이너 데이터 디스크(`/var/lib/docker`)의 크기와 사용량.

use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// 세션 안에서 본 컨테이너 데이터 디스크.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestDisk {
    /// 파일 시스템 전체 크기(바이트). 디스크 한도와 거의 같다.
    pub size: u64,
    pub used: u64,
    pub available: u64,
}

/// 세션 안에서 잴 경로. 이미지·컨테이너·볼륨이 모두 여기에 있다.
pub const GUEST_DATA_PATH: &str = "/var/lib/docker";

/// `df -B1 <경로>` 출력에서 마지막 줄의 크기·사용·남은 바이트를 읽는다.
pub fn parse_df(output: &str) -> Result<GuestDisk> {
    let line = output
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("");
    let fields: Vec<&str> = line.split_whitespace().collect();
    // Filesystem 1B-blocks Used Available Use% Mounted-on
    let number = |i: usize| fields.get(i).and_then(|f| f.parse::<u64>().ok());
    match (fields.len() >= 6, number(1), number(2), number(3)) {
        (true, Some(size), Some(used), Some(available)) => Ok(GuestDisk {
            size,
            used,
            available,
        }),
        _ => Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "디스크 사용량을 읽지 못했습니다: {line:?}",
                "Couldn't read disk usage: {line:?}"
            ),
        }),
    }
}

/// 세션 저장 폴더. `storage_path`는 wslc 설정의 `session.storagePath`(없으면 기본값).
pub fn session_dir(storage_path: Option<&str>, session: &str) -> Option<PathBuf> {
    let base = match storage_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ => PathBuf::from(std::env::var_os("LOCALAPPDATA")?),
    };
    Some(base.join("wslc").join("sessions").join(session))
}

/// 저장 폴더에 있는 세션 디스크 파일.
pub fn storage_vhdx(dir: &Path) -> PathBuf {
    dir.join("storage.vhdx")
}

/// Windows 쪽 파일 크기.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostFile {
    /// 파일 길이.
    pub length: u64,
    /// 실제로 디스크에서 차지하는 크기(sparse·압축 파일이면 길이보다 작다).
    pub allocated: u64,
}

pub fn host_file(path: &Path) -> Option<HostFile> {
    let length = std::fs::metadata(path).ok()?.len();
    Some(HostFile {
        length,
        allocated: allocated_size(path).unwrap_or(length),
    })
}

/// 경로가 있는 드라이브의 (남은 공간, 전체 크기).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriveSpace {
    pub free: u64,
    pub total: u64,
}

#[cfg(windows)]
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn allocated_size(path: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, INVALID_FILE_SIZE};
    let name = wide(path);
    let mut high = 0u32;
    let low = unsafe { GetCompressedFileSizeW(name.as_ptr(), &mut high) };
    if low == INVALID_FILE_SIZE && std::io::Error::last_os_error().raw_os_error() != Some(0) {
        return None;
    }
    Some(((high as u64) << 32) | low as u64)
}

#[cfg(not(windows))]
fn allocated_size(_: &Path) -> Option<u64> {
    None
}

/// 경로가 있는 드라이브의 공간. 경로가 아직 없거나 파일이면 가장 가까운 상위 폴더로 잰다.
#[cfg(windows)]
pub fn drive_space(path: &Path) -> Option<DriveSpace> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let existing = path.ancestors().find(|p| p.is_dir())?;
    let name = wide(existing);
    let (mut free, mut total) = (0u64, 0u64);
    let ok =
        unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0).then_some(DriveSpace { free, total })
}

#[cfg(not(windows))]
pub fn drive_space(_: &Path) -> Option<DriveSpace> {
    None
}

/// 세션 디스크 한 개의 상태(세션 안 사용량은 따로 잰다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDisk {
    pub session: String,
    pub vhdx: PathBuf,
    /// 파일이 아직 없으면(세션을 한 번도 시작하지 않음) `None`.
    pub file: Option<HostFile>,
    pub drive: Option<DriveSpace>,
}

impl SessionDisk {
    pub fn probe(storage_path: Option<&str>, session: &str) -> Option<SessionDisk> {
        let dir = session_dir(storage_path, session)?;
        let vhdx = storage_vhdx(&dir);
        Some(SessionDisk {
            session: session.to_string(),
            file: host_file(&vhdx),
            drive: drive_space(&vhdx),
            vhdx,
        })
    }
}

/// 세션 안에서 지웠지만 Windows 파일에는 남아 있는 크기의 어림값.
/// 파일 시스템 메타데이터 몫이 있어 실제로 되찾을 수 있는 양은 이보다 조금 작다.
pub fn reclaimable(file: HostFile, guest: GuestDisk) -> u64 {
    file.allocated.saturating_sub(guest.used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn df_output_from_a_real_session() {
        // `wslc system session run df -B1 /var/lib/docker` (wslc 3.0.5).
        let out = "Filesystem         1B-blocks      Used     Available Use% Mounted on\n\
                   /dev/sdc       1081101176832 752496640 1025356324864   1% /var/lib/docker\n";
        assert_eq!(
            parse_df(out).unwrap(),
            GuestDisk {
                size: 1081101176832,
                used: 752496640,
                available: 1025356324864,
            }
        );
    }

    #[test]
    fn df_errors_are_reported() {
        assert!(parse_df("").is_err());
        assert!(parse_df("df: /var/lib/docker: No such file or directory").is_err());
    }

    #[test]
    fn session_dir_uses_the_setting_or_localappdata() {
        let dir = session_dir(Some(r"D:\data"), "wslc-cli-me").unwrap();
        assert_eq!(dir, PathBuf::from(r"D:\data\wslc\sessions\wslc-cli-me"));
        assert_eq!(
            storage_vhdx(&dir),
            PathBuf::from(r"D:\data\wslc\sessions\wslc-cli-me\storage.vhdx")
        );
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            assert_eq!(
                session_dir(None, "s").unwrap(),
                PathBuf::from(local).join("wslc").join("sessions").join("s")
            );
        }
    }

    #[test]
    fn reclaimable_never_goes_negative() {
        let guest = GuestDisk {
            size: 100,
            used: 70,
            available: 30,
        };
        let file = HostFile {
            length: 200,
            allocated: 180,
        };
        assert_eq!(reclaimable(file, guest), 110);
        let small = HostFile {
            length: 50,
            allocated: 50,
        };
        assert_eq!(reclaimable(small, guest), 0);
    }

    #[cfg(windows)]
    #[test]
    fn host_sizes_of_a_real_file() {
        let path = std::env::temp_dir().join(format!("wslc-disk-test-{}", std::process::id()));
        std::fs::write(&path, vec![1u8; 10_000]).unwrap();
        let file = host_file(&path).unwrap();
        assert_eq!(file.length, 10_000);
        assert!(file.allocated >= 10_000 || file.allocated == 0);
        let drive = drive_space(&path).unwrap();
        assert!(drive.total > 0 && drive.free <= drive.total);
        // 아직 없는 경로는 상위 폴더의 드라이브로 본다.
        assert!(drive_space(&path.join("nope").join("deeper")).is_some());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(host_file(&path), None);
    }
}
