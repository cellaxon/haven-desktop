//! 터미널 화면: 셀 격자를 그리고, 키·입력기(IME)·마우스 입력을 터미널로 보낸다.
//!
//! - 글자는 고정폭 글꼴(Consolas)로 셀마다 제자리에 그린다. 한글처럼 두 칸을 쓰는 글자와
//!   ASCII가 아닌 글자는 한 글자씩 그려, 대체 글꼴의 폭이 달라도 줄이 어긋나지 않게 한다.
//! - 글자 입력은 입력기를 거쳐 [`EntityInputHandler`]로 들어온다. 조합 중인 한글은 커서 자리에
//!   밑줄과 함께 보이고, 조합이 끝나면 터미널로 보낸다.
//! - 선택: 끌기(단어는 두 번, 줄은 세 번 누르기). 복사는 Ctrl+Shift+C 또는 선택한 채 Ctrl+C,
//!   붙여넣기는 Ctrl+Shift+V·Ctrl+V. 오른쪽 클릭은 선택이 있으면 복사, 없으면 붙여넣기(콘솔 창과 같음).
//! - 휠은 지나간 출력을 본다. 전체 화면 프로그램(vim, less 등)에서는 위·아래 화살표로 보낸다.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use alacritty_terminal::event::Event;
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{point_to_viewport, viewport_to_point, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, Rgb};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    ActiveTheme as _, Sizable as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::{tr, TerminalCommand};

use super::colors::Palette;
use super::keys::{self, KeyMode};
use super::look::Look;
use super::session::{self, GridSize, SharedTerm, Transport};

pub const TERMINAL_ID: &str = "terminal";
pub const RECONNECT_ID: &str = "terminal-reconnect";
pub const CLOSE_ID: &str = "terminal-close";
pub const STATUS_ID: &str = "terminal-status";

const PADDING: f32 = 6.;
/// 휠 한 칸에 넘길 줄 수.
const WHEEL_LINES: f32 = 3.;

/// 셀 크기와 위치. 그릴 때 정해지고 마우스·입력기 위치 계산에 쓴다.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    origin: Point<Pixels>,
    cell: Size<Pixels>,
    size: GridSize,
    /// 화면 안 커서 위치(줄, 칸). 입력기 후보 창 위치에 쓴다.
    cursor: (usize, usize),
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            origin: Point::default(),
            cell: size(px(8.), px(18.)),
            size: GridSize::DEFAULT,
            cursor: (0, 0),
        }
    }
}

/// 터미널 프로세스 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionState {
    Running,
    /// 셸이 끝났다. 종료 코드를 알면 함께.
    Exited(Option<i32>),
    /// 띄우지 못했다.
    Failed(String),
}

pub struct TerminalView {
    /// 진단 로그에 남길 컨테이너 이름.
    name: SharedString,
    command: TerminalCommand,
    term: SharedTerm,
    transport: Option<Arc<dyn Transport>>,
    pub(crate) state: SessionState,
    focus: FocusHandle,
    layout: Rc<Cell<Layout>>,
    /// 입력기에서 조합 중인 글자.
    marked: Option<String>,
    selecting: bool,
    /// 휠의 남은 소수 줄.
    wheel_rest: f32,
    /// 마지막으로 그린 색 표. 프로그램이 색을 물으면(OSC 4/10/11) 이것으로 답한다.
    palette: Option<Palette>,
    /// 셸을 띄웠는지. 첫 그리기에서 창 크기를 안 뒤에 띄운다.
    started: bool,
    /// 마우스 보고 중 마지막으로 알린 칸(같은 칸 안 움직임은 보내지 않는다).
    mouse_cell: Option<(usize, usize)>,
    _events: Task<()>,
    _focus: [Subscription; 2],
    _settings: Option<Subscription>,
    /// 터미널에 마지막으로 준 스크롤 기록·커서 설정.
    term_options: (usize, alacritty_terminal::vte::ansi::CursorStyle),
}

impl TerminalView {
    pub fn new(
        name: impl Into<SharedString>,
        command: TerminalCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // 셸은 첫 그리기에서 창 크기를 안 뒤에 띄운다(connect). 그 전까지 쓸 빈 터미널.
        let (term, _, _) =
            session::new_term(GridSize::DEFAULT, super::look::current_term_options(cx));
        let focus = cx.focus_handle();
        // 설정(글꼴·크기·스크롤 기록·커서)이 바뀌면 열린 창에도 바로 적용한다. 글꼴과 크기는 다음
        // 그리기에서 셀 크기를 다시 재고 행·열을 맞춘다.
        let settings_sub = if cx.has_global::<crate::settings::AppSettings>() {
            Some(
                cx.observe_global::<crate::settings::AppSettings>(|this, cx| {
                    // 설정은 창 위치·테마 등으로도 자주 바뀐다. 스크롤 기록·커서가 바뀔 때만
                    // 터미널에 알린다(set_options는 화면 전체를 다시 그리게 한다).
                    let options = super::look::current_term_options(cx);
                    if options != this.term_options {
                        this.term_options = options;
                        this.term.lock().set_options(session::term_config(options));
                    }
                    cx.notify();
                }),
            )
        } else {
            None
        };
        // 프로그램이 포커스 알림(DECSET 1004)을 켰으면 들어오고 나갈 때 알린다.
        let focus_subs = [
            cx.on_focus(&focus, window, |this, _, cx| this.report_focus(true, cx)),
            cx.on_blur(&focus, window, |this, _, cx| this.report_focus(false, cx)),
        ];
        let view = Self {
            name: name.into(),
            command,
            term,
            transport: None,
            state: SessionState::Running,
            focus,
            layout: Rc::new(Cell::new(Layout::default())),
            marked: None,
            selecting: false,
            wheel_rest: 0.,
            palette: None,
            started: false,
            mouse_cell: None,
            _events: Task::ready(()),
            _focus: focus_subs,
            _settings: settings_sub,
            term_options: super::look::current_term_options(cx),
        };
        window.focus(&view.focus, cx);
        view
    }

    fn report_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.state == SessionState::Running && self.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.write(if focused {
                b"\x1b[I".to_vec()
            } else {
                b"\x1b[O".to_vec()
            });
        }
        cx.notify();
    }

    /// 새 터미널 상태를 만들고 명령을 띄운다. 다시 연결할 때도 쓴다.
    fn connect(&mut self, cx: &mut Context<Self>) {
        self.started = true;
        if let Some(old) = self.transport.take() {
            old.shutdown();
        }
        let layout = self.layout.get();
        let (term, rx, listener) =
            session::new_term(layout.size, super::look::current_term_options(cx));
        self.term = term.clone();
        self.marked = None;
        self.selecting = false;
        self.mouse_cell = None;
        let window_size = layout
            .size
            .window_size(layout.cell.width.into(), layout.cell.height.into());
        match session::spawn(&self.command, term, listener, window_size) {
            Ok(transport) => {
                wslc_core::diag::info(&format!("앱 안 터미널 열림: {}", self.name));
                self.transport = Some(transport);
                self.state = SessionState::Running;
            }
            Err(err) => {
                wslc_core::diag::warn(&format!("터미널을 띄우지 못함: {err}"));
                self.state = SessionState::Failed(err.to_string());
            }
        }
        self._events = cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update(cx, |this, cx| this.on_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        cx.notify();
    }

    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.connect(cx);
    }

    /// 지금 화면의 글자(줄 끝 공백 제외). 테스트에서 쓴다.
    #[cfg(test)]
    pub fn screen_text(&self) -> String {
        use alacritty_terminal::grid::Dimensions as _;
        use alacritty_terminal::index::Line;
        let term = self.term.lock();
        let grid = term.grid();
        let mut lines = Vec::new();
        for line in 0..grid.screen_lines() {
            let mut text = String::new();
            for col in 0..grid.columns() {
                let cell = &grid[GridPoint::new(Line(line as i32), Column(col))];
                if !cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    text.push(cell.c);
                }
            }
            lines.push(text.trim_end().to_string());
        }
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// 프로세스 출력을 흉내 낸다(테스트용).
    #[cfg(test)]
    pub fn feed(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        parser.advance(&mut *self.term.lock(), bytes);
        cx.notify();
    }

    #[cfg(test)]
    pub fn handle_event_for_test(&mut self, event: Event, cx: &mut Context<Self>) {
        self.on_event(event, cx);
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => cx.notify(),
            Event::PtyWrite(text) => self.write(text.into_bytes()),
            Event::ChildExit(status) => {
                self.state = SessionState::Exited(status.code());
                cx.notify();
            }
            Event::Exit => {
                if self.state == SessionState::Running {
                    self.state = SessionState::Exited(None);
                }
                cx.notify();
            }
            Event::ColorRequest(index, format) => {
                let Some(palette) = &self.palette else {
                    return;
                };
                let color = match index {
                    256 => palette.foreground,
                    257 => palette.background,
                    258 => palette.cursor,
                    i if i < 256 => {
                        let term = self.term.lock();
                        palette.resolve(
                            alacritty_terminal::vte::ansi::Color::Indexed(i as u8),
                            term.colors(),
                            false,
                        )
                    }
                    _ => return,
                };
                self.write(format(hsla_to_rgb(color)).into_bytes());
            }
            Event::TextAreaSizeRequest(format) => {
                let layout = self.layout.get();
                let size = layout
                    .size
                    .window_size(layout.cell.width.into(), layout.cell.height.into());
                self.write(format(size).into_bytes());
            }
            // 클립보드(OSC 52)는 설정에서 꺼 두어 오지 않는다(session::new_term).
            Event::Title(_)
            | Event::ResetTitle
            | Event::Bell
            | Event::ClipboardStore(..)
            | Event::ClipboardLoad(..) => {}
        }
    }

    fn write(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some(transport) = &self.transport {
            transport.write(bytes);
        }
    }

    /// 사용자가 입력하면 맨 아래로 돌아오고 선택을 지운다.
    fn input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if self.state != SessionState::Running {
            return;
        }
        {
            let mut term = self.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        self.write(bytes);
        cx.notify();
    }

    fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    fn selected_text(&self) -> Option<String> {
        self.term
            .lock()
            .selection_to_string()
            .filter(|s| !s.is_empty())
    }

    fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selected_text() else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.term.lock().selection = None;
        cx.notify();
        true
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let bracketed = self.mode().contains(TermMode::BRACKETED_PASTE);
        self.input(keys::paste_bytes(&text, bracketed), cx);
    }

    fn scroll(&mut self, scroll: Scroll, cx: &mut Context<Self>) {
        self.term.lock().scroll_display(scroll);
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let m = &ks.modifiers;
        let key = ks.key.as_str();
        let handled = match key {
            "c" if m.control && m.shift && !m.alt => {
                self.copy(cx);
                true
            }
            // Ctrl+V는 Windows Terminal처럼 붙여넣기(셸의 ^V 입력은 쓸 수 없다). Shift+Insert도 같다.
            "v" if m.control && !m.alt => {
                self.paste(cx);
                true
            }
            "insert" if m.shift && !m.control && !m.alt => {
                self.paste(cx);
                true
            }
            "pageup" if m.shift && !m.control => {
                self.scroll(Scroll::PageUp, cx);
                true
            }
            "pagedown" if m.shift && !m.control => {
                self.scroll(Scroll::PageDown, cx);
                true
            }
            "home" if m.shift && m.control => {
                self.scroll(Scroll::Top, cx);
                true
            }
            "end" if m.shift && m.control => {
                self.scroll(Scroll::Bottom, cx);
                true
            }
            _ => {
                let mode = KeyMode {
                    app_cursor: self.mode().contains(TermMode::APP_CURSOR),
                };
                match keys::to_esc(ks, mode) {
                    Some(bytes) => {
                        self.input(bytes, cx);
                        true
                    }
                    None => false,
                }
            }
        };
        if handled {
            cx.stop_propagation();
        }
    }

    /// 창 좌표를 화면 안 칸(줄, 칸)과 칸의 왼쪽·오른쪽 절반으로.
    fn viewport_cell(&self, position: Point<Pixels>) -> (usize, usize, Side) {
        let layout = self.layout.get();
        let x = f32::from(position.x - layout.origin.x).max(0.);
        let y = f32::from(position.y - layout.origin.y).max(0.);
        let cw = f32::from(layout.cell.width).max(1.);
        let ch = f32::from(layout.cell.height).max(1.);
        let col = ((x / cw) as usize).min(layout.size.columns.saturating_sub(1) as usize);
        let line = ((y / ch) as usize).min(layout.size.lines.saturating_sub(1) as usize);
        let side = if (x / cw).fract() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        (line, col, side)
    }

    /// 창 좌표를 격자 위치로(지나간 출력을 보는 중이면 그만큼 위). 선택에 쓴다.
    fn grid_point(&self, position: Point<Pixels>) -> (GridPoint, Side) {
        let (line, col, side) = self.viewport_cell(position);
        let offset = self.term.lock().grid().display_offset();
        (
            viewport_to_point(offset, GridPoint::new(line, Column(col))),
            side,
        )
    }

    /// 프로그램이 마우스 보고를 켰으면 마우스 동작을 보낸다. Shift를 누르면 보내지 않고
    /// 앱이 선택에 쓴다(다른 터미널과 같은 관례). 보냈으면 `true`.
    fn report_mouse(
        &mut self,
        action: keys::MouseAction,
        position: Point<Pixels>,
        modifiers: &Modifiers,
    ) -> bool {
        let mode = self.mode();
        if !mode.intersects(TermMode::MOUSE_MODE) || modifiers.shift {
            return false;
        }
        if self.state != SessionState::Running {
            return false;
        }
        let (line, col, _) = self.viewport_cell(position);
        if matches!(action, keys::MouseAction::Drag(_)) {
            // 누른 채 움직임은 MOUSE_DRAG(1002)나 MOUSE_MOTION(1003)일 때만, 칸이 바뀔 때만.
            if !mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
                || self.mouse_cell == Some((line, col))
            {
                return true;
            }
        }
        self.mouse_cell = Some((line, col));
        let sgr = mode.contains(TermMode::SGR_MOUSE);
        if let Some(bytes) = keys::mouse_report(action, col, line, modifiers, sgr) {
            self.write(bytes);
        }
        true
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if self.report_mouse(
            keys::MouseAction::Press(0),
            event.position,
            &event.modifiers,
        ) {
            return;
        }
        let (point, side) = self.grid_point(event.position);
        let ty = match event.click_count {
            2 => SelectionType::Semantic,
            n if n >= 3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        self.term.lock().selection = Some(Selection::new(ty, point, side));
        self.selecting = true;
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button == Some(MouseButton::Left)
            && !self.selecting
            && self.report_mouse(keys::MouseAction::Drag(0), event.position, &event.modifiers)
        {
            return;
        }
        if !self.selecting || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (point, side) = self.grid_point(event.position);
        if let Some(selection) = self.term.lock().selection.as_mut() {
            selection.update(point, side);
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting
            && self.report_mouse(
                keys::MouseAction::Release(0),
                event.position,
                &event.modifiers,
            )
        {
            return;
        }
        self.selecting = false;
        let mut term = self.term.lock();
        if term.selection.as_ref().is_some_and(|s| s.is_empty()) {
            term.selection = None;
        }
        drop(term);
        cx.notify();
    }

    fn on_right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if self.report_mouse(
            keys::MouseAction::Press(2),
            event.position,
            &event.modifiers,
        ) {
            return;
        }
        if !self.copy(cx) {
            self.paste(cx);
        }
    }

    fn on_right_up(&mut self, event: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.report_mouse(
            keys::MouseAction::Release(2),
            event.position,
            &event.modifiers,
        );
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let layout = self.layout.get();
        let lines = match event.delta {
            ScrollDelta::Lines(p) => p.y * WHEEL_LINES,
            ScrollDelta::Pixels(p) => f32::from(p.y) / f32::from(layout.cell.height).max(1.),
        } + self.wheel_rest;
        let whole = lines.trunc();
        self.wheel_rest = lines - whole;
        let n = whole as i32;
        if n == 0 {
            return;
        }
        let mode = self.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            // 마우스 보고를 켠 프로그램(tmux 등)에는 휠 동작으로 보낸다.
            let action = if n > 0 {
                keys::MouseAction::WheelUp
            } else {
                keys::MouseAction::WheelDown
            };
            for _ in 0..n.unsigned_abs() {
                self.mouse_cell = None;
                self.report_mouse(action, event.position, &event.modifiers);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL)
            && !event.modifiers.shift
        {
            // 전체 화면 프로그램에는 화살표로 보낸다.
            let key = if n > 0 { "A" } else { "B" };
            let prefix = if mode.contains(TermMode::APP_CURSOR) {
                "\x1bO"
            } else {
                "\x1b["
            };
            let bytes = format!("{prefix}{key}").repeat(n.unsigned_abs() as usize);
            self.write(bytes.into_bytes());
        } else {
            self.scroll(Scroll::Delta(n), cx);
        }
        cx.stop_propagation();
    }

    fn close_window(&mut self, window: &mut Window, _: &mut Context<Self>) {
        window.remove_window();
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let message = match &self.state {
            SessionState::Running => return None,
            SessionState::Exited(Some(code)) => tr!(
                "셸이 끝났습니다(종료 코드 {code}).",
                "The shell exited (exit code {code})."
            ),
            SessionState::Exited(None) => tr("셸이 끝났습니다.", "The shell exited.").to_string(),
            SessionState::Failed(err) => tr!(
                "터미널을 열지 못했습니다: {err}",
                "Couldn't open the terminal: {err}"
            ),
        };
        Some(
            div()
                .id(STATUS_ID)
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .text_sm()
                .child(div().flex_1().min_w_0().child(message))
                .child(
                    Button::new(RECONNECT_ID)
                        .small()
                        .primary()
                        .label(tr("다시 연결", "Reconnect"))
                        .on_click(cx.listener(|this, _, _, cx| this.reconnect(cx))),
                )
                .child(
                    Button::new(CLOSE_ID)
                        .small()
                        .outline()
                        .label(tr("창 닫기", "Close window"))
                        .on_click(cx.listener(|this, _, window, cx| this.close_window(window, cx))),
                )
                .test_support()
                .into_any_element(),
        )
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        if let Some(transport) = self.transport.take() {
            transport.shutdown();
        }
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ── 그리기 ─────────────────────────────────────────────

/// 한 번 그리는 데 필요한 것을 잠금 밖으로 꺼낸 것.
struct Frame {
    background: Hsla,
    font_size: Pixels,
    family: SharedString,
    rects: Vec<(Bounds<Pixels>, Hsla)>,
    texts: Vec<(Point<Pixels>, SharedString, TextRun)>,
    cursor: Option<CursorPaint>,
    marked: Option<(Point<Pixels>, SharedString, Hsla)>,
}

struct CursorPaint {
    bounds: Bounds<Pixels>,
    color: Hsla,
    shape: CursorShape,
    /// 블록 커서 위에 다시 그릴 글자.
    text: Option<(SharedString, TextRun)>,
}

#[derive(Clone, PartialEq)]
struct Style {
    fg: Hsla,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

fn run_for(style: &Style, len: usize, family: &SharedString) -> TextRun {
    let mut f = font(family.clone());
    if style.bold {
        f = f.bold();
    }
    if style.italic {
        f = f.italic();
    }
    TextRun {
        len,
        font: f,
        color: style.fg,
        background_color: None,
        underline: style.underline.then(|| UnderlineStyle {
            thickness: px(1.),
            color: Some(style.fg),
            wavy: false,
        }),
        strikethrough: style.strike.then(|| StrikethroughStyle {
            thickness: px(1.),
            color: Some(style.fg),
        }),
    }
}

/// 셀 크기를 정한다. 테스트 글꼴처럼 폭을 알 수 없으면 대략값을 쓴다.
fn cell_size(window: &Window, look: &Look) -> Size<Pixels> {
    let font_size = px(look.size);
    let text = window.text_system();
    let id = text.resolve_font(&font(look.family.clone()));
    let width = text
        .advance(id, font_size, 'm')
        .map(|s| s.width)
        .ok()
        .filter(|w| f32::from(*w) > 1.)
        .unwrap_or(px(look.size * 0.55));
    size(width, px((look.size * look.line_height).round()))
}

fn build_frame(
    term: &SharedTerm,
    palette: &Palette,
    layout: Layout,
    focused: bool,
    marked: Option<&str>,
    look: &Look,
) -> (Frame, (usize, usize)) {
    let term = term.lock();
    let content = term.renderable_content();
    let (cw, ch) = (layout.cell.width, layout.cell.height);
    let origin = layout.origin;
    let at =
        |line: usize, col: usize| point(origin.x + cw * col as f32, origin.y + ch * line as f32);

    let mut frame = Frame {
        background: palette.background,
        font_size: px(look.size),
        family: look.family.clone(),
        rects: Vec::new(),
        texts: Vec::new(),
        cursor: None,
        marked: None,
    };
    let selection = content.selection;
    let offset = content.display_offset;
    let cursor_point = content.cursor.point;
    let mut cursor_cell: Option<(char, Style, Hsla)> = None;

    // 같은 줄에서 이어지는 ASCII 글자를 한 덩어리로 모은다.
    let mut run: Option<(usize, usize, String, Style)> = None; // (줄, 시작 칸, 글자, 모양)
    let flush = |run: &mut Option<(usize, usize, String, Style)>, texts: &mut Vec<_>| {
        if let Some((line, col, text, style)) = run.take() {
            // 공백뿐인 덩어리는 건너뛰되, 밑줄·취소선이 있으면 그 선은 그려야 한다.
            if !text.trim().is_empty() || style.underline || style.strike {
                let len = text.len();
                texts.push((
                    at(line, col),
                    SharedString::from(text),
                    run_for(&style, len, &look.family),
                ));
            }
        }
    };
    // 배경색이 같은 칸을 한 사각형으로.
    let mut bg_run: Option<(usize, usize, usize, Hsla)> = None; // (줄, 시작, 끝, 색)
    let flush_bg = |bg_run: &mut Option<(usize, usize, usize, Hsla)>, rects: &mut Vec<_>| {
        if let Some((line, start, end, color)) = bg_run.take() {
            rects.push((
                Bounds::new(at(line, start), size(cw * (end - start) as f32, ch)),
                color,
            ));
        }
    };

    for indexed in content.display_iter {
        let cell = indexed.cell;
        let Some(vp) = point_to_viewport(offset, indexed.point) else {
            continue;
        };
        let (line, col) = (vp.line, vp.column.0);
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let bold = cell.flags.contains(Flags::BOLD);
        let mut fg = palette.resolve(cell.fg, content.colors, bold);
        let mut bg = palette.resolve(cell.bg, content.colors, false);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.flags.contains(Flags::DIM) {
            fg = fg.opacity(0.7);
        }
        let selected = selection.is_some_and(|s| s.contains(indexed.point));
        if selected {
            bg = palette.selection;
        }
        let style = Style {
            fg,
            bold,
            italic: cell.flags.contains(Flags::ITALIC),
            underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
            strike: cell.flags.contains(Flags::STRIKEOUT),
        };

        // 배경.
        let same_bg = bg_run
            .as_ref()
            .is_some_and(|(l, _, end, c)| *l == line && *end == col && *c == bg);
        if same_bg {
            if let Some(r) = bg_run.as_mut() {
                r.2 = col + width;
            }
        } else {
            flush_bg(&mut bg_run, &mut frame.rects);
            if bg != palette.background {
                bg_run = Some((line, col, col + width, bg));
            }
        }

        if indexed.point == cursor_point {
            cursor_cell = Some((cell.c, style.clone(), bg));
        }

        // 글자.
        let c = if cell.flags.contains(Flags::HIDDEN) {
            ' '
        } else {
            cell.c
        };
        let simple = width == 1 && (c == ' ' || c.is_ascii_graphic());
        let continues = run.as_ref().is_some_and(|(l, start, text, s)| {
            *l == line && *start + text.len() == col && *s == style
        });
        if simple && continues {
            if let Some(r) = run.as_mut() {
                r.2.push(c);
            }
        } else {
            flush(&mut run, &mut frame.texts);
            if simple {
                run = Some((line, col, c.to_string(), style));
            } else if c != ' ' && c != '\0' {
                let text = c.to_string();
                let len = text.len();
                frame.texts.push((
                    at(line, col),
                    SharedString::from(text),
                    run_for(&style, len, &look.family),
                ));
            }
        }
    }
    flush(&mut run, &mut frame.texts);
    flush_bg(&mut bg_run, &mut frame.rects);

    // 커서. 지나간 출력을 보는 중에는 숨긴다.
    let mut cursor_pos = (0, 0);
    if let Some(vp) = point_to_viewport(offset, cursor_point) {
        cursor_pos = (vp.line, vp.column.0);
        let wide = term.grid()[cursor_point].flags.contains(Flags::WIDE_CHAR);
        let bounds = Bounds::new(
            at(vp.line, vp.column.0),
            size(cw * if wide { 2. } else { 1. }, ch),
        );
        let shape = if !focused && content.cursor.shape != CursorShape::Hidden {
            CursorShape::HollowBlock
        } else {
            content.cursor.shape
        };
        if marked.is_none() && shape != CursorShape::Hidden && offset == 0 {
            let text = (shape == CursorShape::Block)
                .then(|| cursor_cell.clone())
                .flatten()
                .filter(|(c, _, _)| *c != ' ' && *c != '\0')
                .map(|(c, mut style, bg)| {
                    style.fg = if bg == palette.cursor {
                        palette.background
                    } else {
                        bg
                    };
                    let text = c.to_string();
                    let len = text.len();
                    (SharedString::from(text), run_for(&style, len, &look.family))
                });
            frame.cursor = Some(CursorPaint {
                bounds,
                color: palette.cursor,
                shape,
                text,
            });
        }
        if let Some(marked) = marked.filter(|m| !m.is_empty()) {
            frame.marked = Some((
                at(vp.line, vp.column.0),
                SharedString::from(marked.to_string()),
                palette.foreground,
            ));
        }
    }
    (frame, cursor_pos)
}

fn paint_frame(
    frame: Frame,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    window.paint_quad(fill(bounds, frame.background));
    for (rect, color) in frame.rects {
        window.paint_quad(fill(rect, color));
    }
    let font_size = frame.font_size;
    let draw = |origin: Point<Pixels>,
                text: SharedString,
                run: TextRun,
                window: &mut Window,
                cx: &mut App| {
        let line = window
            .text_system()
            .shape_line(text, font_size, &[run], None);
        let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
    };
    for (origin, text, run) in frame.texts {
        draw(origin, text, run, window, cx);
    }
    if let Some(cursor) = frame.cursor {
        let b = cursor.bounds;
        match cursor.shape {
            CursorShape::Block => {
                window.paint_quad(fill(b, cursor.color));
                if let Some((text, run)) = cursor.text {
                    draw(b.origin, text, run, window, cx);
                }
            }
            CursorShape::Underline => {
                let h = px(2.);
                window.paint_quad(fill(
                    Bounds::new(
                        point(b.origin.x, b.origin.y + b.size.height - h),
                        size(b.size.width, h),
                    ),
                    cursor.color,
                ));
            }
            CursorShape::Beam => {
                window.paint_quad(fill(
                    Bounds::new(b.origin, size(px(2.), b.size.height)),
                    cursor.color,
                ));
            }
            CursorShape::HollowBlock => {
                window.paint_quad(outline(b, cursor.color, BorderStyle::Solid));
            }
            CursorShape::Hidden => {}
        }
    }
    if let Some((origin, text, color)) = frame.marked {
        // 조합 중인 글자: 밑에 깔린 글자를 가리고 밑줄을 긋는다.
        let run = TextRun {
            len: text.len(),
            font: font(frame.family.clone()),
            color,
            background_color: None,
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(color),
                wavy: false,
            }),
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(text, font_size, &[run], None);
        window.paint_quad(fill(
            Bounds::new(origin, size(line.width(), line_height)),
            frame.background,
        ));
        let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        // 터미널은 테마와 상관없이 어두운 화면이다(색 표도 어두운 쪽).
        let (foreground, background, cursor, ansi) = crate::style::terminal_colors(cx);
        let palette = Palette::new(true, foreground, background, theme.primary)
            .with_cursor(cursor)
            .with_ansi(ansi);
        self.palette = Some(palette.clone());
        let background = palette.background;
        let foreground = palette.foreground;
        let focused = self.focus.is_focused(window);
        let term = self.term.clone();
        let transport = self.transport.clone();
        let layout = self.layout.clone();
        let marked = self.marked.clone();
        let view = cx.entity();
        let weak = view.downgrade();
        let focus = self.focus.clone();
        // 셸은 창 크기를 안 첫 그리기 뒤에 띄운다. 기본 크기로 띄웠다가 곧바로 바꾸면 Windows 10의
        // ConPTY가 첫 프롬프트를 두 번 그리거나 흐트러뜨린다.
        let start = (!self.started).then(|| weak.clone());
        let look = Look::current(cx);

        let grid = canvas(
            move |bounds, window, cx| {
                let cell = cell_size(window, &look);
                let inner_w = f32::from(bounds.size.width) - PADDING * 2.;
                let inner_h = f32::from(bounds.size.height) - PADDING * 2.;
                let size = GridSize {
                    columns: ((inner_w / f32::from(cell.width)) as u16).max(2),
                    lines: ((inner_h / f32::from(cell.height)) as u16).max(1),
                };
                let mut current = layout.get();
                if current.size != size || current.cell != cell {
                    term.lock().resize(size);
                    if let Some(t) = &transport {
                        t.resize(size.window_size(cell.width.into(), cell.height.into()));
                    }
                }
                current.origin =
                    point(bounds.origin.x + px(PADDING), bounds.origin.y + px(PADDING));
                current.cell = cell;
                current.size = size;
                let (frame, cursor) =
                    build_frame(&term, &palette, current, focused, marked.as_deref(), &look);
                current.cursor = cursor;
                layout.set(current);
                if let Some(view) = start {
                    cx.defer(move |cx| {
                        view.update(cx, |v, cx| {
                            if !v.started {
                                v.connect(cx);
                            }
                        })
                        .ok();
                    });
                }
                (frame, cell.height)
            },
            move |bounds, (frame, line_height), window, cx| {
                paint_frame(frame, bounds, line_height, window, cx);
                window.handle_input(&focus, WeakInputHandler { view: weak, bounds }, cx);
            },
        )
        .size_full();

        div()
            .id(TERMINAL_ID)
            .key_context(super::KEY_CONTEXT)
            .on_action(
                cx.listener(|this, _: &super::SendTab, _, cx| this.input(b"\t".to_vec(), cx)),
            )
            .on_action(
                cx.listener(|this, _: &super::SendBackTab, _, cx| {
                    this.input(b"\x1b[Z".to_vec(), cx)
                }),
            )
            .on_action(cx.listener(|this, _: &super::SendInterrupt, _, cx| {
                // 선택이 있으면 복사, 없으면 ^C(인터럽트).
                if !this.copy(cx) {
                    this.input(vec![0x03], cx);
                }
            }))
            .test_support()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(background)
            .text_color(foreground)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_click))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_right_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(div().flex_1().min_h_0().child(grid))
            .children(self.status_bar(cx))
            .test_support()
    }
}

fn hsla_to_rgb(color: Hsla) -> Rgb {
    let c = color.to_rgb();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    Rgb {
        r: byte(c.r),
        g: byte(c.g),
        b: byte(c.b),
    }
}

// ── 입력기(IME) ────────────────────────────────────────

/// 화면을 약하게 잡는 입력 처리기. GPUI의 `ElementInputHandler`는 화면을 강하게 잡는데,
/// Windows에서 창을 X·Alt+F4(WM_CLOSE)로 닫으면 플랫폼 창이 마지막 입력 처리기를 계속 들고 있어
/// 화면이 풀리지 않았다(그래서 셸 프로세스도 끝나지 않았다). 실제 앱에서 확인한 문제.
struct WeakInputHandler {
    view: WeakEntity<TerminalView>,
    bounds: Bounds<Pixels>,
}

impl WeakInputHandler {
    fn with<R>(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut TerminalView, &mut Context<TerminalView>) -> R,
    ) -> Option<R> {
        self.view.upgrade().map(|view| view.update(cx, f))
    }
}

impl InputHandler for WeakInputHandler {
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.with(cx, |v, cx| {
            v.selected_text_range(ignore_disabled_input, window, cx)
        })
        .flatten()
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.with(cx, |v, cx| v.marked_text_range(window, cx))
            .flatten()
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.with(cx, |v, cx| v.text_for_range(range, adjusted, window, cx))
            .flatten()
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.with(cx, |v, cx| v.replace_text_in_range(range, text, window, cx));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.with(cx, |v, cx| {
            v.replace_and_mark_text_in_range(range, text, selected, window, cx)
        });
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.with(cx, |v, cx| v.unmark_text(window, cx));
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let bounds = self.bounds;
        self.with(cx, |v, cx| v.bounds_for_range(range, bounds, window, cx))
            .flatten()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        self.with(cx, |v, cx| v.character_index_for_point(point, window, cx))
            .flatten()
    }

    fn element_bounds(&mut self, _: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        Some(self.bounds)
    }

    fn accepts_text_input(&mut self, _: &mut Window, _: &mut App) -> bool {
        self.view.upgrade().is_some()
    }

    // 글자 키는 입력기로 보낸다(ElementInputHandler와 같다).
    fn prefers_ime_for_printable_keys(&mut self, _: &mut Window, _: &mut App) -> bool {
        self.view.upgrade().is_some()
    }
}

impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = None;
        self.input(text.as_bytes().to_vec(), cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = (!text.is_empty()).then(|| text.to_string());
        // 조합 글자와 후보 창이 커서 자리에 보이도록 맨 아래로 돌아온다.
        if self.marked.is_some() {
            self.term.lock().scroll_display(Scroll::Bottom);
        }
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // 입력기 후보 창을 커서 바로 밑에 띄운다.
        let layout = self.layout.get();
        let (line, col) = layout.cursor;
        Some(Bounds::new(
            point(
                layout.origin.x + layout.cell.width * col as f32,
                layout.origin.y + layout.cell.height * line as f32,
            ),
            layout.cell,
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
