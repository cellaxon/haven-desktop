//! 의사 콘솔(ConPTY)로 `wslc exec -it`를 띄우고 터미널 상태(`Term`)와 잇는다.
//!
//! 읽기·해석은 `alacritty_terminal`의 이벤트 루프가 자기 스레드에서 한다. 화면 쪽은
//! [`Transport`]로 입력과 크기 변경만 보내고, 바뀐 내용은 [`Event`]로 받는다.

use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::CursorStyle;
use wslc_core::TerminalCommand;

/// 터미널이 보내는 알림을 GPUI 쪽 채널로 넘긴다. 이벤트 루프 스레드에서 불린다.
#[derive(Clone)]
pub struct Listener(pub async_channel::Sender<Event>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        // 화면이 먼저 닫혔으면 받을 쪽이 없다. 버린다.
        let _ = self.0.try_send(event);
    }
}

pub type SharedTerm = Arc<FairMutex<Term<Listener>>>;

/// 터미널 화면 크기(셀 수).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub columns: u16,
    pub lines: u16,
}

impl GridSize {
    pub const DEFAULT: GridSize = GridSize {
        columns: 100,
        lines: 30,
    };

    pub fn window_size(self, cell_width: f32, cell_height: f32) -> WindowSize {
        WindowSize {
            num_lines: self.lines,
            num_cols: self.columns,
            cell_width: cell_width.round().max(1.) as u16,
            cell_height: cell_height.round().max(1.) as u16,
        }
    }
}

impl alacritty_terminal::grid::Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines as usize
    }
    fn screen_lines(&self) -> usize {
        self.lines as usize
    }
    fn columns(&self) -> usize {
        self.columns as usize
    }
}

/// 터미널 프로세스로 가는 길. 테스트는 보낸 바이트를 기록하는 가짜를 쓴다.
pub trait Transport: Send + Sync {
    fn write(&self, bytes: Vec<u8>);
    fn resize(&self, size: WindowSize);
    /// 프로세스를 끝낸다(의사 콘솔을 닫는다).
    fn shutdown(&self);
}

/// 터미널 상태 설정: 스크롤 기록 줄 수와 기본 커서 모양(설정에서 고른 값).
pub fn term_config((scrollback, cursor): (usize, CursorStyle)) -> Config {
    Config {
        scrolling_history: scrollback,
        default_cursor_style: cursor,
        // 컨테이너 안 프로그램이 OSC 52로 호스트 클립보드를 몰래 바꾸지 못하게 한다.
        osc52: alacritty_terminal::term::Osc52::Disabled,
        ..Config::default()
    }
}

/// 새 터미널 상태와 이벤트 채널.
pub fn new_term(
    size: GridSize,
    options: (usize, CursorStyle),
) -> (SharedTerm, async_channel::Receiver<Event>, Listener) {
    let (tx, rx) = async_channel::unbounded();
    let listener = Listener(tx);
    let term = Term::new(term_config(options), &size, listener.clone());
    (Arc::new(FairMutex::new(term)), rx, listener)
}

/// 실제 의사 콘솔.
#[cfg(windows)]
mod pty {
    use super::*;
    use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
    use alacritty_terminal::tty::{self, Options, Shell};

    pub struct Pty {
        sender: EventLoopSender,
    }

    impl Transport for Pty {
        fn write(&self, bytes: Vec<u8>) {
            let _ = self.sender.send(Msg::Input(bytes.into()));
        }
        fn resize(&self, size: WindowSize) {
            let _ = self.sender.send(Msg::Resize(size));
        }
        fn shutdown(&self) {
            let _ = self.sender.send(Msg::Shutdown);
        }
    }

    pub fn spawn(
        command: &TerminalCommand,
        term: SharedTerm,
        listener: Listener,
        size: WindowSize,
    ) -> std::io::Result<Arc<dyn Transport>> {
        let options = Options {
            shell: Some(Shell::new(
                command.program.to_string_lossy().into_owned(),
                command.args.clone(),
            )),
            working_directory: None,
            // 프로세스가 끝나도 마지막 출력을 다 읽고 닫는다(오류 문구가 보이도록).
            drain_on_exit: true,
            env: Default::default(),
            // 인자를 따옴표로 감싸 공백이 있어도 한 인자로 넘어가게 한다.
            escape_args: true,
        };
        let pty = tty::new(&options, size, 0)?;
        let event_loop = EventLoop::new(term, listener, pty, true, false)?;
        let sender = event_loop.channel();
        event_loop.spawn();
        Ok(Arc::new(Pty { sender }))
    }
}

/// 명령을 의사 콘솔로 띄운다. 테스트 빌드는 프로세스를 띄우지 않고 보낸 바이트를 기록한다.
#[cfg(all(windows, not(test)))]
pub fn spawn(
    command: &TerminalCommand,
    term: SharedTerm,
    listener: Listener,
    size: WindowSize,
) -> std::io::Result<Arc<dyn Transport>> {
    pty::spawn(command, term, listener, size)
}

#[cfg(all(not(windows), not(test)))]
pub fn spawn(
    _: &TerminalCommand,
    _: SharedTerm,
    _: Listener,
    _: WindowSize,
) -> std::io::Result<Arc<dyn Transport>> {
    Err(std::io::Error::other(wslc_core::i18n::tr(
        "Windows에서만 지원",
        "Only supported on Windows",
    )))
}

#[cfg(test)]
pub use fake::{spawn, spawned, FakeTransport, REAL_PTY};

#[cfg(test)]
mod fake {
    use super::*;
    use std::sync::Mutex;

    /// 테스트용 연결: 보낸 바이트와 크기 변경을 기록한다.
    #[derive(Default)]
    pub struct FakeTransport {
        pub written: Mutex<Vec<u8>>,
        pub sizes: Mutex<Vec<(u16, u16)>>,
        pub shut_down: Mutex<bool>,
    }

    impl FakeTransport {
        pub fn written_text(&self) -> String {
            String::from_utf8_lossy(&self.written.lock().unwrap()).into_owned()
        }
    }

    impl Transport for FakeTransport {
        fn write(&self, bytes: Vec<u8>) {
            self.written.lock().unwrap().extend(bytes);
        }
        fn resize(&self, size: WindowSize) {
            self.sizes
                .lock()
                .unwrap()
                .push((size.num_cols, size.num_lines));
        }
        fn shutdown(&self) {
            *self.shut_down.lock().unwrap() = true;
        }
    }

    thread_local! {
        static SPAWNED: std::cell::RefCell<Vec<(TerminalCommand, Arc<FakeTransport>)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// 이 스레드(테스트)에서 띄운 터미널들.
    pub fn spawned() -> Vec<(TerminalCommand, Arc<FakeTransport>)> {
        SPAWNED.with(|s| s.borrow().clone())
    }

    thread_local! {
        /// 실제 의사 콘솔을 쓰는 통합 시험(평소 건너뜀)에서 켠다.
        pub static REAL_PTY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub fn spawn(
        command: &TerminalCommand,
        term: SharedTerm,
        listener: Listener,
        size: WindowSize,
    ) -> std::io::Result<Arc<dyn Transport>> {
        #[cfg(windows)]
        if REAL_PTY.with(|r| r.get()) {
            return super::pty::spawn(command, term, listener, size);
        }
        let _ = (term, listener);
        let transport = Arc::new(FakeTransport::default());
        // 띄울 때의 크기도 기록한다.
        transport.resize(size);
        SPAWNED.with(|s| s.borrow_mut().push((command.clone(), transport.clone())));
        Ok(transport)
    }
}
