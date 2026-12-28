//! Windows 토스트 알림. 창이 앞에 없을 때(트레이로 숨겼거나 최소화했거나 다른 앱을 보는 중)
//! 비정상 전환, 예상 밖 종료, 이미지 작업 끝남을 알린다. 누르면 앱 창이 앞으로 온다.
//!
//! - MSIX(Store) 사본은 패키지 앱 ID로 보낸다.
//! - zip·소스 사본은 앱 ID(AUMID)를 사용자 레지스트리
//!   `HKCU\Software\Classes\AppUserModelId\CELLAXON.HavenDesktop`에 표시 이름·아이콘과 함께
//!   등록하고, 앱 ID가 든 시작 메뉴 바로가기를 만든다(관리자 권한 필요 없음, 개발 빌드는
//!   바로가기를 만들지 않는다). Windows가 앱 ID를 아직 모르면 트레이 풍선으로 대신 알린다.
//! - 종류마다 태그를 붙여, 같은 종류의 새 알림이 알림 센터의 옛 것을 바꾼다(쌓이지 않게).
//!   다시 시작하면 사라지고, 앱을 끝낼 때 이 앱의 알림을 지운다(끝난 앱의 알림은 눌러도 소용없다).
//! - 창이 앞에 있는 동안(잠금 화면 포함)은 보내지 않는다. 앱 안 알림으로 충분하다.
//!
//! 알림에는 컨테이너·이미지 이름이 들어간다. Windows 설정에 따라 잠금 화면에도 보일 수 있다.
//!
//! 테스트는 실제 토스트를 띄우지 않고 보낸 것을 모아 둔다.

use gpui_kit::*;

use crate::settings::AppSettings;

/// zip·소스 사본의 앱 ID.
pub const AUMID: &str = "CELLAXON.HavenDesktop";

/// 본문에 넣는 줄 수와 길이의 한도.
const MAX_LINES: usize = 3;
const MAX_CHARS: usize = 200;

/// 알림 종류(설정에서 따로 끈다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 비정상 전환, 예상 밖 종료.
    Problem,
    /// 이미지 받기·빌드·올리기 등 긴 작업이 끝남.
    Job,
}

impl Kind {
    /// 알림 센터의 묶음·태그 이름. 같은 종류의 새 알림이 옛 것을 바꾼다.
    #[cfg_attr(test, allow(dead_code))]
    fn tag(self) -> &'static str {
        match self {
            Kind::Problem => "problem",
            Kind::Job => "job",
        }
    }
}

/// 여러 줄을 알림 본문으로 줄인다: 앞 [`MAX_LINES`]줄과 "외 n개", 전체 [`MAX_CHARS`]자까지.
pub fn summarize(lines: &[String]) -> String {
    let mut text = lines
        .iter()
        .take(MAX_LINES)
        .map(|l| l.lines().next().unwrap_or_default().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    if lines.len() > MAX_LINES {
        let more = lines.len() - MAX_LINES;
        text.push_str(&wslc_core::tr!("\n외 {more}개", "\nand {more} more"));
    }
    shorten(&text)
}

/// 글이 길면 [`MAX_CHARS`]자에서 자르고 줄임표를 붙인다.
pub fn shorten(text: &str) -> String {
    if text.chars().count() <= MAX_CHARS {
        return text.to_string();
    }
    let mut out: String = text.chars().take(MAX_CHARS - 1).collect();
    out.push('…');
    out
}

/// 창이 앞에 없고 그 종류가 켜져 있으면 토스트를 보낸다.
pub fn notify(kind: Kind, title: &str, body: &str, window: &Window, cx: &mut App) {
    // 자동 점검 모드의 창은 늘 비활성이다. 본보기 자료의 사건이 사용자의 알림 센터에 뜨지 않게
    // 보내지 않는다(앱 안 알림은 그대로 보인다).
    #[cfg(feature = "automation")]
    if crate::automation::requested() {
        return;
    }
    if window.is_window_active() {
        return;
    }
    if cx.has_global::<AppSettings>() {
        let s = AppSettings::get(cx);
        let on = match kind {
            Kind::Problem => s.notify_problems,
            Kind::Job => s.notify_jobs,
        };
        if !on {
            return;
        }
    }
    send(kind, title, &shorten(body), cx);
}

#[cfg(test)]
#[derive(Default)]
pub struct Sent(pub Vec<(String, String)>);
#[cfg(test)]
impl Global for Sent {}

#[cfg(test)]
fn send(_: Kind, title: &str, body: &str, cx: &mut App) {
    if !cx.has_global::<Sent>() {
        cx.set_global(Sent::default());
    }
    cx.global_mut::<Sent>()
        .0
        .push((title.to_string(), body.to_string()));
}

/// Store 판이거나 Windows가 앱 ID를 알면(시작 메뉴에 바로가기가 올라옴) 토스트, 아니면 트레이
/// 풍선. Windows 10은 앱 ID를 모르는 토스트를 기록에만 넣고 화면에 보이지 않는다.
#[cfg(not(test))]
fn send(kind: Kind, title: &str, body: &str, cx: &mut App) {
    #[cfg(windows)]
    {
        if packaged() || imp::app_id_known() {
            if let Err(err) = imp::show(kind, title, body) {
                wslc_core::diag::warn(&format!("토스트 알림을 보내지 못함: {err}"));
            }
        } else if let Some(hwnd) = crate::tray::window_handle(cx) {
            if !balloon::show(hwnd, title, body, kind == Kind::Problem) {
                wslc_core::diag::warn("트레이 풍선 알림을 보내지 못함");
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (kind, title, body, cx);
}

/// 앱을 시작할 때 부른다. zip·소스 사본이면 앱 ID를 등록하고, 앱 ID가 든 시작 메뉴 바로가기를
/// 만든다(Windows 10은 이것이 있어야 알림을 화면에 보인다. 레지스트리 등록만으로는 기록에만
/// 들어간다 — 2026-11-18 Windows 10 22H2에서 확인).
pub fn init() {
    #[cfg(all(windows, not(test)))]
    if !packaged() {
        if let Err(err) = imp::register() {
            wslc_core::diag::warn(&format!("토스트 앱 ID를 등록하지 못함: {err}"));
        }
        // 개발 빌드(cargo run)는 시작 메뉴에 target 폴더를 가리키는 항목을 남기지 않는다.
        // 알림은 트레이 풍선으로 간다.
        if cfg!(debug_assertions) {
            return;
        }
        // 바로가기는 COM으로 만든다. GPUI가 이미 화면 스레드를 초기화하지만 그것에 기대지
        // 않는다(이미 되어 있으면 S_FALSE, 다른 방식이면 RPC_E_CHANGED_MODE — 둘 다 써도 된다).
        unsafe {
            use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        match std::env::current_exe() {
            Ok(exe) => {
                if let Err(err) = imp::ensure_shortcut(&exe) {
                    wslc_core::diag::warn(&format!("시작 메뉴 바로가기를 만들지 못함: {err}"));
                }
            }
            Err(err) => wslc_core::diag::warn(&format!("실행 파일 경로를 모름: {err}")),
        }
    }
}

/// 앱을 끝낼 때 부른다. 이 앱의 알림을 알림 센터에서 지운다(눌러도 열 앱이 없으므로).
pub fn clear() {
    #[cfg(all(windows, not(test)))]
    if let Err(err) = imp::clear() {
        wslc_core::diag::warn(&format!("토스트 알림을 지우지 못함: {err}"));
    }
}

#[cfg(windows)]
fn packaged() -> bool {
    matches!(
        crate::settings::channel(),
        crate::dist::Channel::Packaged(_)
    )
}

/// XML 글자로 넣을 수 있게 바꾼다. XML에 쓸 수 없는 글자는 빈칸으로.
fn xml_escape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&apos;".to_string(),
            '\u{FFFE}' | '\u{FFFF}' => " ".to_string(),
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' => " ".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// 토스트 내용(XML). `launch`는 누른 것을 앱이 받을 때 쓰는 값이다.
fn toast_xml(title: &str, body: &str) -> String {
    let body = if body.is_empty() {
        String::new()
    } else {
        format!("<text>{}</text>", xml_escape(body))
    };
    format!(
        "<toast launch=\"open\"><visual><binding template=\"ToastGeneric\"><text>{}</text>{body}</binding></visual></toast>",
        xml_escape(title)
    )
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use windows::core::{IInspectable, HSTRING};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        ToastFailedEventArgs, ToastNotification, ToastNotificationManager, ToastNotifier,
    };

    /// 토스트 아이콘(앱 아이콘 PNG). 로컬 데이터 폴더에 써 두고 레지스트리에서 가리킨다.
    const ICON_PNG: &[u8] =
        include_bytes!("../../../packaging/msix/Assets/Square44x44Logo.targetsize-256.png");

    /// 보낸 알림을 잠시 잡아 둔다. 놓으면 누름 처리기가 불리지 않을 수 있다(묶이지 않은 앱).
    static RECENT: Mutex<VecDeque<ToastNotification>> = Mutex::new(VecDeque::new());
    const KEEP: usize = 10;

    fn notifier() -> windows::core::Result<ToastNotifier> {
        if packaged() {
            ToastNotificationManager::CreateToastNotifier()
        } else {
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))
        }
    }

    pub fn show(kind: Kind, title: &str, body: &str) -> windows::core::Result<()> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(toast_xml(title, body)))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        // 같은 종류의 새 알림이 옛 것을 바꾼다. 다시 시작하면 사라진다.
        toast.SetTag(&HSTRING::from(kind.tag()))?;
        toast.SetGroup(&HSTRING::from(kind.tag()))?;
        toast.SetExpiresOnReboot(true)?;
        // 누르면 창을 앞으로. 이 처리기는 다른 스레드에서 불리므로 Win32 호출만 한다.
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            |_, _| {
                crate::tray::show_main_window();
                Ok(())
            },
        ))?;
        // 사용자가 이 앱의 알림을 껐거나 실패하면 진단 로그에 남긴다.
        toast.Failed(
            &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(|_, args| {
                if let Some(args) = args.as_ref() {
                    if let Ok(code) = args.ErrorCode() {
                        wslc_core::diag::warn(&format!("토스트 알림 실패: {code:?}"));
                    }
                }
                Ok(())
            }),
        )?;
        notifier()?.Show(&toast)?;
        let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
        recent.push_back(toast);
        while recent.len() > KEEP {
            recent.pop_front();
        }
        Ok(())
    }

    /// Windows가 이 앱 ID를 아는가: 시작 메뉴 앱 목록(shell:AppsFolder)에 있으면 토스트가 화면에
    /// 보인다. 셸 목록을 여는 데 시간이 걸릴 수 있어서, 알게 되면 기억하고 모르는 동안에는
    /// 몇 분에 한 번만 다시 묻는다.
    #[cfg_attr(test, allow(dead_code))]
    pub fn app_id_known() -> bool {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
        static KNOWN: AtomicBool = AtomicBool::new(false);
        static LAST_ASKED: Mutex<Option<Instant>> = Mutex::new(None);
        const AGAIN: Duration = Duration::from_secs(300);
        if KNOWN.load(Ordering::Relaxed) {
            return true;
        }
        let mut last = LAST_ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < AGAIN) {
            return false;
        }
        *last = Some(Instant::now());
        let name = HSTRING::from(format!(r"shell:AppsFolder\{AUMID}"));
        let known = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&name, None).is_ok() };
        KNOWN.store(known, Ordering::Relaxed);
        known
    }

    /// 시작 메뉴 바로가기 경로(`%APPDATA%\Microsoft\Windows\Start Menu\Programs\CELLAXON Haven Desktop.lnk`).
    pub fn shortcut_path() -> Option<std::path::PathBuf> {
        let appdata = std::env::var_os("APPDATA")?;
        Some(
            std::path::PathBuf::from(appdata)
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join("CELLAXON Haven Desktop.lnk"),
        )
    }

    /// 앱 ID가 든 시작 메뉴 바로가기를 만든다. 앱 ID가 맞고 가리키는 실행 파일이 아직 있으면
    /// (다른 사본의 것이어도) 그대로 둔다. 알림에는 앱 ID가 든 바로가기 하나면 충분하고, 사본을
    /// 오갈 때마다 바꿔 쓰지 않으려는 것이다.
    /// COM이 초기화된 스레드(GPUI 화면 스레드)에서 부른다.
    #[cfg_attr(test, allow(dead_code))]
    pub fn ensure_shortcut(exe: &std::path::Path) -> windows::core::Result<()> {
        use windows::core::{Interface, PCWSTR};
        use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        use windows::Win32::System::Com::{
            CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
        };
        use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let Some(path) = shortcut_path() else {
            return Ok(());
        };
        let wide = |s: &std::ffi::OsStr| -> Vec<u16> {
            use std::os::windows::ffi::OsStrExt;
            s.encode_wide().chain(std::iter::once(0)).collect()
        };
        let path_w = wide(path.as_os_str());
        let exe_w = wide(exe.as_os_str());
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = link.cast()?;
            if path.exists() && file.Load(PCWSTR(path_w.as_ptr()), STGM_READ).is_ok() {
                let mut buf = [0u16; 1024];
                let target_exists = link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_ok() && {
                    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    std::path::PathBuf::from(String::from_utf16_lossy(&buf[..end])).exists()
                };
                let store: IPropertyStore = link.cast()?;
                let same_id = store
                    .GetValue(&PKEY_AppUserModel_ID)
                    .map(|v| v.to_string() == AUMID)
                    .unwrap_or(false);
                if target_exists && same_id {
                    return Ok(());
                }
            }
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(PCWSTR(exe_w.as_ptr()))?;
            if let Some(dir) = exe.parent() {
                let dir_w = wide(dir.as_os_str());
                link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))?;
            }
            let store: IPropertyStore = link.cast()?;
            store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(AUMID))?;
            store.Commit()?;
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let file: IPersistFile = link.cast()?;
            file.Save(PCWSTR(path_w.as_ptr()), true)?;
        }
        Ok(())
    }

    /// 이 앱의 알림을 알림 센터에서 지운다.
    #[cfg_attr(test, allow(dead_code))]
    pub fn clear() -> windows::core::Result<()> {
        let history = ToastNotificationManager::History()?;
        if packaged() {
            history.Clear()
        } else {
            history.ClearWithId(&HSTRING::from(AUMID))
        }
    }

    /// `HKCU\Software\Classes\AppUserModelId\<AUMID>`에 표시 이름과 아이콘을 쓴다. 이름을 먼저
    /// 쓰고, 아이콘은 쓰지 못해도 경고만 한다(아이콘 없이도 알림은 된다).
    pub fn register() -> std::io::Result<()> {
        let key = format!(r"Software\Classes\AppUserModelId\{AUMID}");
        crate::autostart::write_user_string(&key, "DisplayName", "CELLAXON Haven Desktop")?;
        let Some(dir) = crate::settings::local_data_dir() else {
            return Ok(());
        };
        let icon = dir.join("toast-icon.png");
        let written = (|| {
            std::fs::create_dir_all(&dir)?;
            if std::fs::read(&icon).ok().as_deref() != Some(ICON_PNG) {
                std::fs::write(&icon, ICON_PNG)?;
            }
            Ok::<_, std::io::Error>(())
        })();
        match written {
            Ok(()) => {
                crate::autostart::write_user_string(&key, "IconUri", &icon.display().to_string())
            }
            Err(err) => {
                wslc_core::diag::warn(&format!("토스트 아이콘을 쓰지 못함: {err}"));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{summarize, toast_xml};

    #[test]
    fn text_is_escaped_into_the_toast() {
        let xml = toast_xml("web <1> & \"db\"", "line\u{1}x\u{FFFF}");
        assert!(xml.contains("web &lt;1&gt; &amp; &quot;db&quot;"), "{xml}");
        assert!(xml.contains("line x "));
        assert!(
            !toast_xml("t", "").contains("<text></text>"),
            "빈 본문은 넣지 않는다"
        );
    }

    #[test]
    fn long_bodies_are_summarized() {
        let lines: Vec<String> = (1..=5).map(|i| format!("c{i} 끝남")).collect();
        let body = summarize(&lines);
        assert!(body.starts_with("c1 끝남\nc2 끝남\nc3 끝남"), "{body}");
        assert!(body.contains('2'), "{body}");
        assert!(summarize(&["x".repeat(500)]).chars().count() <= 200);
    }

    #[cfg(windows)]
    #[test]
    fn balloon_text_is_cut_on_a_character_boundary() {
        let mut buf = [0xFFFFu16; 4];
        // 'a', 'b' 다음 😀(두 칸)는 남은 한 칸에 들어가지 않는다.
        super::balloon::copy(&mut buf, "ab😀");
        assert_eq!(buf, [b'a' as u16, b'b' as u16, 0, 0xFFFF]);
        super::balloon::copy(&mut buf, "😀z");
        assert_eq!(&buf[..3], &[0xD83D, 0xDE00, b'z' as u16]);
    }

    /// 칸이 없거나 한 칸뿐인 버퍼에도 멈추지 않는다(끝의 0만 들어간다).
    #[cfg(windows)]
    #[test]
    fn balloon_copy_handles_tiny_buffers() {
        let mut empty: [u16; 0] = [];
        super::balloon::copy(&mut empty, "abc");
        let mut one = [0xFFFFu16; 1];
        super::balloon::copy(&mut one, "abc");
        assert_eq!(one, [0]);
    }

    /// 트레이 풍선을 한 번 띄운다(잠깐 트레이 아이콘을 만든다). 손으로만 돌린다.
    #[cfg(windows)]
    #[test]
    #[ignore = "실제 트레이 풍선을 띄운다"]
    fn a_real_balloon_appears() {
        let tray = tray_icon::TrayIconBuilder::new()
            .with_tooltip("Haven Desktop 시험")
            .with_icon(
                tray_icon::Icon::from_rgba([56u8, 189, 248, 255].repeat(32 * 32), 32, 32).unwrap(),
            )
            .build()
            .unwrap();
        assert!(super::balloon::show(
            tray.window_handle(),
            "Haven Desktop 시험 알림",
            "트레이 풍선이 보이면 성공입니다.",
            false
        ));
        // 풍선이 뜰 시간을 준 뒤 아이콘을 없앤다(알림 센터에는 남는다).
        std::thread::sleep(std::time::Duration::from_secs(8));
        drop(tray);
    }

    /// 실제 토스트를 한 번 띄운다(앱 ID를 사용자 레지스트리에 등록한다). 손으로만 돌린다.
    #[cfg(windows)]
    #[test]
    #[ignore = "실제 Windows 알림을 띄운다"]
    fn a_real_toast_appears() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        super::imp::register().unwrap();
        // 바로가기는 빌드된 앱(target/<프로필>/haven-desktop.exe)을 가리키게 한다.
        let test_exe = std::env::current_exe().unwrap();
        let app = test_exe
            .parent()
            .and_then(|d| d.parent())
            .map(|d| d.join("haven-desktop.exe"))
            .filter(|p| p.exists())
            .unwrap_or(test_exe);
        super::imp::ensure_shortcut(&app).unwrap();
        println!("app id known: {}", super::imp::app_id_known());
        super::imp::show(
            super::Kind::Job,
            "Haven Desktop 시험 알림",
            "토스트가 보이면 성공입니다.",
        )
        .unwrap();
    }
}

/// 트레이 아이콘의 풍선 알림. Windows 10·11은 이것을 알림으로 보여 준다. 앱 ID나 시작 메뉴
/// 바로가기가 필요 없다(Windows가 앱 ID를 아직 모를 때 대신 쓴다).
#[cfg(windows)]
pub mod balloon {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_INFO, NIIF_INFO, NIIF_WARNING, NIM_MODIFY, NOTIFYICONDATAW,
    };

    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{
        DefSubclassProc, SetWindowSubclass, NIIF_RESPECT_QUIET_TIME, NIN_BALLOONUSERCLICK,
    };

    /// tray-icon 0.26이 아이콘에 정한 알림 메시지(`WM_USER_TRAYICON`). 판을 올리면 확인한다.
    const TRAY_CALLBACK: u32 = 6002;
    const UNKNOWN: u32 = u32::MAX;
    /// 받아들여진 아이콘 번호. 다음부터는 이것부터 쓴다.
    static UID: AtomicU32 = AtomicU32::new(UNKNOWN);
    static SUBCLASSED: AtomicBool = AtomicBool::new(false);

    /// 넣을 수 있는 만큼 넣되, 한 글자(서로게이트 쌍)를 반으로 자르지 않는다.
    pub(super) fn copy(dst: &mut [u16], text: &str) {
        // 끝의 0 자리를 뺀 칸. 칸이 없으면 쓸 것이 없다.
        let Some(room) = dst.len().checked_sub(1) else {
            return;
        };
        let mut len = 0;
        for ch in text.chars() {
            let n = ch.len_utf16();
            if len + n > room {
                break;
            }
            if let Some(slot) = dst.get_mut(len..len + n) {
                ch.encode_utf16(slot);
            }
            len += n;
        }
        if let Some(end) = dst.get_mut(len) {
            *end = 0;
        }
    }

    /// 트레이 창의 아이콘에 풍선을 띄운다. tray-icon은 아이콘 번호를 밖에 알리지 않으므로(첫
    /// 아이콘이 보통 2) 처음 한 번은 이 창의 번호를 작은 수부터 시도하고, 받아들여진 번호를
    /// 기억한다. 이 창에는 이 앱의 아이콘 하나뿐이다. 실패하면 false.
    pub fn show(hwnd: HWND, title: &str, body: &str, warning: bool) -> bool {
        let known = UID.load(Ordering::Relaxed);
        if known != UNKNOWN && show_with_uid(hwnd, known, title, body, warning) {
            return true;
        }
        let found =
            (0..16).find(|&uid| uid != known && show_with_uid(hwnd, uid, title, body, warning));
        match found {
            Some(uid) => {
                UID.store(uid, Ordering::Relaxed);
                listen_for_clicks(hwnd);
                true
            }
            None => false,
        }
    }

    fn show_with_uid(hwnd: HWND, uid: u32, title: &str, body: &str, warning: bool) -> bool {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = uid;
        nid.uFlags = NIF_INFO;
        let icon = if warning { NIIF_WARNING } else { NIIF_INFO };
        nid.dwInfoFlags = icon | NIIF_RESPECT_QUIET_TIME;
        copy(&mut nid.szInfoTitle, title);
        // 본문이 비면 풍선이 뜨지 않는다.
        copy(&mut nid.szInfo, if body.is_empty() { " " } else { body });
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) != 0 }
    }

    /// 풍선을 누르면 창을 앞으로. tray-icon은 풍선 누름을 넘겨주지 않아서 트레이 창을 한 번
    /// 감싸(subclass) 그 알림만 가로챈다. 나머지 메시지는 그대로 tray-icon에 간다.
    fn listen_for_clicks(hwnd: HWND) {
        if SUBCLASSED.swap(true, Ordering::Relaxed) {
            return;
        }
        if unsafe { SetWindowSubclass(hwnd, Some(on_tray_message), 1, 0) } == 0 {
            wslc_core::diag::warn("트레이 풍선 누름을 받지 못함");
        }
    }

    unsafe extern "system" fn on_tray_message(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if msg == TRAY_CALLBACK && (lparam as u32 & 0xFFFF) == NIN_BALLOONUSERCLICK {
            crate::tray::show_main_window();
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }
}
