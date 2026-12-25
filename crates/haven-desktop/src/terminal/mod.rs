//! 앱 안 터미널: 컨테이너 셸을 앱의 새 창에서 연다.
//!
//! `wslc exec -it`를 의사 콘솔(ConPTY)로 띄우고(`session`), 출력은 `alacritty_terminal`이
//! 해석해 격자로 만든다. 화면(`view`)은 그 격자를 그리고 입력을 보낸다.

mod colors;
mod keys;
pub mod look;
pub mod session;
pub mod view;

use gpui_kit::*;
use wslc_core::{tr, TerminalCommand};

pub use view::TerminalView;

/// 터미널 안에서 쓰는 키 바인딩의 문맥 이름.
pub const KEY_CONTEXT: &str = "Terminal";

actions!(terminal, [SendTab, SendBackTab, SendInterrupt]);

struct KeysBound;
impl Global for KeysBound {}

/// 창 공통 바인딩(Tab은 포커스 이동, Ctrl+C는 복사)보다 터미널 문맥의 바인딩이 앞서게 한다.
/// 터미널에서는 이 키들을 셸로 보내야 한다.
fn bind_keys(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    cx.bind_keys([
        KeyBinding::new("tab", SendTab, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-tab", SendBackTab, Some(KEY_CONTEXT)),
        KeyBinding::new("ctrl-c", SendInterrupt, Some(KEY_CONTEXT)),
    ]);
}

/// 컨테이너 셸 창을 연다. 창마다 셸이 하나씩 뜬다.
pub fn open(
    name: &str,
    command: TerminalCommand,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<TerminalView>)>> {
    bind_keys(cx);
    let title = tr!("{name} — 터미널", "{name} — Terminal");
    let bounds = Bounds::centered(None, size(px(920.), px(600.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(320.), px(200.))),
        ..Default::default()
    };
    let name = name.to_string();
    crate::window_frame::open(title, options, cx, move |window, cx| {
        cx.new(|cx| TerminalView::new(name, command, window, cx))
    })
}

/// 셸 창을 열고, 열지 못하면 `window`에 알린다. `name`은 알림에 쓰는 컨테이너 이름.
pub fn open_or_notify(
    title: &str,
    name: String,
    command: TerminalCommand,
    window: &mut Window,
    cx: &mut App,
) {
    let opened = open(title, command, cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(err) = opened.await {
                let err = crate::store::AppError {
                    kind: wslc_core::ErrorKind::Cli,
                    message: err.to_string().into(),
                };
                cx.update(|window, cx| {
                    crate::ui::notify_error(window, cx, open_failed(&name), &err)
                })
                .ok();
            }
        })
        .detach();
}

/// 창을 열지 못했을 때 알림에 쓰는 문구.
pub fn open_failed(name: &str) -> String {
    tr!(
        "{name}의 터미널을 열지 못했습니다",
        "Couldn't open a terminal for {name}"
    )
}
