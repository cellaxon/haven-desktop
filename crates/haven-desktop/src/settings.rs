//! 앱 설정과 저장 위치.
//!
//! - 설정: `%APPDATA%\haven-desktop\settings.json`
//! - 진단 로그: `%LOCALAPPDATA%\haven-desktop\logs\haven-desktop.log`
//! - MSIX 패키지로 돌 때는 둘 다 패키지 데이터 폴더(`LocalState`) 아래. [`crate::dist`] 참고.
//!
//! 설정 파일이 없거나 깨져 있으면 기본값으로 시작한다. 깨진 파일은 `.bad`로 옮겨 둔다.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::{point, px, size, App, Bounds, Global, Pixels, Window, WindowBounds};
use serde::{Deserialize, Serialize};
use wslc_core::diag;
use wslc_core::i18n::{tr, Lang};

use crate::dist::{Channel, DataDirs};

/// 배포 경로는 실행 중 바뀌지 않으므로 한 번만 알아낸다.
pub fn channel() -> &'static Channel {
    static CHANNEL: OnceLock<Channel> = OnceLock::new();
    CHANNEL.get_or_init(Channel::current)
}

fn data_dirs() -> Option<DataDirs> {
    DataDirs::for_channel(channel())
}

pub fn settings_path() -> Option<PathBuf> {
    data_dirs().map(|d| d.config.join("settings.json"))
}

pub fn log_path() -> Option<PathBuf> {
    data_dirs().map(|d| d.logs.join("haven-desktop.log"))
}

/// 이 컴퓨터에만 두는 앱 자료 폴더(로그 폴더의 부모): 활동 기록, 알림 아이콘.
pub fn local_data_dir() -> Option<PathBuf> {
    data_dirs().and_then(|d| d.logs.parent().map(|p| p.to_path_buf()))
}

/// 색 테마 하나. 테마마다 밝기(라이트·다크)가 정해져 있다. 기본은 로고 색에서 나온 Haven
/// 라이트·다크이고, 나머지는 MIT 오픈소스 VS Code 테마의 색을 옮긴 것이다(출처는 [`crate::style`]과
/// `assets/themes`, 제3자 고지).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppTheme {
    HavenLight,
    GithubLight,
    SolarizedLight,
    CatppuccinLatte,
    AyuLight,
    HavenDark,
    GithubDark,
    SolarizedDark,
    CatppuccinMocha,
    OneDarkPro,
    Dracula,
    Nord,
    TokyoNight,
    NightOwl,
    GruvboxDark,
}

impl AppTheme {
    /// 메뉴에 보이는 차례: 라이트 다음 다크, 각각 기본 테마가 먼저.
    pub const ALL: [AppTheme; 15] = [
        AppTheme::HavenLight,
        AppTheme::GithubLight,
        AppTheme::SolarizedLight,
        AppTheme::CatppuccinLatte,
        AppTheme::AyuLight,
        AppTheme::HavenDark,
        AppTheme::GithubDark,
        AppTheme::SolarizedDark,
        AppTheme::CatppuccinMocha,
        AppTheme::OneDarkPro,
        AppTheme::Dracula,
        AppTheme::Nord,
        AppTheme::TokyoNight,
        AppTheme::NightOwl,
        AppTheme::GruvboxDark,
    ];

    /// 설정 파일에 쓰는 이름.
    pub fn id(self) -> &'static str {
        match self {
            AppTheme::HavenLight => "haven-light",
            AppTheme::GithubLight => "github-light",
            AppTheme::SolarizedLight => "solarized-light",
            AppTheme::CatppuccinLatte => "catppuccin-latte",
            AppTheme::AyuLight => "ayu-light",
            AppTheme::HavenDark => "haven-dark",
            AppTheme::GithubDark => "github-dark",
            AppTheme::SolarizedDark => "solarized-dark",
            AppTheme::CatppuccinMocha => "catppuccin-mocha",
            AppTheme::OneDarkPro => "one-dark-pro",
            AppTheme::Dracula => "dracula",
            AppTheme::Nord => "nord",
            AppTheme::TokyoNight => "tokyo-night",
            AppTheme::NightOwl => "night-owl",
            AppTheme::GruvboxDark => "gruvbox-dark",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }

    /// 기본 테마만 번역하고, 오픈소스 테마는 원래 이름 그대로 쓴다.
    pub fn label(self) -> &'static str {
        match self {
            AppTheme::HavenLight => tr("기본 라이트", "Default Light"),
            AppTheme::GithubLight => "GitHub Light",
            AppTheme::SolarizedLight => "Solarized Light",
            AppTheme::CatppuccinLatte => "Catppuccin Latte",
            AppTheme::AyuLight => "Ayu Light",
            AppTheme::HavenDark => tr("기본 다크", "Default Dark"),
            AppTheme::GithubDark => "GitHub Dark",
            AppTheme::SolarizedDark => "Solarized Dark",
            AppTheme::CatppuccinMocha => "Catppuccin Mocha",
            AppTheme::OneDarkPro => "One Dark Pro",
            AppTheme::Dracula => "Dracula",
            AppTheme::Nord => "Nord",
            AppTheme::TokyoNight => "Tokyo Night",
            AppTheme::NightOwl => "Night Owl",
            AppTheme::GruvboxDark => "Gruvbox Dark",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            AppTheme::HavenLight
                | AppTheme::GithubLight
                | AppTheme::SolarizedLight
                | AppTheme::CatppuccinLatte
                | AppTheme::AyuLight
        )
    }

    /// "시스템 설정 따름"일 때 쓰는 기본 테마.
    pub fn default_for(dark: bool) -> Self {
        if dark {
            AppTheme::HavenDark
        } else {
            AppTheme::HavenLight
        }
    }
}

/// 고른 테마: 운영체제의 라이트·다크 설정을 따르거나(기본 테마), 테마 하나를 고정한다.
/// 설정 파일에는 `"system"` 또는 테마 이름([`AppTheme::id`])으로 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Fixed(AppTheme),
}

impl ThemeChoice {
    pub fn id(self) -> &'static str {
        match self {
            ThemeChoice::System => "system",
            ThemeChoice::Fixed(theme) => theme.id(),
        }
    }

    /// 설정 파일의 값. 예전 판의 `light`·`dark`는 기본 라이트·다크로, 모르는 값은 시스템으로 읽는다.
    pub fn from_id(id: &str) -> Self {
        match id {
            "light" => ThemeChoice::Fixed(AppTheme::HavenLight),
            "dark" => ThemeChoice::Fixed(AppTheme::HavenDark),
            _ => AppTheme::from_id(id).map_or(ThemeChoice::System, ThemeChoice::Fixed),
        }
    }
}

impl Serialize for ThemeChoice {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for ThemeChoice {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Ok(ThemeChoice::from_id(&id))
    }
}

/// 예전 판은 밝기(`theme`: system·light·dark)와 색 묶음(`color_theme`)을 따로 저장했다. 둘을 지금의
/// 테마 하나로 바꾼다. 이번 판에 없는 짝(Tokyo Night 라이트, Ayu 다크)은 같은 밝기의 기본 테마로,
/// "시스템"은 그대로 시스템으로 둔다.
fn migrate_color_theme(value: &mut serde_json::Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let Some(family) = object.remove("color_theme") else {
        return;
    };
    let mode = object.get("theme").and_then(|t| t.as_str()).unwrap_or("");
    let dark = match mode {
        "light" => false,
        "dark" => true,
        _ => return,
    };
    let theme = match (family.as_str().unwrap_or(""), dark) {
        ("github", false) => AppTheme::GithubLight,
        ("github", true) => AppTheme::GithubDark,
        ("catppuccin", false) => AppTheme::CatppuccinLatte,
        ("catppuccin", true) => AppTheme::CatppuccinMocha,
        ("tokyo-night", true) => AppTheme::TokyoNight,
        ("ayu", false) => AppTheme::AyuLight,
        _ => AppTheme::default_for(dark),
    };
    object.insert("theme".into(), theme.id().into());
}

/// 화면 언어 선택. 바꾸면 다시 시작해야 모두 바뀐다([`wslc_core::i18n`] 참고).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguageChoice {
    Ko,
    En,
    /// Windows 표시 언어를 따른다(한국어가 아니면 영어). 모르는 값(다음 버전이 더한 언어 등)도
    /// 이것으로 읽어, 설정 파일 전체를 버리지 않게 한다. `serde(other)`는 마지막 변형에만 붙는다.
    #[default]
    #[serde(other)]
    System,
}

impl LanguageChoice {
    pub const ALL: [LanguageChoice; 3] = [
        LanguageChoice::System,
        LanguageChoice::Ko,
        LanguageChoice::En,
    ];

    /// 언어 이름은 그 언어로 적어, 잘못 고른 사람도 되돌릴 수 있게 한다.
    pub fn label(self) -> &'static str {
        match self {
            LanguageChoice::System => tr("시스템", "System"),
            LanguageChoice::Ko => "한국어",
            LanguageChoice::En => "English",
        }
    }

    pub fn lang(self) -> Option<Lang> {
        match self {
            LanguageChoice::System => None,
            LanguageChoice::Ko => Some(Lang::Ko),
            LanguageChoice::En => Some(Lang::En),
        }
    }
}

pub fn apply_theme(choice: ThemeChoice, window: Option<&mut Window>, cx: &mut App) {
    let theme = match choice {
        ThemeChoice::System => {
            Theme::sync_system_appearance(window, cx);
            AppTheme::default_for(cx.theme().is_dark())
        }
        ThemeChoice::Fixed(theme) => {
            let mode = if theme.is_dark() {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            Theme::change(mode, window, cx);
            theme
        }
    };
    crate::style::apply_brand(theme, cx);
}

/// 설정 화면에서 받은 값을 검사해 [`Settings`]에 넣을 꼴로 바꾼다.
#[derive(Debug, Clone, PartialEq)]
pub struct EditableSettings {
    pub poll_interval_secs: u64,
    pub terminal_shell: String,
    pub group_label_keys: Vec<String>,
}

impl EditableSettings {
    pub const MIN_POLL: u64 = 2;
    pub const MAX_POLL: u64 = 300;

    pub fn parse(poll: &str, shell: &str, keys: &str) -> Result<Self, String> {
        let poll_interval_secs = poll
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|s| (Self::MIN_POLL..=Self::MAX_POLL).contains(s))
            .ok_or_else(|| {
                let (min, max) = (Self::MIN_POLL, Self::MAX_POLL);
                wslc_core::tr!(
                    "갱신 주기는 {min}~{max}초 사이의 정수여야 합니다.",
                    "The refresh interval must be a whole number from {min} to {max} seconds."
                )
            })?;
        let terminal_shell = wslc_core::check_shell(shell.trim())
            .map_err(|_| {
                wslc_core::tr!(
                    "셸은 공백 없는 절대 경로여야 합니다. 예: /bin/bash ({shell})",
                    "The shell must be an absolute path without spaces, such as /bin/bash ({shell})."
                )
            })?
            .to_string();
        let mut group_label_keys = Vec::new();
        for key in keys.split(',').map(str::trim).filter(|k| !k.is_empty()) {
            if key.chars().any(|c| c.is_whitespace() || c == '=') {
                return Err(wslc_core::tr!(
                    "라벨 키에는 공백이나 =를 쓸 수 없습니다: {key}",
                    "Label keys can't contain spaces or '=': {key}"
                ));
            }
            if !group_label_keys.iter().any(|k| k == key) {
                group_label_keys.push(key.to_string());
            }
        }
        Ok(Self {
            poll_interval_secs,
            terminal_shell,
            group_label_keys,
        })
    }
}

/// 설정 화면의 터미널 숫자 칸(글자 크기, 줄 간격, 스크롤 기록)을 검사한다.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalEdits {
    pub font_size: f32,
    pub line_height: f32,
    pub scrollback: usize,
}

impl TerminalEdits {
    pub fn parse(size: &str, line_height: &str, scrollback: &str) -> Result<Self, String> {
        use crate::terminal::look::{FONT_SIZES, LINE_HEIGHTS, SCROLLBACK_LINES};
        let font_size = size
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| FONT_SIZES.contains(v))
            .ok_or_else(|| {
                let (min, max) = (FONT_SIZES.start(), FONT_SIZES.end());
                wslc_core::tr!(
                    "글자 크기는 {min}~{max} 사이여야 합니다.",
                    "The font size must be from {min} to {max}."
                )
            })?;
        let line_height = line_height
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| LINE_HEIGHTS.contains(v))
            .ok_or_else(|| {
                let (min, max) = (LINE_HEIGHTS.start(), LINE_HEIGHTS.end());
                wslc_core::tr!(
                    "줄 간격은 {min}~{max} 사이여야 합니다(글자 크기의 배수).",
                    "The line height must be from {min} to {max} (times the font size)."
                )
            })?;
        let scrollback = scrollback
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|v| SCROLLBACK_LINES.contains(v))
            .ok_or_else(|| {
                let (min, max) = (SCROLLBACK_LINES.start(), SCROLLBACK_LINES.end());
                wslc_core::tr!(
                    "스크롤 기록은 {min}~{max}줄 사이의 정수여야 합니다.",
                    "Scrollback must be a whole number from {min} to {max} lines."
                )
            })?;
        Ok(Self {
            font_size,
            line_height,
            scrollback,
        })
    }
}

/// 마지막 창 위치와 크기(논리 픽셀).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl SavedWindow {
    const MIN_WIDTH: f32 = 480.;
    const MIN_HEIGHT: f32 = 320.;

    pub fn from_window_bounds(bounds: WindowBounds) -> Self {
        let (b, maximized) = match bounds {
            WindowBounds::Windowed(b) => (b, false),
            WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
        };
        Self {
            x: b.origin.x.into(),
            y: b.origin.y.into(),
            width: b.size.width.into(),
            height: b.size.height.into(),
            maximized,
        }
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(self.x), px(self.y)),
            size: size(
                px(self.width.max(Self::MIN_WIDTH)),
                px(self.height.max(Self::MIN_HEIGHT)),
            ),
        }
    }

    /// 저장된 위치가 지금 연결된 화면 중 하나와 겹칠 때만 쓴다(모니터를 뺀 경우 대비).
    pub fn restore(&self, displays: &[Bounds<Pixels>]) -> Option<WindowBounds> {
        if !(self.width.is_finite()
            && self.height.is_finite()
            && self.x.is_finite()
            && self.y.is_finite())
        {
            return None;
        }
        let bounds = self.bounds();
        if !displays.iter().any(|d| d.intersects(&bounds)) {
            return None;
        }
        Some(if self.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// 컨테이너를 묶어 보여 줄 때 쓰는 라벨 키. 앞에 있을수록 먼저 쓴다.
    pub group_label_keys: Vec<String>,
    /// 컨테이너 목록을 라벨로 묶어 보여 줄지.
    pub group_by_label: bool,
    /// 실시간 이벤트가 끊겼을 때 목록을 다시 읽는 주기(초).
    pub poll_interval_secs: u64,
    /// 터미널에서 띄울 셸(컨테이너 안의 경로). 예: /bin/bash
    pub terminal_shell: String,
    pub window: Option<SavedWindow>,
    /// 창의 닫기 버튼을 누르면 끝내지 않고 알림 영역(트레이)으로 숨긴다.
    pub close_to_tray: bool,
    /// 화면 언어. 다시 시작할 때 적용한다.
    pub language: LanguageChoice,
    /// 터미널 글꼴(글꼴 이름). 기본은 앱에 넣은 D2Coding.
    pub terminal_font: String,
    /// 터미널 글자 크기(pt, 8~32).
    pub terminal_font_size: f32,
    /// 터미널 줄 간격(글자 크기의 배수, 1.0~2.0).
    pub terminal_line_height: f32,
    /// 터미널 스크롤 기록 줄 수(100~100000).
    pub terminal_scrollback: usize,
    /// 터미널 기본 커서 모양.
    pub terminal_cursor: CursorChoice,
    /// 창이 앞에 없을 때 비정상 전환·예상 밖 종료를 토스트로 알린다.
    pub notify_problems: bool,
    /// 창이 앞에 없을 때 이미지 작업(받기·빌드 등)이 끝나면 토스트로 알린다.
    pub notify_jobs: bool,
    /// wslc와 함께 보일 Docker Engine이 있는 WSL 배포판 이름.
    pub docker_distros: Vec<String>,
    /// 컨테이너 상세 패널의 폭(논리 픽셀). 가장자리를 끌어 바꾼다.
    pub detail_width: f32,
}

/// 터미널 기본 커서 모양.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorChoice {
    Underline,
    Bar,
    /// 모르는 값(다른 버전이 쓴 것)도 이것으로 읽는다. `serde(other)`는 마지막 변형에만 붙는다.
    #[default]
    #[serde(other)]
    Block,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            group_label_keys: vec!["com.docker.compose.project".into()],
            group_by_label: true,
            poll_interval_secs: 5,
            terminal_shell: crate::store::DEFAULT_SHELL.into(),
            window: None,
            close_to_tray: true,
            language: LanguageChoice::System,
            terminal_font: crate::terminal::look::BUNDLED_FONT.into(),
            terminal_font_size: 14.,
            terminal_line_height: 1.3,
            terminal_scrollback: 5000,
            terminal_cursor: CursorChoice::Block,
            notify_problems: true,
            notify_jobs: true,
            docker_distros: Vec::new(),
            detail_width: crate::container_detail::DETAIL_DEFAULT_WIDTH,
        }
    }
}

impl Settings {
    pub fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_interval_secs.clamp(2, 300))
    }
}

/// 설정 파일 읽기·쓰기.
#[derive(Debug, Clone)]
pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[cfg(test)]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// 없으면 기본값. 깨져 있으면 `.bad`로 옮기고 기본값.
    pub fn load(&self) -> Settings {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Settings::default(),
            Err(err) => {
                diag::warn(&format!("설정을 읽을 수 없음: {err}"));
                return Settings::default();
            }
        };
        let parsed = serde_json::from_str::<serde_json::Value>(&text).and_then(|mut value| {
            migrate_color_theme(&mut value);
            serde_json::from_value(value)
        });
        match parsed {
            Ok(settings) => settings,
            Err(err) => {
                let bad = self.path.with_extension("json.bad");
                let moved = fs::rename(&self.path, &bad).is_ok();
                diag::warn(&format!(
                    "설정 파일 형식 오류, 기본값으로 시작함({}): {err}",
                    if moved {
                        "원본을 .bad로 옮김"
                    } else {
                        "원본 이동 실패"
                    }
                ));
                Settings::default()
            }
        }
    }

    /// 임시 파일에 쓴 뒤 바꿔치기해서, 쓰다가 끊겨도 기존 설정이 깨지지 않게 한다.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &self.path)
    }
}

/// 앱 전역 설정. 테스트에서는 파일 없이(`file: None`) 쓴다.
pub struct AppSettings {
    file: Option<SettingsFile>,
    settings: Settings,
}

impl Global for AppSettings {}

impl AppSettings {
    pub fn init(file: Option<SettingsFile>, cx: &mut App) {
        let settings = file.as_ref().map(SettingsFile::load).unwrap_or_default();
        cx.set_global(AppSettings { file, settings });
    }

    pub fn get(cx: &App) -> &Settings {
        &cx.global::<AppSettings>().settings
    }

    /// 메모리에서만 바꾼다(끌기처럼 자주 바뀌는 값). 나중에 [`Self::save`]로 남긴다.
    /// 설정이 없으면(일부 테스트) 아무것도 하지 않는다.
    pub fn set(cx: &mut App, f: impl FnOnce(&mut Settings)) {
        if cx.has_global::<AppSettings>() {
            f(&mut cx.global_mut::<AppSettings>().settings);
        }
    }

    /// 지금 값을 파일에 남긴다. 저장 실패는 진단 로그에만 남긴다.
    pub fn save(cx: &App) {
        let Some(this) = cx.try_global::<AppSettings>() else {
            return;
        };
        if let Some(file) = &this.file {
            if let Err(err) = file.save(&this.settings) {
                diag::warn(&format!("설정 저장 실패: {err}"));
            }
        }
    }

    /// 바꾸고 바로 저장한다. 저장 실패는 진단 로그에만 남긴다.
    pub fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) {
        let this = cx.global_mut::<AppSettings>();
        f(&mut this.settings);
        if let Some(file) = &this.file {
            if let Err(err) = file.save(&this.settings) {
                diag::warn(&format!("설정 저장 실패: {err}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> SettingsFile {
        let dir =
            std::env::temp_dir().join(format!("haven-desktop-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        SettingsFile::new(dir.join("settings.json"))
    }

    #[test]
    fn missing_file_gives_defaults() {
        let file = temp_file("missing");
        assert_eq!(file.load(), Settings::default());
    }

    #[test]
    fn save_and_load_round_trip() {
        let file = temp_file("roundtrip");
        let settings = Settings {
            theme: ThemeChoice::Fixed(AppTheme::TokyoNight),
            group_label_keys: vec!["com.example.project".into()],
            group_by_label: false,
            poll_interval_secs: 10,
            terminal_shell: "/bin/bash".into(),
            close_to_tray: false,
            language: LanguageChoice::En,
            window: Some(SavedWindow {
                x: 10.,
                y: 20.,
                width: 900.,
                height: 600.,
                maximized: true,
            }),
            terminal_font: "Consolas".into(),
            terminal_font_size: 16.,
            terminal_line_height: 1.5,
            terminal_scrollback: 9000,
            terminal_cursor: CursorChoice::Underline,
            notify_problems: false,
            notify_jobs: true,
            docker_distros: vec!["Ubuntu-24.04".into()],
            detail_width: 520.,
        };
        file.save(&settings).unwrap();
        assert_eq!(file.load(), settings);
        assert!(!file.path().with_extension("json.tmp").exists());
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let file = temp_file("partial");
        fs::create_dir_all(file.path().parent().unwrap()).unwrap();
        fs::write(file.path(), r#"{"theme":"light","future_option":true}"#).unwrap();
        let settings = file.load();
        assert_eq!(settings.theme, ThemeChoice::Fixed(AppTheme::HavenLight));
        assert_eq!(settings.poll_interval_secs, 5);
    }

    #[test]
    fn themes_are_saved_by_name_and_unknown_ones_follow_the_system() {
        let file = temp_file("theme-name");
        fs::create_dir_all(file.path().parent().unwrap()).unwrap();
        for theme in AppTheme::ALL {
            let settings = Settings {
                theme: ThemeChoice::Fixed(theme),
                ..Default::default()
            };
            file.save(&settings).unwrap();
            assert_eq!(file.load().theme, ThemeChoice::Fixed(theme));
        }
        fs::write(file.path(), r#"{"theme":"monokai","poll_interval_secs":9}"#).unwrap();
        let settings = file.load();
        assert_eq!(settings.theme, ThemeChoice::System);
        assert_eq!(settings.poll_interval_secs, 9);
    }

    #[test]
    fn brightness_and_color_family_of_older_versions_become_one_theme() {
        let file = temp_file("theme-migrate");
        fs::create_dir_all(file.path().parent().unwrap()).unwrap();
        let cases = [
            (
                r#"{"theme":"dark","color_theme":"catppuccin"}"#,
                ThemeChoice::Fixed(AppTheme::CatppuccinMocha),
            ),
            (
                r#"{"theme":"light","color_theme":"github"}"#,
                ThemeChoice::Fixed(AppTheme::GithubLight),
            ),
            (
                r#"{"theme":"dark","color_theme":"tokyo-night"}"#,
                ThemeChoice::Fixed(AppTheme::TokyoNight),
            ),
            (
                r#"{"theme":"light","color_theme":"ayu"}"#,
                ThemeChoice::Fixed(AppTheme::AyuLight),
            ),
            // 이번 판에 없는 짝은 같은 밝기의 기본 테마로.
            (
                r#"{"theme":"light","color_theme":"tokyo-night"}"#,
                ThemeChoice::Fixed(AppTheme::HavenLight),
            ),
            (
                r#"{"theme":"dark","color_theme":"ayu"}"#,
                ThemeChoice::Fixed(AppTheme::HavenDark),
            ),
            (
                r#"{"theme":"dark","color_theme":"haven"}"#,
                ThemeChoice::Fixed(AppTheme::HavenDark),
            ),
            (
                r#"{"theme":"system","color_theme":"github"}"#,
                ThemeChoice::System,
            ),
            (r#"{"color_theme":"github"}"#, ThemeChoice::System),
        ];
        for (text, expected) in cases {
            fs::write(file.path(), text).unwrap();
            assert_eq!(file.load().theme, expected, "{text}");
        }
        // 다시 저장하면 예전 항목은 남지 않는다.
        fs::write(file.path(), r#"{"theme":"dark","color_theme":"github"}"#).unwrap();
        file.save(&file.load()).unwrap();
        let saved = fs::read_to_string(file.path()).unwrap();
        assert!(saved.contains(r#""theme": "github-dark""#), "{saved}");
        assert!(!saved.contains("color_theme"), "{saved}");
    }

    #[test]
    fn unknown_language_falls_back_to_system_and_keeps_other_settings() {
        let file = temp_file("language");
        fs::create_dir_all(file.path().parent().unwrap()).unwrap();
        fs::write(file.path(), r#"{"theme":"dark","language":"ja"}"#).unwrap();
        let settings = file.load();
        assert_eq!(settings.language, LanguageChoice::System);
        assert_eq!(settings.theme, ThemeChoice::Fixed(AppTheme::HavenDark));
    }

    #[test]
    fn corrupt_file_is_moved_aside() {
        let file = temp_file("corrupt");
        fs::create_dir_all(file.path().parent().unwrap()).unwrap();
        fs::write(file.path(), "{ not json").unwrap();
        assert_eq!(file.load(), Settings::default());
        assert!(!file.path().exists());
        assert_eq!(
            fs::read_to_string(file.path().with_extension("json.bad")).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn poll_interval_is_clamped() {
        let with = |secs| Settings {
            poll_interval_secs: secs,
            ..Default::default()
        };
        assert_eq!(with(0).poll_interval(), Duration::from_secs(2));
        assert_eq!(with(100_000).poll_interval(), Duration::from_secs(300));
    }

    #[test]
    fn window_is_restored_only_on_a_connected_display() {
        let display = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(1920.), px(1080.)),
        };
        let saved = SavedWindow {
            x: 100.,
            y: 100.,
            width: 800.,
            height: 600.,
            maximized: false,
        };
        assert!(matches!(
            saved.restore(&[display]),
            Some(WindowBounds::Windowed(_))
        ));

        // 빼 버린 두 번째 모니터에 있던 창.
        let off_screen = SavedWindow { x: 3000., ..saved };
        assert_eq!(off_screen.restore(&[display]), None);

        // 너무 작게 저장된 크기는 최소 크기로 올린다.
        let tiny = SavedWindow {
            width: 10.,
            height: 10.,
            ..saved
        };
        let b = tiny.bounds();
        assert_eq!(f32::from(b.size.width), SavedWindow::MIN_WIDTH);
    }

    #[test]
    fn editable_settings_are_validated() {
        let ok = EditableSettings::parse(
            " 10 ",
            "/bin/bash",
            "com.docker.compose.project, app , ,app",
        )
        .unwrap();
        assert_eq!(ok.poll_interval_secs, 10);
        assert_eq!(ok.terminal_shell, "/bin/bash");
        assert_eq!(ok.group_label_keys, ["com.docker.compose.project", "app"]);

        assert!(EditableSettings::parse("1", "/bin/sh", "").is_err());
        assert!(EditableSettings::parse("301", "/bin/sh", "").is_err());
        assert!(EditableSettings::parse("x", "/bin/sh", "").is_err());
        assert!(EditableSettings::parse("5", "bash", "").is_err());
        assert!(EditableSettings::parse("5", "/bin/sh -c x", "").is_err());
        assert!(EditableSettings::parse("5", "/bin/sh", "a b").is_err());
        // 키가 없어도 된다(묶지 않음과 같음).
        assert!(EditableSettings::parse("5", "/bin/sh", "")
            .unwrap()
            .group_label_keys
            .is_empty());
    }

    #[test]
    fn window_bounds_round_trip() {
        let b = Bounds {
            origin: point(px(5.), px(6.)),
            size: size(px(700.), px(500.)),
        };
        let saved = SavedWindow::from_window_bounds(WindowBounds::Maximized(b));
        assert!(saved.maximized);
        assert_eq!(saved.bounds(), b);
    }
}

#[cfg(test)]
mod terminal_settings_tests {
    use super::*;

    #[test]
    fn terminal_numbers_are_checked() {
        let ok = TerminalEdits::parse("16", "1.4", "8000").unwrap();
        assert_eq!(
            ok,
            TerminalEdits {
                font_size: 16.,
                line_height: 1.4,
                scrollback: 8000
            }
        );
        assert!(TerminalEdits::parse("7", "1.4", "8000").is_err());
        assert!(TerminalEdits::parse("14", "2.5", "8000").is_err());
        assert!(TerminalEdits::parse("14", "1.2", "50").is_err());
        assert!(TerminalEdits::parse("abc", "1.2", "5000").is_err());
    }

    #[test]
    fn older_or_newer_settings_files_still_load() {
        // 터미널 칸이 없던 예전 파일은 기본값으로, 모르는 커서 값은 블록으로 읽는다.
        let old: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(old.terminal_font, crate::terminal::look::BUNDLED_FONT);
        assert_eq!(old.terminal_font_size, 14.);
        assert_eq!(old.terminal_cursor, CursorChoice::Block);
        let newer: Settings = serde_json::from_str(r#"{"terminal_cursor":"hollow"}"#).unwrap();
        assert_eq!(newer.terminal_cursor, CursorChoice::Block);
        let bar: Settings = serde_json::from_str(r#"{"terminal_cursor":"bar"}"#).unwrap();
        assert_eq!(bar.terminal_cursor, CursorChoice::Bar);
    }

    #[test]
    fn notification_switches_default_on_for_old_files() {
        let old: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(old.notify_problems && old.notify_jobs);
    }
}
