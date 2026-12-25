//! tar 파일 엿보기: 이미지 묶음(`wslc save`로 만든 것)인지 컨테이너 파일 시스템(`wslc export`)인지.
//!
//! "불러오기"와 "가져오기"를 바꿔 쓰면 쓸모없는 이미지가 생기거나 알기 어려운 오류가 난다. 맨 위에
//! `manifest.json`·`index.json`·`oci-layout`이 있으면 이미지 묶음이다. 머리(512바이트)만 읽고 내용은
//! 건너뛰므로 큰 파일도 빠르다.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// 살펴볼 항목 수의 한도. 이미지 묶음의 표시 파일은 대개 앞쪽에 있다.
const MAX_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TarKind {
    /// 이미지 묶음(불러오기로 쓴다).
    ImageArchive,
    /// 그 밖의 tar(파일 시스템으로 가져올 수 있다).
    Filesystem,
}

/// tar의 종류. 읽을 수 없거나 tar가 아니면 `None`(판단하지 않고 wslc에 맡긴다).
pub fn tar_kind(path: &Path) -> Option<TarKind> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 512];
    let mut saw_entry = false;
    for _ in 0..MAX_ENTRIES {
        if file.read_exact(&mut header).is_err() {
            break;
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        // ustar 표시가 없으면 tar가 아니다(오래된 v7 tar는 드물어 다루지 않는다).
        if &header[257..262] != b"ustar" {
            return None;
        }
        saw_entry = true;
        let name = field(&header[0..100]);
        let prefix = field(&header[345..500]);
        let full = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let root = full.trim_start_matches("./");
        if matches!(root, "manifest.json" | "index.json" | "oci-layout") {
            return Some(TarKind::ImageArchive);
        }
        let size = octal(&header[124..136])?;
        let blocks = size.div_ceil(512);
        file.seek(SeekFrom::Current((blocks * 512) as i64)).ok()?;
    }
    saw_entry.then_some(TarKind::Filesystem)
}

fn field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn octal(bytes: &[u8]) -> Option<u64> {
    let text = field(bytes);
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text.trim_matches(|c: char| c == ' ' || c == '\0'), 8).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 머리 하나: 이름, 크기, 그리고 내용(512 단위로 채움).
    fn entry(name: &str, body: &[u8]) -> Vec<u8> {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        let size = format!("{:011o}\0", body.len());
        h[124..136].copy_from_slice(size.as_bytes());
        h[156] = b'0';
        h[257..263].copy_from_slice(b"ustar\0");
        let mut out = h.to_vec();
        out.extend_from_slice(body);
        out.resize(out.len().div_ceil(512) * 512, 0);
        out
    }

    fn write(name: &str, entries: &[Vec<u8>]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "haven-tar-{name}-{}-{:?}.tar",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut bytes: Vec<u8> = entries.concat();
        bytes.extend_from_slice(&[0u8; 1024]);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn image_archives_and_filesystems() {
        let image = write(
            "image",
            &[
                entry("blobs/sha256/abc", &[1; 700]),
                entry("index.json", b"{}"),
                entry("manifest.json", b"[]"),
            ],
        );
        assert_eq!(tar_kind(&image), Some(TarKind::ImageArchive));
        let rootfs = write(
            "rootfs",
            &[entry("etc/hostname", b"x\n"), entry("bin/sh", &[0; 1500])],
        );
        assert_eq!(tar_kind(&rootfs), Some(TarKind::Filesystem));
        // 맨 위가 아닌 manifest.json은 이미지 묶음 표시가 아니다.
        let nested = write("nested", &[entry("app/manifest.json", b"{}")]);
        assert_eq!(tar_kind(&nested), Some(TarKind::Filesystem));
        for p in [image, rootfs, nested] {
            std::fs::remove_file(p).ok();
        }
    }

    #[test]
    fn non_tar_files_are_left_to_wslc() {
        let path = std::env::temp_dir().join(format!("haven-not-tar-{}.bin", std::process::id()));
        std::fs::write(&path, vec![7u8; 2048]).unwrap();
        assert_eq!(tar_kind(&path), None);
        std::fs::remove_file(&path).ok();
        assert_eq!(tar_kind(Path::new(r"Z:\haven\nope.tar")), None);
    }
}
