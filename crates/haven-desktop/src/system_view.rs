//! 설정 화면(사이드바 '설정'): 왼쪽 트리로 고른 묶음만 오른쪽에 보인다. wslc·세션 정보와 세션 종료, 앱 설정
//! (일반, 컨테이너, 터미널, 백그라운드), 진단 파일.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    switch::Switch,
    ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::{tr, ErrorKind, Info};

use crate::autostart;
use crate::container_list::ContainerList;
use crate::settings::{
    self, AppSettings, CursorChoice, EditableSettings, LanguageChoice, TerminalEdits,
};
use crate::store::{AppError, Store};
use crate::style;
use crate::terminal::look::{self, Look};
use crate::ui::{self, Confirm};
use gpui_kit::assets::IconName;
use gpui_kit::component::Selectable as _;
use gpui_kit::prelude::FluentBuilder as _;

pub const SYSTEM_REFRESH_ID: &str = "system-refresh";
pub const SYSTEM_INFO_ID: &str = "system-info";
pub const SYSTEM_ERROR_ID: &str = "system-error";
pub const POLL_INPUT_ID: &str = "settings-poll";
pub const SHELL_INPUT_ID: &str = "settings-shell";
pub const KEYS_INPUT_ID: &str = "settings-keys";
pub const SETTINGS_APPLY_ID: &str = "settings-apply";
pub const SETTINGS_ERROR_ID: &str = "settings-error";
pub const OPEN_LOG_ID: &str = "open-log";
pub const REVEAL_LOG_ID: &str = "reveal-log";
pub const SHARE_LOG_ID: &str = "share-log";
pub const NOTICES_ID: &str = "third-party-notices";

/// 앱과 함께 배포하는 제3자 고지(zip·MSIX에서 실행 파일 옆). 소스 빌드(cargo install)에는
/// 없어서, 그때는 앱에 든 글꼴 라이선스와 안내를 로컬 데이터 폴더에 써서 그것을 연다.
fn notices_path() -> Option<PathBuf> {
    static BESIDE_EXE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let beside = BESIDE_EXE.get_or_init(|| {
        let path = std::env::current_exe()
            .ok()?
            .parent()?
            .join("THIRD-PARTY-NOTICES.txt");
        path.exists().then_some(path)
    });
    if let Some(path) = beside {
        return Some(path.clone());
    }
    let path = crate::settings::local_data_dir()?.join("THIRD-PARTY-NOTICES.txt");
    let text = format!(
        "{}\n\n{}\n\nD2Coding font (assets/fonts/D2Coding-Regular.ttf)\n\n{}",
        tr(
            "이 사본(소스 빌드)에는 전체 고지 파일이 없습니다. Rust 구성 요소의 라이선스는 `cargo about` 또는 저장소의 scripts/third-party-notices.ps1로 볼 수 있습니다.",
            "This copy (a source build) has no full notices file. Licenses of the Rust components can be listed with `cargo about` or the repository's scripts/third-party-notices.ps1.",
        ),
        "=".repeat(72),
        haven_fonts::D2CODING_LICENSE
    );
    let written = std::fs::create_dir_all(path.parent()?).and_then(|_| std::fs::write(&path, text));
    match written {
        Ok(()) => Some(path),
        Err(err) => {
            wslc_core::diag::warn(&format!("고지 파일을 쓰지 못함: {err}"));
            None
        }
    }
}
pub const OPEN_WSLC_SETTINGS_ID: &str = "open-wslc-settings";
pub const REVEAL_APP_SETTINGS_ID: &str = "reveal-app-settings";
pub const APP_VERSION_ID: &str = "app-version";
pub const CLOSE_TO_TRAY_ID: &str = "close-to-tray";
pub const AUTOSTART_ID: &str = "autostart";
pub const NOTIFY_PROBLEMS_ID: &str = "notify-problems";
pub const NOTIFY_JOBS_ID: &str = "notify-jobs";
pub const AUTOSTART_SETTINGS_ID: &str = "autostart-settings";
pub const AUTOSTART_NOTE_ID: &str = "autostart-note";
pub const LANGUAGE_NOTE_ID: &str = "language-note";
pub const SETTINGS_TREE_ID: &str = "settings-tree";
pub const SETTINGS_GROUP_ID: &str = "settings-group";
pub const FONT_SIZE_INPUT_ID: &str = "settings-font-size";
pub const LINE_HEIGHT_INPUT_ID: &str = "settings-line-height";
pub const SCROLLBACK_INPUT_ID: &str = "settings-scrollback";
pub const FONT_LIST_ID: &str = "settings-font-list";

pub fn terminal_font_id(name: &str) -> ElementId {
    SharedString::from(format!("terminal-font-{name}")).into()
}

pub fn cursor_id(choice: CursorChoice) -> &'static str {
    match choice {
        CursorChoice::Block => "cursor-block",
        CursorChoice::Underline => "cursor-underline",
        CursorChoice::Bar => "cursor-bar",
    }
}

/// 왼쪽 트리의 항목. "설정" 묶음(접고 펼 수 있다) 아래에 일반·컨테이너·터미널·백그라운드가 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsNode {
    System,
    Engines,
    General,
    Containers,
    Terminal,
    Background,
    Diagnostics,
}

impl SettingsNode {
    pub const ALL: [SettingsNode; 7] = [
        SettingsNode::System,
        SettingsNode::Engines,
        SettingsNode::General,
        SettingsNode::Containers,
        SettingsNode::Terminal,
        SettingsNode::Background,
        SettingsNode::Diagnostics,
    ];

    /// "설정" 묶음 아래 항목인가.
    pub fn in_group(self) -> bool {
        matches!(
            self,
            SettingsNode::General
                | SettingsNode::Containers
                | SettingsNode::Terminal
                | SettingsNode::Background
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            SettingsNode::System => tr("wslc와 세션", "wslc and sessions"),
            SettingsNode::Engines => tr("Docker 엔진", "Docker engines"),
            SettingsNode::General => tr("일반", "General"),
            SettingsNode::Containers => tr("컨테이너", "Containers"),
            SettingsNode::Terminal => tr("터미널", "Terminal"),
            SettingsNode::Background => tr("백그라운드", "Background"),
            SettingsNode::Diagnostics => tr("진단", "Diagnostics"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            SettingsNode::System => IconName::Info,
            SettingsNode::Engines => IconName::Boxes,
            SettingsNode::General => IconName::Palette,
            SettingsNode::Containers => IconName::Container,
            SettingsNode::Terminal => IconName::SquareTerminal,
            SettingsNode::Background => IconName::Monitor,
            SettingsNode::Diagnostics => IconName::FileText,
        }
    }
}

pub fn settings_node_id(node: SettingsNode) -> &'static str {
    match node {
        SettingsNode::System => "settings-node-system",
        SettingsNode::Engines => "settings-node-engines",
        SettingsNode::General => "settings-node-general",
        SettingsNode::Containers => "settings-node-containers",
        SettingsNode::Terminal => "settings-node-terminal",
        SettingsNode::Background => "settings-node-background",
        SettingsNode::Diagnostics => "settings-node-diagnostics",
    }
}
/// 이 앱의 버전(`Cargo.toml`). 실행 파일의 버전 정보와 같은 값이다.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 자동 시작 등록 위치. 테스트는 실제 Run 키 대신 시험용 키를 쓴다.
#[cfg(not(test))]
fn autostart_location() -> autostart::Location {
    autostart::Location::run_key()
}

#[cfg(test)]
fn autostart_location() -> autostart::Location {
    autostart::Location::for_test(&format!("system-view-{}", std::process::id()))
}

pub fn session_row_id(name: &str) -> ElementId {
    SharedString::from(format!("session-{name}")).into()
}
pub fn session_terminate_id(name: &str) -> ElementId {
    SharedString::from(format!("session-terminate-{name}")).into()
}
pub fn language_id(choice: LanguageChoice) -> &'static str {
    match choice {
        LanguageChoice::System => "language-system",
        LanguageChoice::Ko => "language-ko",
        LanguageChoice::En => "language-en",
    }
}

pub struct SystemView {
    store: Entity<Store>,
    /// Docker 엔진 고르기.
    pub(crate) engines: Entity<crate::engine_settings::EngineSettings>,
    containers: Entity<ContainerList>,
    pub(crate) info: Option<Info>,
    info_error: Option<AppError>,
    loading: bool,
    /// 종료 중인 세션 이름.
    pub(crate) terminating: BTreeSet<String>,
    pub(crate) language: LanguageChoice,
    poll: Entity<InputState>,
    shell: Entity<InputState>,
    keys: Entity<InputState>,
    font_size: Entity<InputState>,
    line_height: Entity<InputState>,
    scrollback: Entity<InputState>,
    pub(crate) settings_error: Option<String>,
    /// 트리에서 고른 항목과 "설정" 묶음이 펼쳐졌는지.
    pub(crate) node: SettingsNode,
    pub(crate) group_open: bool,
    tree_focus: FocusHandle,
    /// 고정폭 글꼴 목록. 터미널 항목을 처음 열 때 읽는다(글꼴이 많으면 잠깐 걸린다).
    fonts: Option<Vec<SharedString>>,
    /// 자동 시작 등록 위치. 테스트는 Run 키가 아닌 시험용 키를 쓴다.
    pub(crate) autostart: autostart::Location,
    /// 등록할 명령줄(이 실행 파일).
    autostart_command: String,
    pub(crate) autostart_state: autostart::State,
}

impl SystemView {
    pub fn new(
        store: Entity<Store>,
        containers: Entity<ContainerList>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (poll, shell) = {
            let s = store.read(cx);
            (s.poll_interval().as_secs(), s.terminal_shell.clone())
        };
        let term = if cx.has_global::<AppSettings>() {
            AppSettings::get(cx).clone()
        } else {
            settings::Settings::default()
        };
        let term_look = Look::from_settings(&term);
        let (term_scrollback, _) = look::term_options(&term);
        let keys = containers
            .read(cx)
            .table
            .read(cx)
            .delegate()
            .group_keys
            .join(", ");
        let language = if cx.has_global::<AppSettings>() {
            AppSettings::get(cx).language
        } else {
            LanguageChoice::System
        };
        let input = |value: String,
                     placeholder: &'static str,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let engines = cx.new(|_| crate::engine_settings::EngineSettings::new(store.clone()));
        Self {
            store,
            engines,
            containers,
            info: None,
            info_error: None,
            loading: false,
            terminating: BTreeSet::new(),
            language,
            poll: input(poll.to_string(), tr("초", "seconds"), window, cx),
            shell: input(shell, "/bin/sh", window, cx),
            keys: input(
                keys,
                tr(
                    "쉼표로 구분. 예: com.docker.compose.project",
                    "Comma-separated, e.g. com.docker.compose.project",
                ),
                window,
                cx,
            ),
            // 손으로 고친 설정 파일의 범위 밖 값은 실제로 쓰는 값(잘라 낸 값)으로 보인다.
            font_size: input(term_look.size.to_string(), "8–32", window, cx),
            line_height: input(term_look.line_height.to_string(), "1.0–2.0", window, cx),
            scrollback: input(term_scrollback.to_string(), "100–50000", window, cx),
            settings_error: None,
            node: SettingsNode::System,
            group_open: true,
            // 트리 전체가 Tab 한 번에 들어가는 자리. 안의 항목은 화살표로 옮긴다.
            tree_focus: cx.focus_handle().tab_stop(true),
            fonts: None,
            autostart: autostart_location(),
            autostart_command: std::env::current_exe()
                .map(|exe| autostart::command_for(&exe))
                .unwrap_or_default(),
            autostart_state: autostart::State::Off,
        }
        .with_autostart_state()
    }

    fn with_autostart_state(mut self) -> Self {
        self.autostart_state = self.autostart.state(&self.autostart_command);
        self
    }

    fn set_close_to_tray(&mut self, on: bool, cx: &mut Context<Self>) {
        if cx.has_global::<AppSettings>() {
            AppSettings::update(cx, |s| s.close_to_tray = on);
        }
        cx.notify();
    }

    pub fn set_autostart(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let result = if on {
            self.autostart.enable(&self.autostart_command)
        } else {
            self.autostart.disable()
        };
        if let Err(e) = result {
            ui::notify_error(
                window,
                cx,
                tr("자동 시작을 바꾸지 못했습니다", "Couldn't change autostart"),
                &AppError {
                    kind: ErrorKind::Cli,
                    message: e.to_string().into(),
                },
            );
        }
        self.autostart_state = self.autostart.state(&self.autostart_command);
        cx.notify();
    }

    /// wslc 정보와 세션 목록을 다시 읽는다. 화면을 열 때마다 부른다.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let backend = self.store.read(cx).backend();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.info() })
                .await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(info) => {
                        this.info = Some(info);
                        this.info_error = None;
                    }
                    Err(err) => this.info_error = Some(err.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn confirm_terminate(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let mut description = tr!(
            "{name} 세션을 종료합니다. 이 세션에서 실행 중인 컨테이너가 모두 멈춥니다.",
            "End session {name}? Every container running in it will stop."
        );
        if crate::usage_view::WslcLocation::current(cx)
            .session
            .as_deref()
            == Some(name.as_str())
        {
            description.push_str(tr(
                " 이 앱과 wslc 명령이 함께 쓰는 기본 세션입니다. 다음 명령 때 새로 시작되며, \
                 그때 몇 초 걸릴 수 있습니다.",
                " This is the default session shared by this app and the wslc command. It starts \
                 again with the next command, which can take a few seconds.",
            ));
        }
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("세션 종료", "End session"),
                description,
                tr("종료", "End"),
            ),
            move |_, window, cx| {
                let name = name.clone();
                view.update(cx, |view, cx| view.terminate(name, window, cx))
                    .ok();
            },
        );
    }

    pub fn terminate(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.terminating.insert(name.clone()) {
            return;
        }
        cx.notify();
        let backend = self.store.read(cx).backend();
        let target = name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.terminate_session(&target) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.terminating.remove(&name);
                match result {
                    Ok(()) => ui::notify_success(
                        window,
                        cx,
                        tr!("{name} 세션을 종료했습니다.", "Ended session {name}."),
                    ),
                    Err(err) => ui::notify_error(
                        window,
                        cx,
                        tr!(
                            "{name} 세션을 종료하지 못했습니다",
                            "Couldn't end session {name}"
                        ),
                        &err.into(),
                    ),
                }
                this.refresh(cx);
                // 컨테이너 상태가 바뀌었으니 목록도 맞춘다.
                this.store.update(cx, |store, cx| store.refresh(cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn set_language(&mut self, choice: LanguageChoice, cx: &mut Context<Self>) {
        self.language = choice;
        if cx.has_global::<AppSettings>() {
            AppSettings::update(cx, |s| s.language = choice);
        }
        cx.notify();
    }

    /// 트리에서 항목을 고른다. 묶음 안 항목이면 묶음을 편다.
    pub fn select_node(&mut self, node: SettingsNode, cx: &mut Context<Self>) {
        if self.node != node {
            // 앞 묶음의 오류 문구는 그 묶음 것이다.
            self.settings_error = None;
        }
        self.node = node;
        if node.in_group() {
            self.group_open = true;
        }
        if node == SettingsNode::Engines {
            self.engines.update(cx, |e, cx| e.ensure_loaded(cx));
        }
        if node == SettingsNode::Terminal && self.fonts.is_none() {
            // 처음엔 글꼴을 하나씩 열어 보느라 오래 걸릴 수 있어 화면 밖에서 읽는다.
            let view = cx.entity().downgrade();
            self.fonts = look::FontCatalog::get_or_load(cx, move |cx| {
                view.update(cx, |this, cx| {
                    this.fonts = cx
                        .try_global::<look::FontCatalog>()
                        .and_then(|c| c.fonts.clone());
                    cx.notify();
                })
                .ok();
            });
        }
        cx.notify();
    }

    /// 지금 보이는 트리 항목(접힌 묶음 안은 빠진다).
    fn visible_nodes(&self) -> Vec<SettingsNode> {
        SettingsNode::ALL
            .into_iter()
            .filter(|n| self.group_open || !n.in_group())
            .collect()
    }

    /// 키보드로 위·아래 항목으로 옮긴다.
    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let nodes = self.visible_nodes();
        if nodes.is_empty() {
            return;
        }
        let at = nodes.iter().position(|n| *n == self.node).unwrap_or(0) as isize;
        let next = (at + delta).clamp(0, nodes.len() as isize - 1) as usize;
        self.select_node(nodes[next], cx);
    }

    /// 묶음을 접거나 편다. 접을 때 안의 항목을 보고 있었으면 첫 항목(wslc와 세션)으로.
    pub fn set_group_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.group_open = open;
        if !open && self.node.in_group() {
            self.node = SettingsNode::System;
        }
        cx.notify();
    }

    fn on_tree_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let m = &event.keystroke.modifiers;
        if m.control || m.alt || m.shift || m.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.move_selection(-1, cx),
            "down" => self.move_selection(1, cx),
            "home" => self.move_selection(-100, cx),
            "end" => self.move_selection(100, cx),
            "left" => self.set_group_open(false, cx),
            "right" => self.set_group_open(true, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// 터미널 글꼴을 바꾼다. 고르면 바로 저장하고 열린 터미널 창에도 적용된다.
    pub fn set_terminal_font(&mut self, name: SharedString, cx: &mut Context<Self>) {
        if cx.has_global::<AppSettings>() {
            AppSettings::update(cx, |s| s.terminal_font = name.to_string());
        }
        cx.notify();
    }

    pub fn set_cursor(&mut self, choice: CursorChoice, cx: &mut Context<Self>) {
        if cx.has_global::<AppSettings>() {
            AppSettings::update(cx, |s| s.terminal_cursor = choice);
        }
        cx.notify();
    }

    /// 지금 보이는 묶음(컨테이너 또는 터미널)의 칸만 검사하고 저장한다. 다른 묶음의 칸은 건드리지
    /// 않는다(보이지 않는 칸의 오류로 막히거나, 고치다 둔 값이 몰래 저장되지 않게).
    pub fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (current_poll, current_shell, current_keys) = {
            let store = self.store.read(cx);
            let keys = self
                .containers
                .read(cx)
                .table
                .read(cx)
                .delegate()
                .group_keys
                .join(", ");
            (
                store.poll_interval().as_secs().to_string(),
                store.terminal_shell.clone(),
                keys,
            )
        };
        let terminal_page = self.node == SettingsNode::Terminal;
        let parsed = if terminal_page {
            EditableSettings::parse(&current_poll, &self.shell.read(cx).value(), &current_keys)
                .and_then(|edited| {
                    TerminalEdits::parse(
                        &self.font_size.read(cx).value(),
                        &self.line_height.read(cx).value(),
                        &self.scrollback.read(cx).value(),
                    )
                    .map(|terminal| (edited, Some(terminal)))
                })
        } else {
            EditableSettings::parse(
                &self.poll.read(cx).value(),
                &current_shell,
                &self.keys.read(cx).value(),
            )
            .map(|edited| (edited, None))
        };
        let (edited, terminal) = match parsed {
            Ok(both) => both,
            Err(message) => {
                self.settings_error = Some(message.clone());
                ui::notify_error(
                    window,
                    cx,
                    tr("설정을 적용할 수 없습니다", "Can't apply settings"),
                    &AppError {
                        kind: ErrorKind::Cli,
                        message: message.into(),
                    },
                );
                cx.notify();
                return;
            }
        };
        self.settings_error = None;
        if let Some(terminal) = terminal {
            self.store.update(cx, |store, _| {
                store.terminal_shell = edited.terminal_shell.clone();
            });
            if cx.has_global::<AppSettings>() {
                AppSettings::update(cx, |s| {
                    s.terminal_shell = edited.terminal_shell;
                    s.terminal_font_size = terminal.font_size;
                    s.terminal_line_height = terminal.line_height;
                    s.terminal_scrollback = terminal.scrollback;
                });
            }
        } else {
            let poll = std::time::Duration::from_secs(edited.poll_interval_secs);
            self.store
                .update(cx, |store, cx| store.set_poll_interval(poll, cx));
            let keys = edited.group_label_keys.clone();
            self.containers
                .update(cx, |list, cx| list.set_group_keys(keys, cx));
            if cx.has_global::<AppSettings>() {
                AppSettings::update(cx, |s| {
                    s.poll_interval_secs = edited.poll_interval_secs;
                    s.group_label_keys = edited.group_label_keys;
                });
            }
        }
        ui::notify_success(window, cx, tr("설정을 저장했습니다.", "Settings saved."));
        cx.notify();
    }
}
/// 화면에 보일 앱 파일 경로. 테스트(스크린샷)에서는 실제 사용자 폴더 이름이 찍히지 않게 가린다.
fn shown_path(path: Option<&PathBuf>) -> String {
    let Some(path) = path else {
        return tr("(경로 없음)", "(no path)").into();
    };
    let text = path.display().to_string();
    if cfg!(test) {
        wslc_core::diag::mask_personal(&text, &wslc_core::diag::Personal::from_env())
    } else {
        text
    }
}

/// 보낼 로그 사본의 파일 이름(진단 로그 옆에 만든다).
pub const SHARE_LOG_FILE: &str = "haven-desktop-report.log";

/// 사본을 만드는 중인가. 여러 번 눌러도 한 번만 만든다(같은 파일을 두 작업이 쓰지 않게).
static SHARING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 진단 로그(이전 것 포함)에서 사용자 폴더·이름·컴퓨터 이름을 가린 사본을 로그 폴더에 만들고,
/// 탐색기에서 그 파일을 고른 채로 연다.
fn make_shareable_log(log: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    use std::sync::atomic::Ordering;
    let Some(log) = log else { return };
    if SHARING.swap(true, Ordering::AcqRel) {
        return;
    }
    let out = log.with_file_name(SHARE_LOG_FILE);
    let header = format!(
        "# CELLAXON Haven Desktop {APP_VERSION} ({}) diagnostic log, shareable copy.",
        settings::channel().label()
    );
    let task = cx.background_executor().spawn({
        let out = out.clone();
        async move {
            wslc_core::diag::write_shareable(
                &log,
                &out,
                &header,
                &wslc_core::diag::Personal::from_env(),
            )
        }
    });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            SHARING.store(false, Ordering::Release);
            cx.update(|window, cx| match result {
                Ok(_) => {
                    ui::notify_success(
                        window,
                        cx,
                        tr!(
                            "가린 사본 {SHARE_LOG_FILE}을(를) 만들었습니다. 보내기 전에 한 번 훑어봐 주세요.",
                            "Made the masked copy {SHARE_LOG_FILE}. Look it over before sending it."
                        ),
                    );
                    cx.reveal_path(&out);
                }
                Err(e) => ui::notify_warning(
                    window,
                    cx,
                    tr("사본을 만들지 못했습니다", "Couldn't make the copy"),
                    e.to_string(),
                ),
            })
            .ok();
        })
        .detach();
}

fn open_path(path: Option<PathBuf>, reveal: bool, cx: &mut App) {
    let Some(path) = path else { return };
    if reveal {
        cx.reveal_path(&path);
    } else {
        cx.open_with_system(&path);
    }
}

/// 설정 한 줄: 왼쪽에 이름과 설명, 오른쪽 끝에 조절 칸. 본문이 창 폭을 다 쓰므로 이름은 왼쪽,
/// 조절 칸은 오른쪽 끝에 붙는다(Windows 설정과 같은 배치). 좁은 창에서는 조절 칸이 이름 아래로
/// 내려간다. `divided`면 위에 구분선을 긋는다.
fn setting_row(
    divided: bool,
    title: &'static str,
    notes: Vec<AnyElement>,
    control: impl IntoElement,
    border: Hsla,
) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x_6()
        .gap_y_2()
        .when(divided, |d| d.pt_3().border_t_1().border_color(border))
        .child(
            // 좁은 창에서 이름이 이 폭보다 좁아지면 조절 칸을 다음 줄로 내린다.
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .flex_1()
                .min_w(px(200.))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
                .children(notes),
        )
        .child(div().flex_shrink_0().child(control))
}

/// 설정 줄 아래의 작은 설명.
fn note(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .text_xs()
        .text_color(color)
        .child(text.into())
        .into_any_element()
}

impl Render for SystemView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let card_bg = style::card_bg(cx);
        let section = |title: &'static str| {
            div()
                .flex()
                .flex_col()
                .p_4()
                .gap_3()
                .rounded_lg()
                .bg(card_bg)
                .border_1()
                .border_color(theme.border)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        };
        let row = |label: &'static str, value: String| {
            div()
                .flex()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .w(px(120.))
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().truncate().child(value))
        };
        // 경로는 고정폭 글꼴로. 맑은 고딕은 `\`를 `₩`로 그린다.
        let path_row = |label: &'static str, value: String| {
            div()
                .flex()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .w(px(120.))
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(label),
                )
                // D2Coding의 영문은 같은 크기에서 UI 글꼴보다 작아 보여서 옆 글과 같은 크기로 쓴다.
                .child(style::mono(value).flex_1().min_w_0())
        };

        let info_section = {
            let mut s = section("wslc");
            if let Some(info) = &self.info {
                s = s
                    .child(
                        div()
                            .id(SYSTEM_INFO_ID)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(row(
                                tr("WSL 버전", "WSL version"),
                                info.client.version.clone(),
                            ))
                            .child(row(
                                tr("세션 관리자", "Session manager"),
                                info.server.session_manager_version.clone(),
                            ))
                            .child(row(
                                tr("커널", "Kernel"),
                                info.client.kernel_version.clone(),
                            ))
                            .child(row("Windows", info.client.windows_version.clone()))
                            .child(path_row(
                                tr("wslc 설정 파일", "wslc settings file"),
                                info.client.settings_file.clone(),
                            ))
                            .test_support(),
                    )
                    .children((!info.client.settings_file.is_empty()).then(|| {
                        let path = PathBuf::from(&info.client.settings_file);
                        div().flex().child(
                            style::header_button(
                                OPEN_WSLC_SETTINGS_ID,
                                IconName::FileText,
                                tr("wslc 설정 파일 열기", "Open wslc settings"),
                            )
                            .small()
                            .on_click(move |_, _, cx| open_path(Some(path.clone()), false, cx)),
                        )
                    }));
            } else if self.info_error.is_none() {
                s = s.child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(tr("불러오는 중…", "Loading…")),
                );
            }
            s.children(self.info_error.as_ref().map(|error| {
                div()
                    .id(SYSTEM_ERROR_ID)
                    .text_sm()
                    .text_color(theme.danger)
                    .child(error.message.clone())
                    .test_support()
            }))
        };

        let sessions = self
            .info
            .as_ref()
            .map(|i| i.server.sessions.clone())
            .unwrap_or_default();
        let sessions_section = section(tr("세션", "Sessions"))
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(tr("컨테이너는 세션 안에서 돌아갑니다. 세션을 종료하면 그 안의 컨테이너가 모두 멈춥니다.", "Containers run inside a session. Ending a session stops every container in it.")),
            )
            .children(sessions.is_empty().then(|| {
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(if self.info.is_some() {
                        tr("실행 중인 세션이 없습니다.", "No sessions are running.")
                    } else {
                        ""
                    })
            }))
            .children(sessions.into_iter().map(|session| {
                let busy = self.terminating.contains(&session.name);
                let name = session.name.clone();
                div()
                    .id(session_row_id(&session.name))
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_sm()
                    .child(div().flex_1().min_w_0().truncate().child(session.name.clone()))
                    .child(div().text_color(muted).child(format!("ID {}", session.id)))
                    .child(
                        div()
                            .text_color(muted)
                            .child(tr!("생성 PID {}", "Creator PID {}", session.creator_pid)),
                    )
                    .child(
                        crate::style::danger_soft(Button::new(session_terminate_id(&session.name)), cx)
                            .small()
                            .label(tr("종료", "End"))
                            .loading(busy)
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_terminate(name.clone(), window, cx)
                            })),
                    )
                    .test_support()
            }));

        let language_buttons = style::segmented(
            LanguageChoice::ALL.map(|choice| {
                style::segment(
                    language_id(choice),
                    choice.label(),
                    choice == self.language,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.set_language(choice, cx)))
            }),
            cx,
        );
        let settings_error = || {
            self.settings_error.clone().map(|message| {
                div()
                    .id(SETTINGS_ERROR_ID)
                    .text_sm()
                    .text_color(theme.danger)
                    .child(message)
                    .test_support()
            })
        };
        let border = theme.border;
        // 표와 메뉴가 만들 때 문구를 담아 두므로 다시 시작해야 모두 바뀐다. 설정 이름이 아니라
        // 실제로 쓰게 될 언어를 비교한다(한국어 Windows에서 시스템→한국어는 바뀌는 것이 없음).
        let language_notes = {
            let next = wslc_core::i18n::resolve(self.language.lang());
            let mut notes = vec![note(
                tr(
                    "시스템은 Windows 표시 언어를 따릅니다.",
                    "System follows the Windows display language.",
                ),
                muted,
            )];
            if next != wslc_core::i18n::current() {
                // 새 언어로 적어, 고른 사람이 읽을 수 있게 한다. 창을 닫으면 트레이로 숨으므로
                // 끝내는 방법까지 알려 준다.
                notes.push(
                    div()
                        .id(LANGUAGE_NOTE_ID)
                        .text_xs()
                        .text_color(theme.warning)
                        .child(wslc_core::i18n::pick(
                            next,
                            "트레이 메뉴의 끝내기로 앱을 끝낸 뒤 다시 실행하면 바뀐 언어가 적용됩니다.",
                            "Quit the app from the tray menu and start it again to apply the new language.",
                        ))
                        .test_support()
                        .into_any_element(),
                );
            }
            notes
        };
        let general_section = section(tr("일반", "General"))
            .child(setting_row(
                false,
                tr("테마", "Theme"),
                vec![note(
                    tr(
                        "사이드바 맨 아래의 테마 버튼으로도 바꿀 수 있습니다.",
                        "Also available from the theme button at the bottom of the sidebar.",
                    ),
                    muted,
                )],
                crate::theme_menu::button(crate::theme_menu::SETTINGS_THEME_ID, false, cx),
                border,
            ))
            .child(setting_row(
                true,
                tr("언어", "Language"),
                language_notes,
                language_buttons,
                border,
            ));
        let containers_section = section(tr("컨테이너", "Containers"))
            .child(setting_row(
                false,
                tr("갱신 주기(초)", "Refresh interval (sec)"),
                vec![note(
                    tr(
                        "실시간 이벤트가 끊겼을 때 목록을 다시 읽는 주기입니다(2~300초).",
                        "How often lists are reloaded when live events drop out (2–300 seconds).",
                    ),
                    muted,
                )],
                div()
                    .w(px(120.))
                    .child(Input::new(&self.poll).id(POLL_INPUT_ID)),
                border,
            ))
            .child(setting_row(
                true,
                tr("묶음 라벨 키", "Group label keys"),
                vec![note(
                    tr(
                        "이 라벨 값이 같은 컨테이너를 목록에서 한 묶음으로 보입니다. 여러 개는 쉼표로 나눕니다.",
                        "Containers with the same value for one of these labels are grouped in the list. Separate several keys with commas.",
                    ),
                    muted,
                )],
                div()
                    .w(px(320.))
                    .child(Input::new(&self.keys).id(KEYS_INPUT_ID)),
                border,
            ));

        // ── 터미널 ───────────────────────────── 고른 때만 만든다(글꼴마다 버튼이 생겨 무겁다).
        let terminal_section = (self.node == SettingsNode::Terminal).then(|| {
        let saved = if cx.has_global::<AppSettings>() {
            AppSettings::get(cx).clone()
        } else {
            settings::Settings::default()
        };
        let current_font = Look::from_settings(&saved).family;
        let loading_fonts = self.fonts.is_none();
        let fonts = self.fonts.clone().unwrap_or_default();
        let font_missing = !fonts.is_empty() && !fonts.contains(&current_font);
        let font_list = div()
            .id(FONT_LIST_ID)
            .flex()
            .flex_col()
            .w(px(320.))
            .max_h(px(148.))
            .overflow_y_scroll()
            .p_1()
            .rounded_md()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .children(loading_fonts.then(|| {
                div()
                    .p_1()
                    .text_sm()
                    .text_color(muted)
                    .child(tr("글꼴 목록을 읽는 중…", "Reading the font list…"))
            }))
            .children(fonts.into_iter().map(|name| {
                let current = name == current_font;
                let label = if name.as_ref() == look::BUNDLED_FONT {
                    tr!("{name} (내장)", "{name} (bundled)")
                } else {
                    name.to_string()
                };
                let pick = name.clone();
                Button::new(terminal_font_id(&name))
                    .small()
                    .ghost()
                    .w_full()
                    .selected(current)
                    .when(current, |b| b.bg(theme.accent))
                    .accessibility_label(label.clone())
                    .child(div().w_full().font_family(name.clone()).child(label))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_terminal_font(pick.clone(), cx)),
                    )
            }))
            .test_support();
        let cursor_buttons = style::segmented(
            [
                (CursorChoice::Block, tr("블록", "Block")),
                (CursorChoice::Underline, tr("밑줄", "Underline")),
                (CursorChoice::Bar, tr("세로 막대", "Bar")),
            ]
            .map(|(choice, label)| {
                style::segment(cursor_id(choice), label, choice == saved.terminal_cursor, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_cursor(choice, cx)))
            }),
            cx,
        );
        // 미리 보기는 아직 적용하지 않은 숫자 칸도 맞으면 보여 준다.
        let preview_look = {
            let mut l = Look::from_settings(&saved);
            if let Ok(t) = TerminalEdits::parse(
                &self.font_size.read(cx).value(),
                &self.line_height.read(cx).value(),
                &self.scrollback.read(cx).value(),
            ) {
                l.size = t.font_size;
                l.line_height = t.line_height;
            }
            l
        };
        let number_input = |state: &Entity<InputState>, id: &'static str| {
            div().w(px(120.)).child(Input::new(state).id(id))
        };
        let mut font_notes = Vec::new();
        if font_missing {
            font_notes.push(note(
                tr!(
                    "설정의 글꼴({current_font})이 이 PC에 없어 다른 글꼴로 그려질 수 있습니다.",
                    "The font {current_font} isn't installed, so another font may be used."
                ),
                theme.warning,
            ));
        }
        font_notes.push(note(
            tr(
                "고정폭 글꼴만 보입니다. 고르면 바로 적용됩니다. 한글은 D2Coding처럼 한글이 두 칸에 맞는 글꼴이 깔끔합니다.",
                "Only monospaced fonts are listed. A choice applies right away. For CJK text, a font whose wide characters are exactly two cells wide (e.g. D2Coding) looks cleanest.",
            ),
            muted,
        ));
        section(tr("터미널", "Terminal"))
            .child(setting_row(
                false,
                tr("셸", "Shell"),
                vec![note(
                    tr(
                        "컨테이너 터미널을 열 때 실행할 셸입니다.",
                        "The shell started when you open a container terminal.",
                    ),
                    muted,
                )],
                div().w(px(240.)).child(
                    Input::new(&self.shell)
                        .id(SHELL_INPUT_ID)
                        .font_family(style::mono_font()),
                ),
                border,
            ))
            .child(
                setting_row(true, tr("글꼴", "Font"), font_notes, font_list, border).items_start(),
            )
            .child(setting_row(
                true,
                tr("글자 크기(px)", "Font size (px)"),
                Vec::new(),
                number_input(&self.font_size, FONT_SIZE_INPUT_ID),
                border,
            ))
            .child(setting_row(
                true,
                tr("줄 높이(배수)", "Line height (×)"),
                Vec::new(),
                number_input(&self.line_height, LINE_HEIGHT_INPUT_ID),
                border,
            ))
            .child(setting_row(
                true,
                tr("스크롤 기록(줄)", "Scrollback (lines)"),
                vec![note(
                    tr(
                        "줄이면 열린 터미널에서 넘치는 기록은 지워집니다.",
                        "Lowering it drops the extra history in open terminals.",
                    ),
                    muted,
                )],
                number_input(&self.scrollback, SCROLLBACK_INPUT_ID),
                border,
            ))
            .child(setting_row(
                true,
                tr("커서", "Cursor"),
                vec![note(
                    tr(
                        "vim처럼 커서 모양을 스스로 정하는 프로그램은 그 모양을 씁니다.",
                        "Programs that set their own cursor shape (e.g. vim) override this.",
                    ),
                    muted,
                )],
                cursor_buttons,
                border,
            ))
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(border)
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(tr("미리 보기", "Preview")),
            )
            .child(look::preview(&preview_look, saved.terminal_cursor, cx))
        });
        // ── 백그라운드 실행 ─────────────────────────────
        let close_to_tray = !cx.has_global::<AppSettings>() || AppSettings::get(cx).close_to_tray;
        let (notify_problems, notify_jobs) = if cx.has_global::<AppSettings>() {
            let s = AppSettings::get(cx);
            (s.notify_problems, s.notify_jobs)
        } else {
            (true, true)
        };
        let packaged = matches!(settings::channel(), crate::dist::Channel::Packaged(_));
        let bg_row = |divided: bool,
                      title: &'static str,
                      desc: Option<&'static str>,
                      control: AnyElement| {
            setting_row(
                divided,
                title,
                desc.map(|text| note(text, muted)).into_iter().collect(),
                control,
                border,
            )
        };
        let autostart_row = if packaged {
            // 패키지 앱의 Run 키 쓰기는 가상화되어 듣지 않는다. 매니페스트의 시작 작업을 켠다.
            bg_row(
                true,
                tr("Windows 로그인 때 자동 시작", "Start at Windows sign-in"),
                Some(tr(
                    "Windows 설정의 시작 앱에서 켭니다.",
                    "Turn on under Startup apps in Windows Settings.",
                )),
                style::header_button(
                    AUTOSTART_SETTINGS_ID,
                    IconName::Settings,
                    tr("시작 앱 설정 열기", "Open Startup apps"),
                )
                .small()
                .on_click(|_, _, cx| cx.open_url("ms-settings:startupapps"))
                .into_any_element(),
            )
            .into_any_element()
        } else {
            let on = self.autostart_state == autostart::State::On;
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(bg_row(
                    true,
                    tr(
                        "Windows 로그인 때 자동 시작(창 없이 트레이로)",
                        "Start at Windows sign-in (in the tray, no window)",
                    ),
                    None,
                    Switch::new(AUTOSTART_ID)
                        .small()
                        .checked(on)
                        .on_click(cx.listener(|this, value: &bool, window, cx| {
                            this.set_autostart(*value, window, cx)
                        }))
                        .into_any_element(),
                ))
                .children(match &self.autostart_state {
                    autostart::State::Elsewhere(other) => Some(
                        div()
                            .id(AUTOSTART_NOTE_ID)
                            .text_xs()
                            .text_color(theme.warning)
                            .child(tr!(
                                "다른 위치의 실행 파일이 등록되어 있습니다: {other}. 켜면 이 실행 파일로 바꿉니다.",
                                "A copy at another location is registered: {other}. Turning this on switches it to this copy."
                            ))
                            .test_support(),
                    ),
                    _ => None,
                })
                .into_any_element()
        };
        let background_section = section(tr("백그라운드 실행", "Background"))
            .child(bg_row(
                false,
                tr("창을 닫으면 알림 영역(트레이)으로 숨기기", "Hide to the notification area (tray) when the window is closed"),
                Some(tr("숨긴 창은 트레이 아이콘을 누르면 다시 열립니다. 앱을 끝내려면 트레이 메뉴의 끝내기를 고르세요.", "Click the tray icon to bring the window back. To quit, choose Quit from the tray menu.")),
                Switch::new(CLOSE_TO_TRAY_ID)
                    .small()
                    .checked(close_to_tray)
                    .on_click(
                        cx.listener(|this, value: &bool, _, cx| this.set_close_to_tray(*value, cx)),
                    )
                    .into_any_element(),
            ))
            .child(autostart_row)
            .child(bg_row(
                true,
                tr(
                    "비정상·예상 밖 종료를 Windows 알림으로",
                    "Windows notification when a container turns unhealthy or stops unexpectedly",
                ),
                None,
                Switch::new(NOTIFY_PROBLEMS_ID)
                    .small()
                    .checked(notify_problems)
                    .on_click(cx.listener(|_, value: &bool, _, cx| {
                        let on = *value;
                        if cx.has_global::<AppSettings>() {
                            AppSettings::update(cx, |s| s.notify_problems = on);
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            ))
            .child(bg_row(
                true,
                tr(
                    "이미지 받기·빌드 등이 끝나면 Windows 알림으로",
                    "Windows notification when an image pull, build or similar job finishes",
                ),
                Some(tr(
                    "창이 앞에 없을 때만 보냅니다. 알림에는 컨테이너·이미지 이름이 들어가며 Windows 설정에 따라 잠금 화면에도 보일 수 있습니다.",
                    "Sent only while the window isn't in front. Notifications include container and image names and may show on the lock screen, depending on Windows settings.",
                )),
                Switch::new(NOTIFY_JOBS_ID)
                    .small()
                    .checked(notify_jobs)
                    .on_click(cx.listener(|_, value: &bool, _, cx| {
                        let on = *value;
                        if cx.has_global::<AppSettings>() {
                            AppSettings::update(cx, |s| s.notify_jobs = on);
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            ));

        let log = settings::log_path();
        let app_settings = settings::settings_path();
        let diag_section = section(tr("진단", "Diagnostics"))
            .child(
                div()
                    .id(APP_VERSION_ID)
                    .child(row(
                        tr("앱 버전", "App version"),
                        format!("{APP_VERSION} · {}", settings::channel().label()),
                    ))
                    .test_support(),
            )
            .child(path_row(
                tr("진단 로그", "Diagnostic log"),
                shown_path(log.as_ref()),
            ))
            .child(path_row(
                tr("앱 설정 파일", "App settings file"),
                shown_path(app_settings.as_ref()),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child({
                        let log = log.clone();
                        style::header_button(OPEN_LOG_ID, IconName::FileText, tr("로그 열기", "Open log"))
                            .small()
                            .disabled(log.is_none())
                            .on_click(move |_, _, cx| open_path(log.clone(), false, cx))
                    })
                    .child({
                        let log = log.clone();
                        style::header_button(REVEAL_LOG_ID, IconName::FolderOpen, tr("로그 폴더 열기", "Show log folder"))
                            .small()
                            .disabled(log.is_none())
                            .on_click(move |_, _, cx| open_path(log.clone(), true, cx))
                    })
                    .child(
                        style::header_button(
                            NOTICES_ID,
                            IconName::FileText,
                            tr("제3자 고지", "Third-party notices"),
                        )
                        .small()
                        .tooltip(tr(
                            "앱에 든 오픈소스 구성 요소와 글꼴의 라이선스",
                            "Licenses of the open source components and fonts in the app",
                        ))
                        // 누를 때만 찾는다(소스 빌드는 파일을 써야 해서).
                        .on_click(move |_, _, cx| open_path(notices_path(), false, cx)),
                    )
                    .child(
                        style::header_button(SHARE_LOG_ID, IconName::FileOutput, tr("보낼 사본 만들기", "Make a copy to send"))
                            .small()
                            .disabled(log.is_none())
                            .on_click(move |_, window, cx| make_shareable_log(log.clone(), window, cx)),
                    )
                    .child(
                        style::header_button(REVEAL_APP_SETTINGS_ID, IconName::FolderOpen, tr("설정 폴더 열기", "Show settings folder"))
                            .small()
                            .disabled(app_settings.is_none())
                            .on_click(move |_, _, cx| open_path(app_settings.clone(), true, cx)),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(tr("문제를 알릴 때 \"보낼 사본 만들기\"로 만든 파일을 보내 주세요. 사용자 폴더·이름·컴퓨터 이름을 가린 사본입니다(환경 변수 값과 암호는 원래 로그에도 남지 않습니다). 사용자 폴더 밖의 경로와 컨테이너·이미지 이름은 그대로이니 보내기 전에 훑어봐 주세요.", "When reporting a problem, send the file from \"Make a copy to send\": a copy with your user folder, user name and computer name masked (environment variable values and passwords are never logged at all). Paths outside your user folder and container and image names stay, so look it over before sending it.")),
            );

        // 적용 단추가 있는 항목은 단추를 스크롤 밖 아래 막대에 고정한다. 터미널처럼 긴 항목에서도
        // 값을 고친 자리에서 바로 누를 수 있다.
        let footer = matches!(self.node, SettingsNode::Containers | SettingsNode::Terminal).then(|| {
            // 바로 적용되는 글꼴·커서와 달리 나머지는 단추를 눌러야 하므로 그 단추 옆에 적는다.
            let hint = if self.node == SettingsNode::Terminal {
                tr(
                    "글꼴과 커서는 바로 적용됩니다. 셸·글자 크기·줄 높이·스크롤 기록은 '설정 적용'을 눌러야 바뀝니다.",
                    "Font and cursor apply right away. Shell, font size, line height and scrollback change when you select Apply settings.",
                )
            } else {
                tr(
                    "'설정 적용'을 눌러야 바뀝니다.",
                    "Changes take effect when you select Apply settings.",
                )
            };
            div()
                .id("settings-footer")
                .flex()
                .items_center()
                .gap_4()
                .pt_3()
                .border_t_1()
                .border_color(border)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .flex_1()
                        .min_w_0()
                        .children(settings_error())
                        .child(div().text_xs().text_color(muted).child(hint)),
                )
                .child(
                    Button::new(SETTINGS_APPLY_ID)
                        .small()
                        .primary()
                        .label(tr("설정 적용", "Apply settings"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.apply_settings(window, cx)),
                        ),
                )
        });
        let content: Vec<AnyElement> = match self.node {
            SettingsNode::System => vec![
                info_section.into_any_element(),
                sessions_section.into_any_element(),
            ],
            SettingsNode::Engines => vec![self.engines.clone().into_any_element()],
            SettingsNode::General => vec![general_section.into_any_element()],
            SettingsNode::Containers => vec![containers_section.into_any_element()],
            SettingsNode::Terminal => terminal_section
                .map(IntoElement::into_any_element)
                .into_iter()
                .collect(),
            SettingsNode::Background => vec![background_section.into_any_element()],
            SettingsNode::Diagnostics => vec![diag_section.into_any_element()],
        };
        let tree = self.render_tree(cx);

        let refresh_btn = match self.node {
            SettingsNode::System => Some(
                style::tool_button(
                    SYSTEM_REFRESH_ID,
                    IconName::RefreshCw,
                    tr("새로 고침", "Refresh"),
                )
                .loading(self.loading)
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                .into_any_element(),
            ),
            SettingsNode::Engines => {
                let loading = self.engines.read(cx).loading;
                Some(
                    style::tool_button(
                        SYSTEM_REFRESH_ID,
                        IconName::RefreshCw,
                        tr("새로 고침", "Refresh"),
                    )
                    .loading(loading)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.engines.update(cx, |e, cx| e.reload(cx));
                    }))
                    .into_any_element(),
                )
            }
            _ => None,
        };

        div()
            .id("system-page")
            .flex()
            .flex_col()
            .size_full()
            .p_4()
            .gap_3()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(style::page_header(
                crate::workspace::Page::System,
                tr("설정", "Settings"),
                None,
                refresh_btn,
            ))
            .child(
                div().flex().flex_1().min_h_0().gap_4().child(tree).child(
                    // 본문은 다른 화면처럼 창 폭을 다 쓴다. 설정 줄은 이름을 왼쪽, 조절 칸을 오른쪽 끝에 둔다.
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(
                            div()
                                .id("settings-content")
                                .flex()
                                .flex_col()
                                .gap_3()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(content),
                        )
                        .children(footer),
                ),
            )
    }
}

impl SystemView {
    /// 왼쪽 트리: wslc와 세션, 설정(묶음: 일반·컨테이너·터미널·백그라운드), 진단.
    /// 위·아래 화살표로 옮기고, 왼쪽·오른쪽으로 설정 묶음을 접고 편다.
    fn render_tree(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let item = |node: SettingsNode, cx: &mut Context<Self>| {
            let current = node == self.node;
            let fg = if current {
                theme.sidebar_accent_foreground
            } else {
                theme.foreground
            };
            Button::new(settings_node_id(node))
                .ghost()
                .small()
                .w_full()
                .tab_stop(false)
                .accessibility_label(node.label())
                .selected(current)
                .when(current, |b| {
                    b.bg(theme.sidebar_accent).font_weight(FontWeight::SEMIBOLD)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .when(node.in_group(), |d| d.pl_3())
                        .child(
                            div()
                                .w(px(3.))
                                .h_3p5()
                                .flex_shrink_0()
                                .rounded_full()
                                .when(current, |d| d.bg(theme.primary)),
                        )
                        .child(style::icon(node.icon()).size_4().text_color(fg))
                        .child(div().flex_1().truncate().text_color(fg).child(node.label())),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_node(node, cx);
                    window.focus(&this.tree_focus, cx);
                }))
        };
        let open = self.group_open;
        div()
            .id(SETTINGS_TREE_ID)
            .role(Role::Tree)
            .aria_label(tr("시스템과 설정 항목", "System and settings sections"))
            .test_support()
            .track_focus(&self.tree_focus)
            .on_key_down(
                cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_tree_key(event, cx)),
            )
            .flex()
            .flex_col()
            .gap_0p5()
            .w(px(200.))
            .flex_shrink_0()
            .pr_3()
            .border_r_1()
            .border_color(theme.border)
            .child(item(SettingsNode::System, cx))
            .child(item(SettingsNode::Engines, cx))
            .child(
                Button::new(SETTINGS_GROUP_ID)
                    .ghost()
                    .small()
                    .w_full()
                    .tab_stop(false)
                    .toggled(open)
                    .accessibility_label(if open {
                        tr("설정 접기", "Collapse settings")
                    } else {
                        tr("설정 펴기", "Expand settings")
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .child(
                                style::icon(if open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size_4()
                                .text_color(theme.muted_foreground),
                            )
                            .child(div().flex_1().child(tr("앱 설정", "App settings"))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_group_open(!open, cx);
                        window.focus(&this.tree_focus, cx);
                    })),
            )
            .children(
                SettingsNode::ALL
                    .into_iter()
                    .filter(|n| open && n.in_group())
                    .map(|n| item(n, cx))
                    .collect::<Vec<_>>(),
            )
            .child(item(SettingsNode::Diagnostics, cx))
            .test_support()
    }
}
