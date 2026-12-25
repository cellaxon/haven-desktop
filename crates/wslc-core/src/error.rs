//! 오류 모델.
//!
//! 화면은 [`ErrorKind`]로 안내 방식을 고르고, 문구는 [`Error`]의 `Display`를 그대로 쓴다.

use std::{fmt, io};

use crate::i18n::tr;

#[derive(Debug)]
pub enum Error {
    /// wslc 실행 파일을 찾지 못함.
    NotInstalled,
    /// 실행 파일은 있지만 프로세스를 시작하지 못함(권한 등).
    Spawn(io::Error),
    /// CLI가 0이 아닌 코드로 끝남. `message`는 CLI가 출력한 문구 그대로다.
    Cli { code: Option<i32>, message: String },
    /// 정해진 시간 안에 끝나지 않아 프로세스를 끝냈다.
    Timeout { seconds: u64 },
    /// 출력 형식이 예상과 다름. wslc 버전 변화가 원인일 수 있다.
    Parse {
        source: serde_json::Error,
        /// 문제가 된 줄의 앞부분. 진단용.
        line: String,
    },
    /// 사용자가 취소해 프로세스를 끝냈다([`crate::cancel`]).
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotInstalled => f.write_str(tr(
                "wslc를 찾을 수 없습니다. WSL 컨테이너 기능이 포함된 WSL이 설치되어 있는지 확인하세요.",
                "Can't find wslc. Make sure WSL with the WSL container feature is installed.",
            )),
            Error::Spawn(e) => f.write_str(&crate::tr!(
                "wslc를 실행할 수 없습니다: {e}",
                "Couldn't run wslc: {e}"
            )),
            Error::Cli { message, .. } => f.write_str(message),
            Error::Timeout { seconds } => f.write_str(&crate::tr!(
                "wslc 명령이 {seconds}초 안에 끝나지 않아 중단했습니다.",
                "The wslc command didn't finish within {seconds} s and was stopped."
            )),
            Error::Parse { source, .. } => f.write_str(&crate::tr!(
                "wslc 출력 형식이 예상과 다릅니다(지원하지 않는 버전일 수 있습니다): {source}",
                "Unexpected wslc output (the version may be unsupported): {source}"
            )),
            Error::Cancelled => f.write_str(tr("취소했습니다.", "Cancelled.")),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Parse { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// 화면에서 안내 방식을 고르기 위한 분류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    NotInstalled,
    Spawn,
    Cli,
    Timeout,
    Parse,
    Cancelled,
}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Error::NotInstalled => ErrorKind::NotInstalled,
            Error::Spawn(_) => ErrorKind::Spawn,
            Error::Cli { .. } => ErrorKind::Cli,
            Error::Timeout { .. } => ErrorKind::Timeout,
            Error::Parse { .. } => ErrorKind::Parse,
            Error::Cancelled => ErrorKind::Cancelled,
        }
    }

    pub(crate) fn parse(source: serde_json::Error, line: &str) -> Self {
        Error::Parse {
            source,
            line: line.chars().take(200).collect(),
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        if err.kind() == io::ErrorKind::NotFound {
            Error::NotInstalled
        } else {
            Error::Spawn(err)
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
