//! 컨테이너 터미널: 앱 안 터미널 창과 Windows 콘솔 창.
//!
//! 앱 안 터미널은 테스트에서 프로세스를 띄우지 않는다. 보낸 바이트를 기록하는 가짜 연결을 쓰고,
//! 프로세스 출력은 터미널에 바이트를 직접 넣어 흉내 낸다.

use std::sync::Arc;

use alacritty_terminal::event::Event;
use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, ClipboardItem, Entity,
    TestAppContext,
};

use super::fake::*;
use crate::container_detail::{DETAIL_EXTERNAL_TERMINAL_ID, DETAIL_TERMINAL_ID};
use crate::terminal::session::{self, FakeTransport};
use crate::terminal::view::{SessionState, RECONNECT_ID, STATUS_ID};
use crate::terminal::TerminalView;

fn open_detail_and_click(
    backend: &Arc<FakeBackend>,
    id: &str,
    button: &'static str,
    shell: &str,
    cx: &mut TestAppContext,
) -> AnyWindowHandle {
    let (window, view, store) = mount_list(backend.clone(), cx);
    store.update(cx, |store, _| store.terminal_shell = shell.into());
    let id = id.to_string();
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| view.open_detail(id, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(button, cx);
    })
    .unwrap();
    cx.run_until_parked();
    window
}

#[gpui_kit::test]
fn console_window_opens_for_running_containers_only(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    // 멈춘 컨테이너: 버튼이 꺼져 있다.
    open_detail_and_click(&backend, APP, DETAIL_EXTERNAL_TERMINAL_ID, "/bin/sh", cx);
    assert!(!backend.calls().iter().any(|c| c.starts_with("terminal")));
    // 실행 중인 컨테이너: 설정한 셸로 연다.
    open_detail_and_click(&backend, PG, DETAIL_EXTERNAL_TERMINAL_ID, "/bin/bash", cx);
    assert!(backend
        .calls()
        .contains(&format!("terminal {PG} /bin/bash")));
}

#[gpui_kit::test]
fn no_shell_for_a_paused_container(cx: &mut TestAppContext) {
    // Docker Engine은 일시 중지를 `paused` 상태로 보고한다. 멈춘 프로세스에는 셸을 띄울 수 없다.
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "paused");
    open_detail_and_click(&backend, PG, DETAIL_EXTERNAL_TERMINAL_ID, "/bin/sh", cx);
    assert!(!backend.calls().iter().any(|c| c.starts_with("terminal")));
}

#[gpui_kit::test]
fn app_terminal_opens_a_window_with_exec_it(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let before = cx.read(|cx| cx.windows().len());
    open_detail_and_click(&backend, APP, DETAIL_TERMINAL_ID, "/bin/sh", cx);
    assert!(session::spawned().is_empty(), "멈춘 컨테이너는 열지 않는다");

    open_detail_and_click(&backend, PG, DETAIL_TERMINAL_ID, "/bin/bash", cx);
    let spawned = session::spawned();
    assert_eq!(spawned.len(), 1);
    assert_eq!(
        spawned[0].0.args,
        ["exec", "--interactive", "--tty", PG, "/bin/bash"]
    );
    // 목록 창 두 개(위에서 두 번 띄움)와 터미널 창 하나.
    assert_eq!(cx.read(|cx| cx.windows().len()), before + 3);
}

#[gpui_kit::test]
fn a_bad_shell_setting_is_reported(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(PG, "running");
    let window = open_detail_and_click(&backend, PG, DETAIL_TERMINAL_ID, "bash -c x", cx);
    assert!(session::spawned().is_empty());
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some());
    })
    .unwrap();
}

// ── 터미널 창 ──

fn open_terminal(
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<TerminalView>, Arc<FakeTransport>) {
    let command = wslc_core::TerminalCommand {
        program: "wslc".into(),
        args: vec!["exec".into(), "-it".into(), "box".into(), "/bin/sh".into()],
    };
    cx.update(gpui_kit::init);
    let (window, view) = crate::tests::opened(cx, |cx| crate::terminal::open("box", command, cx));
    // 셸은 창 크기를 안 첫 그리기 뒤에 뜬다.
    render(window, cx);
    cx.run_until_parked();
    let transport = session::spawned().last().unwrap().1.clone();
    (window, view, transport)
}

fn render(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

#[gpui_kit::test]
fn terminal_focus_state_is_observable(cx: &mut TestAppContext) {
    let (window, _, _) = open_terminal(cx);
    assert_focus_observable(window, cx);
}

#[gpui_kit::test]
fn output_is_shown_including_korean(cx: &mut TestAppContext) {
    let (window, view, _) = open_terminal(cx);
    view.update(cx, |v, cx| {
        v.feed("/ # echo 안녕\r\n안녕\r\n/ # ".as_bytes(), cx)
    });
    render(window, cx);
    let text = view.read_with(cx, |v, _| v.screen_text());
    assert_eq!(text, "/ # echo 안녕\n안녕\n/ #");
}

#[gpui_kit::test]
fn keys_and_text_are_sent_to_the_shell(cx: &mut TestAppContext) {
    let (window, _, transport) = open_terminal(cx);
    cx.simulate_input(window, "ls");
    cx.simulate_keystrokes(window, "enter up ctrl-c tab");
    assert_eq!(transport.written_text(), "ls\r\x1b[A\x03\t");
}

#[gpui_kit::test]
fn ime_composition_is_sent_when_committed(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let (window, view, transport) = open_terminal(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |v, cx| {
            // 조합 중에는 보내지 않는다.
            v.replace_and_mark_text_in_range(None, "하", None, window, cx);
            assert_eq!(v.marked_text_range(window, cx), Some(0..1));
            v.replace_and_mark_text_in_range(None, "한", None, window, cx);
        });
    })
    .unwrap();
    assert_eq!(transport.written_text(), "");
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |v, cx| v.replace_text_in_range(None, "한", window, cx));
    })
    .unwrap();
    assert_eq!(transport.written_text(), "한");
}

#[gpui_kit::test]
fn paste_uses_bracketed_mode_when_the_program_asks(cx: &mut TestAppContext) {
    let (window, view, transport) = open_terminal(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("echo a\necho b".into()));
    cx.simulate_keystrokes(window, "ctrl-v");
    assert_eq!(transport.written_text(), "echo a\recho b");

    transport.written.lock().unwrap().clear();
    view.update(cx, |v, cx| v.feed(b"\x1b[?2004h", cx));
    cx.simulate_keystrokes(window, "ctrl-shift-v");
    assert_eq!(transport.written_text(), "\x1b[200~echo a\recho b\x1b[201~");
}

#[gpui_kit::test]
fn the_shell_starts_at_the_window_size(cx: &mut TestAppContext) {
    let (_, _, transport) = open_terminal(cx);
    let sizes = transport.sizes.lock().unwrap().clone();
    // 기본 크기(100×30)로 띄웠다가 바꾸지 않고, 처음부터 창에 맞는 크기로 띄운다.
    assert_eq!(sizes.len(), 1, "{sizes:?}");
    let (cols, lines) = sizes[0];
    assert!(cols >= 2 && lines >= 1);
    assert_ne!((cols, lines), (100, 30));
}

#[gpui_kit::test]
fn clicks_go_to_programs_that_ask_for_the_mouse(cx: &mut TestAppContext) {
    use crate::terminal::view::TERMINAL_ID;
    let (window, view, transport) = open_terminal(cx);
    // 마우스 보고를 켜지 않았으면 클릭은 선택에 쓴다.
    cx.update_window(window, |_, window, cx| window.click(TERMINAL_ID, cx))
        .unwrap();
    assert_eq!(transport.written_text(), "");
    // 프로그램이 마우스 보고(1000)와 SGR 형식(1006)을 켰다.
    view.update(cx, |v, cx| v.feed(b"\x1b[?1000h\x1b[?1006h", cx));
    render(window, cx);
    cx.update_window(window, |_, window, cx| window.click(TERMINAL_ID, cx))
        .unwrap();
    let written = transport.written_text();
    assert!(written.starts_with("\x1b[<0;"), "{written:?}");
    assert!(
        written.contains("M\x1b[<0;") && written.ends_with('m'),
        "{written:?}"
    );
}

#[gpui_kit::test]
fn exit_shows_a_banner_and_reconnect_starts_again(cx: &mut TestAppContext) {
    let (window, view, _) = open_terminal(cx);
    render(window, cx);
    cx.update_window(window, |_, window, _| {
        assert!(window.try_find(STATUS_ID).is_none());
    })
    .unwrap();

    view.update(cx, |v, cx| v.handle_event_for_test(Event::Exit, cx));
    render(window, cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.state.clone()),
        SessionState::Exited(None)
    );
    cx.update_window(window, |_, window, cx| {
        assert!(window.try_find(STATUS_ID).is_some());
        window.click(RECONNECT_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(session::spawned().len(), 2);
    assert_eq!(
        view.read_with(cx, |v, _| v.state.clone()),
        SessionState::Running
    );
    // 이전 연결은 닫았다.
    assert!(*session::spawned()[0].1.shut_down.lock().unwrap());
}

#[gpui_kit::test]
fn closing_the_window_ends_the_shell(cx: &mut TestAppContext) {
    let (window, _, transport) = open_terminal(cx);
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(*transport.shut_down.lock().unwrap());
}
