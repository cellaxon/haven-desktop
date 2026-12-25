//! 키 입력을 터미널(xterm)이 알아듣는 바이트로 바꾼다.
//!
//! 글자 입력(한글 조합 포함)은 입력기(IME)를 거쳐 [`super::view`]의 텍스트 입력으로 들어온다.
//! 여기서는 글자가 아닌 키(Enter, 화살표, F1 등)와 Ctrl·Alt 조합만 다룬다. `None`이면 이 키는
//! 텍스트 입력으로 흘려보낸다.

use gpui_kit::Keystroke;

/// 키를 바꿀 때 필요한 터미널 상태.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyMode {
    /// 응용 프로그램 커서 모드(DECCKM). vim·less 같은 프로그램이 켠다.
    pub app_cursor: bool,
}

/// 키 하나를 터미널 입력 바이트로 바꾼다.
pub fn to_esc(keystroke: &Keystroke, mode: KeyMode) -> Option<Vec<u8>> {
    let m = &keystroke.modifiers;
    // 운영체제 키(Windows 키)가 눌린 조합은 터미널로 보내지 않는다.
    if m.platform {
        return None;
    }
    let key = keystroke.key.as_str();
    // Alt+F4(창 닫기)는 Windows에 맡긴다. 터미널에서 처리하면 창이 닫히지 않는다.
    if key == "f4" && m.alt && !m.control && !m.shift {
        return None;
    }

    // xterm 수정자 번호: 1 + Shift(1) + Alt(2) + Ctrl(4). 수정자가 없으면 1.
    let modifier = 1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.control as u8;

    // 화살표·Home·End: 수정자가 있으면 CSI 1;<m>X, 없으면 모드에 따라 SS3 또는 CSI.
    let cursor = |c: char| -> Vec<u8> {
        if modifier > 1 {
            format!("\x1b[1;{modifier}{c}").into_bytes()
        } else if mode.app_cursor {
            format!("\x1bO{c}").into_bytes()
        } else {
            format!("\x1b[{c}").into_bytes()
        }
    };
    // PageUp 같은 `CSI n ~` 키.
    let tilde = |n: u8| -> Vec<u8> {
        if modifier > 1 {
            format!("\x1b[{n};{modifier}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };

    let bytes = match key {
        "up" => cursor('A'),
        "down" => cursor('B'),
        "right" => cursor('C'),
        "left" => cursor('D'),
        "home" => cursor('H'),
        "end" => cursor('F'),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f1" => fkey('P', modifier),
        "f2" => fkey('Q', modifier),
        "f3" => fkey('R', modifier),
        "f4" => fkey('S', modifier),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "enter" => alt_prefixed(m.alt, b"\r"),
        "tab" if m.shift => b"\x1b[Z".to_vec(),
        "tab" => alt_prefixed(m.alt, b"\t"),
        "escape" => alt_prefixed(m.alt, b"\x1b"),
        // Ctrl+Backspace는 단어 지우기(^W)로 쓰는 셸이 많다. 보통은 DEL(0x7f).
        "backspace" if m.control => b"\x17".to_vec(),
        "backspace" => alt_prefixed(m.alt, b"\x7f"),
        "space" if m.control => alt_prefixed(m.alt, b"\x00"),
        _ => return control_or_alt(keystroke),
    };
    Some(bytes)
}

fn fkey(c: char, modifier: u8) -> Vec<u8> {
    if modifier > 1 {
        format!("\x1b[1;{modifier}{c}").into_bytes()
    } else {
        format!("\x1bO{c}").into_bytes()
    }
}

fn alt_prefixed(alt: bool, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    if alt {
        out.push(0x1b);
    }
    out.extend_from_slice(bytes);
    out
}

/// Ctrl+글자는 제어 문자로, Alt+글자는 ESC를 앞에 붙여 보낸다. 그 밖의 키는 `None`.
fn control_or_alt(keystroke: &Keystroke) -> Option<Vec<u8>> {
    let m = &keystroke.modifiers;
    if !m.control && !m.alt {
        return None;
    }
    // Ctrl+Alt는 일부 자판에서 AltGr(예: @, €)이므로 글자 입력으로 둔다.
    if m.control && m.alt {
        return None;
    }
    let mut chars = keystroke.key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    if m.control {
        let code = match c.to_ascii_lowercase() {
            c @ 'a'..='z' => c as u8 - b'a' + 1,
            '@' | '2' => 0x00,
            '[' | '3' => 0x1b,
            '\\' | '4' => 0x1c,
            ']' | '5' => 0x1d,
            '^' | '6' => 0x1e,
            '_' | '-' | '7' => 0x1f,
            '/' => 0x1f,
            '8' | '?' => 0x7f,
            _ => return None,
        };
        return Some(vec![code]);
    }
    // Alt+글자: 실제로 입력될 글자(Shift 반영)를 쓴다.
    let typed = keystroke.key_char.clone().unwrap_or_else(|| c.to_string());
    if typed.chars().all(|c| c.is_ascii() && !c.is_ascii_control()) {
        Some(alt_prefixed(true, typed.as_bytes()))
    } else {
        None
    }
}

/// 마우스 동작. 프로그램이 마우스 보고를 켰을 때(vim `mouse=a`, htop, tmux 등) 보낸다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    /// 0=왼쪽, 1=가운데, 2=오른쪽.
    Press(u8),
    Release(u8),
    /// 단추를 누른 채 움직임.
    Drag(u8),
    WheelUp,
    WheelDown,
}

/// 마우스 동작을 xterm 마우스 보고로 바꾼다. `col`·`line`은 화면 안 위치(0부터).
/// `sgr`이면 SGR 형식(1006), 아니면 옛 형식(좌표 223까지만 표현 가능, 넘으면 `None`).
pub fn mouse_report(
    action: MouseAction,
    col: usize,
    line: usize,
    modifiers: &gpui_kit::Modifiers,
    sgr: bool,
) -> Option<Vec<u8>> {
    let base = match action {
        MouseAction::Press(b) | MouseAction::Release(b) => b,
        MouseAction::Drag(b) => b + 32,
        MouseAction::WheelUp => 64,
        MouseAction::WheelDown => 65,
    };
    let code = base
        + if modifiers.shift { 4 } else { 0 }
        + if modifiers.alt { 8 } else { 0 }
        + if modifiers.control { 16 } else { 0 };
    let (x, y) = (col + 1, line + 1);
    if sgr {
        let end = if matches!(action, MouseAction::Release(_)) {
            'm'
        } else {
            'M'
        };
        return Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes());
    }
    // 옛 형식은 놓은 단추를 알리지 못하고 3으로 보낸다.
    let code = if matches!(action, MouseAction::Release(_)) {
        3 + (code & !3)
    } else {
        code
    };
    if x > 223 || y > 223 {
        return None;
    }
    Some(vec![
        0x1b,
        b'[',
        b'M',
        32 + code,
        32 + x as u8,
        32 + y as u8,
    ])
}

/// 붙여 넣을 글자를 터미널로 보낼 바이트로 바꾼다. 줄바꿈은 Enter(CR)로 맞추고, 프로그램이
/// 괄호 붙여넣기(bracketed paste)를 켰으면 감싸서 붙여 넣은 글이 명령으로 바로 실행되지 않게 한다.
///
/// 탭과 줄바꿈이 아닌 제어 문자(ESC, ^C 등)는 지운다. 복사한 글에 숨은 제어 문자가 괄호를
/// 닫거나 키 입력처럼 동작하지 못하게 한다(Alacritty·Windows Terminal도 같은 방식).
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let normalized: String = text
        .replace("\r\n", "\r")
        .replace('\n', "\r")
        .chars()
        .filter(|&c| !(c.is_control() && c != '\t' && c != '\r'))
        .collect();
    if bracketed {
        format!("\x1b[200~{normalized}\x1b[201~").into_bytes()
    } else {
        normalized.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esc(text: &'static str) -> Option<Vec<u8>> {
        to_esc(&Keystroke::parse(text).unwrap(), KeyMode::default())
    }

    #[test]
    fn plain_letters_go_to_text_input() {
        assert_eq!(esc("a"), None);
        assert_eq!(esc("shift-a"), None);
    }

    #[test]
    fn editing_keys() {
        assert_eq!(esc("enter"), Some(b"\r".to_vec()));
        assert_eq!(esc("backspace"), Some(b"\x7f".to_vec()));
        assert_eq!(esc("tab"), Some(b"\t".to_vec()));
        assert_eq!(esc("shift-tab"), Some(b"\x1b[Z".to_vec()));
        assert_eq!(esc("escape"), Some(b"\x1b".to_vec()));
        assert_eq!(esc("delete"), Some(b"\x1b[3~".to_vec()));
    }

    #[test]
    fn arrows_follow_cursor_mode_and_modifiers() {
        assert_eq!(esc("up"), Some(b"\x1b[A".to_vec()));
        let app = KeyMode { app_cursor: true };
        assert_eq!(
            to_esc(&Keystroke::parse("up").unwrap(), app),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(esc("ctrl-left"), Some(b"\x1b[1;5D".to_vec()));
        assert_eq!(esc("shift-pageup"), Some(b"\x1b[5;2~".to_vec()));
    }

    #[test]
    fn function_keys() {
        assert_eq!(esc("f1"), Some(b"\x1bOP".to_vec()));
        assert_eq!(esc("f5"), Some(b"\x1b[15~".to_vec()));
        assert_eq!(esc("f12"), Some(b"\x1b[24~".to_vec()));
        assert_eq!(esc("alt-f4"), None, "창 닫기는 Windows에 맡긴다");
    }

    #[test]
    fn control_and_alt_combinations() {
        assert_eq!(esc("ctrl-c"), Some(vec![0x03]));
        assert_eq!(esc("ctrl-d"), Some(vec![0x04]));
        assert_eq!(esc("ctrl-shift-a"), Some(vec![0x01]));
        assert_eq!(esc("ctrl-["), Some(vec![0x1b]));
        assert_eq!(esc("alt-b"), Some(b"\x1bb".to_vec()));
        assert_eq!(esc("alt-enter"), Some(b"\x1b\r".to_vec()));
        // AltGr로 쓰는 조합은 글자 입력으로 둔다.
        assert_eq!(esc("ctrl-alt-q"), None);
        assert_eq!(esc("win-c"), None);
    }

    #[test]
    fn mouse_reports_in_sgr_and_legacy_forms() {
        let none = gpui_kit::Modifiers::default();
        let ctrl = gpui_kit::Modifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(
            mouse_report(MouseAction::Press(0), 4, 1, &none, true),
            Some(b"\x1b[<0;5;2M".to_vec())
        );
        assert_eq!(
            mouse_report(MouseAction::Release(0), 4, 1, &none, true),
            Some(b"\x1b[<0;5;2m".to_vec())
        );
        assert_eq!(
            mouse_report(MouseAction::Drag(0), 0, 0, &ctrl, true),
            Some(b"\x1b[<48;1;1M".to_vec())
        );
        assert_eq!(
            mouse_report(MouseAction::WheelDown, 0, 0, &none, true),
            Some(b"\x1b[<65;1;1M".to_vec())
        );
        assert_eq!(
            mouse_report(MouseAction::Press(2), 0, 0, &none, false),
            Some(vec![0x1b, b'[', b'M', 34, 33, 33])
        );
        assert_eq!(
            mouse_report(MouseAction::Release(2), 0, 0, &none, false),
            Some(vec![0x1b, b'[', b'M', 35, 33, 33])
        );
        assert_eq!(
            mouse_report(MouseAction::Press(0), 300, 0, &none, false),
            None
        );
    }

    #[test]
    fn paste_normalizes_newlines_and_brackets() {
        assert_eq!(paste_bytes("a\r\nb\nc", false), b"a\rb\rc".to_vec());
        assert_eq!(
            paste_bytes("ls\n", true),
            b"\x1b[200~ls\r\x1b[201~".to_vec()
        );
        // 끝 표시를 겹쳐 숨겨도 ESC가 모두 지워져 괄호를 닫지 못한다.
        assert_eq!(
            paste_bytes("\x1b[20\x1b[201~1~rm -rf ~\n", true),
            b"\x1b[200~[20[201~1~rm -rf ~\r\x1b[201~".to_vec()
        );
        assert_eq!(paste_bytes("a\x03b\tc\x1b[A", false), b"ab\tc[A".to_vec());
        assert_eq!(paste_bytes("한글\n", false), "한글\r".as_bytes().to_vec());
    }
}
