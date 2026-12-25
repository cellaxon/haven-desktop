//! Compose 단계 실행: 단계마다의 판단(기다리기, 빌드 결과, 지금 상태 읽기)과 블로킹 실행기.
//!
//! 판단은 입출력을 하지 않는 조각으로 두어 앱(비동기, 화면에 진행을 옮김)과 블로킹 실행기
//! ([`run_steps_blocking`], 실제 wslc 점검 도구가 쓴다)가 함께 쓴다. 그래서 점검 도구가 앱과 같은
//! 규칙을 시험한다. 다른 점은 기다리는 방법(타이머·`sleep`)과 진행을 알리는 곳뿐이다.
//!
//! 블로킹 실행기는 [`crate::cancel::scope`] 안에서 부르면 취소를 따른다.

use std::time::{Duration, Instant};

use crate::compose::{
    self, ComposePlan, DownContainer, Existing, Step, StepKind, UpOptions, Wait, WaitCheck,
    LABEL_PROJECT,
};
use crate::i18n::tr;
use crate::{Backend, BuildForm, Container, StreamItem};

/// 기다리는 단계에서 목록을 읽는 간격.
pub const WAIT_POLL: Duration = Duration::from_secs(2);
/// 목록 읽기가 잇달아 이만큼 실패하면 기다리기를 실패로 본다(세션이 깨어나는 중 등은 참는다).
const LIST_RETRIES: u32 = 3;

/// 지금 있는 네트워크·볼륨·이미지·컨테이너(블로킹). 앱의 Compose는 wslc로 올리므로 wslc 객체만
/// 견준다.
pub fn existing(backend: &dyn Backend) -> Result<Existing, String> {
    let networks = backend.list_networks().map_err(|e| e.to_string())?;
    let volumes = backend.list_volumes().map_err(|e| e.to_string())?;
    let images = backend.list_images().map_err(|e| e.to_string())?;
    let containers = backend.list_containers().map_err(|e| e.to_string())?;
    Ok(Existing {
        networks: networks.into_iter().map(|n| n.name).collect(),
        volumes: volumes.into_iter().map(|v| v.name).collect(),
        // 태그 없는(<none>) 이미지는 이름으로 찾을 수 없으니 뺀다.
        images: images
            .iter()
            .filter(|i| crate::engine::distro_of(&i.id).is_none())
            .filter(|i| !i.tag.is_empty() && i.tag != "<none>")
            .map(|i| compose::image_key(&i.reference()))
            .collect(),
        containers: containers
            .iter()
            .map(|c| {
                (
                    c.names.clone(),
                    compose::ExistingContainer::from_container(c),
                )
            })
            .collect(),
    })
}

/// 화면·오류에 쓰는 단계 이름.
pub fn step_label(step: &Step) -> String {
    let t = &step.target;
    match step.kind {
        StepKind::Build => crate::tr!("{t} 이미지 빌드", "Build the {t} image"),
        StepKind::CreateNetwork => crate::tr!("네트워크 {t} 만들기", "Create network {t}"),
        StepKind::CreateVolume => crate::tr!("볼륨 {t} 만들기", "Create volume {t}"),
        StepKind::Run => crate::tr!("{t} 시작(새로 만듦)", "Start {t} (new container)"),
        StepKind::Start => crate::tr!("{t} 시작(멈춰 있던 것)", "Start {t} (was stopped)"),
        StepKind::Skip => crate::tr!("{t} 이미 실행 중", "{t} is already running"),
        StepKind::Connect => crate::tr!(
            "{t}을(를) 네트워크에 더 연결",
            "Connect {t} to another network"
        ),
        StepKind::WaitHealthy => crate::tr!(
            "{t} 서비스가 정상(healthy)이 되기를 기다림",
            "Wait for {t} to be healthy"
        ),
        StepKind::WaitCompleted => {
            crate::tr!("{t} 서비스가 끝나기를 기다림", "Wait for {t} to finish")
        }
        StepKind::Restart => crate::tr!("{t} 다시 시작", "Restart {t}"),
        StepKind::Stop => crate::tr!("{t} 멈추기", "Stop {t}"),
        StepKind::Remove => crate::tr!("{t} 지우기", "Remove {t}"),
        StepKind::RemoveNetwork => crate::tr!("네트워크 {t} 지우기", "Remove network {t}"),
    }
}

/// 사용자가 중단해 멈춘 단계의 결과 글.
pub fn stopped_text() -> String {
    tr("중단했습니다.", "Stopped.").to_string()
}

/// 기다리기 단계의 한 번 확인 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitStatus {
    Ready,
    Failed(String),
    /// 아직. 화면에 보일 지금 상태(예: "starting, 4s").
    Waiting(String),
}

/// 기다리기 단계 하나(입출력 없음): 읽은 목록을 넣으면 다음에 할 일을 말한다. 목록 읽기 실패는
/// 잇달아 [`LIST_RETRIES`]번까지 참고, 한도를 넘으면 실패다.
#[derive(Debug, Clone)]
pub struct WaitPoll {
    container: String,
    wait: Wait,
    limit: Duration,
    list_errors: u32,
}

impl WaitPoll {
    /// 기다리기 단계면 만든다. args는 [컨테이너, 한도 초].
    pub fn new(step: &Step) -> Option<Self> {
        let wait = match step.kind {
            StepKind::WaitHealthy => Wait::Healthy,
            StepKind::WaitCompleted => Wait::Completed,
            _ => return None,
        };
        let limit = step
            .args
            .get(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(compose::wait_timeout_secs(&[]));
        Some(Self {
            container: step.args.first().cloned().unwrap_or_default(),
            wait,
            limit: Duration::from_secs(limit),
            list_errors: 0,
        })
    }

    /// 기다리기 시작부터 `elapsed`가 지난 때 읽은 목록으로 확인한다.
    pub fn check(&mut self, list: crate::Result<Vec<Container>>, elapsed: Duration) -> WaitStatus {
        let check = match list {
            Ok(list) => {
                self.list_errors = 0;
                compose::check_wait(&list, &self.container, self.wait, elapsed)
            }
            Err(err) => {
                self.list_errors += 1;
                if self.list_errors >= LIST_RETRIES {
                    WaitCheck::Failed(err.to_string())
                } else {
                    WaitCheck::NotYet(String::new())
                }
            }
        };
        let state = match check {
            WaitCheck::Ready => return WaitStatus::Ready,
            WaitCheck::Failed(message) => return WaitStatus::Failed(message),
            WaitCheck::NotYet(state) => state,
        };
        if elapsed >= self.limit {
            let (container, limit) = (&self.container, self.limit.as_secs());
            return WaitStatus::Failed(crate::tr!(
                "{container}을(를) {limit}초 동안 기다렸지만 준비되지 않았습니다.",
                "Waited {limit}s for {container}, but it wasn't ready."
            ));
        }
        let secs = elapsed.as_secs();
        WaitStatus::Waiting(if state.is_empty() {
            crate::tr!("{secs}초", "{secs}s")
        } else {
            crate::tr!("{state}, {secs}초", "{state}, {secs}s")
        })
    }
}

/// 빌드 단계가 빌드할 양식(그 서비스의 `build:`).
pub fn build_form(plan: &ComposePlan, step: &Step) -> Result<BuildForm, String> {
    plan.services
        .iter()
        .find(|s| s.service == step.target)
        .and_then(|s| s.build.clone())
        .ok_or_else(|| {
            tr(
                "빌드할 내용을 찾지 못했습니다.",
                "Couldn't find what to build.",
            )
            .into()
        })
}

/// 빌드 진행 줄 중 화면에 보일 것(빈 줄은 `None`). 너무 긴 줄은 자른다.
pub fn build_detail(line: &str) -> Option<String> {
    (!line.trim().is_empty()).then(|| line.chars().take(120).collect())
}

/// 빌드가 실패한 까닭. 빌드의 마지막 줄이 까닭을 가장 잘 말하므로 붙인다.
pub fn build_failure(err: &crate::Error, last: &str) -> String {
    if last.is_empty() {
        err.to_string()
    } else {
        format!("{err} ({last})")
    }
}

/// wslc 명령 하나로 끝나는 단계(만들기·시작·연결 등).
pub fn command_step(backend: &dyn Backend, step: &Step) -> Result<(), String> {
    backend
        .compose_step(&step.args)
        .map(drop)
        .map_err(|e| e.to_string())
}

/// 블로킹 실행기가 알리는 진행.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Started(usize),
    /// 기다리기·빌드의 지금 상태.
    Detail(usize, String),
    Finished(usize, Result<(), String>),
}

/// 단계를 차례로 실행한다(블로킹). 처음 실패에서 멈추고 실행한 단계의 결과를 돌려준다. `Skip`은
/// 바로 성공이다. [`crate::cancel::scope`] 안이면 취소를 따른다(남은 단계는 하지 않는다).
pub fn run_steps_blocking(
    backend: &dyn Backend,
    plan: &ComposePlan,
    steps: &[Step],
    poll: Duration,
    on: &mut dyn FnMut(Progress),
) -> Vec<Result<(), String>> {
    let mut results = Vec::new();
    for (ix, step) in steps.iter().enumerate() {
        if crate::cancel::requested() {
            break;
        }
        on(Progress::Started(ix));
        let result = match step.kind {
            StepKind::Skip => Ok(()),
            StepKind::WaitHealthy | StepKind::WaitCompleted => {
                wait_blocking(backend, step, ix, poll, on)
            }
            StepKind::Build => build_blocking(backend, plan, step, ix, on),
            _ => command_step(backend, step).map_err(|e| {
                if crate::cancel::requested() {
                    stopped_text()
                } else {
                    e
                }
            }),
        };
        on(Progress::Finished(ix, result.clone()));
        let failed = result.is_err();
        results.push(result);
        if failed {
            break;
        }
    }
    results
}

fn wait_blocking(
    backend: &dyn Backend,
    step: &Step,
    ix: usize,
    poll: Duration,
    on: &mut dyn FnMut(Progress),
) -> Result<(), String> {
    let Some(mut wait) = WaitPoll::new(step) else {
        return Err(step_label(step));
    };
    let started = Instant::now();
    loop {
        match wait.check(backend.list_containers(), started.elapsed()) {
            WaitStatus::Ready => return Ok(()),
            WaitStatus::Failed(message) => return Err(message),
            WaitStatus::Waiting(detail) => on(Progress::Detail(ix, detail)),
        }
        // 기다리는 동안에도 취소를 본다.
        let until = Instant::now() + poll;
        while Instant::now() < until {
            if crate::cancel::requested() {
                return Err(stopped_text());
            }
            std::thread::sleep(Duration::from_millis(50).min(poll));
        }
    }
}

fn build_blocking(
    backend: &dyn Backend,
    plan: &ComposePlan,
    step: &Step,
    ix: usize,
    on: &mut dyn FnMut(Progress),
) -> Result<(), String> {
    let form = build_form(plan, step)?;
    let stream = backend.build(&form).map_err(|e| e.to_string())?;
    let mut last = String::new();
    loop {
        // 스트림을 버리면 빌드가 끝나므로, 취소면 그냥 돌아간다.
        if crate::cancel::requested() {
            return Err(stopped_text());
        }
        match stream.try_next() {
            Some(StreamItem::Item(line)) => {
                if let Some(detail) = build_detail(&line) {
                    last = line;
                    on(Progress::Detail(ix, detail));
                }
            }
            Some(StreamItem::Ended(result)) => return result.map_err(|e| build_failure(&e, &last)),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// [`up_blocking`]의 결과: 만든 단계와, 실행한 단계(앞에서부터)의 결과.
pub type UpRun = (Vec<Step>, Vec<Result<(), String>>);

/// 계획을 지금 상태와 견주어 올린다(블로킹): 단계를 만들어 [`run_steps_blocking`]으로 실행한다.
pub fn up_blocking(
    backend: &dyn Backend,
    plan: &ComposePlan,
    options: UpOptions,
    poll: Duration,
    on: &mut dyn FnMut(Progress),
) -> Result<UpRun, String> {
    let existing = existing(backend)?;
    let steps = compose::up_steps(plan, &existing, options).map_err(|e| e.0)?;
    let results = run_steps_blocking(backend, plan, &steps, poll, on);
    Ok((steps, results))
}

/// wslc의 프로젝트를 내린다(블로킹): 지금 목록에서 그 프로젝트 라벨이 붙은 컨테이너를 기대는
/// 쪽부터 멈추고 지운 뒤, 프로젝트 라벨이 붙은 네트워크를 지운다(사용자가 만든 것은 건드리지
/// 않는다). 하나가 실패해도 나머지는 계속하고, 실패를 모아 돌려준다.
pub fn down_blocking(
    backend: &dyn Backend,
    project: &str,
    remove_volumes: bool,
) -> Result<(), String> {
    let containers: Vec<DownContainer> = backend
        .list_containers()
        .map_err(|e| e.to_string())?
        .iter()
        .filter(|c| c.labels_map().get(LABEL_PROJECT).map(String::as_str) == Some(project))
        .map(DownContainer::from_container)
        .collect();
    let networks: Vec<String> = backend
        .list_networks()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|n| {
            crate::parse_labels(&n.labels)
                .get(LABEL_PROJECT)
                .map(String::as_str)
                == Some(project)
        })
        .map(|n| n.name)
        .collect();
    let errors: Vec<String> = compose::down_steps(&containers, &networks, remove_volumes)
        .into_iter()
        .filter_map(|step| {
            command_step(backend, &step)
                .err()
                .map(|e| format!("{}: {e}", step_label(&step)))
        })
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(name: &str, state: &str, status: &str, health: &str) -> Container {
        Container {
            names: name.into(),
            state: state.into(),
            status: status.into(),
            health_status: health.into(),
            ..Default::default()
        }
    }

    fn wait_step(kind: StepKind, limit: u64) -> Step {
        Step {
            kind,
            target: "db".into(),
            args: vec!["shop-db-1".into(), limit.to_string()],
        }
    }

    #[test]
    fn waiting_reports_progress_then_ready_or_times_out() {
        let mut wait = WaitPoll::new(&wait_step(StepKind::WaitHealthy, 60)).unwrap();
        let starting = || Ok(vec![container("shop-db-1", "running", "Up", "starting")]);
        assert_eq!(
            wait.check(starting(), Duration::from_secs(4)),
            WaitStatus::Waiting(crate::tr!("starting, 4초", "starting, 4s"))
        );
        assert_eq!(
            wait.check(
                Ok(vec![container("shop-db-1", "running", "Up", "healthy")]),
                Duration::from_secs(6)
            ),
            WaitStatus::Ready
        );
        assert!(matches!(
            wait.check(starting(), Duration::from_secs(60)),
            WaitStatus::Failed(m) if m.contains("60")
        ));
        assert!(WaitPoll::new(&wait_step(StepKind::Run, 1)).is_none());
    }

    #[test]
    fn list_errors_are_tolerated_a_few_times() {
        let mut wait = WaitPoll::new(&wait_step(StepKind::WaitCompleted, 60)).unwrap();
        let fail = || {
            Err(crate::Error::Cli {
                code: None,
                message: "session waking".into(),
            })
        };
        assert!(matches!(
            wait.check(fail(), Duration::ZERO),
            WaitStatus::Waiting(_)
        ));
        assert!(matches!(
            wait.check(fail(), Duration::ZERO),
            WaitStatus::Waiting(_)
        ));
        // 사이에 한 번 읽히면 다시 센다.
        let exited = Ok(vec![container("shop-db-1", "running", "Up", "")]);
        assert!(matches!(
            wait.check(exited, Duration::ZERO),
            WaitStatus::Waiting(_)
        ));
        assert!(matches!(
            wait.check(fail(), Duration::ZERO),
            WaitStatus::Waiting(_)
        ));
        assert!(matches!(
            wait.check(fail(), Duration::ZERO),
            WaitStatus::Waiting(_)
        ));
        assert!(matches!(
            wait.check(fail(), Duration::ZERO),
            WaitStatus::Failed(m) if m == "session waking"
        ));
    }

    #[test]
    fn build_failure_names_the_last_line() {
        let err = crate::Error::Cli {
            code: Some(1),
            message: "build failed".into(),
        };
        assert_eq!(build_failure(&err, ""), "build failed");
        assert_eq!(
            build_failure(&err, "RUN apk add x: not found"),
            "build failed (RUN apk add x: not found)"
        );
        assert_eq!(build_detail("   "), None);
        assert_eq!(build_detail(&"x".repeat(200)).unwrap().len(), 120);
    }
}
