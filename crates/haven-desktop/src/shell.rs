//! 앱 껍데기: 시작할 때 wslc 상태를 점검하고, 문제가 있으면 안내 화면을 보여 준다.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    ActiveTheme as _, Sizable as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::{diag, health, tr, Backend, Health, MIN_SUPPORTED};

use crate::container_list::{ContainerList, ListOptions};
use crate::store::Store;
use crate::style;
use crate::workspace::Workspace;
use gpui_kit::assets::IconName;

/// WSL 컨테이너 설명 문서.
pub const DOCS_URL: &str = "https://learn.microsoft.com/windows/wsl/wsl-container";
pub const RETRY_ID: &str = "retry-check";
pub const DOCS_ID: &str = "open-docs";
pub const GUIDE_ID: &str = "setup-guide";
pub const COPY_COMMAND_ID: &str = "copy-command";

/// 설정에서 가져와 화면들에 넘기는 값.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub poll_interval: Duration,
    pub list: ListOptions,
    /// 터미널에서 띄울 셸(컨테이너 안의 경로).
    pub terminal_shell: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_secs(5),
            list: ListOptions::default(),
            terminal_shell: crate::store::DEFAULT_SHELL.into(),
        }
    }
}

pub enum ShellState {
    Checking,
    Ready(Entity<Workspace>),
    Problem(Health),
}

pub struct Shell {
    backend: Arc<dyn Backend>,
    config: AppConfig,
    pub(crate) state: ShellState,
    _check: Option<Task<()>>,
}

impl Shell {
    pub fn new(
        backend: Arc<dyn Backend>,
        config: AppConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // F1 도움말(앱마다 한 번).
        crate::help::init(cx);
        let mut this = Self {
            backend,
            config,
            state: ShellState::Checking,
            _check: None,
        };
        this.check(window, cx);
        this
    }

    /// 트레이에 보일 (실행 중, 전체) 컨테이너 수. wslc가 준비되지 않았으면 None.
    pub fn running_summary(&self, cx: &App) -> Option<crate::workspace::ContainerSummary> {
        match &self.state {
            ShellState::Ready(workspace) => workspace.read(cx).running_summary(cx),
            _ => None,
        }
    }

    /// wslc 상태를 (다시) 점검한다.
    pub fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = ShellState::Checking;
        cx.notify();
        let backend = self.backend.clone();
        self._check = Some(cx.spawn_in(window, async move |this, cx| {
            let health = cx
                .background_executor()
                .spawn(async move { health::check(backend.as_ref()) })
                .await;
            this.update_in(cx, |this, window, cx| this.apply(health, window, cx))
                .ok();
        }));
    }

    fn apply(&mut self, health: Health, window: &mut Window, cx: &mut Context<Self>) {
        match health {
            Health::Ready { version, info } => {
                diag::info(&format!(
                    "wslc {version}, 세션 관리자 {}, 세션 {}개",
                    info.server.session_manager_version,
                    info.server.sessions.len()
                ));
                set_wslc_version(version, cx);
                let backend = self.backend.clone();
                let poll = self.config.poll_interval;
                let options = self.config.list.clone();
                let shell = self.config.terminal_shell.clone();
                let store = cx.new(|cx| {
                    let mut store = Store::new(backend, poll, cx);
                    store.terminal_shell = shell;
                    // 활동 기록은 이 컴퓨터에만 두는 자료라 로그와 같은 로컬 폴더에 둔다(로밍 프로필로
                    // 다른 컴퓨터에 올라가지 않게). 테스트는 메모리에만.
                    if !cfg!(test) {
                        if let Some(dir) = crate::settings::local_data_dir() {
                            store.set_activity_file(dir.join("activity.jsonl"), cx);
                        }
                    }
                    store
                });
                let list = cx.new(|cx| {
                    ContainerList::new(
                        store.clone(),
                        format!("wslc {version}"),
                        options,
                        window,
                        cx,
                    )
                });
                let workspace = cx.new(|cx| Workspace::new(store, list, window, cx));
                self.state = ShellState::Ready(workspace);
            }
            problem => {
                diag::warn(&format!("wslc 점검 실패: {problem:?}"));
                self.state = ShellState::Problem(problem);
            }
        }
        cx.notify();
    }
}

/// 점검에서 읽은 wslc 버전. 버전에 따라 다른 기능을 고를 때 쓴다.
struct WslcVersion(wslc_core::Version);

impl Global for WslcVersion {}

pub(crate) fn set_wslc_version(version: wslc_core::Version, cx: &mut App) {
    cx.set_global(WslcVersion(version));
}

/// wslc가 재시작 정책 `on-failure`와 `unless-stopped`도 받는가. 버전을 모르면 아니라고 본다.
pub fn full_restart(cx: &App) -> bool {
    cx.try_global::<WslcVersion>()
        .is_some_and(|v| v.0.supports_full_restart())
}

/// 안내 화면의 내용.
struct Guide {
    title: &'static str,
    body: String,
    /// CLI가 낸 문구 그대로.
    cli_message: Option<String>,
    /// 사용자가 실행해 볼 명령.
    command: &'static str,
}

fn guide(health: &Health) -> Guide {
    match health {
        Health::NotInstalled => Guide {
            title: tr("wslc를 찾을 수 없습니다", "Can't find wslc"),
            body: tr!(
                "WSL 컨테이너 기능(wslc) {MIN_SUPPORTED} 이상이 포함된 WSL이 필요합니다. \
                 아래 명령으로 WSL을 설치하거나 업데이트한 뒤 '다시 확인'을 누르세요.",
                "This app needs WSL with the WSL container feature (wslc). Install or update WSL \
                 with the command below, then select Check again. Requires wslc {MIN_SUPPORTED} or later."
            ),
            cli_message: None,
            command: "wsl --update",
        },
        Health::Unsupported { found } => Guide {
            title: tr("지원하지 않는 wslc 버전입니다", "Unsupported wslc version"),
            body: tr!(
                "설치된 버전: {found}\nwslc {MIN_SUPPORTED} 이상이 필요합니다. \
                 아래 명령으로 WSL을 업데이트한 뒤 '다시 확인'을 누르세요.",
                "Installed version: {found}\nRequires wslc {MIN_SUPPORTED} or later. \
                 Update WSL with the command below, then select Check again."
            ),
            cli_message: None,
            command: "wsl --update",
        },
        Health::Unavailable { message } => Guide {
            title: tr(
                "wslc 서비스에 연결할 수 없습니다",
                "Can't connect to the wslc service",
            ),
            body: tr(
                "WSL이 켜져 있는지, BIOS에서 가상화가 켜져 있는지 확인하세요. \
                 아래 명령으로 WSL 상태를 볼 수 있습니다.",
                "Make sure WSL is enabled and virtualization is turned on in the BIOS. \
                 Use the command below to check WSL status.",
            )
            .into(),
            cli_message: Some(message.clone()),
            command: "wsl --status",
        },
        // 준비된 상태는 안내 화면을 쓰지 않는다. 혹시 여기로 오면 멈추지 않고 다시 확인하게 한다.
        Health::Ready { .. } => Guide {
            title: tr("wslc 상태를 다시 확인하세요", "Check wslc again"),
            body: tr(
                "'다시 확인'을 누르면 wslc 상태를 다시 읽습니다.",
                "Select Check again to read the wslc status again.",
            )
            .into(),
            cli_message: None,
            command: "wsl --status",
        },
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let base = div()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground);

        match &self.state {
            ShellState::Ready(list) => base.child(list.clone()),
            ShellState::Checking => base
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(theme.muted_foreground)
                .child(style::icon(IconName::LoaderCircle).size_4())
                .child(tr("wslc 상태를 확인하는 중…", "Checking wslc status…")),
            ShellState::Problem(health) => {
                let guide = guide(health);
                base.flex().items_center().justify_center().p_6().child(
                    div()
                        .id(GUIDE_ID)
                        .flex()
                        .flex_col()
                        .gap_3()
                        .max_w(px(560.))
                        .p_6()
                        .rounded_lg()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.sidebar)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .size_9()
                                        .flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .justify_center()
                                        .rounded_full()
                                        .bg(theme.warning.opacity(0.15))
                                        .text_color(theme.warning)
                                        .child(style::icon(IconName::TriangleAlert).size_5()),
                                )
                                .child(
                                    div()
                                        .text_xl()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(guide.title),
                                ),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(guide.body),
                        )
                        .children(guide.cli_message.map(|message| {
                            div()
                                .id("cli-message")
                                .p_2()
                                .rounded_md()
                                .border_1()
                                .border_color(theme.danger)
                                .text_color(theme.danger)
                                .text_sm()
                                .child(message)
                                .test_support()
                        }))
                        .child({
                            let command = guide.command;
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .pl_3()
                                .pr_1()
                                .py_1()
                                .rounded_md()
                                .bg(theme.muted)
                                .child(
                                    div()
                                        .flex_1()
                                        .font_family(crate::style::mono_font())
                                        .text_sm()
                                        .child(command),
                                )
                                .child(
                                    style::tool_button(
                                        COPY_COMMAND_ID,
                                        IconName::Copy,
                                        tr("명령 복사", "Copy command"),
                                    )
                                    .small()
                                    .on_click(
                                        move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                command.to_string(),
                                            ))
                                        },
                                    ),
                                )
                        })
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .pt_1()
                                .child(
                                    Button::new(RETRY_ID)
                                        .primary()
                                        .icon(style::icon(IconName::RefreshCw))
                                        .label(tr("다시 확인", "Check again"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.check(window, cx)
                                        })),
                                )
                                .child(
                                    Button::new(DOCS_ID)
                                        .outline()
                                        .icon(style::icon(IconName::ExternalLink))
                                        .label(tr("설치 안내 문서", "Setup guide"))
                                        .on_click(|_, _, cx| cx.open_url(DOCS_URL)),
                                )
                                .child(
                                    Button::new(crate::help::SETUP_HELP_ID)
                                        .outline()
                                        .icon(style::icon(IconName::CircleQuestionMark))
                                        .label(tr("도움말", "Help"))
                                        .on_click(|_, _, cx| {
                                            crate::help::open(crate::help::Topic::Start, cx)
                                        }),
                                ),
                        )
                        .test_support(),
                )
            }
        }
    }
}
