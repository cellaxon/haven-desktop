//! 터미널의 모양: 글꼴, 글자 크기, 줄 간격, 스크롤 기록, 커서 모양. 설정 화면에서 고른다.
//!
//! 기본 글꼴은 앱에 넣은 D2Coding(NAVER, SIL OFL 1.1)이다. 한글이 영문의 정확히 두 칸이라
//! 터미널 격자가 맞는다. 굵은 글씨는 보통체를 프로그램이 굵게 그린다(굵은 체는 넣지 않았다).

use std::borrow::Cow;
use std::ops::RangeInclusive;

use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::settings::{AppSettings, CursorChoice, Settings};

/// 앱에 넣은 글꼴 이름(글꼴 파일 안의 이름 그대로, OFL의 예약 이름이라 바꾸지 않는다).
pub const BUNDLED_FONT: &str = "D2Coding";
/// 앱에 넣은 글꼴 파일(haven-fonts crate). 출처와 해시는 assets/fonts/README.md.
#[cfg(not(test))]
fn bundled_font_bytes() -> Cow<'static, [u8]> {
    Cow::Borrowed(haven_fonts::D2CODING_REGULAR)
}

/// 테스트 실행 파일에는 넣지 않고 저장소의 파일을 읽는다. 4MB를 넣으면 테스트 빌드가 몇 배 느려진다.
#[cfg(test)]
fn bundled_font_bytes() -> Cow<'static, [u8]> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/D2Coding-Regular.ttf"
    );
    std::fs::read(path).map(Cow::Owned).unwrap_or_default()
}

pub const FONT_SIZES: RangeInclusive<f32> = 8.0..=32.0;
pub const LINE_HEIGHTS: RangeInclusive<f32> = 1.0..=2.0;
/// 스크롤 기록의 범위. 한 줄에 칸마다 수십 바이트를 쓰므로, 넓은 창에서 5만 줄이면 수백 MB까지 갈 수 있다.
pub const SCROLLBACK_LINES: RangeInclusive<usize> = 100..=50_000;

/// 셀을 그리는 데 쓰는 값.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub family: SharedString,
    pub size: f32,
    pub line_height: f32,
}

impl Look {
    pub fn from_settings(s: &Settings) -> Self {
        let family = s.terminal_font.trim();
        Self {
            family: if family.is_empty() {
                BUNDLED_FONT.into()
            } else {
                SharedString::from(family.to_string())
            },
            size: clamp_f32(s.terminal_font_size, FONT_SIZES, 14.),
            line_height: clamp_f32(s.terminal_line_height, LINE_HEIGHTS, 1.3),
        }
    }

    /// 지금 설정의 모양. 설정이 없으면(일부 테스트) 기본값.
    pub fn current(cx: &App) -> Self {
        if cx.has_global::<AppSettings>() {
            Self::from_settings(AppSettings::get(cx))
        } else {
            Self::from_settings(&Settings::default())
        }
    }
}

fn clamp_f32(value: f32, range: RangeInclusive<f32>, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(*range.start(), *range.end())
    } else {
        fallback
    }
}

/// 터미널 상태(`Term`)의 설정 중 사용자가 고르는 것: 스크롤 기록 줄 수와 기본 커서 모양.
/// 프로그램이 커서 모양을 따로 바꾸면(DECSCUSR) 그쪽이 앞선다.
pub fn term_options(s: &Settings) -> (usize, CursorStyle) {
    let lines = s
        .terminal_scrollback
        .clamp(*SCROLLBACK_LINES.start(), *SCROLLBACK_LINES.end());
    let shape = match s.terminal_cursor {
        CursorChoice::Block => CursorShape::Block,
        CursorChoice::Underline => CursorShape::Underline,
        CursorChoice::Bar => CursorShape::Beam,
    };
    (
        lines,
        CursorStyle {
            shape,
            blinking: false,
        },
    )
}

/// 지금 설정의 터미널 상태 설정 값(설정이 없으면 기본값).
pub fn current_term_options(cx: &App) -> (usize, CursorStyle) {
    if cx.has_global::<AppSettings>() {
        term_options(AppSettings::get(cx))
    } else {
        term_options(&Settings::default())
    }
}

struct BundledFontLoaded;
impl Global for BundledFontLoaded {}

/// 앱에 넣은 글꼴을 글꼴 목록에 더한다. 여러 번 불러도 한 번만.
pub fn register_bundled_font(cx: &mut App) {
    if cx.has_global::<BundledFontLoaded>() {
        return;
    }
    cx.set_global(BundledFontLoaded);
    match cx.text_system().add_fonts(vec![bundled_font_bytes()]) {
        Ok(()) => BUNDLED_OK.store(true, std::sync::atomic::Ordering::Relaxed),
        Err(err) => wslc_core::diag::warn(&format!("내장 글꼴을 읽지 못함: {err}")),
    }
}

static BUNDLED_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 앱 화면(경로·로그·JSON)에 쓰는 고정폭 글꼴. 내장 글꼴을 넣지 못했으면 Windows에 늘 있는
/// Consolas로 한다(없는 이름을 주면 고정폭이 아닌 UI 글꼴로 그려진다).
pub fn ui_mono_font() -> &'static str {
    if BUNDLED_OK.load(std::sync::atomic::Ordering::Relaxed) {
        BUNDLED_FONT
    } else {
        "Consolas"
    }
}

/// 고정폭 글꼴 목록(설치된 것 + 내장 글꼴). 내장 글꼴이 맨 앞, 나머지는 이름 순.
/// 'i', 'W', 'M', '.', '0'의 폭이 모두 같은 글꼴만 넣는다. 세로쓰기용(@로 시작) 이름과 기호 글꼴
/// (Webdings처럼 글자 자리에 그림이 든 것)은 뺀다. 글꼴을 하나씩 열어 보므로 처음엔 오래 걸릴 수
/// 있다. 화면 스레드가 아닌 곳에서 부른다([`FontCatalog`]).
///
/// 이름은 Windows 표시 언어의 이름이다(예: 굴림체). 표시 언어를 바꾸면 이름이 달라져 설정의 글꼴이
/// 없는 것으로 보일 수 있고, 그때는 [`fall_back_if_missing`]이 내장 글꼴로 되돌린다.
pub fn monospace_fonts(text: &TextSystem) -> Vec<SharedString> {
    const SYMBOL: [&str; 6] = [
        "webdings",
        "wingdings",
        "marlett",
        "symbol",
        "mdl2",
        "icons",
    ];
    let size = px(16.);
    let mut names: Vec<String> = text
        .all_font_names()
        .into_iter()
        .filter(|name| !name.starts_with('@') && name != BUNDLED_FONT)
        .filter(|name| {
            let lower = name.to_lowercase();
            !SYMBOL.iter().any(|s| lower.contains(s)) && !lower.contains("emoji")
        })
        .filter(|name| {
            let id = text.resolve_font(&font(SharedString::from(name.clone())));
            let widths: Vec<f32> = ['i', 'W', 'M', '.', '0']
                .into_iter()
                .filter_map(|c| text.advance(id, size, c).ok().map(|s| f32::from(s.width)))
                .collect();
            widths.len() == 5
                && widths[0] > 1.
                && widths.iter().all(|w| (w - widths[0]).abs() < 0.5)
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    std::iter::once(SharedString::from(BUNDLED_FONT))
        .chain(names.into_iter().map(SharedString::from))
        .collect()
}

/// 고정폭 글꼴 목록을 앱이 도는 동안 한 번만 읽어 둔다(창을 다시 열어도 다시 읽지 않는다).
#[derive(Default)]
pub struct FontCatalog {
    pub fonts: Option<Vec<SharedString>>,
    loading: bool,
}

impl Global for FontCatalog {}

impl FontCatalog {
    /// 읽어 둔 목록. 없으면 읽기 시작하고 None. 다 읽으면 `on_ready`를 부른다.
    pub fn get_or_load(
        cx: &mut App,
        on_ready: impl FnOnce(&mut App) + 'static,
    ) -> Option<Vec<SharedString>> {
        if let Some(fonts) = cx.try_global::<FontCatalog>().and_then(|c| c.fonts.clone()) {
            return Some(fonts);
        }
        if cx.try_global::<FontCatalog>().is_some_and(|c| c.loading) {
            return None;
        }
        cx.set_global(FontCatalog {
            fonts: None,
            loading: true,
        });
        let text = cx.text_system().clone();
        let task = cx.background_spawn(async move { monospace_fonts(&text) });
        cx.spawn(async move |cx| {
            let fonts = task.await;
            cx.update(|cx| {
                cx.set_global(FontCatalog {
                    fonts: Some(fonts),
                    loading: false,
                });
                on_ready(cx);
            });
        })
        .detach();
        None
    }
}
/// 설정 화면의 미리 보기: 지금 모양과 실제 터미널 색 표로 몇 줄을 그린다. `look`은 아직 저장하지
/// 않은 값일 수 있다(고른 글꼴은 바로 저장되지만 숫자 칸은 "설정 적용" 전).
pub fn preview(look: &Look, cursor: CursorChoice, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let (foreground, background, cursor_color, ansi) = crate::style::terminal_colors(cx);
    let palette =
        super::colors::Palette::new(true, foreground, background, theme.primary).with_ansi(ansi);
    let line_height = px((look.size * look.line_height).round());
    // 실제 터미널과 같은 셀 폭('m'의 폭). 글자마다 셀에 놓아 격자를 그대로 보인다.
    let cell_w = {
        let text = cx.text_system();
        let id = text.resolve_font(&font(look.family.clone()));
        text.advance(id, px(look.size), 'm')
            .map(|s| s.width)
            .ok()
            .filter(|w| f32::from(*w) > 1.)
            .unwrap_or(px(look.size * 0.55))
    };
    let span = |text: &str, color: Hsla| -> Vec<Div> {
        text.chars()
            .map(|ch| {
                let cells = if is_wide(ch) { 2. } else { 1. };
                div()
                    .flex_none()
                    .w(cell_w * cells)
                    .text_color(color)
                    .child(ch.to_string())
            })
            .collect()
    };
    let line = |parts: Vec<Vec<Div>>| {
        div()
            .flex()
            .h(line_height)
            .items_center()
            .children(parts.into_iter().flatten())
    };
    let caret = match cursor {
        CursorChoice::Block => div().w(cell_w).h(line_height).bg(cursor_color),
        CursorChoice::Underline => div()
            .w(cell_w)
            .h(line_height)
            .border_b_2()
            .border_color(cursor_color),
        CursorChoice::Bar => div().w(px(2.)).h(line_height).bg(cursor_color),
    };
    let prompt = || {
        vec![
            span("root@web", palette.ansi(2)),
            span(":", foreground),
            span("/app", palette.ansi(4)),
        ]
    };
    let mut last = prompt();
    last.push(span("# ", foreground));
    last.push(vec![caret]);
    let mut first = prompt();
    first.push(span("# ls --color", foreground));
    div()
        .id(PREVIEW_ID)
        .flex()
        .flex_col()
        .p_2()
        .rounded_md()
        // 터미널은 두 테마 모두 어둡다. 어두운 테마에서는 바탕이 카드와 거의 같아 테두리로 경계를 보인다.
        .border_1()
        .border_color(theme.border)
        .bg(background)
        .text_color(foreground)
        .font_family(look.family.clone())
        .text_size(px(look.size))
        .line_height(line_height)
        .overflow_hidden()
        .child(line(first))
        .child(line(vec![
            span("bin  ", palette.ansi(4)),
            span("start.sh  ", palette.ansi(2)),
            span("README.md  ", palette.ansi(5)),
            span("error.log", palette.ansi(1)),
        ]))
        .child(line(vec![
            span(
                wslc_core::i18n::tr("한글 너비: ", "Hangul width: "),
                foreground,
            ),
            span("가나다라", foreground),
            span(" = ", foreground),
            span("abcdefgh", foreground),
        ]))
        .child(line(vec![span("0O 1lI {}[]() => != ==", palette.ansi(3))]))
        .child(line(last))
        .test_support()
}

/// 터미널에서 두 칸을 쓰는 글자(한글, 한자, 전각, 그림 문자 등). 터미널과 같은 판별을 쓴다.
fn is_wide(ch: char) -> bool {
    unicode_width::UnicodeWidthChar::width(ch) == Some(2)
}
/// 미리 보기 상자.
pub const PREVIEW_ID: &str = "terminal-preview";

/// 설정에 남은 글꼴이 이 컴퓨터에 없으면(지운 경우) 내장 글꼴로 되돌린다. 앱을 시작할 때 부른다.
pub fn fall_back_if_missing(cx: &mut App) {
    if !cx.has_global::<AppSettings>() {
        return;
    }
    let family = AppSettings::get(cx).terminal_font.clone();
    if family.is_empty() || family == BUNDLED_FONT {
        return;
    }
    if !cx.text_system().all_font_names().contains(&family) {
        wslc_core::diag::warn(&format!(
            "터미널 글꼴 {family}이(가) 없어 {BUNDLED_FONT}로 되돌림"
        ));
        AppSettings::update(cx, |s| s.terminal_font = BUNDLED_FONT.into());
    }
}
