//! 첫 실행 점검: wslc가 있는지, 지원하는 버전인지, 서비스에 연결되는지.

use std::fmt;

use crate::{Backend, ErrorKind, Info};

/// 버전 번호. `3.0.5.0`처럼 최대 네 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u32; 4]);

/// 이 앱이 확인한 가장 낮은 wslc 버전.
pub const MIN_SUPPORTED: Version = Version([3, 0, 5, 0]);

/// 재시작 정책 `on-failure`, `unless-stopped`를 받기 시작한 버전. 그 전에는 `no`와 `always`뿐이다.
const FULL_RESTART: Version = Version([3, 1, 0, 0]);

impl Version {
    /// `--restart`에 `on-failure[:N]`와 `unless-stopped`도 쓸 수 있는가.
    pub fn supports_full_restart(self) -> bool {
        self >= FULL_RESTART
    }

    /// 문구 안에서 처음 나오는 `숫자.숫자…`를 읽는다. 예: `wslc 3.0.5.0` → 3.0.5.0
    pub fn parse(text: &str) -> Option<Self> {
        text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .filter(|token| token.contains('.'))
            .find_map(|token| {
                let parts: Vec<u32> = token
                    .split('.')
                    .filter(|p| !p.is_empty())
                    .map(str::parse)
                    .collect::<Result<_, _>>()
                    .ok()?;
                if parts.len() < 2 || parts.len() > 4 {
                    return None;
                }
                let mut out = [0; 4];
                out[..parts.len()].copy_from_slice(&parts);
                Some(Version(out))
            })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}

/// 점검 결과.
#[derive(Debug, Clone, PartialEq)]
pub enum Health {
    Ready {
        version: Version,
        info: Info,
    },
    /// wslc 실행 파일이 없다.
    NotInstalled,
    /// 버전이 너무 낮거나 읽을 수 없다. `found`는 `wslc --version`의 출력 그대로다.
    Unsupported {
        found: String,
    },
    /// wslc는 있지만 서비스에 연결되지 않는다(WSL 비활성 등). `message`는 CLI 문구 그대로다.
    Unavailable {
        message: String,
    },
}

/// 블로킹. UI 스레드에서 부르지 않는다.
pub fn check(backend: &dyn Backend) -> Health {
    let text = match backend.version() {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotInstalled => return Health::NotInstalled,
        Err(err) => {
            return Health::Unavailable {
                message: err.to_string(),
            };
        }
    };
    let version = match Version::parse(&text) {
        Some(version) if version >= MIN_SUPPORTED => version,
        _ => return Health::Unsupported { found: text },
    };
    match backend.info() {
        Ok(info) => Health::Ready { version, info },
        Err(err) => Health::Unavailable {
            message: err.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(Version::parse("wslc 3.0.5.0"), Some(Version([3, 0, 5, 0])));
        assert_eq!(
            Version::parse("wslc version 4.1"),
            Some(Version([4, 1, 0, 0]))
        );
        assert_eq!(Version::parse("3.10.2"), Some(Version([3, 10, 2, 0])));
        assert_eq!(Version::parse("wslc"), None);
        assert_eq!(Version::parse(""), None);
        assert_eq!(Version([3, 0, 5, 0]).to_string(), "3.0.5.0");
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(Version::parse("3.0.10").unwrap() > Version::parse("3.0.9").unwrap());
        assert!(Version::parse("3.0.4.9").unwrap() < MIN_SUPPORTED);
        assert!(Version::parse("3.0.5").unwrap() >= MIN_SUPPORTED);
        assert!(!Version::parse("wslc 3.0.5.0")
            .unwrap()
            .supports_full_restart());
        assert!(Version::parse("wslc 3.1.0.0")
            .unwrap()
            .supports_full_restart());
    }
}
