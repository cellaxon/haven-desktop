//! 알림 영역(트레이) 아이콘.
//!
//! - 아이콘을 누르면 창을 연다. 메뉴: 창 열기, 실행 중 컨테이너 수, 끝내기.
//! - 창의 닫기 버튼은 설정(`close_to_tray`)에 따라 창을 숨기기만 한다. 끝내기는 트레이 메뉴에서.
//!
//! `tray-icon`은 자기 숨은 창으로 메시지를 받고 그 창을 만든 스레드(GPUI 메인 스레드)에서
//! 처리기를 부른다. 처리기에서 GPUI 상태를 직접 만지지 않고 채널로 넘겨, GPUI 작업이 받아 처리한다.

use std::time::Duration;

use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;

use crate::settings::{AppSettings, SavedWindow};
use crate::shell::Shell;

/// 실행 중 개수를 다시 셀 주기. 목록 갱신 자체는 저장소가 하므로 표시만 맞춘다.
const STATUS_INTERVAL: Duration = Duration::from_secs(2);

/// 트레이가 떠 있는 동안 들고 있는다. 버리면 아이콘이 사라진다.
pub struct Tray {
    #[cfg(windows)]
    icon: tray_icon::TrayIcon,
    #[cfg(windows)]
    status: tray_icon::menu::MenuItem,
}

impl Global for Tray {}

enum Command {
    Show,
    Help,
    Quit,
}

/// 트레이 아이콘의 숨은 창(풍선 알림을 보낼 때 쓴다). 트레이가 없으면 None.
#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
pub fn window_handle(cx: &App) -> Option<windows_sys::Win32::Foundation::HWND> {
    cx.try_global::<Tray>().map(|t| t.icon.window_handle())
}

/// 트레이가 있으면 창을 숨길 수 있다(없으면 닫기 버튼이 앱을 끝내야 한다).
pub fn is_installed(cx: &App) -> bool {
    cx.has_global::<Tray>()
}

/// 창의 위치·크기를 설정에 남긴다. 숨기거나 끝내기 전에 부른다.
pub fn save_window_bounds(window: &Window, cx: &mut App) {
    let saved = SavedWindow::from_window_bounds(window.window_bounds());
    AppSettings::update(cx, |s| s.window = Some(saved));
}

/// 앱 창을 보이고 앞으로 가져온다.
pub fn show_main_window() {
    #[cfg(windows)]
    if let Some(hwnd) = crate::single_instance::find_window() {
        crate::single_instance::show_window(hwnd);
    }
}

/// 앱 창을 숨긴다.
pub fn hide_main_window() {
    #[cfg(windows)]
    if let Some(hwnd) = crate::single_instance::find_window() {
        crate::single_instance::hide_window(hwnd);
    }
}

/// 트레이 아이콘을 띄운다. 실패하면(드묾) 경고만 남기고 트레이 없이 동작한다.
#[cfg(windows)]
pub fn install(window: AnyWindowHandle, shell: Entity<Shell>, cx: &mut App) {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::with_id("show", tr("창 열기", "Open window"), true, None);
    let help = MenuItem::with_id("help", tr("도움말", "Help"), true, None);
    let status = MenuItem::with_id(
        "status",
        tr("컨테이너 확인 중…", "Checking containers…"),
        false,
        None,
    );
    let quit = MenuItem::with_id("quit", tr("끝내기", "Quit"), true, None);
    let menu = Menu::new();
    let built = menu
        .append(&show)
        .and_then(|_| menu.append(&help))
        .and_then(|_| menu.append(&PredefinedMenuItem::separator()))
        .and_then(|_| menu.append(&status))
        .and_then(|_| menu.append(&PredefinedMenuItem::separator()))
        .and_then(|_| menu.append(&quit));
    if let Err(e) = built {
        wslc_core::diag::warn(&format!("트레이 메뉴를 만들지 못함: {e}"));
        return;
    }
    // 실행 파일에 넣은 아이콘(리소스 ID 1)을 쓴다. 트레이 크기에 맞는 그림을 Windows가 고른다.
    let icon = match Icon::from_resource(1, None) {
        Ok(icon) => icon,
        Err(e) => {
            wslc_core::diag::warn(&format!("트레이 아이콘을 읽지 못함: {e}"));
            return;
        }
    };
    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip(crate::single_instance::WINDOW_TITLE)
        .with_menu(Box::new(menu))
        // 왼쪽 클릭은 창 열기, 메뉴는 오른쪽 클릭에만.
        .with_menu_on_left_click(false)
        .build();
    let icon = match tray {
        Ok(icon) => icon,
        Err(e) => {
            wslc_core::diag::warn(&format!("트레이 아이콘을 띄우지 못함: {e}"));
            return;
        }
    };

    let (tx, rx) = async_channel::unbounded::<Command>();
    let menu_tx = tx.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let command = match event.id().as_ref() {
            "show" => Command::Show,
            "help" => Command::Help,
            "quit" => Command::Quit,
            _ => return,
        };
        let _ = menu_tx.send_blocking(command);
    }));
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = tx.send_blocking(Command::Show);
        }
    }));

    cx.set_global(Tray { icon, status });
    // 끝낼 때 아이콘을 명시적으로 지운다. 지우지 않고 프로세스가 끝나면 알림 영역에 아이콘이
    // 남았다가 마우스를 올려야 사라진다.
    cx.on_app_quit(|cx| {
        if cx.has_global::<Tray>() {
            cx.remove_global::<Tray>();
        }
        async {}
    })
    .detach();

    cx.spawn(async move |cx| {
        while let Ok(command) = rx.recv().await {
            match command {
                Command::Show => show_main_window(),
                Command::Help => cx.update(|cx| crate::help::open(crate::help::Topic::Start, cx)),
                Command::Quit => {
                    cx.update(|cx| {
                        cx.update_window(window, |_, window, cx| save_window_bounds(window, cx))
                            .ok();
                        cx.quit();
                    });
                }
            }
        }
    })
    .detach();

    // 실행 중 컨테이너 수를 메뉴와 툴팁에 보인다.
    cx.spawn(async move |cx| {
        let mut last = None;
        loop {
            let summary = cx.update(|cx| shell.read(cx).running_summary(cx));
            if summary != last {
                last = summary;
                let (label, tip) = match summary {
                    Some(s) => {
                        let (running, total, unhealthy) = (s.running, s.total, s.unhealthy);
                        let title = crate::single_instance::WINDOW_TITLE;
                        if unhealthy > 0 {
                            (
                                tr!(
                                    "실행 중 {running}개 / 전체 {total}개 · 비정상 {unhealthy}개",
                                    "{running} of {total} running · {unhealthy} unhealthy"
                                ),
                                tr!(
                                    "{title} · 실행 중 {running}개 · 비정상 {unhealthy}개",
                                    "{title} · {running} running · {unhealthy} unhealthy"
                                ),
                            )
                        } else {
                            (
                                tr!(
                                    "실행 중 컨테이너 {running}개 / 전체 {total}개",
                                    "{running} of {total} containers running"
                                ),
                                tr!(
                                    "{title} · 실행 중 {running}개",
                                    "{title} · {running} running"
                                ),
                            )
                        }
                    }
                    None => (
                        tr("wslc 연결 안 됨", "wslc not connected").to_string(),
                        crate::single_instance::WINDOW_TITLE.to_string(),
                    ),
                };
                cx.update(|cx| {
                    if cx.has_global::<Tray>() {
                        let tray = cx.global::<Tray>();
                        tray.status.set_text(label);
                        let _ = tray.icon.set_tooltip(Some(tip));
                    }
                });
            }
            cx.background_executor().timer(STATUS_INTERVAL).await;
        }
    })
    .detach();
}

#[cfg(not(windows))]
pub fn install(_: AnyWindowHandle, _: Entity<Shell>, _: &mut App) {}
