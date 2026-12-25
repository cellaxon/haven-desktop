//! Windows 로그인 때 앱을 자동으로 시작한다.
//!
//! - zip·소스 빌드: 사용자 레지스트리의 Run 키(`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`)
//!   에 실행 파일과 `--background`를 등록한다. 관리자 권한이 필요 없고, 작업 관리자의 "시작 앱"
//!   에서도 끌 수 있다. 실행 파일을 옮기면 등록이 맞지 않으므로 화면에 다시 등록하라고 알린다.
//! - MSIX 패키지: 패키지 앱이 Run 키에 쓰면 패키지 안으로 가상화되어 듣지 않는다. 대신
//!   매니페스트의 시작 작업(기본 꺼짐)을 Windows 설정의 "시작 앱"에서 켠다.

/// 자동 시작으로 띄울 때 붙이는 인자. 창 없이 트레이로만 시작한다.
pub const BACKGROUND_ARG: &str = "--background";

// 테스트 빌드는 실제 Run 키를 쓰지 않으므로 아래 셋이 쓰이지 않는다.
/// Run 키에 쓰는 값 이름.
#[cfg_attr(test, allow(dead_code))]
const VALUE_NAME: &str = "Haven Desktop";
/// 앞선 이름(WSLC Desktop) 때의 값 이름. 처음 실행할 때 새 이름으로 옮긴다.
#[cfg_attr(test, allow(dead_code))]
const LEGACY_VALUE_NAME: &str = "WSLC Desktop";
#[cfg_attr(test, allow(dead_code))]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// 앞선 이름으로 등록된 자동 시작을 새 이름으로 옮긴다. 켜 두었으면 지금 실행 파일로 다시 등록하고
/// 옛 값은 지운다(옛 실행 파일 이름은 이제 없다). 패키지가 아닐 때만 부른다. 옮겼으면 그 일을 글로.
pub fn migrate_legacy(exe: &std::path::Path) -> Option<String> {
    let legacy = Location {
        key: RUN_KEY.into(),
        value: LEGACY_VALUE_NAME.into(),
    };
    migrate(&legacy, &Location::run_key(), exe)
}

fn migrate(legacy: &Location, new: &Location, exe: &std::path::Path) -> Option<String> {
    let old = imp::read(&legacy.key, &legacy.value)?;
    // 같은 폴더의 새 실행 파일일 때만 옮긴다. 다른 곳에 푼 사본(내려받기 폴더 등)이나 개발 빌드가
    // 등록을 가져가지 않게 한다. 다른 곳이면 옛 등록을 그대로 둔다.
    let old_exe = std::path::PathBuf::from(old.trim().trim_start_matches('"').split('"').next()?);
    let same_dir = old_exe.parent().zip(exe.parent()).is_some_and(|(a, b)| {
        a.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
    });
    if !same_dir {
        return None;
    }
    let command = command_for(exe);
    if new.state(&command) == State::Off {
        new.enable(&command).ok()?;
    }
    legacy.disable().ok();
    Some(format!(
        "앞선 이름의 자동 시작 등록을 옮김: {old} → {command}"
    ))
}

/// 자동 시작 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    /// 등록은 있지만 다른 경로의 실행 파일을 가리킨다(앱을 옮겼거나 다른 사본).
    Elsewhere(String),
}

/// 등록할 명령줄: `"<실행 파일>" --background`.
pub fn command_for(exe: &std::path::Path) -> String {
    format!("\"{}\" {BACKGROUND_ARG}", exe.display())
}

/// 레지스트리 위치. 테스트는 Run 키를 건드리지 않도록 다른 키를 쓴다.
#[derive(Debug, Clone)]
pub struct Location {
    key: String,
    value: String,
}

impl Location {
    #[cfg_attr(test, allow(dead_code))]
    pub fn run_key() -> Self {
        Self {
            key: RUN_KEY.into(),
            value: VALUE_NAME.into(),
        }
    }

    #[cfg(test)]
    pub fn for_test(name: &str) -> Self {
        Self {
            // 테스트마다 키를 따로 둔다. 정리할 때 키째 지우므로, 함께 쓰면 동시에 도는 테스트의 값도 지워진다.
            key: format!(r"Software\HavenDesktopTest-{name}"),
            value: name.into(),
        }
    }

    pub fn state(&self, command: &str) -> State {
        match imp::read(&self.key, &self.value) {
            None => State::Off,
            Some(v) if v.eq_ignore_ascii_case(command) => State::On,
            Some(v) => State::Elsewhere(v),
        }
    }

    pub fn enable(&self, command: &str) -> std::io::Result<()> {
        imp::write(&self.key, &self.value, command)
    }

    pub fn disable(&self) -> std::io::Result<()> {
        imp::delete(&self.key, &self.value)
    }

    /// 시험용 값과 (비었으면) 키를 지운다.
    #[cfg(test)]
    pub fn cleanup(&self) {
        let _ = self.disable();
        #[cfg(windows)]
        imp::delete_key(&self.key);
    }
}

/// 사용자 레지스트리(HKCU)에 문자열 값을 쓴다. 이미 같은 값이면 쓰지 않는다(토스트 앱 ID 등록에 쓴다).
#[cfg_attr(test, allow(dead_code))]
pub fn write_user_string(key: &str, value: &str, data: &str) -> std::io::Result<()> {
    if imp::read(key, value).as_deref() == Some(data) {
        return Ok(());
    }
    imp::write(key, value, data)
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn check(rc: u32) -> std::io::Result<()> {
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(rc as i32))
        }
    }

    pub fn read(key: &str, value: &str) -> Option<String> {
        let (key, value) = (wide(key), wide(value));
        let mut size = 0u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if rc != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2];
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16(&buf[..end]).ok()
    }

    pub fn write(key: &str, value: &str, data: &str) -> std::io::Result<()> {
        let (key, value, data) = (wide(key), wide(value), wide(data));
        check(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        })
    }

    /// 테스트가 만든 빈 키를 지운다.
    #[cfg(test)]
    pub fn delete_key(key: &str) {
        let key = wide(key);
        unsafe {
            windows_sys::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, key.as_ptr());
        }
    }

    pub fn delete(key: &str, value: &str) -> std::io::Result<()> {
        let (key, value) = (wide(key), wide(value));
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) };
        // 이미 없으면 끈 것과 같다.
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        check(rc)
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn read(_: &str, _: &str) -> Option<String> {
        None
    }
    pub fn write(_: &str, _: &str, _: &str) -> std::io::Result<()> {
        Err(std::io::Error::other(wslc_core::i18n::tr(
            "Windows에서만 지원",
            "Only supported on Windows",
        )))
    }
    pub fn delete(_: &str, _: &str) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quotes_the_path() {
        let cmd = command_for(std::path::Path::new(
            r"C:\Program Files\App\haven-desktop.exe",
        ));
        assert_eq!(
            cmd,
            r#""C:\Program Files\App\haven-desktop.exe" --background"#
        );
    }

    #[cfg(windows)]
    #[test]
    fn enable_reports_disable_round_trip() {
        let loc = Location::for_test(&format!("roundtrip-{}", std::process::id()));
        let cmd = r#""C:\x\haven-desktop.exe" --background"#;
        loc.disable().unwrap();
        assert_eq!(loc.state(cmd), State::Off);
        loc.enable(cmd).unwrap();
        assert_eq!(loc.state(cmd), State::On);
        // 다른 사본이 등록한 경우.
        assert_eq!(
            loc.state(r#""D:\y\haven-desktop.exe" --background"#),
            State::Elsewhere(cmd.into())
        );
        loc.disable().unwrap();
        assert_eq!(loc.state(cmd), State::Off);
        loc.disable().unwrap(); // 이미 없어도 성공
        loc.cleanup();
    }

    #[cfg(windows)]
    #[test]
    fn legacy_registration_moves_to_the_new_name() {
        let id = std::process::id();
        let legacy = Location::for_test(&format!("legacy-{id}"));
        let new = Location::for_test(&format!("new-{id}"));
        let exe = std::path::Path::new(r"C:\apps\haven-desktop.exe");
        // 옛 등록이 없으면 아무것도 하지 않는다.
        assert_eq!(migrate(&legacy, &new, exe), None);
        assert_eq!(new.state(&command_for(exe)), State::Off);

        legacy
            .enable(r#""C:\apps\wslc-desktop.exe" --background"#)
            .unwrap();
        // 다른 폴더의 사본은 가져가지 않는다.
        assert_eq!(
            migrate(
                &legacy,
                &new,
                std::path::Path::new(r"D:\other\haven-desktop.exe")
            ),
            None
        );
        assert_eq!(new.state(&command_for(exe)), State::Off);
        assert!(migrate(&legacy, &new, exe).is_some());
        assert_eq!(new.state(&command_for(exe)), State::On);
        assert_eq!(legacy.state(""), State::Off, "옛 값은 지운다");
        new.cleanup();
        legacy.cleanup();
    }
}
