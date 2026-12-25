//! 앱 전체의 시각 규칙: 브랜드 색, 아이콘 묶음, 여러 화면이 함께 쓰는 머리·버튼·상태 표시.
//!
//! 화면마다 버튼 모양과 강조를 따로 정하면 금방 어긋난다. 규칙은 여기 한곳에 둔다.
//! - 주 버튼(primary)은 화면당 하나, 그 화면의 핵심 동작(받기·만들기 등)에만 쓴다.
//! - 버튼은 적어도 외곽선을 둔다. 글자만 있으면 눌리는 것인지 알기 어렵다. 보조 동작(새로 고침,
//!   폴더 열기 등)은 외곽선 버튼으로 둔다.
//! - 표의 행 동작은 같은 크기의 아이콘 버튼으로 맞추고, 이름은 툴팁으로 알린다. 행마다 외곽선을
//!   두면 표가 어지러우므로 이것만 고스트로 둔다(아이콘이 버튼임을 알려 준다).
//! - 사이드바·탭·세그먼트처럼 묶음 안에서 하나를 고르는 것은 묶음 배경이 버튼임을 알려 준다.
//! - 경로·ID 같은 기계용 문자열은 고정폭 글꼴로 쓴다. 맑은 고딕은 `\`를 `₩`로 그린다.

use std::borrow::Cow;

use gpui_kit::assets::{icon_assets, Assets, IconName};
use gpui_kit::component::{
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, Size, Theme,
};
use gpui_kit::*;

use crate::settings::AppTheme;

// 기본 묶음(101개)에 없는 아이콘만 더 넣는다. 전체(1,830개)를 넣으면 실행 파일이 1MB 커진다.
icon_assets!(
    ExtraIcons,
    [
        Container,
        Boxes,
        Layers,
        Download,
        Upload,
        Hammer,
        Tag,
        LogIn,
        LogOut,
        Trash,
        CircleStop,
        Package,
        Brush,
        Import,
        Cable,
        Monitor,
        Folder,
        File,
        Link,
        CornerLeftUp,
        ArrowLeftRight,
        Archive,
        FileInput,
        FileOutput,
        Activity,
        Unplug,
        CircleAlert,
        CircleCheck,
        CircleArrowUp,
        Clock,
        FileDiff,
        ImagePlus,
        Gauge,
        Save,
        CircleQuestionMark,
        Plug,
    ]
);

/// 앱이 쓰는 그림 공급원: 추가 아이콘을 먼저 찾고, 없으면 GPUI Kit 기본 묶음.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        // 도움말 그림(`help/shots/...`).
        if let Some(bytes) = crate::help::asset(path) {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.extend(
            crate::help::asset_paths()
                .filter(|p| p.starts_with(path))
                .map(SharedString::from),
        );
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// 화면 색상표. 로고(assets/brand)의 네 색에서 나왔다: 짙은 남색 `#0B1120`(바탕), 하늘색
/// `#38BDF8`(상자 윗면), 바다색 `#0284C7`(상자 옆면), 청록 `#2DD4BF`(터미널 커서).
///
/// 글자와 바탕의 대비는 4.5:1을 넘게 맞췄다(WCAG AA). 그래서 받은 제안과 다른 곳이 있다.
/// - 주 버튼: 어두운 테마는 하늘색 바탕에 남색 글자(바다색에 흰 글자는 4.1:1), 밝은 테마는 더 짙은
///   `#0369A1`에 흰 글자.
/// - 흐린 글자: 이 앱은 흐린 글자 한 단계로 보조 정보를 쓰므로 제안의 "보조 설명" 색에 가깝게 둔다.
/// - 밝은 테마의 상태 색(실행·작업 중·오류)은 한 단계 짙게.
#[derive(Clone, Copy)]
struct Palette {
    background: u32,
    sidebar: u32,
    card: u32,
    hover: u32,
    pressed: u32,
    border: u32,
    border_strong: u32,
    text: u32,
    text_muted: u32,
    primary: u32,
    primary_hover: u32,
    primary_active: u32,
    on_primary: u32,
    running: u32,
    working: u32,
    error: u32,
    /// 확정하는 위험 버튼(대화 상자의 삭제·덮어쓰기)의 진한 빨강: 올렸을 때, 눌렀을 때, 그 위 글자.
    error_hover: u32,
    error_active: u32,
    on_error: u32,
    /// 확인을 여는 위험 버튼(화면의 삭제·종료)의 바탕(빨강을 옅게 깐 색)과 올렸을 때.
    error_tint: u32,
    error_tint_hover: u32,
    info: u32,
    /// 터미널 바탕. 터미널은 밝은 테마에서도 어두운 화면이다.
    terminal_bg: u32,
    /// 터미널 글자와 16색(같은 묶음의 어두운 쪽 것).
    terminal_fg: u32,
    ansi: [u32; 16],
}

const DARK: Palette = Palette {
    background: 0x080C16,
    sidebar: 0x0B1120,
    card: 0x111827,
    hover: 0x182236,
    pressed: 0x1E293B,
    // 제안값(#1E293B)은 바탕과 거의 구분되지 않아(체크 상자 테두리 포함) 한 단계 밝게.
    border: 0x273449,
    border_strong: 0x334155,
    text: 0xF8FAFC,
    text_muted: 0x94A3B8,
    primary: 0x38BDF8,
    primary_hover: 0x7DD3FC,
    primary_active: 0x0EA5E9,
    on_primary: 0x0B1120,
    running: 0x2DD4BF,
    working: 0xFBBF24,
    error: 0xF87171,
    // 어두운 테마의 주 버튼처럼 밝은 바탕에 어두운 글자(대비 7:1 넘음).
    error_hover: 0xFCA5A5,
    error_active: 0xEF4444,
    on_error: 0x0B1120,
    error_tint: 0x3A1D26,
    error_tint_hover: 0x4C2430,
    info: 0x38BDF8,
    terminal_bg: 0x05080F,
    terminal_fg: 0xE2E8F0,
    ansi: HAVEN_ANSI,
};

const LIGHT: Palette = Palette {
    background: 0xF8FAFC,
    sidebar: 0xF1F5F9,
    card: 0xFFFFFF,
    hover: 0xE9EEF5,
    pressed: 0xE2E8F0,
    border: 0xE2E8F0,
    border_strong: 0xCBD5E1,
    text: 0x0B1120,
    text_muted: 0x526079,
    primary: 0x0369A1,
    primary_hover: 0x075985,
    primary_active: 0x0C4A6E,
    on_primary: 0xFFFFFF,
    running: 0x0F766E,
    working: 0xB45309,
    error: 0xB91C1C,
    // 흰 글자와의 대비 6.5:1.
    error_hover: 0x991B1B,
    error_active: 0x7F1D1D,
    on_error: 0xFFFFFF,
    error_tint: 0xFEE2E2,
    // 빨강 글자와 4.5:1이 되도록 한 단계 옅게(#FECACA는 4.47).
    error_tint_hover: 0xFED5D5,
    info: 0x0369A1,
    terminal_bg: 0x0B1120,
    terminal_fg: 0xE2E8F0,
    ansi: HAVEN_ANSI,
};

// 16색. 어두운 표는 앱 색상표(로고의 남색·하늘색·청록)에 맞췄다.
const HAVEN_ANSI: [u32; 16] = [
    0x1E293B, 0xF87171, 0x4ADE80, 0xFBBF24, 0x38BDF8, 0xC084FC, 0x2DD4BF, 0xCBD5E1, //
    0x64748B, 0xFCA5A5, 0x86EFAC, 0xFDE68A, 0x7DD3FC, 0xD8B4FE, 0x5EEAD4, 0xF8FAFC,
];

// ── 오픈소스 색 테마(MIT). 원본 색을 옮기고, 글자·상태 색이 바탕과 4.5:1이 안 되면 명도만
// 옮겨 맞췄다(THIRD-PARTY-NOTICES에 출처와 고친 점). 반투명 색은 바탕에 섞은 값이다.
// - GitHub: primer/github-vscode-theme 6.3.5, @primer/primitives 7.10.0 (Copyright (c) 2020 Primer,
//   (c) 2018 GitHub Inc.)
// - Catppuccin: catppuccin/palette, Latte·Mocha (Copyright (c) 2021 Catppuccin)
// - Tokyo Night: enkia/tokyo-night-vscode-theme, Night (Copyright (c) 2018-present Enkia)
// - Ayu: ayu-theme/vscode-ayu, Light (Dark는 Ayu Light의 터미널 색으로만 쓴다)
//   (Copyright (c) 2016 Ike Kurghinyan)
// - Solarized: microsoft/vscode 내장 Solarized Light·Dark (Copyright (c) 2015 - present Microsoft
//   Corporation)
// - One Dark Pro: Binaryify/OneDark-Pro (Copyright (c) 2013-2022 Binaryify)
// - Dracula: dracula/visual-studio-code (Copyright (c) 2016 Dracula Theme)
// - Nord: nordtheme/visual-studio-code (Copyright (C) 2017-present Arctic Ice Studio, Sven Greb)
// - Night Owl: sdras/night-owl-vscode-theme (Copyright (c) 2018 Sarah Drasner)
// - Gruvbox: jdinhify/vscode-theme-gruvbox, Dark Medium (Copyright (c) 2017 JD)

const GITHUB_LIGHT: Palette = Palette {
    background: 0xFFFFFF,
    sidebar: 0xF6F8FA,
    card: 0xFFFFFF,
    hover: 0xF3F4F6,
    pressed: 0xEAEEF2,
    border: 0xD0D7DE,
    border_strong: 0xAFB8C1,
    text: 0x24292F,
    text_muted: 0x57606A,
    primary: 0x0969DA,
    primary_hover: 0x0550AE,
    primary_active: 0x033D8B,
    on_primary: 0xFFFFFF,
    running: 0x1A7F37,
    working: 0x9A6700,
    error: 0xB71C28,
    error_hover: 0x981721,
    error_active: 0x79131A,
    on_error: 0xFFFFFF,
    error_tint: 0xFFEBE9,
    error_tint_hover: 0xFFCECB,
    info: 0x0969DA,
    terminal_bg: 0x161B22,
    terminal_fg: 0xC9D1D9,
    ansi: GITHUB_ANSI,
};

const GITHUB_DARK: Palette = Palette {
    background: 0x0D1117,
    sidebar: 0x010409,
    card: 0x161B22,
    hover: 0x21262C,
    pressed: 0x21262D,
    border: 0x30363D,
    border_strong: 0x484F58,
    text: 0xC9D1D9,
    text_muted: 0x8B949E,
    primary: 0x58A6FF,
    primary_hover: 0x79C0FF,
    primary_active: 0x388BFD,
    on_primary: 0x0D1117,
    running: 0x3FB950,
    working: 0xD29922,
    error: 0xF8564E,
    error_hover: 0xF97770,
    error_active: 0xFB9893,
    on_error: 0x0D1117,
    error_tint: 0x25181C,
    error_tint_hover: 0x3C1E21,
    info: 0x58A6FF,
    terminal_bg: 0x010409,
    terminal_fg: 0xC9D1D9,
    ansi: GITHUB_ANSI,
};

const GITHUB_ANSI: [u32; 16] = [
    0x484F58, 0xFF7B72, 0x3FB950, 0xD29922, 0x58A6FF, 0xBC8CFF, 0x39C5CF, 0xB1BAC4, //
    0x6E7681, 0xFFA198, 0x56D364, 0xE3B341, 0x79C0FF, 0xD2A8FF, 0x56D4DD, 0xFFFFFF,
];

const CATPPUCCIN_LIGHT: Palette = Palette {
    background: 0xEFF1F5,
    sidebar: 0xE6E9EF,
    card: 0xEFF1F5,
    hover: 0xDCE0E8,
    pressed: 0xCCD0DA,
    border: 0xCCD0DA,
    border_strong: 0xBCC0CC,
    text: 0x4C4F69,
    text_muted: 0x5E6175,
    primary: 0x0A5AF5,
    primary_hover: 0x094DD3,
    primary_active: 0x0741B0,
    on_primary: 0xEFF1F5,
    running: 0x2D7821,
    working: 0xB84201,
    error: 0xAF0F32,
    error_hover: 0x8E0C29,
    error_active: 0x6D091F,
    on_error: 0xEFF1F5,
    error_tint: 0xECDAE2,
    error_tint_hover: 0xE9C4CF,
    info: 0x0A5AF5,
    terminal_bg: 0x1E1E2E,
    terminal_fg: 0xCDD6F4,
    ansi: CATPPUCCIN_ANSI,
};

const CATPPUCCIN_DARK: Palette = Palette {
    background: 0x1E1E2E,
    sidebar: 0x181825,
    card: 0x181825,
    hover: 0x313244,
    pressed: 0x45475A,
    border: 0x313244,
    border_strong: 0x45475A,
    text: 0xCDD6F4,
    text_muted: 0xA6ADC8,
    primary: 0x89B4FA,
    primary_hover: 0xB4BEFE,
    primary_active: 0x74C7EC,
    on_primary: 0x11111B,
    running: 0xA6E3A1,
    working: 0xFAB387,
    error: 0xF38BA8,
    error_hover: 0xEBA0AC,
    error_active: 0xEF668C,
    on_error: 0x11111B,
    error_tint: 0x382B3D,
    error_tint_hover: 0x4D3649,
    info: 0x89B4FA,
    terminal_bg: 0x11111B,
    terminal_fg: 0xCDD6F4,
    ansi: CATPPUCCIN_ANSI,
};

const CATPPUCCIN_ANSI: [u32; 16] = [
    0x45475A, 0xF38BA8, 0xA6E3A1, 0xF9E2AF, 0x89B4FA, 0xF5C2E7, 0x94E2D5, 0xBAC2DE, //
    0x585B70, 0xF38BA8, 0xA6E3A1, 0xF9E2AF, 0x89B4FA, 0xF5C2E7, 0x94E2D5, 0xA6ADC8,
];

const TOKYO_NIGHT_DARK: Palette = Palette {
    background: 0x1A1B26,
    sidebar: 0x16161E,
    card: 0x16161E,
    hover: 0x202330,
    pressed: 0x292E42,
    border: 0x292E42,
    border_strong: 0x3B4261,
    text: 0xA9B1D6,
    text_muted: 0x858AA7,
    primary: 0x7AA2F7,
    primary_hover: 0x7DCFFF,
    primary_active: 0x5487F5,
    on_primary: 0x16161E,
    running: 0x73DACA,
    working: 0xE0AF68,
    error: 0xF77B92,
    error_hover: 0xF99DAE,
    error_active: 0xFBBECA,
    on_error: 0x16161E,
    error_tint: 0x352633,
    error_tint_hover: 0x4B2F3D,
    info: 0x7AA2F7,
    terminal_bg: 0x16161E,
    terminal_fg: 0xA9B1D6,
    ansi: TOKYO_NIGHT_ANSI,
};

const TOKYO_NIGHT_ANSI: [u32; 16] = [
    0x363B54, 0xF7768E, 0x73DACA, 0xE0AF68, 0x7AA2F7, 0xBB9AF7, 0x7DCFFF, 0x787C99, //
    0x363B54, 0xF7768E, 0x73DACA, 0xE0AF68, 0x7AA2F7, 0xBB9AF7, 0x7DCFFF, 0xACB0D0,
];

const AYU_LIGHT: Palette = Palette {
    background: 0xFCFCFC,
    sidebar: 0xF8F9FA,
    card: 0xFAFAFA,
    hover: 0xE8EAED,
    pressed: 0xDCE0E4,
    border: 0xEAEDEF,
    border_strong: 0xD8DCE1,
    text: 0x5C6166,
    text_muted: 0x616975,
    primary: 0xA3630D,
    primary_hover: 0x824F0A,
    primary_active: 0x613B08,
    on_primary: 0xFEF7EE,
    running: 0x497D30,
    working: 0x966700,
    error: 0xC31E1E,
    error_hover: 0xA41919,
    error_active: 0x851414,
    on_error: 0xFFFFFF,
    error_tint: 0xFAEAEA,
    error_tint_hover: 0xF8DADA,
    info: 0x1279A2,
    terminal_bg: 0x0D1017,
    terminal_fg: 0xBFBDB6,
    ansi: AYU_ANSI,
};

const AYU_DARK: Palette = Palette {
    background: 0x10141C,
    sidebar: 0x0D1017,
    card: 0x141821,
    hover: 0x1E242F,
    pressed: 0x262D3A,
    border: 0x1B1F29,
    border_strong: 0x313948,
    text: 0xBFBDB6,
    text_muted: 0x858CA0,
    primary: 0xE6B450,
    primary_hover: 0xDEAE4D,
    primary_active: 0xE1A52C,
    on_primary: 0x0D1017,
    running: 0xAAD94C,
    working: 0xFFB454,
    error: 0xDF6F6F,
    error_hover: 0xE58C8C,
    error_active: 0xECA9A9,
    on_error: 0x0D1017,
    error_tint: 0x281C23,
    error_tint_hover: 0x3C2329,
    info: 0x59C2FF,
    terminal_bg: 0x0D1017,
    terminal_fg: 0xBFBDB6,
    ansi: AYU_ANSI,
};

const AYU_ANSI: [u32; 16] = [
    0x1B1F29, 0xF06B73, 0x70BF56, 0xFDB04C, 0x4FBFFF, 0xD0A1FF, 0x93E2C8, 0xC7C7C7, //
    0x686868, 0xF07178, 0xAAD94C, 0xFFB454, 0x59C2FF, 0xD2A6FF, 0x95E6CB, 0xFFFFFF,
];

const SOLARIZED_LIGHT: Palette = Palette {
    background: 0xFDF6E3,
    sidebar: 0xEEE8D5,
    card: 0xFDF6E3,
    hover: 0xEBE4CF,
    pressed: 0xDCD4BD,
    border: 0xDCD4BD,
    border_strong: 0xC4BCA5,
    text: 0x073642,
    text_muted: 0x506870,
    primary: 0x073642,
    primary_hover: 0x062E38,
    primary_active: 0x05262E,
    on_primary: 0xFDF6E3,
    running: 0x636E00,
    working: 0x826300,
    error: 0xBD2421,
    error_hover: 0xA11F1C,
    error_active: 0x841917,
    on_error: 0xFFFFFF,
    error_tint: 0xF8E5D3,
    error_tint_hover: 0xF5DBCA,
    info: 0x1F6DA4,
    terminal_bg: 0x002B36,
    terminal_fg: 0xEEE8D5,
    ansi: SOLARIZED_ANSI,
};

const SOLARIZED_DARK: Palette = Palette {
    background: 0x073642,
    sidebar: 0x002B36,
    card: 0x0B3F4C,
    hover: 0x124956,
    pressed: 0x1D5260,
    border: 0x1D5260,
    border_strong: 0x2E6270,
    text: 0xEEE8D5,
    text_muted: 0xA7B4B4,
    primary: 0xEEE8D5,
    primary_hover: 0xF1EDDD,
    primary_active: 0xD1CCBB,
    on_primary: 0x002B36,
    running: 0xA5BC00,
    working: 0xD9A400,
    error: 0xF28380,
    error_hover: 0xF59C99,
    error_active: 0xF7AEAC,
    on_error: 0x002B36,
    error_tint: 0x18343D,
    error_tint_hover: 0x293A43,
    info: 0x57AAE3,
    terminal_bg: 0x002B36,
    terminal_fg: 0xEEE8D5,
    ansi: SOLARIZED_ANSI,
};

const SOLARIZED_ANSI: [u32; 16] = [
    0x073642, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5, //
    0x002B36, 0xCB4B16, 0x586E75, 0x657B83, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3,
];

const ONE_DARK_PRO: Palette = Palette {
    background: 0x282C34,
    sidebar: 0x21252B,
    card: 0x2C313A,
    hover: 0x333842,
    pressed: 0x3E4451,
    border: 0x3E4451,
    border_strong: 0x4B5263,
    text: 0xD7DAE0,
    text_muted: 0x9DA5B4,
    primary: 0x61AFEF,
    primary_hover: 0x81BFF2,
    primary_active: 0x559AD2,
    on_primary: 0x21252B,
    running: 0x98C379,
    working: 0xE5C07B,
    error: 0xE07A83,
    error_hover: 0xE6959C,
    error_active: 0xEBA9AE,
    on_error: 0x21252B,
    error_tint: 0x2C2A30,
    error_tint_hover: 0x362E35,
    info: 0x61AFEF,
    terminal_bg: 0x21252B,
    terminal_fg: 0xABB2BF,
    ansi: ONE_DARK_PRO_ANSI,
};

const ONE_DARK_PRO_ANSI: [u32; 16] = [
    0x3F4451, 0xE05561, 0x8CC265, 0xD18F52, 0x4AA5F0, 0xC162DE, 0x42B3C2, 0xD7DAE0, //
    0x4F5666, 0xFF616E, 0xA5E075, 0xF0A45D, 0x4DC4FF, 0xDE73FF, 0x4CD1E0, 0xE6E6E6,
];

const DRACULA: Palette = Palette {
    background: 0x282A36,
    sidebar: 0x21222C,
    card: 0x303341,
    hover: 0x383A4B,
    pressed: 0x44475A,
    border: 0x44475A,
    border_strong: 0x565A75,
    text: 0xF8F8F2,
    text_muted: 0xB4B9D4,
    primary: 0xBD93F9,
    primary_hover: 0xCAA9FA,
    primary_active: 0xA681DB,
    on_primary: 0x21222C,
    running: 0x50FA7B,
    working: 0xFFB86C,
    error: 0xFF6D6D,
    error_hover: 0xFF8A8A,
    error_active: 0xFFA0A0,
    on_error: 0x21222C,
    error_tint: 0x332831,
    error_tint_hover: 0x402C35,
    info: 0x8BE9FD,
    terminal_bg: 0x191A21,
    terminal_fg: 0xF8F8F2,
    ansi: DRACULA_ANSI,
};

const DRACULA_ANSI: [u32; 16] = [
    0x21222C, 0xFF5555, 0x50FA7B, 0xF1FA8C, 0xBD93F9, 0xFF79C6, 0x8BE9FD, 0xF8F8F2, //
    0x6272A4, 0xFF6E6E, 0x69FF94, 0xFFFFA5, 0xD6ACFF, 0xFF92DF, 0xA4FFFF, 0xFFFFFF,
];

const NORD: Palette = Palette {
    background: 0x3B4252,
    sidebar: 0x2E3440,
    card: 0x404859,
    hover: 0x434C5E,
    pressed: 0x4C566A,
    border: 0x4C566A,
    border_strong: 0x5C6880,
    text: 0xECEFF4,
    text_muted: 0xC5CDDA,
    primary: 0x88C0D0,
    primary_hover: 0xA0CDD9,
    primary_active: 0x78A9B7,
    on_primary: 0x2E3440,
    running: 0xA4BF8E,
    working: 0xEBCB8B,
    error: 0xE9A4AC,
    error_hover: 0xEDB6BD,
    error_active: 0xF1C4C9,
    on_error: 0x2E3440,
    error_tint: 0x3D3D49,
    error_tint_hover: 0x48444F,
    info: 0x88C0D0,
    terminal_bg: 0x2E3440,
    terminal_fg: 0xD8DEE9,
    ansi: NORD_ANSI,
};

const NORD_ANSI: [u32; 16] = [
    0x3B4252, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x88C0D0, 0xE5E9F0, //
    0x4C566A, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x8FBCBB, 0xECEFF4,
];

const NIGHT_OWL: Palette = Palette {
    background: 0x011627,
    sidebar: 0x010E1A,
    card: 0x0B2942,
    hover: 0x13344F,
    pressed: 0x1D3B53,
    border: 0x1D3B53,
    border_strong: 0x2A4A64,
    text: 0xD6DEEB,
    text_muted: 0xA6B9CC,
    primary: 0x82AAFF,
    primary_hover: 0x9BBBFF,
    primary_active: 0x7296E0,
    on_primary: 0x011627,
    running: 0xADDB67,
    working: 0xECC48D,
    error: 0xEF6461,
    error_hover: 0xF28381,
    error_active: 0xF59A98,
    on_error: 0x010E1A,
    error_tint: 0x191721,
    error_tint_hover: 0x291D26,
    info: 0x82AAFF,
    terminal_bg: 0x010E1A,
    terminal_fg: 0xD6DEEB,
    ansi: NIGHT_OWL_ANSI,
};

const NIGHT_OWL_ANSI: [u32; 16] = [
    0x011627, 0xEF5350, 0x22DA6E, 0xC5E478, 0x82AAFF, 0xC792EA, 0x21C7A8, 0xFFFFFF, //
    0x575656, 0xEF5350, 0x22DA6E, 0xFFEB95, 0x82AAFF, 0xC792EA, 0x7FDBCA, 0xFFFFFF,
];

const GRUVBOX_DARK: Palette = Palette {
    background: 0x282828,
    sidebar: 0x1D2021,
    card: 0x32302F,
    hover: 0x3C3836,
    pressed: 0x504945,
    border: 0x504945,
    border_strong: 0x665C54,
    text: 0xEBDBB2,
    text_muted: 0xBDAE93,
    primary: 0xFABD2F,
    primary_hover: 0xFBCA59,
    primary_active: 0xDCA629,
    on_primary: 0x282828,
    running: 0xB8BB26,
    working: 0xFE8019,
    error: 0xFB6955,
    error_hover: 0xFC8777,
    error_active: 0xFC9E90,
    on_error: 0x1D2021,
    error_tint: 0x2F2625,
    error_tint_hover: 0x3C2A28,
    info: 0x83A598,
    terminal_bg: 0x1D2021,
    terminal_fg: 0xEBDBB2,
    ansi: GRUVBOX_ANSI,
};

const GRUVBOX_ANSI: [u32; 16] = [
    0x282828, 0xCC241D, 0x98971A, 0xD79921, 0x458588, 0xB16286, 0x689D6A, 0xA89984, //
    0x928374, 0xFB4934, 0xB8BB26, 0xFABD2F, 0x83A598, 0xD3869B, 0x8EC07C, 0xEBDBB2,
];

/// 테마의 화면 색상표.
fn palette(theme: AppTheme) -> Palette {
    match theme {
        AppTheme::HavenLight => LIGHT,
        AppTheme::GithubLight => GITHUB_LIGHT,
        AppTheme::SolarizedLight => SOLARIZED_LIGHT,
        AppTheme::CatppuccinLatte => CATPPUCCIN_LIGHT,
        AppTheme::AyuLight => AYU_LIGHT,
        AppTheme::HavenDark => DARK,
        AppTheme::GithubDark => GITHUB_DARK,
        AppTheme::SolarizedDark => SOLARIZED_DARK,
        AppTheme::CatppuccinMocha => CATPPUCCIN_DARK,
        AppTheme::OneDarkPro => ONE_DARK_PRO,
        AppTheme::Dracula => DRACULA,
        AppTheme::Nord => NORD,
        AppTheme::TokyoNight => TOKYO_NIGHT_DARK,
        AppTheme::NightOwl => NIGHT_OWL,
        AppTheme::GruvboxDark => GRUVBOX_DARK,
    }
}

/// 터미널 글자·커서·16색을 가져올 어두운 색상표. 터미널은 라이트 테마에서도 어두운 화면이므로
/// 라이트 테마는 같은 묶음의 다크 쪽 것을 쓴다.
fn terminal_palette(theme: AppTheme) -> Palette {
    match theme {
        AppTheme::HavenLight => DARK,
        AppTheme::GithubLight => GITHUB_DARK,
        AppTheme::SolarizedLight => SOLARIZED_DARK,
        AppTheme::CatppuccinLatte => CATPPUCCIN_DARK,
        AppTheme::AyuLight => AYU_DARK,
        dark => palette(dark),
    }
}

/// 지금 입힌 테마([`apply_brand`]가 정한다).
struct Applied(AppTheme);
impl Global for Applied {}

/// 지금 입힌 테마. 아직 입히지 않았으면 지금 밝기의 기본 테마.
pub fn applied_theme(cx: &App) -> AppTheme {
    cx.try_global::<Applied>()
        .map(|a| a.0)
        .unwrap_or_else(|| AppTheme::default_for(cx.theme().is_dark()))
}

/// 지금 테마의 색상표.
fn current(cx: &App) -> Palette {
    palette(applied_theme(cx))
}

/// 지금 테마의 카드 바탕색.
pub fn card_bg(cx: &App) -> Hsla {
    rgb(current(cx).card).into()
}

/// 카드 표면: 바탕과 구분되는 `card` 배경, 1px 테두리, 라이트 테마의 미세한 그림자.
pub fn card(cx: &App) -> Div {
    use gpui_kit::prelude::FluentBuilder as _;
    div()
        .flex()
        .flex_col()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(card_bg(cx))
        .when(!cx.theme().is_dark(), |d| d.shadow_xs())
}

/// 테마 메뉴의 색 견본: 바탕, 주 색, 실행 색.
pub fn swatches(theme: AppTheme) -> [Hsla; 3] {
    let p = palette(theme);
    [
        rgb(p.background).into(),
        rgb(p.primary).into(),
        rgb(p.running).into(),
    ]
}

/// 터미널 창의 색: (글자, 바탕, 커서, 16색). 밝은 테마에서도 터미널은 어두운 화면으로 두고,
/// 글자·커서·16색은 고른 색 테마의 어두운 쪽 것을 쓴다.
pub fn terminal_colors(cx: &App) -> (Hsla, Hsla, Hsla, [u32; 16]) {
    let dark = terminal_palette(applied_theme(cx));
    (
        rgb(dark.terminal_fg).into(),
        rgb(current(cx).terminal_bg).into(),
        rgb(dark.running).into(),
        dark.ansi,
    )
}

/// 테마의 화면 색상표를 입힌다. `Theme::change`가 색을 기본값으로 되돌리므로 테마를 바꿀 때마다
/// 뒤이어 부른다([`crate::settings::apply_theme`]).
pub fn apply_brand(theme: AppTheme, cx: &mut App) {
    cx.set_global(Applied(theme));
    let dark = cx.theme().is_dark();
    let p = palette(theme);
    let c = |v: u32| -> Hsla { rgb(v).into() };
    let (base, hover, active, on_base) = (
        c(p.primary),
        c(p.primary_hover),
        c(p.primary_active),
        c(p.on_primary),
    );
    Theme::update(cx, |t| {
        // 알림은 오른쪽 아래에. 오른쪽 위는 화면마다 엔진 선택기·상세 패널 단추·탭이 있어 가린다.
        t.notification.placement = Anchor::BottomRight;
        // 바탕과 면.
        t.background = c(p.background);
        t.foreground = c(p.text);
        t.sidebar = c(p.sidebar);
        t.sidebar_foreground = c(p.text);
        t.sidebar_border = c(p.border);
        t.title_bar = c(p.sidebar);
        t.title_bar_border = c(p.border);
        t.popover = c(p.card);
        t.popover_foreground = c(p.text);
        t.border = c(p.border);
        t.input = c(p.border_strong);
        t.muted = c(p.pressed);
        t.muted_foreground = c(p.text_muted);
        t.secondary = c(p.card);
        t.secondary_hover = c(p.hover);
        t.secondary_active = c(p.pressed);
        t.secondary_foreground = c(p.text);
        t.accent = c(p.hover);
        t.accent_foreground = c(p.text);
        t.list_even = c(p.background);
        t.list_hover = c(p.hover);
        t.list_head = c(p.sidebar);
        t.table = c(p.background);
        t.table_even = c(p.background);
        t.table_hover = c(p.hover);
        t.table_head = c(p.sidebar);
        t.table_head_foreground = c(p.text_muted);
        t.table_row_border = c(p.border);
        // 주 색.
        t.primary = base;
        t.primary_hover = hover;
        t.primary_active = active;
        t.primary_foreground = on_base;
        t.button_primary = base;
        t.button_primary_hover = hover;
        t.button_primary_active = active;
        t.button_primary_foreground = on_base;
        t.ring = base;
        t.caret = base;
        t.link = base;
        t.link_hover = hover;
        t.link_active = active;
        t.progress_bar = base;
        t.slider_bar = base;
        t.sidebar_primary = base;
        t.sidebar_primary_foreground = on_base;
        // 꺼진 스위치의 바탕. 켜지면 주 색이다.
        t.switch = c(p.border_strong);
        // 상태 색.
        t.success = c(p.running);
        t.warning = c(p.working);
        t.danger = c(p.error);
        t.danger_hover = c(p.error);
        t.danger_active = c(p.error);
        // 위험 버튼은 두 단계다. 대화 상자에서 확정하는 버튼(`.danger()`: 삭제·덮어쓰기·정리)은
        // 진한 빨강 바탕이라 되돌릴 수 없는 결정임이 분명하다. 확인을 여는 화면의 버튼은
        // `danger_soft`로 옅은 빨강 바탕에 빨강 글자(눌러도 바로 지워지지 않는다).
        t.button_danger = c(p.error);
        t.button_danger_hover = c(p.error_hover);
        t.button_danger_active = c(p.error_active);
        t.button_danger_foreground = c(p.on_error);
        t.info = c(p.info);
        // 선택한 행·사이드바 현재 항목은 주 색을 옅게 깐다.
        let tint = base.opacity(if dark { 0.16 } else { 0.10 });
        t.sidebar_accent = tint;
        t.sidebar_accent_foreground = if dark { hover } else { active };
        t.table_active = tint;
        t.table_active_border = base.opacity(0.5);
        t.list_active = tint;
        t.list_active_border = base.opacity(0.5);
        // 대화 상자 뒤를 가리는 막. 대화 상자의 면이 화면 바탕과 같은 색이라 어두운 테마에서는
        // 막을 진하게 깔아야 대화 상자가 떠 보인다.
        t.overlay = gpui_kit::hsla(0., 0., 0., if dark { 0.6 } else { 0.25 });
    });
}

/// 확인 대화 상자를 여는 위험 버튼(화면의 삭제·종료): 옅은 빨강 바탕에 빨강 글자.
/// 대화 상자에서 확정하는 버튼은 `.danger()`(진한 빨강)를 쓴다.
pub fn danger_soft(button: Button, cx: &App) -> Button {
    let p = current(cx);
    let c = |v: u32| -> Hsla { rgb(v).into() };
    button
        .custom(
            ButtonCustomVariant::new(cx)
                .color(c(p.error_tint))
                .foreground(c(p.error))
                .hover(c(p.error_tint_hover))
                .active(c(p.error_tint_hover)),
        )
        // 옅은 바탕만으로는 어두운 테마·회색 막대 위에서 빨간 글자로만 보여 단추임을 알리는 테두리.
        .border_1()
        .border_color(Hsla::from(rgb(p.error)).opacity(0.45))
}

/// 아이콘 하나.
pub fn icon(name: IconName) -> Icon {
    Icon::new(name)
}

/// 화면 머리: 제목, 제목 옆의 보조 정보, 오른쪽 동작.
/// 맨 오른쪽에는 그 화면의 도움말을 여는 `?` 단추가 붙는다.
pub fn page_header(
    page: crate::workspace::Page,
    title: impl Into<SharedString>,
    meta: Option<AnyElement>,
    actions: impl IntoIterator<Item = AnyElement>,
) -> Div {
    // 폭이 모자라면(상세 패널이 열린 좁은 창) 동작 버튼 묶음이 다음 줄 오른쪽으로 내려간다.
    // 그 줄에도 다 들어가지 않으면 묶음이 줄 폭에 맞춰 줄고, 줄어들 수 있는 칸(찾기 칸)이 먼저
    // 줄어든다(`min_w_0`이 없으면 묶음이 제 내용 폭 아래로 줄지 않아 뒤쪽 버튼이 잘린다).
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_2()
        .min_h(px(36.))
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .children(meta)
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .ml_auto()
                .min_w_0()
                .children(actions)
                .child(crate::help::button(page)),
        )
}

/// 제목 옆의 개수(`4개`). 비어 있으면 빈 화면이 말해 주므로 내지 않는다.
pub fn count_meta(count: usize, muted: Hsla) -> Option<AnyElement> {
    (count > 0).then(|| {
        div()
            .text_sm()
            .text_color(muted)
            .child(wslc_core::tr!("{count}개", "{count}"))
            .into_any_element()
    })
}

/// 거르기 입력이 적용된 화면의 제목 옆 개수(`2/5개` 또는 `5개`).
pub fn count_meta_filtered(shown: usize, total: usize, muted: Hsla) -> Option<AnyElement> {
    if total == 0 {
        None
    } else if shown == total {
        count_meta(total, muted)
    } else {
        Some(
            div()
                .text_sm()
                .text_color(muted)
                .child(wslc_core::tr!("{shown}/{total}개", "{shown}/{total}"))
                .into_any_element(),
        )
    }
}

/// 늘 있는 보조 동작(새로 고침 등): 아이콘만 있는 고스트 버튼. 이름은 툴팁과 접근성 이름으로.
pub fn tool_button(id: impl Into<ElementId>, name: IconName, label: &'static str) -> Button {
    Button::new(id)
        .outline()
        .icon(icon(name))
        .tooltip(label)
        .accessibility_label(label)
}

/// 머리의 보조 동작: 아이콘과 글자가 함께 있는 외곽선 버튼.
pub fn header_button(id: impl Into<ElementId>, name: IconName, label: &'static str) -> Button {
    Button::new(id).outline().icon(icon(name)).label(label)
}

/// 표 행의 동작 버튼: 같은 크기의 아이콘 버튼. 32px 단추에 16px 아이콘으로, 누르기 쉬운
/// 크기(24px 이상)를 넉넉히 둔다. 표 행 높이는 [`TABLE_ROW`]다.
pub fn row_button(id: impl Into<ElementId>, name: IconName, label: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .icon(icon(name))
        .tooltip(label)
        .accessibility_label(label)
}

/// 클립보드로 값을 복사하는 작은 아이콘 버튼. 복사 후 짧은 알림을 띄운다.
pub fn copy_icon_button(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    label: &'static str,
    copied_message: impl Into<SharedString>,
) -> Button {
    let value: SharedString = value.into();
    let copied: SharedString = copied_message.into();
    row_button(id, IconName::Copy, label).on_click(move |_, window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(value.to_string()));
        crate::ui::notify_success(window, cx, copied.clone());
    })
}

/// 표 행의 위험한 동작(삭제) 버튼. 평소에는 다른 동작과 같은 색이고, 마우스를 올리면 위험 색으로
/// 바뀐다. 행마다 빨간 아이콘이 늘 보이면 시선이 흩어지고 진짜 경고(비정상 등)가 덜 띄기 때문이다.
/// 누를 수 없을 때는 비활성 모양을 그대로 둔다.
pub fn danger_row_button(
    id: impl Into<ElementId>,
    name: IconName,
    label: &'static str,
    disabled: bool,
    cx: &App,
) -> Button {
    let button = row_button(id, name, label).disabled(disabled);
    if disabled {
        return button;
    }
    let theme = cx.theme();
    button.custom(
        ButtonCustomVariant::new(cx)
            .color(gpui_kit::transparent_black())
            .foreground(theme.foreground)
            .hover(theme.danger.opacity(0.14))
            .active(theme.danger.opacity(0.24)),
    )
}

/// 표 행 높이(40px). 32px 행 동작 단추가 위아래 여백을 두고 들어간다. `Size::Large`는 글자까지
/// 키우므로 높이만 정하고, 글자 크기는 [`table_frame`]이 앱의 본문 크기로 맞춘다.
pub const TABLE_ROW: Size = Size::Size(px(40.));

/// 표의 열. 40px 행에서 본문 크기 글자(줄 높이 20px)가 체크 상자·행 단추와 같은 가운데에
/// 오도록 위아래 여백을 10px씩 둔다(기본 여백은 4px이라 글자가 위로 치우친다).
pub fn table_column(
    key: impl Into<SharedString>,
    name: impl Into<SharedString>,
) -> gpui_kit::component::table::Column {
    gpui_kit::component::table::Column::new(key, name).paddings(Edges {
        top: px(10.),
        bottom: px(10.),
        left: px(8.),
        right: px(8.),
    })
}

/// 행 동작 열의 여백: 32px 단추가 40px 행 가운데에 오도록 위아래 4px.
pub fn action_cell_padding() -> Edges<Pixels> {
    Edges {
        top: px(4.),
        bottom: px(4.),
        left: px(4.),
        right: px(8.),
    }
}

/// 체크 열의 여백: 16px 체크 상자가 40px 행 가운데에 오도록 위아래 12px.
pub fn check_cell_padding() -> Edges<Pixels> {
    Edges {
        top: px(12.),
        bottom: px(12.),
        left: px(8.),
        right: px(8.),
    }
}

/// 표 틀: 행이 적으면 내용(머리 + 행) 높이에서 끝나고, 많으면 남은 높이를 다 쓰고 스크롤한다.
/// 행 몇 개에 테두리 상자가 화면 바닥까지 늘어나면 빈 상자가 남아 미완성처럼 보인다.
/// 부모는 높이가 정해진 칸(`flex_1` + `min_h_0`)이어야 한다.
pub fn table_frame(rows: usize, table: impl IntoElement) -> Div {
    let row = TABLE_ROW.table_row_height();
    div()
        .w_full()
        .h(row * (rows as f32 + 1.) + px(2.))
        .max_h_full()
        .text_sm()
        .child(table)
}

/// 앱 곳곳의 고정폭 글꼴(경로·ID·로그·JSON): 터미널 기본 글꼴과 같은 내장 D2Coding.
/// 한글 너비가 영문 두 칸이고 백슬래시를 ₩로 그리지 않는다.
pub use crate::terminal::look::ui_mono_font as mono_font;

/// 고정폭 글꼴로 쓴 한 줄(경로·ID·명령). 칸을 넘치면 말줄임.
pub fn mono(value: impl Into<SharedString>) -> Div {
    div()
        .font_family(mono_font())
        .truncate()
        .child(value.into())
}

/// 목록 화면(활동·파일 전송)의 거르개 묶음: 회색 바탕에 고른 것만 흰 단추.
pub fn segmented(buttons: impl IntoIterator<Item = Button>, cx: &App) -> Div {
    div()
        .flex()
        .gap_0p5()
        .p_0p5()
        .rounded_md()
        .bg(cx.theme().muted)
        .children(buttons)
}

/// 세그먼트에서 고른 칸의 바탕. 홈(muted)보다 밝아야 한다: 밝은 테마는 바탕색(흰색에 가까움),
/// 어두운 테마는 바탕색이 홈보다 어두워 구멍처럼 보이므로 한 단계 밝은 색.
pub fn segment_fill(cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        rgb(current(cx).border_strong).into()
    } else {
        cx.theme().background
    }
}

/// 거르개 묶음의 단추 하나. 누를 때 할 일은 부르는 쪽이 붙인다.
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    current: bool,
    cx: &App,
) -> Button {
    use gpui_kit::component::Selectable as _;
    use gpui_kit::prelude::FluentBuilder as _;
    let background = segment_fill(cx);
    Button::new(id)
        .small()
        .ghost()
        .label(label)
        .selected(current)
        .when(current, |b| b.bg(background).shadow_xs())
}

/// 목록 화면의 도구 줄: 거르개 묶음과 찾기 칸.
pub fn list_toolbar(filters: Div, search: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_3()
        .child(filters)
        .child(div().w(px(260.)).child(search))
}

/// 고정폭 글꼴로 쓴 글. 자르지 않고 줄을 바꿔 다 보인다(상세의 전체 경로 등).
pub fn mono_wrap(value: impl Into<SharedString>) -> Div {
    div().font_family(mono_font()).child(value.into())
}

/// 컨테이너 상태를 사람이 읽는 말과 색으로.
pub fn container_state(state: &str, cx: &App) -> (&'static str, Hsla) {
    let theme = cx.theme();
    let color = match state {
        "running" => theme.success,
        "paused" | "restarting" | "removing" => theme.warning,
        "created" => theme.info,
        "dead" => theme.danger,
        _ => theme.muted_foreground,
    };
    (crate::container_rows::state_label(state), color)
}

/// 목록에 보이는 컨테이너 상태: 상태 검사가 있으면 결과를 덧붙이고, 비정상이면 위험 색으로.
pub fn container_status(c: &wslc_core::Container, cx: &App) -> (String, Hsla) {
    use wslc_core::ContainerHealth;
    let (_, state_color) = container_state(&c.state, cx);
    let theme = cx.theme();
    let color = match c.health() {
        Some(ContainerHealth::Unhealthy) => theme.danger,
        Some(ContainerHealth::Starting) => theme.warning,
        _ => state_color,
    };
    (crate::container_rows::status_text(c), color)
}

/// 점과 글자로 된 상태 표시. 원래 값(`running` 등)은 툴팁 대신 접근성 이름에 남긴다.
pub fn status_dot(label: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().size_2().flex_shrink_0().rounded_full().bg(color))
        .child(div().truncate().child(label.into()))
}

/// 내용이 없을 때의 안내: 아이콘, 한 줄 제목, 설명.
pub fn empty_state(
    id: impl Into<ElementId>,
    name: IconName,
    title: impl Into<SharedString>,
    detail: Option<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let muted = cx.theme().muted_foreground;
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .py_10()
        .text_color(muted)
        .child(icon(name).size_8())
        .child(
            div()
                .text_color(cx.theme().foreground)
                .font_weight(FontWeight::MEDIUM)
                .child(title.into()),
        )
        .children(detail.map(|d| div().text_sm().max_w(px(420.)).text_center().child(d)))
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    fn luminance(c: u32) -> f64 {
        let ch = |v: u32| {
            let v = v as f64 / 255.;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c >> 16 & 0xFF) + 0.7152 * ch(c >> 8 & 0xFF) + 0.0722 * ch(c & 0xFF)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// 모든 색 테마의 밝은·어두운 색상표가 글자·상태 색과 버튼 글자를 4.5:1(WCAG AA) 넘게 둔다.
    #[::core::prelude::v1::test]
    fn every_color_theme_keeps_text_readable() {
        let mut failures = Vec::new();
        for theme in AppTheme::ALL {
            for (mode, p) in [
                ("screen", palette(theme)),
                ("terminal", terminal_palette(theme)),
            ] {
                let mut check = |what: &str, fg: u32, bg: u32| {
                    let ratio = contrast(fg, bg);
                    if ratio < 4.5 {
                        failures.push(format!(
                            "{theme:?} {mode} {what}: {fg:06X} on {bg:06X} = {ratio:.2}"
                        ));
                    }
                };
                for (bg_name, bg) in [
                    ("background", p.background),
                    ("card", p.card),
                    ("sidebar", p.sidebar),
                ] {
                    for (name, fg) in [
                        ("text", p.text),
                        ("text_muted", p.text_muted),
                        ("primary", p.primary),
                        ("running", p.running),
                        ("working", p.working),
                        ("error", p.error),
                        ("info", p.info),
                    ] {
                        check(&format!("{name}/{bg_name}"), fg, bg);
                    }
                }
                // 마우스를 올린 표 줄·목록 항목의 바탕에서도 글자와 회색 글자를 읽을 수 있게.
                check("text/hover", p.text, p.hover);
                check("text_muted/hover", p.text_muted, p.hover);
                for bg in [p.primary, p.primary_hover, p.primary_active] {
                    check("on_primary", p.on_primary, bg);
                }
                for bg in [p.error, p.error_hover, p.error_active] {
                    check("on_error", p.on_error, bg);
                }
                for bg in [p.error_tint, p.error_tint_hover] {
                    check("error/tint", p.error, bg);
                }
                check("terminal", p.terminal_fg, p.terminal_bg);
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
