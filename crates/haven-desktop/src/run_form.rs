//! 이미지로 컨테이너를 실행하는 양식.
//!
//! 검증은 [`wslc_core::RunForm::validate`]가 한다. 틀린 칸이 있으면 대화 상자를 닫지 않고
//! 오류를 보여 주며 해당 탭으로 이동한다. 기본·자원/네트워크·고급 세 탭으로 나뉜다.
//! 처음 값을 받을 수 있어 기존 컨테이너와 같은 설정으로 다시 만들 때도 쓴다.

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputState, Textarea, TextareaState},
    ActiveTheme as _, WindowExt as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::{AdvancedForm, FormError, RestartPolicy, RunForm, RunSpec};

use crate::image_store::ImageStore;
use crate::style;

pub const RUN_IMAGE_ID: &str = "run-image";
pub const RUN_NAME_ID: &str = "run-name";
pub const RUN_COMMAND_ID: &str = "run-command";
pub const RUN_RM_ID: &str = "run-rm";
pub const RUN_ERROR_ID: &str = "run-error";
pub const RUN_SUBMIT_ID: &str = "run-submit";
pub const RUN_TAB_BASIC_ID: &str = "run-tab-basic";
pub const RUN_TAB_RESOURCES_ID: &str = "run-tab-resources";
pub const RUN_ADVANCED_ID: &str = "run-advanced";
pub const RUN_GPUS_ID: &str = "run-gpus";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunTab {
    Basic,
    Resources,
    Advanced,
}
pub const RUN_MEMORY_ID: &str = "run-memory";
pub const RUN_REPLACE_ID: &str = "run-replace";
pub const RUN_INTERACTIVE_ID: &str = "run-interactive";
pub const RUN_PORTS_ID: &str = "run-ports";
pub const RUN_ENV_ID: &str = "run-env";
pub const RUN_VOLUMES_ID: &str = "run-volumes";
const RUN_SCROLL_ID: &str = "run-form-scroll";

pub fn restart_id(policy: RestartPolicy) -> &'static str {
    match policy {
        RestartPolicy::No => "restart-no",
        RestartPolicy::Always => "restart-always",
        RestartPolicy::UnlessStopped => "restart-unless-stopped",
        RestartPolicy::OnFailure(_) => "restart-on-failure",
    }
}

pub(crate) fn restart_label(policy: RestartPolicy) -> SharedString {
    match policy {
        RestartPolicy::No => tr("안 함", "Never").into(),
        RestartPolicy::Always => tr("항상", "Always").into(),
        RestartPolicy::UnlessStopped => tr("직접 멈출 때까지", "Unless stopped").into(),
        RestartPolicy::OnFailure(0) => tr("실패했을 때", "On failure").into(),
        RestartPolicy::OnFailure(max) => {
            tr!("실패했을 때(최대 {max}번)", "On failure (up to {max})").into()
        }
    }
}

/// 고급 옵션 칸들.
pub(crate) struct AdvancedInputs {
    pub(crate) network: Entity<InputState>,
    pub(crate) network_alias: Entity<InputState>,
    pub(crate) memory: Entity<InputState>,
    pub(crate) cpus: Entity<InputState>,
    pub(crate) workdir: Entity<InputState>,
    pub(crate) user: Entity<InputState>,
    pub(crate) entrypoint: Entity<InputState>,
    pub(crate) hostname: Entity<InputState>,
    pub(crate) env_file: Entity<InputState>,
    pub(crate) labels: Entity<TextareaState>,
    pub(crate) health_cmd: Entity<InputState>,
    pub(crate) health_interval: Entity<InputState>,
    pub(crate) extra: Entity<InputState>,
}

pub struct RunFormView {
    pub(crate) image: Entity<InputState>,
    pub(crate) name: Entity<InputState>,
    pub(crate) ports: Entity<TextareaState>,
    pub(crate) volumes: Entity<TextareaState>,
    pub(crate) env: Entity<TextareaState>,
    pub(crate) command: Entity<InputState>,
    pub(crate) restart: RestartPolicy,
    /// 고를 수 있는 재시작 정책. 3.1.0 전의 wslc는 안 함과 항상만 받는다.
    restart_choices: Vec<RestartPolicy>,
    pub(crate) remove_on_exit: bool,
    pub(crate) advanced: AdvancedInputs,
    pub(crate) gpus: bool,
    pub(crate) interactive: bool,
    pub(crate) tab: RunTab,
    pub(crate) error: Option<FormError>,
    /// 양식 위에 보일 안내(다시 만들 때 옮기지 못한 것 등).
    pub(crate) notes: Vec<String>,
    /// 다시 만들기: 지금 컨테이너를 지우고 같은 이름으로 만들지. `None`이면 보이지 않는다.
    pub(crate) replace: Option<bool>,
    /// 다시 만들기: 지금 컨테이너 이름. 바꾸기를 끄고 같은 이름이면 겹친다고 알린다.
    pub(crate) original_name: Option<String>,
    scroll: ScrollHandle,
}

impl RunFormView {
    pub fn new(image: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_form(
            RunForm {
                image: image.to_string(),
                ..Default::default()
            },
            window,
            cx,
        )
    }

    /// 칸을 `initial` 값으로 채운다.
    pub fn with_form(initial: RunForm, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |placeholder: &'static str,
                     value: &str,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            let value = value.to_string();
            cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
        let area = |placeholder: &'static str,
                    value: &str,
                    window: &mut Window,
                    cx: &mut Context<Self>| {
            let value = value.to_string();
            cx.new(|cx| {
                let mut state = TextareaState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
        let a = &initial.advanced;
        let advanced = AdvancedInputs {
            network: input(
                tr(
                    "예: bridge 또는 만든 네트워크",
                    "e.g. bridge or a network you made",
                ),
                &a.network,
                window,
                cx,
            ),
            network_alias: input(
                tr("그 네트워크에서 부를 이름", "Name on that network"),
                &a.network_alias,
                window,
                cx,
            ),
            memory: input(tr("예: 512m, 2g", "e.g. 512m, 2g"), &a.memory, window, cx),
            cpus: input(tr("예: 0.5, 2", "e.g. 0.5, 2"), &a.cpus, window, cx),
            workdir: input(tr("예: /app", "e.g. /app"), &a.workdir, window, cx),
            user: input(
                tr("예: 1000:1000 또는 postgres", "e.g. 1000:1000 or postgres"),
                &a.user,
                window,
                cx,
            ),
            entrypoint: input(tr("예: /bin/sh", "e.g. /bin/sh"), &a.entrypoint, window, cx),
            hostname: input(
                tr("비우면 컨테이너 ID", "Container ID if empty"),
                &a.hostname,
                window,
                cx,
            ),
            env_file: input(
                tr("예: C:\\app\\.env", "e.g. C:\\app\\.env"),
                &a.env_file,
                window,
                cx,
            ),
            labels: area(
                tr("한 줄에 하나. 예: team=web", "One per line. e.g. team=web"),
                &a.labels,
                window,
                cx,
            ),
            health_cmd: input(
                tr(
                    "예: curl -f http://localhost/",
                    "e.g. curl -f http://localhost/",
                ),
                &a.health_cmd,
                window,
                cx,
            ),
            health_interval: input(tr("예: 30s", "e.g. 30s"), &a.health_interval, window, cx),
            extra: input(
                tr(
                    "예: --shm-size 1g --cap-add NET_ADMIN",
                    "e.g. --shm-size 1g --cap-add NET_ADMIN",
                ),
                &a.extra,
                window,
                cx,
            ),
        };
        Self {
            image: input(
                tr("예: nginx:1.27", "e.g. nginx:1.27"),
                &initial.image,
                window,
                cx,
            ),
            name: input(
                tr("비우면 자동으로 정함", "Leave empty for a random name"),
                &initial.name,
                window,
                cx,
            ),
            ports: area(
                tr("한 줄에 하나. 예: 8080:80", "One per line. e.g. 8080:80"),
                &initial.ports,
                window,
                cx,
            ),
            volumes: area(
                tr(
                    "한 줄에 하나. 예: C:\\data:/data 또는 볼륨 이름:/data:ro",
                    "One per line. e.g. C:\\data:/data or volume-name:/data:ro",
                ),
                &initial.volumes,
                window,
                cx,
            ),
            env: area(
                tr(
                    "한 줄에 하나. 예: TZ=Asia/Seoul",
                    "One per line. e.g. TZ=Asia/Seoul",
                ),
                &initial.env,
                window,
                cx,
            ),
            command: input(
                tr(
                    "비우면 이미지 기본 명령",
                    "Leave empty for the image default",
                ),
                &initial.command,
                window,
                cx,
            ),
            restart: initial.restart,
            restart_choices: restart_choices(initial.restart, crate::shell::full_restart(cx)),
            remove_on_exit: initial.remove_on_exit,
            advanced,
            gpus: a.gpus,
            interactive: a.interactive,
            tab: RunTab::Basic,
            error: None,
            notes: Vec::new(),
            replace: None,
            original_name: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Docker 엔진에서 실행하는 양식: wslc 버전과 상관없이 모든 재시작 정책을 고를 수 있다.
    pub fn for_docker(mut self) -> Self {
        self.restart_choices = restart_choices(self.restart, true);
        self
    }

    pub fn set_tab(&mut self, tab: RunTab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    pub fn form(&self, cx: &App) -> RunForm {
        let text = |state: &Entity<InputState>| state.read(cx).value().to_string();
        let area = |state: &Entity<TextareaState>| state.read(cx).value().to_string();
        let a = &self.advanced;
        RunForm {
            image: text(&self.image),
            name: text(&self.name),
            ports: area(&self.ports),
            volumes: area(&self.volumes),
            env: area(&self.env),
            restart: self.restart,
            remove_on_exit: self.remove_on_exit,
            command: text(&self.command),
            advanced: AdvancedForm {
                network: text(&a.network),
                network_alias: text(&a.network_alias),
                memory: text(&a.memory),
                cpus: text(&a.cpus),
                workdir: text(&a.workdir),
                user: text(&a.user),
                entrypoint: text(&a.entrypoint),
                hostname: text(&a.hostname),
                env_file: text(&a.env_file),
                labels: area(&a.labels),
                health_cmd: text(&a.health_cmd),
                health_interval: text(&a.health_interval),
                gpus: self.gpus,
                interactive: self.interactive,
                extra: text(&a.extra),
            },
        }
    }

    /// 검증에 성공하면 명세를 돌려준다. 실패하면 오류를 보여 주고 해당 탭으로 옮긴 뒤 `None`.
    pub fn submit(&mut self, cx: &mut Context<Self>) -> Option<RunSpec> {
        let form = self.form(cx);
        match form.validate() {
            // 다시 만들기에서 지우지 않고 같은 이름이면 wslc가 이름이 겹친다고 거부한다.
            Ok(spec)
                if self.replace == Some(false)
                    && self.original_name.as_deref() == spec.name.as_deref() =>
            {
                self.tab = RunTab::Basic;
                self.scroll.set_offset(point(px(0.), px(0.)));
                self.error = Some(FormError {
                    field: tr("컨테이너 이름", "Container name"),
                    message: tr(
                        "지금 컨테이너와 이름이 같습니다. 이름을 바꾸거나 위의 '지우고 만들기'를 켜세요.",
                        "It has the same name as the current container. Change the name or turn on the replace option above.",
                    )
                    .into(),
                });
                cx.notify();
                None
            }
            Ok(spec) => {
                self.error = None;
                Some(spec)
            }
            Err(error) => {
                self.tab = error_tab(&form, &error);
                self.scroll.set_offset(point(px(0.), px(0.)));
                self.error = Some(error);
                cx.notify();
                None
            }
        }
    }
}

/// 여러 줄 입력란은 ID를 받지 않아, 시험·자동 점검이 가리킬 수 있게 ID 붙은 틀로 감싼다.
fn labeled_area(id: &'static str, area: Textarea) -> impl IntoElement {
    div().id(id).w_full().child(area).test_support()
}

fn error_tab(form: &RunForm, error: &FormError) -> RunTab {
    if form.advanced.validate().err().as_ref() != Some(error) {
        return RunTab::Basic;
    }
    if [
        "메모리 제한",
        "Memory limit",
        "CPU 수",
        "CPUs",
        "네트워크",
        "Network",
        "네트워크 별칭",
        "Network alias",
    ]
    .contains(&error.field)
    {
        RunTab::Resources
    } else {
        RunTab::Advanced
    }
}

fn non_empty_count(values: &[&str]) -> usize {
    values.iter().filter(|v| !v.trim().is_empty()).count()
}

fn tab_label(base: &'static str, count: usize) -> String {
    if count == 0 {
        base.to_string()
    } else {
        format!("{base} ({count})")
    }
}

fn field(label: &'static str, input: impl IntoElement, muted: Hsla) -> Div {
    crate::ui::form_field(label, input, muted)
}

/// 고급 옵션의 두 칸 한 줄.
fn pair(left: Div, right: Div) -> Div {
    div()
        .flex()
        .gap_3()
        .child(left.flex_1())
        .child(right.flex_1())
}

impl RunFormView {
    fn render_basic(&self, muted: Hsla, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(replace) = self.replace {
            rows.push(
                Checkbox::new(RUN_REPLACE_ID)
                    .label(tr(
                        "지금 컨테이너를 멈추고 지운 뒤 같은 이름으로 만들기 (컨테이너 안에만 있던 파일은 사라집니다. 볼륨은 남습니다)",
                        "Stop and remove the current container, then create it with the same name (files only inside the container are lost; volumes are kept)",
                    ))
                    .checked(replace)
                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                        this.replace = Some(*value);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if !self.notes.is_empty() {
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .text_xs()
                    .text_color(muted)
                    .children(self.notes.iter().cloned())
                    .into_any_element(),
            );
        }
        rows.push(
            pair(
                field(
                    tr("이미지", "Image"),
                    Input::new(&self.image).id(RUN_IMAGE_ID),
                    muted,
                ),
                field(
                    tr("컨테이너 이름", "Container name"),
                    Input::new(&self.name).id(RUN_NAME_ID),
                    muted,
                ),
            )
            .into_any_element(),
        );
        rows.push(
            pair(
                field(
                    tr("포트 (호스트:컨테이너)", "Ports (host:container)"),
                    labeled_area(RUN_PORTS_ID, Textarea::new(&self.ports).h_16()),
                    muted,
                ),
                field(
                    tr("환경 변수 (이름=값)", "Environment variables (NAME=value)"),
                    labeled_area(RUN_ENV_ID, Textarea::new(&self.env).h_16()),
                    muted,
                ),
            )
            .into_any_element(),
        );
        rows.push(
            field(
                tr(
                    "볼륨 (원본:/컨테이너 경로)",
                    "Volumes (source:/container path)",
                ),
                labeled_area(
                    RUN_VOLUMES_ID,
                    Textarea::new(&self.volumes)
                        .h_16()
                        .font_family(style::mono_font()),
                ),
                muted,
            )
            .into_any_element(),
        );
        rows.push(
            field(
                tr("명령", "Command"),
                Input::new(&self.command)
                    .id(RUN_COMMAND_ID)
                    .font_family(style::mono_font()),
                muted,
            )
            .into_any_element(),
        );
        rows.push(
            field(
                tr("재시작 정책", "Restart policy"),
                div().flex().child(style::segmented(
                    self.restart_choices.iter().copied().map(|policy| {
                        style::segment(
                            restart_id(policy),
                            restart_label(policy),
                            self.restart == policy,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.restart = policy;
                            cx.notify();
                        }))
                    }),
                    cx,
                )),
                muted,
            )
            .into_any_element(),
        );
        rows.push(
            Checkbox::new(RUN_RM_ID)
                .label(tr(
                    "끝나면 컨테이너 삭제 (--rm)",
                    "Remove container when it exits (--rm)",
                ))
                .checked(self.remove_on_exit)
                .on_click(cx.listener(|this, value: &bool, _, cx| {
                    this.remove_on_exit = *value;
                    cx.notify();
                }))
                .into_any_element(),
        );
        rows
    }

    fn render_resources(&self, muted: Hsla, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let a = &self.advanced;
        vec![
            pair(
                field(
                    tr("네트워크", "Network"),
                    Input::new(&a.network).id("run-network"),
                    muted,
                ),
                field(
                    tr("네트워크 별칭", "Network alias"),
                    Input::new(&a.network_alias).id("run-network-alias"),
                    muted,
                ),
            )
            .into_any_element(),
            pair(
                field(
                    tr("메모리 한도", "Memory limit"),
                    Input::new(&a.memory).id(RUN_MEMORY_ID),
                    muted,
                ),
                field(
                    tr("CPU 수", "CPUs"),
                    Input::new(&a.cpus).id("run-cpus"),
                    muted,
                ),
            )
            .into_any_element(),
            Checkbox::new(RUN_GPUS_ID)
                .label(tr(
                    "GPU 모두 쓰기 (--gpus all)",
                    "Use all GPUs (--gpus all)",
                ))
                .checked(self.gpus)
                .on_click(cx.listener(|this, value: &bool, _, cx| {
                    this.gpus = *value;
                    cx.notify();
                }))
                .into_any_element(),
        ]
    }

    fn render_advanced(&self, muted: Hsla, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let a = &self.advanced;
        vec![
            pair(
                field(
                    tr("작업 폴더", "Working directory"),
                    Input::new(&a.workdir)
                        .id("run-workdir")
                        .font_family(style::mono_font()),
                    muted,
                ),
                field(
                    tr("사용자", "User"),
                    Input::new(&a.user).id("run-user"),
                    muted,
                ),
            )
            .into_any_element(),
            pair(
                field(
                    tr("진입점", "Entrypoint"),
                    Input::new(&a.entrypoint)
                        .id("run-entrypoint")
                        .font_family(style::mono_font()),
                    muted,
                ),
                field(
                    tr("호스트 이름", "Hostname"),
                    Input::new(&a.hostname).id("run-hostname"),
                    muted,
                ),
            )
            .into_any_element(),
            field(
                tr("env 파일 (Windows 경로)", "Env file (Windows path)"),
                Input::new(&a.env_file)
                    .id("run-env-file")
                    .font_family(style::mono_font()),
                muted,
            )
            .into_any_element(),
            field(
                tr("라벨 (이름=값)", "Labels (name=value)"),
                Textarea::new(&a.labels).h_12(),
                muted,
            )
            .into_any_element(),
            pair(
                field(
                    tr("상태 검사 명령", "Health check command"),
                    Input::new(&a.health_cmd)
                        .id("run-health-cmd")
                        .font_family(style::mono_font()),
                    muted,
                ),
                field(
                    tr("상태 검사 간격", "Health check interval"),
                    Input::new(&a.health_interval).id("run-health-interval"),
                    muted,
                ),
            )
            .into_any_element(),
            Checkbox::new(RUN_INTERACTIVE_ID)
                .label(tr(
                    "입력과 터미널 열어 두기 (-it, 나중에 연결해 입력할 수 있음)",
                    "Keep input and a terminal open (-it, so you can attach later)",
                ))
                .checked(self.interactive)
                .on_click(cx.listener(|this, value: &bool, _, cx| {
                    this.interactive = *value;
                    cx.notify();
                }))
                .into_any_element(),
            field(
                tr(
                    "추가 옵션 (위에 없는 wslc run 옵션)",
                    "Extra options (other wslc run options)",
                ),
                Input::new(&a.extra)
                    .id("run-extra")
                    .font_family(style::mono_font()),
                muted,
            )
            .into_any_element(),
        ]
    }
}

impl Render for RunFormView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        // 대화 상자가 창보다 커지지 않게 양식만 스크롤한다(제목과 탭, 버튼은 늘 보인다).
        let max_h = (window.viewport_size().height - px(250.)).max(px(220.));
        let adv = self.form(cx).advanced;
        let res_count =
            non_empty_count(&[&adv.network, &adv.network_alias, &adv.memory, &adv.cpus])
                + usize::from(adv.gpus);
        let adv_count = non_empty_count(&[
            &adv.workdir,
            &adv.user,
            &adv.entrypoint,
            &adv.hostname,
            &adv.env_file,
            &adv.labels,
            &adv.health_cmd,
            &adv.health_interval,
            &adv.extra,
        ]) + usize::from(adv.interactive);
        let tabs = style::segmented(
            [
                (
                    RunTab::Basic,
                    RUN_TAB_BASIC_ID,
                    tr("기본", "Basic").to_string(),
                ),
                (
                    RunTab::Resources,
                    RUN_TAB_RESOURCES_ID,
                    tab_label(tr("자원 · 네트워크", "Resources & network"), res_count),
                ),
                (
                    RunTab::Advanced,
                    RUN_ADVANCED_ID,
                    tab_label(tr("고급", "Advanced"), adv_count),
                ),
            ]
            .into_iter()
            .map(|(tab, id, label)| {
                style::segment(id, label, self.tab == tab, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
            }),
            cx,
        );
        let rows = match self.tab {
            RunTab::Basic => self.render_basic(muted, cx),
            RunTab::Resources => self.render_resources(muted, cx),
            RunTab::Advanced => self.render_advanced(muted, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(div().flex().child(tabs))
            .child(
                div()
                    .id(RUN_SCROLL_ID)
                    .max_h(max_h)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pr_2()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(rows),
            )
            // 오류는 스크롤 밖(버튼 바로 위)에 두어 어느 칸이 틀려도 보인다.
            .children(self.error.as_ref().map(|error| {
                div()
                    .id(RUN_ERROR_ID)
                    .text_color(theme.danger)
                    .child(error.to_string())
                    .test_support()
            }))
    }
}

/// 양식에 보일 재시작 정책. 처음 값(다시 만들기)은 최대 횟수까지 그대로 고를 수 있게 넣는다.
fn restart_choices(initial: RestartPolicy, full: bool) -> Vec<RestartPolicy> {
    let on_failure = match initial {
        RestartPolicy::OnFailure(_) => initial,
        _ => RestartPolicy::OnFailure(0),
    };
    [
        RestartPolicy::No,
        RestartPolicy::Always,
        RestartPolicy::UnlessStopped,
        on_failure,
    ]
    .into_iter()
    .filter(|p| full || p.is_basic() || *p == initial)
    .collect()
}

/// 실행 양식을 띄운다. 확인을 누르면 검증하고, 통과하면 컨테이너를 실행한다.
pub fn open_run_dialog(
    image: &str,
    images: Entity<ImageStore>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<RunFormView> {
    // 이미지가 Docker 엔진의 것이면 그 엔진에서 실행한다. 양식에는 접두어 없는 이름을 보인다.
    let distro = wslc_core::engine::distro_of(image).map(str::to_string);
    let form = cx.new(|cx| {
        let view = RunFormView::new(crate::engines::name(image), window, cx);
        if distro.is_some() {
            view.for_docker()
        } else {
            view
        }
    });
    let title: SharedString = match &distro {
        Some(d) => tr!(
            "컨테이너 실행 · Docker · {d}",
            "Run container · Docker · {d}"
        )
        .into(),
        None => tr("컨테이너 실행", "Run container").into(),
    };
    let on_run: OnRun = std::rc::Rc::new(move |mut spec, _, _, _, cx| {
        spec.image = crate::engines::qualify_for(distro.as_deref(), &spec.image);
        images.update(cx, |images, cx| images.run_container(spec, cx));
    });
    show_dialog_with(form.clone(), title, tr("실행", "Run"), on_run, window, cx);
    form
}

/// 실행을 누르면 할 일: (명세, 다시 만들기의 바꾸기 여부, …).
/// 실행을 누르면 할 일: (명세, 양식 값(실패하면 다시 열 때 씀), 다시 만들기의 바꾸기 여부, …).
pub(crate) type OnRun = std::rc::Rc<dyn Fn(RunSpec, RunForm, bool, &mut Window, &mut App)>;

/// 실행 양식 대화 상자. 검증을 통과하면 `on_run`을 부른다.
pub(crate) fn show_dialog_with(
    form: Entity<RunFormView>,
    title: impl Into<SharedString>,
    submit_label: &'static str,
    on_run: OnRun,
    window: &mut Window,
    cx: &mut App,
) {
    let title = title.into();
    window.open_dialog(cx, move |dialog, _, _| {
        let submit_form = form.clone();
        let on_run = on_run.clone();
        dialog
            .title(crate::ui::dialog_title(title.clone()))
            .width(px(600.))
            .child(form.clone())
            .footer(
                DialogFooter::new()
                    .child(crate::ui::footer_slot(
                        DialogClose::new().trigger(|button| button.label(tr("취소", "Cancel"))),
                    ))
                    .child(crate::ui::footer_slot(DialogAction::new().child(
                        Button::new(RUN_SUBMIT_ID).primary().label(submit_label),
                    ))),
            )
            .on_ok(
                move |_, window, cx| match submit_form.update(cx, |form, cx| form.submit(cx)) {
                    Some(spec) => {
                        let replace = submit_form.read(cx).replace == Some(true);
                        let values = submit_form.read(cx).form(cx);
                        on_run(spec, values, replace, window, cx);
                        true
                    }
                    None => false,
                },
            )
    });
}
