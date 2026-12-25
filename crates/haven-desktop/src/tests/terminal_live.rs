//! 실제 wslc와 의사 콘솔로 앱 안 터미널을 확인한다. 평소 테스트에서는 돌지 않는다.
//!
//! 쓰는 법(셸이 있는 실행 중 컨테이너가 필요하다):
//! `$env:TERMINAL_LIVE_CONTAINER='wslc-desktop-probe'; cargo test -p haven-desktop terminal_live -- --ignored --nocapture`
//!
//! 셸이 살아 있는 채로 창을 닫으면 호스트의 `wslc exec` 프로세스가 끝나는지 본다.

use std::time::Duration;

use gpui_kit::*;

/// 이 앱이 띄운 `wslc exec` 프로세스 수(호스트).
fn exec_children() -> usize {
    let me = std::process::id();
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-Command",
            // 큰따옴표는 인자 전달 중 바뀌므로 작은따옴표만 쓴다.
            &format!(
                "@(Get-CimInstance Win32_Process | Where-Object {{ $_.Name -eq 'wslc.exe' \
                 -and $_.ParentProcessId -eq {me} -and $_.CommandLine -match ' exec ' }}).Count"
            ),
        ])
        .output()
        .expect("powershell");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}

thread_local! {
    static RESULT: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
}

#[::core::prelude::v1::test]
#[ignore = "실제 wslc 컨테이너와 창이 필요하다"]
fn terminal_live() {
    let container =
        std::env::var("TERMINAL_LIVE_CONTAINER").unwrap_or_else(|_| "wslc-desktop-probe".into());
    crate::terminal::session::REAL_PTY.with(|r| r.set(true));
    application()
        .with_assets(crate::style::AppAssets)
        .run(move |cx| {
            init(cx);
            let backend = wslc_core::Wslc::new();
            let command = wslc_core::Backend::terminal_command(&backend, &container, "/bin/sh")
                .expect("명령");
            // 터미널 창을 닫아도 앱이 끝나지 않도록 빈 창을 하나 더 띄운다.
            let blank = cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| Blank));
            let title = wslc_core::tr!("{container} — 터미널", "{container} — Terminal");
            let opened = crate::terminal::open(&container, command, cx);
            cx.spawn(async move |cx| {
                blank.await.expect("빈 창");
                // 화면을 붙들고 있으면 창을 닫아도 셸이 끝나지 않으므로 약한 참조만 남긴다.
                let (window, view) = {
                    let (window, view) = opened.await.expect("창");
                    (window, view.downgrade())
                };
                let executor = cx.background_executor().clone();
                let wait = |ms| executor.timer(Duration::from_millis(ms));
                wait(4000).await;
                let before = exec_children();
                println!("창 열린 동안 wslc exec: {before}");
                // 사용자가 제목 표시줄의 X나 Alt+F4로 닫을 때처럼 WM_CLOSE로 닫는다.
                let _ = window;
                close_like_the_user(&title);
                wait(4000).await;
                let after = exec_children();
                println!("창 닫은 뒤 wslc exec: {after}");
                println!("화면이 아직 살아 있음: {}", view.upgrade().is_some());
                let windows = cx.update(|cx| cx.windows().len());
                println!("남은 창 수: {windows}");
                RESULT.with(|r| r.set(Some((before, after))));
                // 창을 남긴 채 테스트 스레드가 끝나면 GPUI가 창 메시지를 처리하다 패닉하므로 먼저 닫는다.
                cx.update(|cx| {
                    for w in cx.windows() {
                        cx.update_window(w, |_, window, _| window.remove_window())
                            .ok();
                    }
                    cx.quit()
                });
            })
            .detach();
        });
    let (before, after) = RESULT.with(|r| r.get()).expect("시험이 끝까지 돌아야 한다");
    assert_eq!(before, 1, "창이 열린 동안 셸이 하나 떠 있어야 한다");
    assert_eq!(after, 0, "창을 닫으면 wslc exec가 끝나야 한다");
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 창 제목으로 이 앱의 창을 찾아 WM_CLOSE를 보낸다(제목 표시줄 X와 같은 경로).
fn close_like_the_user(title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (class, title) = (wide("Zed::Window"), wide(title));
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), title.as_ptr());
        assert!(!hwnd.is_null(), "터미널 창을 찾지 못함");
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}
