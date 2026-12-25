//! 터미널 색(ANSI 16색, 256색, 24비트)을 화면 색으로 바꾼다.
//!
//! 기본 글자·배경색은 앱 테마를 따르고, 16색은 밝은·어두운 테마에 맞춘 표를 쓴다.
//! 프로그램이 OSC 4/10/11로 색을 바꾸면 그 값을 먼저 쓴다.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use gpui_kit::{rgb, Hsla};

/// 한 화면을 그리는 동안 쓰는 색 표.
#[derive(Debug, Clone)]
pub struct Palette {
    pub foreground: Hsla,
    pub background: Hsla,
    pub cursor: Hsla,
    pub selection: Hsla,
    ansi: [Hsla; 16],
}

// 16색 표. 0~7은 보통, 8~15는 밝은 색. 어두운 표는 앱 색상표(로고의 남색·하늘색·청록)에 맞췄다.
// 터미널은 테마와 상관없이 어두운 화면이라 보통 어두운 표를 쓴다.
const DARK: [u32; 16] = [
    0x1e293b, 0xf87171, 0x4ade80, 0xfbbf24, 0x38bdf8, 0xc084fc, 0x2dd4bf, 0xcbd5e1, //
    0x64748b, 0xfca5a5, 0x86efac, 0xfde68a, 0x7dd3fc, 0xd8b4fe, 0x5eead4, 0xf8fafc,
];
const LIGHT: [u32; 16] = [
    0x383a42, 0xc8312c, 0x3a8a1e, 0x986801, 0x2f62d9, 0xa626a4, 0x0e7f8c, 0xa0a1a7, //
    0x696c77, 0xe45649, 0x50a14f, 0xc18401, 0x4078f2, 0xb854b6, 0x0997b3, 0xfafafa,
];

impl Palette {
    pub fn new(dark: bool, foreground: Hsla, background: Hsla, accent: Hsla) -> Self {
        let table = if dark { DARK } else { LIGHT };
        Self {
            foreground,
            background,
            cursor: foreground,
            selection: accent.opacity(0.35),
            ansi: table.map(|c| rgb(c).into()),
        }
    }

    /// 16색 표의 한 색(0~15). 설정 화면의 미리 보기에 쓴다.
    pub fn ansi(&self, index: usize) -> Hsla {
        self.ansi[index % 16]
    }

    /// 16색 표를 바꾼다(색 테마의 것).
    pub fn with_ansi(mut self, table: [u32; 16]) -> Self {
        self.ansi = table.map(|c| rgb(c).into());
        self
    }

    /// 커서 색을 따로 정한다(기본은 글자색).
    pub fn with_cursor(mut self, cursor: Hsla) -> Self {
        self.cursor = cursor;
        self
    }

    /// 셀의 색을 실제 색으로. `bold`면 보통 색(0~7)을 밝은 색으로 올린다(xterm 관례).
    pub fn resolve(&self, color: Color, overrides: &Colors, bold: bool) -> Hsla {
        match color {
            Color::Spec(rgb) => to_hsla(rgb),
            Color::Indexed(i) => self.indexed(i as usize, overrides, bold),
            Color::Named(named) => self.named(named, overrides, bold),
        }
    }

    fn named(&self, named: NamedColor, overrides: &Colors, bold: bool) -> Hsla {
        if let Some(rgb) = overrides[named] {
            return to_hsla(rgb);
        }
        let index = named as usize;
        match named {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::DimForeground => self.foreground.opacity(0.7),
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            _ if index < 16 => self.indexed(index, overrides, bold),
            // DimBlack..DimWhite: 보통 색을 흐리게.
            _ => {
                let base = index.saturating_sub(NamedColor::DimBlack as usize) % 8;
                self.ansi[base].opacity(0.7)
            }
        }
    }

    fn indexed(&self, index: usize, overrides: &Colors, bold: bool) -> Hsla {
        let index = if bold && index < 8 { index + 8 } else { index };
        if let Some(rgb) = overrides[index] {
            return to_hsla(rgb);
        }
        match index {
            0..=15 => self.ansi[index],
            16..=231 => {
                // 6×6×6 색 정육면체.
                let i = index - 16;
                let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
                to_hsla(Rgb {
                    r: level(i / 36),
                    g: level((i / 6) % 6),
                    b: level(i % 6),
                })
            }
            232..=255 => {
                let v = (8 + (index - 232) * 10) as u8;
                to_hsla(Rgb { r: v, g: v, b: v })
            }
            _ => self.foreground,
        }
    }
}

fn to_hsla(c: Rgb) -> Hsla {
    rgb(((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        Palette::new(
            true,
            rgb(0xeeeeee).into(),
            rgb(0x101010).into(),
            rgb(0x0f766e).into(),
        )
    }

    #[test]
    fn named_defaults_follow_theme() {
        let p = palette();
        let colors = Colors::default();
        assert_eq!(
            p.resolve(Color::Named(NamedColor::Foreground), &colors, false),
            p.foreground
        );
        assert_eq!(
            p.resolve(Color::Named(NamedColor::Background), &colors, false),
            p.background
        );
    }

    #[test]
    fn bold_brightens_basic_colors() {
        let p = palette();
        let colors = Colors::default();
        let red = p.resolve(Color::Named(NamedColor::Red), &colors, false);
        let bright = p.resolve(Color::Named(NamedColor::Red), &colors, true);
        assert_eq!(red, rgb(DARK[1]).into());
        assert_eq!(bright, rgb(DARK[9]).into());
    }

    #[test]
    fn cube_and_grayscale() {
        let p = palette();
        let colors = Colors::default();
        assert_eq!(
            p.resolve(Color::Indexed(16), &colors, false),
            rgb(0x000000).into()
        );
        assert_eq!(
            p.resolve(Color::Indexed(231), &colors, false),
            rgb(0xffffff).into()
        );
        assert_eq!(
            p.resolve(Color::Indexed(232), &colors, false),
            rgb(0x080808).into()
        );
        assert_eq!(
            p.resolve(Color::Spec(Rgb { r: 1, g: 2, b: 3 }), &colors, false),
            rgb(0x010203).into()
        );
    }

    #[test]
    fn program_overrides_win() {
        let p = palette();
        let mut colors = Colors::default();
        colors[NamedColor::Red] = Some(Rgb { r: 9, g: 9, b: 9 });
        assert_eq!(
            p.resolve(Color::Named(NamedColor::Red), &colors, false),
            rgb(0x090909).into()
        );
    }
}
