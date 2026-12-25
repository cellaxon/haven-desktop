//! 화면 언어(한국어·영어).
//!
//! 문구는 호출하는 자리에 두 언어를 나란히 적는다: `tr("컨테이너", "Containers")`,
//! 형식 문구는 `tr!("실행 중 {n}개", "{n} running")`. 열쇠 이름을 따로 짓지 않아 문맥이 코드에 그대로
//! 남고, 빠진 번역은 컴파일 오류가 된다. 세 번째 언어가 필요해지면 번역 파일 방식으로 옮긴다.
//!
//! 언어는 시작할 때 한 번 정한다(`init`). 표와 메뉴가 만들 때 문구를 담아 두므로, 실행 중에 바꾸면
//! 다시 시작해야 모두 바뀐다.

use std::sync::atomic::{AtomicU8, Ordering};

/// 화면 언어.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ko,
    En,
}

impl Lang {
    /// 설정 파일과 환경 변수에 쓰는 이름.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::En => "en",
        }
    }

    /// `ko`, `ko-KR`, `en-US` 같은 이름을 읽는다. 모르는 언어면 `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let primary = text.trim().split(['-', '_']).next()?.to_ascii_lowercase();
        match primary.as_str() {
            "ko" => Some(Lang::Ko),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    /// Windows 표시 언어. 한국어면 한국어, 그 밖에는 영어.
    pub fn system() -> Self {
        #[cfg(windows)]
        {
            // LANGID의 아래 10비트가 주 언어. LANG_KOREAN = 0x12.
            let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
            if id & 0x3ff == 0x12 {
                return Lang::Ko;
            }
        }
        Lang::En
    }
}

/// 설정보다 우선하는 환경 변수. 예: `HAVEN_DESKTOP_LANG=en`. 영어 화면 스크린샷에 쓴다.
pub const ENV_VAR: &str = "HAVEN_DESKTOP_LANG";
/// 앞선 이름(WSLC Desktop 때). 새 이름이 없을 때만 읽는다.
pub const LEGACY_ENV_VAR: &str = "WSLC_DESKTOP_LANG";

const KO: u8 = 0;
const EN: u8 = 1;

static CURRENT: AtomicU8 = AtomicU8::new(KO);

/// 설정이 `choice`일 때 쓰게 될 언어. 환경 변수가 있으면 그것을, 없으면 `choice`(설정), 그것도
/// 없으면 Windows 표시 언어.
pub fn resolve(choice: Option<Lang>) -> Lang {
    std::env::var(ENV_VAR)
        .or_else(|_| std::env::var(LEGACY_ENV_VAR))
        .ok()
        .and_then(|v| Lang::parse(&v))
        .or(choice)
        .unwrap_or_else(Lang::system)
}

/// 시작할 때 언어를 정한다([`resolve`]).
pub fn init(choice: Option<Lang>) -> Lang {
    let lang = resolve(choice);
    set(lang);
    lang
}

fn set(lang: Lang) {
    let v = match lang {
        Lang::Ko => KO,
        Lang::En => EN,
    };
    CURRENT.store(v, Ordering::Relaxed);
}

/// 지금 언어. `init` 전에는 한국어. 테스트는 `init`을 부르지 않으므로 환경 변수와 상관없이
/// 한국어로 돌아 한국어 문구를 확인할 수 있다.
pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        EN => Lang::En,
        _ => Lang::Ko,
    }
}

/// 지금 언어로 고른다.
pub fn tr(ko: &'static str, en: &'static str) -> &'static str {
    pick(current(), ko, en)
}

/// 주어진 언어로 고른다.
pub fn pick<T>(lang: Lang, ko: T, en: T) -> T {
    match lang {
        Lang::Ko => ko,
        Lang::En => en,
    }
}

/// 형식 문구: `tr!("실행 중 {n}개", "{n} running")`. 두 문구 모두 같은 변수를 바로 쓴다.
#[macro_export]
macro_rules! tr {
    ($ko:literal, $en:literal $(,)?) => {
        match $crate::i18n::current() {
            $crate::i18n::Lang::Ko => format!($ko),
            $crate::i18n::Lang::En => format!($en),
        }
    };
    ($ko:literal, $en:literal, $($arg:tt)+) => {
        match $crate::i18n::current() {
            $crate::i18n::Lang::Ko => format!($ko, $($arg)+),
            $crate::i18n::Lang::En => format!($en, $($arg)+),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_tags() {
        assert_eq!(Lang::parse("ko"), Some(Lang::Ko));
        assert_eq!(Lang::parse("ko-KR"), Some(Lang::Ko));
        assert_eq!(Lang::parse("EN_us"), Some(Lang::En));
        assert_eq!(Lang::parse(" en "), Some(Lang::En));
        assert_eq!(Lang::parse("ja"), None);
        assert_eq!(Lang::parse(""), None);
    }

    #[test]
    fn code_round_trips() {
        for lang in [Lang::Ko, Lang::En] {
            assert_eq!(Lang::parse(lang.code()), Some(lang));
        }
    }

    #[test]
    fn pick_chooses_by_language() {
        assert_eq!(pick(Lang::Ko, "예", "Yes"), "예");
        assert_eq!(pick(Lang::En, "예", "Yes"), "Yes");
    }
}
