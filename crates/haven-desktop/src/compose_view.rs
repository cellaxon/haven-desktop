//! Compose 파일로 컨테이너 묶음 올리기·내리기.
//!
//! - 올리기: 파일을 고르면 [`wslc_core::compose`]가 읽어 계획을 만들고, 대화 상자에서 서비스·
//!   네트워크·볼륨과 경고를 보여 준다. 올리기를 누르면 지금 있는 것을 확인해 필요한 단계만
//!   차례로 실행하고 단계마다 결과를 보인다. 처음 실패에서 멈춘다.
//! - 내리기: 컨테이너 목록의 프로젝트 묶음에서. 컨테이너를 멈추고 지운 뒤 프로젝트 네트워크를
//!   지운다. 볼륨(데이터)은 남긴다.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
};
use gpui_kit::*;
use wslc_core::cancel::CancelToken;
use wslc_core::compose::{self, ComposePlan, Step, StepKind};
use wslc_core::compose_exec;
use wslc_core::i18n::tr;
use wslc_core::{tr, Backend, ErrorKind, MergeSource, Stream, StreamItem};

use crate::store::{AppError, Store};
use crate::style;
use crate::ui::{self, Confirm};

pub const COMPOSE_OPEN_ID: &str = "compose-open";
pub const COMPOSE_UP_ID: &str = "compose-up";
pub const COMPOSE_CLOSE_ID: &str = "compose-close";
pub const COMPOSE_VIEW_ID: &str = "compose-view";
pub const COMPOSE_WARNINGS_ID: &str = "compose-warnings";
/// `docker compose`로 올릴 때 미리 보기와 다를 수 있다는 안내.
pub const COMPOSE_ENGINE_NOTE_ID: &str = "compose-engine-note";
/// `docker compose`가 적용하는, 권한이나 접근 범위를 넓히는 설정.
pub const COMPOSE_WIDENING_ID: &str = "compose-widening";
pub const COMPOSE_STOP_ID: &str = "compose-stop";
pub const COMPOSE_OUTPUT_ID: &str = "compose-output";

/// `docker compose` 출력에서 화면에 남기는 마지막 줄 수.
pub const NATIVE_OUTPUT_LINES: usize = 8;

pub fn compose_profile_id(profile: &str) -> ElementId {
    SharedString::from(format!("compose-profile-{profile}")).into()
}
pub const COMPOSE_RETRY_ID: &str = "compose-retry";
pub const COMPOSE_REBUILD_ID: &str = "compose-rebuild";
pub const COMPOSE_PROFILE_ERROR_ID: &str = "compose-profile-error";

pub fn compose_step_id(ix: usize) -> ElementId {
    SharedString::from(format!("compose-step-{ix}")).into()
}

/// 단계 하나의 진행 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    Running,
    Done,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState {
    /// 계획만 보여 주는 중.
    Preview,
    /// 지금 상태를 확인하는 중.
    Checking,
    Running,
    Finished,
    /// 시작도 못 했다(외부 네트워크가 없는 등).
    Refused(String),
}

pub struct ComposeView {
    store: Entity<Store>,
    pub plan: ComposePlan,
    pub state: RunState,
    pub steps: Vec<(Step, StepStatus)>,
    /// 화면의 프로필 체크 상태. 다시 읽는 동안에도 누른 대로 보인다.
    pub requested_profiles: Vec<String>,
    /// 프로필을 바꿔 파일을 다시 읽는 중(그동안 올리기와 다른 프로필을 막는다).
    pub reloading: bool,
    /// 프로필을 바꿔 다시 읽지 못한 까닭. 계획은 그대로 둔다.
    pub profile_error: Option<String>,
    /// 기다리는 단계의 지금 상태(단계 번호, 보일 글). 빌드 단계는 빌드의 마지막 줄.
    pub wait_detail: Option<(usize, String)>,
    /// `build:`가 있는 서비스의 이미지를 있어도 다시 빌드한다(`up --build`).
    pub rebuild: bool,
    /// 대화 상자를 연 창. 닫힌 뒤에 끝나면 이 창에 결과를 알린다.
    window: Option<AnyWindowHandle>,
    /// 올릴 곳: `None`이면 wslc(앱이 단계를 실행), 아니면 그 배포판의 `docker compose`.
    pub target: Option<String>,
    /// `docker compose`가 낸 마지막 줄들(받기·만들기·시작 진행).
    pub native_output: VecDeque<String>,
    /// 도는 `docker compose`를 멈추는 신호. 대화 상자를 닫아 이것이 사라져도 명령은 끝까지 간다.
    native_stop: Option<async_channel::Sender<StreamItem<String>>>,
    /// wslc 단계 실행을 멈추는 신호(도는 wslc 명령도 끝낸다).
    step_stop: Option<CancelToken>,
    /// 빌드 단계를 멈추는 신호(빌드 스트림을 끝낸다).
    build_stop: Option<async_channel::Sender<StreamItem<String>>>,
    /// 사용자가 중단했다.
    pub stopped: bool,
}

impl ComposeView {
    pub fn new(store: Entity<Store>, plan: ComposePlan) -> Self {
        Self {
            store,
            requested_profiles: plan.active_profiles.clone(),
            plan,
            state: RunState::Preview,
            steps: Vec::new(),
            reloading: false,
            profile_error: None,
            wait_detail: None,
            rebuild: false,
            window: None,
            target: None,
            native_output: VecDeque::new(),
            native_stop: None,
            step_stop: None,
            build_stop: None,
            stopped: false,
        }
    }

    /// 올릴 곳을 바꾼다(미리 보기에서만).
    pub fn set_target(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        if self.state == RunState::Preview && self.target != target {
            self.target = target;
            cx.notify();
        }
    }

    /// 배포판의 `docker compose`로 올린다. 그 엔진이 Compose 파일을 다 다루므로 앱의 단계 계획은
    /// 미리 보기에만 쓴다.
    fn start_native(&mut self, distro: String, cx: &mut Context<Self>) {
        let backend =
            match crate::engines::backend_for(Some(&distro), self.store.read(cx).backend(), cx) {
                Ok(b) => b,
                Err(err) => {
                    self.state = RunState::Refused(err.to_string());
                    cx.notify();
                    return;
                }
            };
        let mut args = vec![
            "-p".to_string(),
            self.plan.project.clone(),
            "-f".to_string(),
            self.plan.file.display().to_string(),
        ];
        for profile in &self.plan.active_profiles {
            args.extend(["--profile".to_string(), profile.clone()]);
        }
        args.extend(["up".to_string(), "-d".to_string()]);
        if self.rebuild {
            args.push("--build".to_string());
        }
        self.state = RunState::Running;
        self.stopped = false;
        self.native_output.clear();
        let (stop_tx, stop) = Stream::channel();
        self.native_stop = Some(stop_tx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let started = cx
                .background_executor()
                .spawn(async move { backend.native_compose_stream(&args) })
                .await;
            let result = match started {
                Err(err) => Err(err.to_string()),
                Ok(output) => follow_native(this.clone(), output, stop, cx).await,
            };
            let report = this
                .update(cx, |this, cx| {
                    this.native_stop = None;
                    let failure = match result {
                        Ok(()) => None,
                        Err(_) if this.stopped => Some(
                            tr(
                                "중단했습니다. 그사이 받은 이미지와 만든 컨테이너는 그대로 둡니다. 다시 올리면 남은 것을 이어서 합니다.",
                                "Stopped. Images pulled and containers created so far are kept; bring up again to finish the rest.",
                            )
                            .to_string(),
                        ),
                        Err(message) => Some(message),
                    };
                    this.state = match &failure {
                        None => RunState::Finished,
                        Some(message) => RunState::Refused(message.clone()),
                    };
                    this.store.update(cx, |s, cx| s.refresh(cx));
                    cx.notify();
                    (this.window, failure, this.plan.project.clone())
                })
                .ok();
            // 대화 상자를 닫았으면(이미지를 받느라 오래 걸린다) 결과를 알림으로.
            if let Some((Some(handle), failure, project)) = report {
                cx.update_window(handle, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    match failure {
                        None => ui::notify_success(
                            window,
                            cx,
                            tr!("{project}을(를) 모두 올렸습니다.", "{project} is up."),
                        ),
                        Some(message) => ui::notify_error(
                            window,
                            cx,
                            tr!(
                                "{project}을(를) 올리지 못했습니다",
                                "Couldn't bring up {project}"
                            ),
                            &AppError {
                                kind: ErrorKind::Cli,
                                message: message.into(),
                            },
                        ),
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// 올리기를 멈춘다. 도는 명령(docker compose, wslc 단계, 빌드)은 끝내고 남은 단계는 하지 않는다.
    /// 이미 만든 것은 되돌리지 않는다.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.native_stop.is_some() {
            self.stop_native(cx);
            return;
        }
        if let Some(stop) = self.step_stop.as_ref().filter(|s| !s.is_cancelled()) {
            stop.cancel();
            self.stopped = true;
            if let Some(build) = self.build_stop.take() {
                build
                    .try_send(StreamItem::Ended(Err(wslc_core::Error::Cancelled)))
                    .ok();
            }
            cx.notify();
        }
    }

    /// 멈출 수 있는 올리기가 도는 중인가.
    pub fn can_stop(&self) -> bool {
        self.native_stop.is_some() || self.step_stop.as_ref().is_some_and(|s| !s.is_cancelled())
    }

    /// 도는 `docker compose`를 멈춘다(프로세스를 끝낸다). 이미 만든 것은 되돌리지 않는다.
    pub fn stop_native(&mut self, cx: &mut Context<Self>) {
        if let Some(stop) = self.native_stop.take() {
            self.stopped = true;
            stop.try_send(StreamItem::Ended(Err(wslc_core::Error::Cli {
                code: None,
                message: String::new(),
            })))
            .ok();
            cx.notify();
        }
    }

    /// 지금 있는 네트워크·볼륨·컨테이너를 확인하고 필요한 단계를 차례로 실행한다. 대화 상자를 닫아도
    /// 끝까지 실행하고(반쯤 올라간 채로 두지 않도록), 그때는 결과를 알림으로 보인다.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.state != RunState::Preview || self.reloading {
            return;
        }
        if let Some(distro) = crate::engines::effective(self.target.as_deref(), cx) {
            self.start_native(distro, cx);
            return;
        }
        self.state = RunState::Checking;
        self.stopped = false;
        let stop = CancelToken::new();
        self.step_stop = Some(stop.clone());
        cx.notify();
        let backend = self.store.read(cx).backend();
        let plan = self.plan.clone();
        let options = compose::UpOptions {
            rebuild: self.rebuild,
        };
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let b = backend.clone();
            let steps = cx
                .background_executor()
                .spawn(async move {
                    compose_exec::existing(b.as_ref())
                        .and_then(|e| compose::up_steps(&plan, &e, options).map_err(|e| e.0))
                })
                .await;
            let steps = match steps {
                Ok(steps) => steps,
                Err(message) => {
                    this.update(cx, |this, cx| {
                        this.state = RunState::Refused(message);
                        cx.notify();
                    });
                    return;
                }
            };
            let count = steps.len();
            this.update(cx, |this, cx| {
                    this.steps = steps
                        .into_iter()
                        .map(|s| {
                            let status = if s.kind == StepKind::Skip {
                                StepStatus::Done
                            } else {
                                StepStatus::Pending
                            };
                            (s, status)
                        })
                        .collect();
                    this.state = RunState::Running;
                    cx.notify();
                });
            run_steps(this.clone(), backend, stop, count, cx).await;
            let report = this
                .update(cx, |this, cx| {
                    this.step_stop = None;
                    this.state = RunState::Finished;
                    this.wait_detail = None;
                    this.store.update(cx, |s, cx| s.refresh(cx));
                    cx.notify();
                    (this.window, this.succeeded(), this.plan.project.clone())
                });
            // 대화 상자가 닫혔으면 결과를 알림으로.
            if let (Some(handle), succeeded, project) = report {
                cx.update_window(handle, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    if succeeded {
                        ui::notify_success(
                            window,
                            cx,
                            tr!("{project}을(를) 모두 올렸습니다.", "{project} is up."),
                        );
                    } else {
                        ui::notify_warning(
                            window,
                            cx,
                            tr!(
                                "{project}을(를) 다 올리지 못했습니다",
                                "{project} isn't fully up"
                            ),
                            tr(
                                "실패한 단계에서 멈췄습니다. 고친 뒤 Compose 파일로 다시 올리면 이미 된 것은 건너뜁니다.",
                                "Stopped at the failed step. Fix it and bring up again from the Compose file; finished parts are skipped.",
                            ),
                        );
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// 미리 보기에서 프로필을 켜거나 끈다. 파일을 그 프로필로 다시 읽는다. 읽는 동안은 다른 프로필과
    /// 올리기를 막고, 읽지 못하면 계획과 체크를 되돌리고 까닭을 보인다.
    pub fn set_profile(&mut self, profile: &str, on: bool, cx: &mut Context<Self>) {
        if self.state != RunState::Preview || self.reloading {
            return;
        }
        self.requested_profiles.retain(|p| p != profile);
        if on {
            self.requested_profiles.push(profile.to_string());
        }
        self.reloading = true;
        self.profile_error = None;
        cx.notify();
        let options = compose::LoadOptions {
            profiles: Some(self.requested_profiles.clone()),
            full_restart: crate::shell::full_restart(cx),
        };
        let file = self.plan.file.clone();
        cx.spawn(async move |this, cx| {
            let plan = cx
                .background_executor()
                .spawn(async move {
                    let env: HashMap<String, String> = std::env::vars().collect();
                    compose::load_with(&file, &env, &options)
                })
                .await;
            this.update(cx, |this, cx| {
                this.reloading = false;
                match plan {
                    Ok(plan) => this.plan = plan,
                    Err(err) => this.profile_error = Some(err.0),
                }
                this.requested_profiles = this.plan.active_profiles.clone();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 실패했거나 거부된 뒤 다시 시도한다. 이미 된 것은 지금 상태를 다시 확인해 건너뛴다.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        let failed = matches!(self.state, RunState::Refused(_))
            || (self.state == RunState::Finished && !self.succeeded());
        if failed {
            // 다시 빌드가 이미 끝났으면 다시 하지 않는다(만든 것을 또 지우지 않게).
            if self
                .steps
                .iter()
                .any(|(s, status)| s.kind == StepKind::Build && *status == StepStatus::Done)
            {
                self.rebuild = false;
            }
            self.state = RunState::Preview;
            self.steps.clear();
            self.start(cx);
        }
    }

    fn push_native_output(&mut self, lines: Vec<String>) {
        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            if self.native_output.len() == NATIVE_OUTPUT_LINES {
                self.native_output.pop_front();
            }
            self.native_output.push_back(line);
        }
    }

    pub fn succeeded(&self) -> bool {
        self.state == RunState::Finished && self.steps.iter().all(|(_, s)| *s == StepStatus::Done)
    }
}

/// `docker compose` 출력을 끝까지 따라가며 마지막 줄들을 화면에 옮긴다. `stop`에 끝이 오면 멈춘다
/// (스트림을 버려 프로세스를 끝낸다). 대화 상자가 닫혀 화면이 없어도 끝까지 따라간다(버리면 중간에
/// 끝나므로).
async fn follow_native(
    this: WeakEntity<ComposeView>,
    output: Stream<String>,
    stop: Stream<String>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let stream = Stream::merge(vec![
        MergeSource {
            stream: output,
            map: None,
            optional: false,
        },
        MergeSource {
            stream: stop,
            map: None,
            optional: false,
        },
    ]);
    while let Some(first) = stream.next().await {
        // 이미 와 있는 줄은 모아 한 번에 옮긴다(받기 진행 줄이 몰려온다).
        let mut lines = Vec::new();
        let mut end = None;
        let mut next = Some(first);
        while let Some(item) = next.take() {
            match item {
                StreamItem::Item(line) => lines.push(line),
                StreamItem::Ended(result) => {
                    end = Some(result);
                    break;
                }
            }
            if lines.len() < 500 {
                next = stream.try_next();
            }
        }
        this.update(cx, |this, cx| {
            this.push_native_output(lines);
            cx.notify();
        })
        .ok();
        if let Some(result) = end {
            return result.map_err(|e| e.to_string());
        }
    }
    Err(tr(
        "docker compose의 출력이 끊겼습니다.",
        "Lost the output of docker compose.",
    )
    .to_string())
}

/// 단계를 하나씩 실행하며 상태를 화면에 옮긴다. 처음 실패나 중단에서 멈춘다. 판단(기다리기, 빌드
/// 결과)은 [`compose_exec`]의 것을 쓰고(실제 wslc 점검 도구와 같은 규칙), 여기서는 기다리는 방법
/// (타이머)과 화면에 옮기는 일만 한다.
async fn run_steps(
    this: Entity<ComposeView>,
    backend: Arc<dyn Backend>,
    stop: CancelToken,
    count: usize,
    cx: &mut AsyncApp,
) {
    for ix in 0..count {
        if stop.is_cancelled() {
            break;
        }
        // 실행 중에 단계 목록이 바뀌었으면(창을 닫고 다시 계획 등) 남은 단계를 하지 않는다.
        let step = this.update(cx, |this, cx| {
            let (step, status) = this.steps.get_mut(ix)?;
            if *status != StepStatus::Pending {
                return None;
            }
            *status = StepStatus::Running;
            cx.notify();
            Some(step.clone())
        });
        let Some(step) = step else { continue };
        let result: Result<(), String> = match step.kind {
            // 기다리기는 wslc 명령이 아니다. 목록을 읽으며 조건을 본다.
            StepKind::WaitHealthy | StepKind::WaitCompleted => {
                wait_step(&this, ix, &backend, &step, &stop, cx).await
            }
            StepKind::Build => build_step(&this, ix, &backend, &step, &stop, cx).await,
            _ => {
                let (b, token) = (backend.clone(), stop.clone());
                cx.background_executor()
                    .spawn(async move {
                        wslc_core::cancel::scope(&token, || {
                            compose_exec::command_step(b.as_ref(), &step)
                        })
                    })
                    .await
            }
        };
        let result = match result {
            Err(_) if stop.is_cancelled() => Err(compose_exec::stopped_text()),
            result => result,
        };
        let failed = result.is_err();
        this.update(cx, |this, cx| {
            this.wait_detail = None;
            if let Some((_, status)) = this.steps.get_mut(ix) {
                *status = match result {
                    Ok(()) => StepStatus::Done,
                    Err(err) => StepStatus::Failed(err),
                };
            }
            cx.notify();
        });
        if failed {
            break;
        }
    }
}

/// 기다리기 단계: 간격마다 목록을 한 번 읽어 [`compose_exec::WaitPoll`]에 묻는다.
async fn wait_step(
    this: &Entity<ComposeView>,
    ix: usize,
    backend: &Arc<dyn Backend>,
    step: &Step,
    stop: &CancelToken,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let Some(mut wait) = compose_exec::WaitPoll::new(step) else {
        return Err(compose_exec::step_label(step));
    };
    let started = std::time::Instant::now();
    loop {
        let b = backend.clone();
        let list = cx
            .background_executor()
            .spawn(async move { b.list_containers() })
            .await;
        match wait.check(list, started.elapsed()) {
            compose_exec::WaitStatus::Ready => return Ok(()),
            compose_exec::WaitStatus::Failed(message) => return Err(message),
            compose_exec::WaitStatus::Waiting(detail) => {
                this.update(cx, |this, cx| {
                    this.wait_detail = Some((ix, detail));
                    cx.notify();
                });
            }
        }
        cx.background_executor()
            .timer(compose_exec::WAIT_POLL)
            .await;
        if stop.is_cancelled() {
            return Err(compose_exec::stopped_text());
        }
    }
}

/// 빌드 단계: 그 서비스의 빌드 양식으로 빌드하며 마지막 줄을 단계 옆에 보인다. 중단하면 스트림을
/// 버려 빌드를 끝낸다.
async fn build_step(
    this: &Entity<ComposeView>,
    ix: usize,
    backend: &Arc<dyn Backend>,
    step: &Step,
    stop: &CancelToken,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let form = this.update(cx, |this, _| compose_exec::build_form(&this.plan, step))?;
    let b = backend.clone();
    let stream = cx
        .background_executor()
        .spawn(async move { b.build(&form) })
        .await
        .map_err(|e| e.to_string())?;
    // 중단 신호가 오면 끝나도록 함께 기다린다.
    let (stop_tx, stop_rx) = Stream::channel();
    this.update(cx, |this, _| this.build_stop = Some(stop_tx));
    let stream = Stream::merge(vec![
        MergeSource {
            stream,
            map: None,
            optional: false,
        },
        MergeSource {
            stream: stop_rx,
            map: None,
            optional: false,
        },
    ]);
    let mut last = String::new();
    let result = loop {
        if stop.is_cancelled() {
            break Err(compose_exec::stopped_text());
        }
        match stream.next().await {
            Some(StreamItem::Item(line)) => {
                if let Some(detail) = compose_exec::build_detail(&line) {
                    last = line;
                    this.update(cx, |this, cx| {
                        this.wait_detail = Some((ix, detail));
                        cx.notify();
                    });
                }
            }
            Some(StreamItem::Ended(result)) => {
                break result.map_err(|e| compose_exec::build_failure(&e, &last))
            }
            None => break Ok(()),
        }
    };
    this.update(cx, |this, _| this.build_stop = None);
    result
}

impl Render for ComposeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let plan = &self.plan;
        let target = crate::engines::effective(self.target.as_deref(), cx);
        let native = target.is_some();

        let services = div()
            .flex()
            .flex_col()
            .gap_1()
            .children(plan.services.iter().map(|s| {
                // 언제 시작하는지: 기다리는 조건(정상·끝남)이 있으면 그것을, 아니면 순서만.
                let waits: Vec<String> = s
                    .waits
                    .iter()
                    .map(|(dep, wait)| match wait {
                        compose::Wait::Healthy => {
                            tr!(
                                "{dep} 서비스가 정상(healthy)이 된 뒤",
                                "after {dep} is healthy"
                            )
                        }
                        compose::Wait::Completed => {
                            tr!(
                                "{dep} 서비스가 성공적으로 끝난 뒤",
                                "after {dep} finishes successfully"
                            )
                        }
                    })
                    .chain(
                        s.depends_on
                            .iter()
                            .filter(|d| !s.waits.iter().any(|(w, _)| w == *d))
                            .map(|dep| tr!("{dep} 다음", "after {dep}")),
                    )
                    .collect();
                let when =
                    (!waits.is_empty()).then(|| tr!("시작: {}", "Starts {}", waits.join(", ")));
                let profile = (!s.profiles.is_empty())
                    .then(|| tr!("프로필 {}", "profile {}", s.profiles.join(", ")));
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(style::icon(IconName::Container).small().text_color(muted))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(s.service.clone()),
                            )
                            .child(style::mono(s.image.clone()).text_xs().text_color(muted))
                            .children(s.build.is_some().then(|| {
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_xs()
                                    .text_color(muted)
                                    .child(tr("빌드", "build"))
                            }))
                            .children((!s.ports.is_empty()).then(|| {
                                div().text_xs().text_color(muted).child(s.ports.join(", "))
                            }))
                            .children(profile.map(|p| {
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_xs()
                                    .text_color(muted)
                                    .child(p)
                            })),
                    )
                    .children(when.map(|w| div().pl(px(22.)).text_xs().text_color(muted).child(w)))
            }));
        // 남이 준 파일일 수 있으므로 어떤 Windows 폴더가 열리고 무엇을 허용하는지 미리 보인다.
        // (설명, 경로). 설명은 보통 글꼴, 경로만 고정폭으로 그린다.
        let exposure: Vec<(String, Option<String>)> = plan
            .services
            .iter()
            .flat_map(|s| {
                let binds = if native { &s.docker_binds } else { &s.binds };
                binds
                    .iter()
                    .map(move |b| {
                        let label = if native && b.starts_with(['/', '~']) {
                            tr!("{} · 배포판 폴더", "{} · distribution folder", s.service)
                        } else {
                            tr!("{} · Windows 폴더", "{} · Windows folder", s.service)
                        };
                        (label, Some(b.clone()))
                    })
                    .chain(s.build.iter().map(move |b| {
                        (
                            tr!(
                                "{} · 빌드 폴더 (빌드에 보냄)",
                                "{} · build context (sent to the build)",
                                s.service
                            ),
                            Some(b.context.clone()),
                        )
                    }))
                    .chain(
                        s.notes
                            .iter()
                            .map(move |n| (format!("{} · {n}", s.service), None)),
                    )
            })
            .collect();
        let exposure = (!exposure.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .text_xs()
                .text_color(muted)
                .child(div().font_weight(FontWeight::MEDIUM).child(if native {
                    tr(
                        "컨테이너·빌드와 공유하는 경로",
                        "Paths shared with containers and builds",
                    )
                } else {
                    tr(
                        "컨테이너·빌드와 공유하는 Windows 경로",
                        "Windows paths shared with containers and builds",
                    )
                }))
                .children(exposure.into_iter().map(|(label, path)| {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x_2()
                        .child(label)
                        .children(path.map(|p| style::mono_wrap(p).text_xs()))
                }))
        });
        let resources = {
            let nets: Vec<_> = plan.networks.iter().map(|n| n.name.clone()).collect();
            let vols: Vec<_> = plan.volumes.iter().map(|v| v.name.clone()).collect();
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .text_xs()
                .text_color(muted)
                .children(
                    (!nets.is_empty())
                        .then(|| tr!("네트워크: {}", "Networks: {}", nets.join(", "))),
                )
                .children((!vols.is_empty()).then(|| {
                    tr!(
                        "볼륨: {} (Compose를 내려도 남습니다)",
                        "Volumes: {} (kept when the project is taken down)",
                        vols.join(", ")
                    )
                }))
        };
        // 프로필: 미리 보기에서만 고를 수 있다.
        let preview = self.state == RunState::Preview;
        // 다시 빌드: build가 있는 서비스가 있을 때만. 없는 이미지는 이 선택과 상관없이 빌드한다.
        let rebuild = plan.services.iter().any(|s| s.build.is_some()).then(|| {
            Checkbox::new(COMPOSE_REBUILD_ID)
                .checked(self.rebuild)
                .disabled(!preview)
                .label(tr(
                    "이미지 다시 빌드 (있어도 새로 빌드하고 그 서비스의 컨테이너를 다시 만듭니다)",
                    "Rebuild images and recreate their containers",
                ))
                .on_click(cx.listener(|this, value: &bool, _, cx| {
                    this.rebuild = *value;
                    cx.notify();
                }))
        });
        let profiles = (!plan.profiles.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .text_xs()
                .child(
                    div()
                        .text_color(muted)
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr(
                            "프로필 (켜면 그 프로필의 서비스도 올립니다)",
                            "Profiles (select to include their services)",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_3()
                        .children(plan.profiles.iter().map(|(name, services)| {
                            let on = self.requested_profiles.contains(name);
                            let profile = name.clone();
                            Checkbox::new(compose_profile_id(name))
                                .checked(on)
                                .disabled(!preview || self.reloading)
                                .label(format!("{name} ({})", services.join(", ")))
                                .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                    this.set_profile(&profile, *value, cx)
                                }))
                        })),
                )
                .children(self.profile_error.clone().map(|e| {
                    div()
                        .id(COMPOSE_PROFILE_ERROR_ID)
                        .text_color(theme.danger)
                        .child(tr!(
                            "그 프로필로 읽지 못해 되돌렸습니다: {e}",
                            "Couldn't use that profile, so it was turned back: {e}"
                        ))
                        .test_support()
                }))
        });
        // `docker compose`는 파일을 직접 읽어 앱이 모르는 설정도 적용한다. 그 사실과, 권한이나 범위를
        // 넓히는 설정을 맨 위에 따로 보인다(남이 준 파일일 수 있다).
        let engine_note = target.as_ref().map(|distro| {
            div()
                .id(COMPOSE_ENGINE_NOTE_ID)
                .text_xs()
                .text_color(muted)
                .child(tr!(
                    "{distro} 배포판의 docker compose가 이 파일 전체를 직접 읽어 적용합니다. 이 미리 보기는 Haven Desktop이 읽은 것이라, 여기에 보이지 않는 설정도 적용될 수 있습니다.",
                    "The {distro} distribution's docker compose reads and applies this whole file itself. This preview is Haven Desktop's own reading, so settings not shown here can apply too."
                ))
                .test_support()
        });
        let widening = (native && !plan.docker.widening.is_empty()).then(|| {
            div()
                .id(COMPOSE_WIDENING_ID)
                .flex()
                .flex_col()
                .gap_0p5()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.danger)
                .text_xs()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_color(theme.danger)
                        .font_weight(FontWeight::MEDIUM)
                        .child(style::icon(IconName::TriangleAlert).small())
                        .child(tr!(
                            "권한이나 접근 범위를 넓히는 설정 ({})",
                            "Settings that widen privileges or access ({})",
                            plan.docker.widening.len()
                        )),
                )
                .child(div().text_color(muted).child(tr(
                    "Docker Compose가 모두 적용합니다. 믿을 수 있는 파일인지 확인하세요.",
                    "Docker Compose applies all of these. Make sure you trust this file.",
                )))
                .children(plan.docker.widening.iter().map(|w| div().child(w.clone())))
                .test_support()
        });
        // 앱이 올릴 때(wslc)는 빠지는 설정을, `docker compose`로 올릴 때는 그쪽에서 맞는 알림을.
        let notices = if native {
            &plan.docker.warnings
        } else {
            &plan.warnings
        };
        let warnings = (!notices.is_empty()).then(|| {
            div()
                .id(COMPOSE_WARNINGS_ID)
                .flex()
                .flex_col()
                .gap_0p5()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.warning)
                .text_xs()
                .text_color(theme.warning)
                .children(notices.iter().map(|w| div().child(w.clone())))
                .test_support()
        });

        let progress = (!self.steps.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .text_sm()
                .children(self.steps.iter().enumerate().map(|(ix, (step, status))| {
                    let (mark, color) = match status {
                        StepStatus::Pending => ("·", muted),
                        StepStatus::Running => ("…", theme.info),
                        StepStatus::Done => ("✓", theme.success),
                        StepStatus::Failed(_) => ("✕", theme.danger),
                    };
                    div()
                        .id(compose_step_id(ix))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(div().w(px(14.)).text_color(color).child(mark))
                                .child(compose_exec::step_label(step))
                                .children(
                                    self.wait_detail.as_ref().filter(|(i, _)| *i == ix).map(
                                        |(_, d)| div().text_color(muted).child(format!("({d})")),
                                    ),
                                ),
                        )
                        .children(match status {
                            StepStatus::Failed(message) => Some(
                                div()
                                    .pl(px(22.))
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(message.clone()),
                            ),
                            _ => None,
                        })
                        .test_support()
                }))
        });

        let summary = match &self.state {
            RunState::Preview => None,
            RunState::Checking => Some((
                tr("지금 있는 것을 확인하는 중…", "Checking what already exists…").to_string(),
                muted,
            )),
            RunState::Running if target.is_some() => Some((
                tr(
                    "docker compose로 올리는 중… (이미지를 받느라 오래 걸릴 수 있습니다)",
                    "Bringing up with docker compose… (pulling images can take a while)",
                )
                .to_string(),
                theme.info,
            )),
            RunState::Running => Some((tr("올리는 중…", "Bringing up…").to_string(), theme.info)),
            RunState::Finished if self.succeeded() => Some((
                tr("모두 올렸습니다.", "Everything is up.").to_string(),
                theme.success,
            )),
            RunState::Finished if self.stopped => Some((
                tr(
                    "중단했습니다. 그사이 만든 것은 그대로 둡니다. 다시 올리면 이미 된 것은 건너뜁니다.",
                    "Stopped. What was created so far is kept; bring up again and finished parts are skipped.",
                )
                .to_string(),
                theme.warning,
            )),
            RunState::Finished => Some((
                tr(
                    "실패한 단계에서 멈췄습니다. 고친 뒤 다시 올리면 이미 된 것은 건너뜁니다.",
                    "Stopped at the failed step. Fix it and bring up again; finished parts are skipped.",
                )
                .to_string(),
                theme.danger,
            )),
            RunState::Refused(message) => Some((message.clone(), theme.danger)),
        };

        // 올릴 곳(Docker를 켰을 때, 미리 보기에서만 바꿀 수 있다).
        let picker = if self.state == RunState::Preview {
            let view = cx.entity().downgrade();
            crate::engines::picker(
                "compose",
                target.as_deref(),
                std::rc::Rc::new(move |pick, _, cx| {
                    view.update(cx, |v, cx| v.set_target(pick, cx)).ok();
                }),
                cx,
            )
        } else {
            None
        };

        div()
            .id(COMPOSE_VIEW_ID)
            .flex()
            .flex_col()
            .gap_3()
            // 내용만 스크롤하고 아래 단추는 늘 보인다(알림이 길어도 올리기를 찾을 수 있게).
            .child(
                div()
                    .id("compose-body")
                    .flex()
                    .flex_col()
                    .gap_3()
                    .max_h(px(460.))
                    .overflow_y_scroll()
                    .child({
                        // 파일은 폴더 이름과 파일 이름만 보인다(전체 경로는 마우스를 올리면). 긴 전체 경로는
                        // 끝이 잘려 정작 파일 이름이 안 보인다. 공유되는 Windows 경로는 아래에 전체를 둔다.
                        let full = plan.file.display().to_string();
                        div()
                            .id("compose-file")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(theme.muted)
                            .border_1()
                            .border_color(theme.border)
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(full.clone())
                                    .build(window, cx)
                            })
                            .child(
                                style::mono(short_file(&plan.file))
                                    .text_xs()
                                    .text_color(muted),
                            )
                    })
                    .children(picker)
                    .children(engine_note)
                    .children(widening)
                    .children(profiles)
                    .children(warnings)
                    .child(services)
                    .children(exposure)
                    .child(resources)
                    .children(rebuild)
                    .children(progress)
                    .children(
                        summary.map(|(text, color)| div().text_sm().text_color(color).child(text)),
                    )
                    .children((!self.native_output.is_empty()).then(|| {
                        div()
                            .id(COMPOSE_OUTPUT_ID)
                            .flex()
                            .flex_col()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(theme.muted)
                            .border_1()
                            .border_color(theme.border)
                            .font_family(style::mono_font())
                            .text_xs()
                            .text_color(muted)
                            .children(self.native_output.iter().map(|line| {
                                div()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(crate::container_logs::display_text(line))
                            }))
                            .test_support()
                    })),
            )
            .child({
                // 버튼을 화면 안에 두어 상태가 바뀔 때마다 함께 다시 그린다.
                let retryable = matches!(self.state, RunState::Refused(_))
                    || (self.state == RunState::Finished && !self.succeeded());
                let busy = matches!(self.state, RunState::Checking | RunState::Running);
                let close = Button::new(COMPOSE_CLOSE_ID)
                    .outline()
                    // 시작하기 전에는 다른 대화 상자처럼 "취소", 시작한 뒤에는 되돌리는 것이 아니므로 "닫기".
                    .label(if self.state == RunState::Preview {
                        tr("취소", "Cancel")
                    } else {
                        tr("닫기", "Close")
                    })
                    .on_click(|_, window, cx| window.close_dialog(cx));
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(close)
                    .children(self.can_stop().then(|| {
                        Button::new(COMPOSE_STOP_ID)
                            .outline()
                            .icon(style::icon(IconName::CircleStop))
                            .label(tr("중단", "Stop"))
                            .tooltip(tr(
                                "올리기를 멈춥니다. 그사이 만든 것은 지우지 않습니다",
                                "Stops bringing up. What has been created so far is kept",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                    }))
                    .child(if retryable {
                        Button::new(COMPOSE_RETRY_ID)
                            .primary()
                            .icon(style::icon(IconName::RefreshCw))
                            .label(tr("다시 시도", "Try again"))
                            .on_click(cx.listener(|this, _, _, cx| this.retry(cx)))
                    } else {
                        Button::new(COMPOSE_UP_ID)
                            .primary()
                            .icon(style::icon(IconName::Play))
                            .label(tr("올리기", "Bring up"))
                            .loading(busy || self.reloading)
                            .disabled(self.state != RunState::Preview || self.reloading)
                            .on_click(cx.listener(|this, _, _, cx| this.start(cx)))
                    })
            })
            .test_support()
    }
}

/// 파일을 골라 Compose 대화 상자를 연다.
pub fn pick_and_open(store: Entity<Store>, window: &mut Window, cx: &mut App) {
    let paths = crate::file_prompt::paths(
        cx,
        PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Compose 파일 선택", "Choose a Compose file").into()),
        },
    );
    window
        .spawn(cx, async move |cx| {
            if let Some(paths) = paths.await {
                if let Some(path) = paths.into_iter().next() {
                    cx.update(|window, cx| open_file(store, path, window, cx))
                        .ok();
                }
            }
        })
        .detach();
}

/// Compose 파일을 읽어 대화 상자를 연다. 읽지 못하면 이유를 알린다.
pub fn open_file(store: Entity<Store>, path: PathBuf, window: &mut Window, cx: &mut App) {
    // 실행 중인 서비스(프로젝트, 서비스). 다시 올릴 때 그 서비스의 프로필을 켜 둔다. 한 번 돌고 끝난
    // 것(벤치마크 등)은 넣지 않는다. 다시 돌지 않도록.
    let running: Vec<(String, String)> = store
        .read(cx)
        .containers
        .iter()
        .filter(|c| c.is_running())
        .filter_map(|c| {
            let labels = c.labels_map();
            Some((
                crate::engines::name(labels.get(compose::LABEL_PROJECT)?).to_string(),
                labels.get(compose::LABEL_SERVICE)?.clone(),
            ))
        })
        .collect();
    let full_restart = crate::shell::full_restart(cx);
    window
        .spawn(cx, async move |cx| {
            let file = path.clone();
            let plan = cx
                .background_executor()
                .spawn(async move {
                    let env: HashMap<String, String> = std::env::vars().collect();
                    let options = compose::LoadOptions {
                        profiles: None,
                        full_restart,
                    };
                    let plan = compose::load_with(&file, &env, &options)?;
                    let mut active = plan.active_profiles.clone();
                    let before = active.len();
                    active.extend(
                        plan.profiles
                            .iter()
                            .filter(|(name, services)| {
                                !plan.active_profiles.contains(name)
                                    && services.iter().any(|s| {
                                        running
                                            .iter()
                                            .any(|(p, svc)| *p == plan.project && svc == s)
                                    })
                            })
                            .map(|(name, _)| name.clone()),
                    );
                    if active.len() == before {
                        return Ok(plan);
                    }
                    // 미리 켜기는 덤이다. 그 프로필로 읽지 못하면 기본 계획으로 연다.
                    let options = compose::LoadOptions {
                        profiles: Some(active),
                        ..options
                    };
                    Ok::<_, compose::ComposeError>(
                        compose::load_with(&file, &env, &options).unwrap_or(plan),
                    )
                })
                .await;
            cx.update(|window, cx| match plan {
                Ok(plan) => open_dialog(store, plan, window, cx),
                Err(err) => ui::notify_error(
                    window,
                    cx,
                    tr(
                        "Compose 파일을 쓸 수 없습니다",
                        "Can't use this Compose file",
                    ),
                    &AppError {
                        kind: ErrorKind::Cli,
                        message: err.0.into(),
                    },
                ),
            })
            .ok();
        })
        .detach();
}

fn open_dialog(store: Entity<Store>, plan: ComposePlan, window: &mut Window, cx: &mut App) {
    let title = tr!(
        "Compose로 올리기: {}",
        "Bring up with Compose: {}",
        plan.project
    );
    let handle = window.window_handle();
    let running_in = store
        .read(cx)
        .containers
        .iter()
        .filter_map(|c| c.labels_map().get(compose::LABEL_PROJECT).cloned())
        .find(|label| {
            wslc_core::engine::distro_of(label).is_some()
                && crate::engines::name(label) == plan.project
        })
        .and_then(|label| crate::engines::effective(wslc_core::engine::distro_of(&label), cx));
    let view = cx.new(|_| {
        let mut view = ComposeView::new(store, plan);
        view.window = Some(handle);
        view.target = running_in;
        view
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let _ = cx;
        dialog
            .title(crate::ui::dialog_title(title.clone()))
            .w(px(680.))
            // 닫기와 주 버튼은 화면 안의 맨 아래 줄에 함께 둔다(주 버튼이 상태에 따라 바뀐다).
            .child(view.clone())
    });
}

/// 프로젝트를 다시 시작할 때 store.busy에 넣는 열쇠(헤더 버튼을 잠그는 데 쓴다).
pub fn restart_busy_key(project: &str) -> String {
    format!("compose-restart:{project}")
}

/// 프로젝트를 다시 시작한다: 기대는 서비스부터 하나씩 `restart`(멈춘 것도 시작한다). 코드 0으로
/// 끝난 것(마이그레이션 같은 한 번 도는 서비스)은 다시 돌리지 않는다. healthy 조건은 기다리지 않는다
/// (순서만). 하나가 실패해도 계속하고 모아 알린다. 도는 동안 같은 프로젝트를 또 누를 수 없다.
pub fn restart(store: Entity<Store>, project: String, window: &mut Window, cx: &mut App) {
    let key = restart_busy_key(&project);
    let started = store.update(cx, |s, cx| {
        let started = s.busy.insert(key.clone());
        cx.notify();
        started
    });
    if !started {
        return;
    }
    let backend = store.read(cx).backend();
    window
        .spawn(cx, async move |cx| {
            let p = project.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let containers: Vec<compose::DownContainer> = backend
                        .list_containers()
                        .map_err(|e| e.to_string())?
                        .iter()
                        .filter(|c| {
                            c.labels_map()
                                .get(compose::LABEL_PROJECT)
                                .map(String::as_str)
                                == Some(p.as_str())
                        })
                        .filter(|c| c.is_running() || compose::exit_code(&c.status) != Some(0))
                        .map(compose::DownContainer::from_container)
                        .collect();
                    let errors: Vec<String> = compose::restart_steps(&containers)
                        .into_iter()
                        .filter_map(|step| {
                            backend
                                .compose_step(&step.args)
                                .err()
                                .map(|e| format!("{}: {e}", compose_exec::step_label(&step)))
                        })
                        .collect();
                    if errors.is_empty() {
                        Ok(())
                    } else {
                        Err(errors.join("\n"))
                    }
                })
                .await;
            cx.update(|window, cx| {
                store.update(cx, |s, cx| {
                    s.busy.remove(&key);
                    s.refresh(cx);
                });
                let project = crate::engines::titled(&project);
                match result {
                    Ok(()) => ui::notify_success(
                        window,
                        cx,
                        tr!("{project}을(를) 다시 시작했습니다.", "Restarted {project}."),
                    ),
                    Err(message) => ui::notify_error(
                        window,
                        cx,
                        tr!(
                            "{project}을(를) 다 다시 시작하지 못했습니다",
                            "Couldn't fully restart {project}"
                        ),
                        &AppError {
                            kind: ErrorKind::Cli,
                            message: message.into(),
                        },
                    ),
                }
            })
            .ok();
        })
        .detach();
}

/// 프로젝트를 내린다: 확인을 받은 뒤 컨테이너를 멈추고 지우고, 프로젝트 네트워크를 지운다.
pub fn confirm_down(store: Entity<Store>, project: String, window: &mut Window, cx: &mut App) {
    use wslc_core::compose::LABEL_PROJECT;
    // 확인 문구에 쓸 개수만 지금 목록에서 센다. 실제로 내릴 것은 실행할 때 다시 읽는다.
    let count = store
        .read(cx)
        .containers
        .iter()
        .filter(|c| c.labels_map().get(LABEL_PROJECT).map(String::as_str) == Some(project.as_str()))
        .count();
    let shown = crate::engines::titled(&project);
    // Docker 엔진의 docker compose down --volumes는 파일에 적은 이름 있는 볼륨까지 지운다.
    let volume_option = if wslc_core::engine::distro_of(&project).is_some() {
        tr(
            "볼륨도 함께 지우기: Compose 파일에 적은 이름 있는 볼륨과 익명 볼륨(데이터가 지워집니다)",
            "Also remove volumes: named volumes declared in the Compose file and anonymous ones (their data is deleted)",
        )
    } else {
        tr(
            "컨테이너가 만든 익명 볼륨도 함께 지우기",
            "Also remove anonymous volumes the containers created",
        )
    };
    ui::confirm(
        window,
        cx,
        Confirm::danger(
            tr!("{shown} 내리기", "Take down {shown}"),
            tr!(
                "컨테이너 {count}개를 멈추고 지운 뒤 이 프로젝트의 네트워크를 지웁니다. 볼륨(데이터)은 남깁니다.",
                "Stops and removes {count} containers, then removes this project's networks. Volumes (data) are kept."
            ),
            tr("내리기", "Take down"),
        )
        // 기본은 남긴다(Compose와 같게).
        .with_option(volume_option),
        move |remove_volumes, window, cx| {
            down(store.clone(), project.clone(), remove_volumes, window, cx)
        },
    );
}

fn down(
    store: Entity<Store>,
    project: String,
    remove_volumes: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let backend = store.read(cx).backend();
    let docker = wslc_core::engine::distro_of(&project).is_some();
    let shown = crate::engines::titled(&project);
    window
        .spawn(cx, async move |cx| {
            let p = project.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut args = vec!["-p".to_string(), p.clone(), "down".to_string()];
                    if remove_volumes {
                        args.push("--volumes".to_string());
                    }
                    // `-p <프로젝트>`의 프로젝트 이름에서 엔진 표시를 뗀다.
                    let mut plain = args.clone();
                    if let Some(project) = plain.get_mut(1) {
                        *project = crate::engines::name(&p).to_string();
                    }
                    // Docker 엔진의 프로젝트는 그 엔진의 docker compose가 라벨로 찾아 내린다.
                    // docker compose가 받지 않는 이름(대문자 등, 다른 도구가 붙인 라벨)이면 아래의
                    // 하나씩 내리기로 한다.
                    if docker && wslc_core::docker::allowed_compose(&plain) {
                        return backend
                            .native_compose(&args)
                            .map(drop)
                            .map_err(|e| e.to_string());
                    }
                    // 확인 창을 연 사이에 바뀌었을 수 있으므로 지금 목록으로 정한다.
                    compose_exec::down_blocking(backend.as_ref(), &p, remove_volumes)
                })
                .await;
            cx.update(|window, cx| {
                store.update(cx, |s, cx| s.refresh(cx));
                match result {
                    Ok(()) => ui::notify_success(
                        window,
                        cx,
                        tr!("{shown}을(를) 내렸습니다.", "Took down {shown}."),
                    ),
                    Err(message) => ui::notify_error(
                        window,
                        cx,
                        tr!(
                            "{shown}을(를) 다 내리지 못했습니다",
                            "Couldn't fully take down {shown}"
                        ),
                        &AppError {
                            kind: ErrorKind::Cli,
                            message: message.into(),
                        },
                    ),
                }
            })
            .ok();
        })
        .detach();
}

/// Compose 파일을 짧게: `…\폴더\파일`. 폴더가 없으면 파일 이름만.
fn short_file(file: &std::path::Path) -> String {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.display().to_string());
    match file
        .parent()
        .and_then(|p| p.file_name())
        .map(|p| p.to_string_lossy().into_owned())
    {
        Some(dir) => format!("…{sep}{dir}{sep}{name}", sep = std::path::MAIN_SEPARATOR),
        None => name,
    }
}

#[cfg(test)]
mod short_file_tests {
    use super::short_file;

    #[::core::prelude::v1::test]
    fn compose_file_is_shown_with_its_folder_only() {
        let sep = std::path::MAIN_SEPARATOR;
        let file = std::path::Path::new("projects")
            .join("shop")
            .join("compose.yaml");
        assert_eq!(short_file(&file), format!("…{sep}shop{sep}compose.yaml"));
        assert_eq!(
            short_file(std::path::Path::new("compose.yaml")),
            "compose.yaml"
        );
    }
}
