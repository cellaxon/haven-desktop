//! 한 사용자 세션에 앱을 하나만 띄운다.
//!
//! 이미 떠 있으면 그 창을 앞으로 가져오고 새 프로세스는 끝낸다. 두 개가 뜨면 같은 설정 파일을
//! 번갈아 덮어쓰고, 나중에 자동 업데이트가 실행 중인 파일을 바꾸지 못한다.
//!
//! 이름 있는 뮤텍스로 판단한다. 프로세스가 끝나면(강제 종료 포함) 운영체제가 풀어 준다.

/// 창 제목. 이미 떠 있는 창을 찾을 때도 쓴다.
pub const WINDOW_TITLE: &str = "CELLAXON Haven Desktop";

/// 이미 떠 있는 창을 찾는 횟수와 간격(최대 약 5초).
#[cfg(windows)]
const FIND_ATTEMPTS: usize = 50;
#[cfg(windows)]
const FIND_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// 이 프로세스가 첫 인스턴스인 동안 들고 있는 뮤텍스. 버리면 풀린다.
pub struct Guard {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
}

impl Drop for Guard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// 뮤텍스 이름. `Local\`은 로그온 세션 단위라 다른 사용자의 앱과 겹치지 않는다.
/// 개발 빌드는 이름을 달리해, 설치한 앱을 켜 둔 채로 `cargo run`을 할 수 있게 한다.
fn mutex_name() -> &'static str {
    if cfg!(debug_assertions) {
        "Local\\CELLAXON.HavenDesktop.SingleInstance.Dev"
    } else {
        "Local\\CELLAXON.HavenDesktop.SingleInstance"
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 첫 인스턴스면 `Some(Guard)`. 이미 떠 있으면 그 창을 앞으로 가져오고 `None`.
/// 뮤텍스를 만들 수 없으면(드문 경우) 막지 않고 실행한다.
#[cfg(windows)]
pub fn acquire() -> Option<Guard> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name = wide(mutex_name());
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        wslc_core::diag::warn("단일 실행 확인용 뮤텍스를 만들지 못함. 그대로 실행함");
        return Some(Guard { handle });
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
        focus_existing();
        return None;
    }
    Some(Guard { handle })
}

#[cfg(not(windows))]
pub fn acquire() -> Option<Guard> {
    Some(Guard {})
}

/// 이 앱의 창(이 프로세스든 이미 떠 있는 다른 인스턴스든). 없으면 `None`.
/// GPUI가 등록하는 창 클래스와 창 제목으로 찾는다.
#[cfg(windows)]
pub fn find_window() -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let class = wide("Zed::Window");
    let title = wide(WINDOW_TITLE);
    let hwnd = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    (!hwnd.is_null()).then_some(hwnd)
}

/// 숨겼거나 최소화한 창을 다시 보이고 앞으로 가져온다.
#[cfg(windows)]
pub fn show_window(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, SetForegroundWindow, SetWindowPos, ShowWindow, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE,
    };
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            // ShowWindow는 프로세스의 첫 호출에서 실행한 쪽이 준 표시 방식(STARTUPINFO, 예: 숨김)
            // 으로 바뀔 수 있다. 다시 실행된 두 번째 프로세스가 숨긴 창을 보일 때 그 규칙에 걸리지
            // 않도록 SetWindowPos로 보인다.
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW,
            );
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        // 사용자가 방금 실행했거나 트레이 아이콘을 눌렀으므로 전경 창을 바꿀 권한이 있다.
        SetForegroundWindow(hwnd);
    }
}

/// 창을 숨긴다(작업 표시줄에서도 사라진다). 트레이 아이콘으로 다시 연다.
#[cfg(windows)]
pub fn hide_window(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
}

/// 떠 있는 창을 찾아 보이고 앞으로 가져온다(트레이로 숨긴 창 포함). 아직 창을 만드는 중이면
/// 잠시 다시 찾는다. 창이 뜨기까지 보통 1.5초 남짓 걸린다.
#[cfg(windows)]
fn focus_existing() {
    for _ in 0..FIND_ATTEMPTS {
        if let Some(hwnd) = find_window() {
            show_window(hwnd);
            return;
        }
        std::thread::sleep(FIND_INTERVAL);
    }
    wslc_core::diag::info("이미 실행 중이지만 창을 찾지 못함");
}

#[cfg(test)]
mod tests {
    #[test]
    fn dev_and_release_builds_use_different_names() {
        // 테스트는 개발 빌드로 돈다.
        assert!(super::mutex_name().ends_with(".Dev"));
        assert!(super::mutex_name().starts_with("Local\\"));
    }
}
