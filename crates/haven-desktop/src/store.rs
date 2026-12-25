//! 화면들이 함께 쓰는 wslc 상태.
//!
//! 목록은 이 엔티티 하나가 들고 있고, 화면은 이것을 관찰한다. `wslc events`를 구독해
//! 바뀐 것이 있으면 목록을 다시 읽는다. 구독이 끊기면 설정한 주기로 다시 읽다가
//! 잠시 뒤 재연결을 시도한다.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{Context, EventEmitter, SharedString, Subscription, Task};
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::{
    diag, Backend, Container, ContainerDetail, ContainerStats, ErrorKind, LogLine, Stream,
    StreamItem,
};

/// 터미널의 기본 셸. 대부분의 이미지(알파인 포함)에 있다.
pub const DEFAULT_SHELL: &str = "/bin/sh";

/// 자원 사용량을 다시 읽는 주기.
pub const STATS_INTERVAL: Duration = Duration::from_secs(3);
/// 컨테이너마다 보관하는 자원 사용량 기록 수(주기 3초면 3분).
pub const STATS_HISTORY: usize = 60;

/// 자원 사용량 한 번.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatsSample {
    pub cpu_percent: f32,
    pub mem_bytes: u64,
    pub mem_percent: f32,
}

/// 이벤트가 몰려올 때 목록을 한 번만 다시 읽도록 기다리는 시간.
pub const DEBOUNCE: Duration = Duration::from_millis(250);
/// 구독이 끊긴 뒤 이만큼 주기 갱신을 하고 재연결을 시도한다.
pub const RECONNECT_AFTER_POLLS: u32 = 6;
/// 실시간으로 이어져 있어도 이 주기로 목록을 다시 읽는다. 이벤트는 바뀐 때만 오므로, 그대로면
/// `Up 5 seconds` 같은 상대 시각 문구가 다음 이벤트까지 굳는다.
pub const FRESHEN_INTERVAL: Duration = Duration::from_secs(60);

/// 예상 밖 종료를 모아 한 번에 알리는 시간과, 같은 컨테이너를 다시 알리기까지의 시간.
pub const CRASH_BATCH: Duration = Duration::from_secs(2);
pub const CRASH_COOLDOWN: Duration = Duration::from_secs(10 * 60);

/// 활동 기록을 파일에 쓰기 전에 모으는 시간(한꺼번에 오는 이벤트를 한 번에 쓴다).
const ACTIVITY_SAVE_DELAY: Duration = Duration::from_secs(2);

/// 지금 Unix 시각(초).
fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

use std::path::PathBuf;
use wslc_core::activity::Activity;

/// 화면에 보여 줄 오류. 원본 오류는 `Clone`이 아니어서 필요한 것만 옮긴다.
#[derive(Debug, Clone, PartialEq)]
pub struct AppError {
    pub kind: ErrorKind,
    /// CLI 문구 그대로, 또는 앱이 만든 문구.
    pub message: SharedString,
}

impl AppError {
    /// 오류 종류별 안내. CLI 오류는 문구 자체가 안내이므로 덧붙이지 않는다.
    pub fn hint(&self) -> Option<&'static str> {
        match self.kind {
            ErrorKind::Cli => None,
            ErrorKind::NotInstalled => Some(tr(
                "WSL을 최신 버전으로 업데이트한 뒤 앱을 다시 시작하세요.",
                "Update WSL to the latest version, then restart the app.",
            )),
            ErrorKind::Spawn => Some(tr(
                "보안 프로그램이 wslc 실행을 막고 있지 않은지 확인하세요.",
                "Check that security software isn't blocking wslc.",
            )),
            ErrorKind::Timeout => Some(tr(
                "wslc 세션이 응답하지 않습니다. 잠시 뒤 새로 고침을 눌러 다시 시도하세요.",
                "The wslc session isn't responding. Wait a moment, then click Refresh to try again.",
            )),
            ErrorKind::Parse => Some(tr(
                "wslc 버전이 바뀌어 출력 형식이 달라졌을 수 있습니다. 진단 로그를 확인하세요.",
                "The wslc output format may have changed with a new version. Check the diagnostic log.",
            )),
            ErrorKind::Cancelled => None,
        }
    }
}

impl From<wslc_core::Error> for AppError {
    fn from(err: wslc_core::Error) -> Self {
        Self {
            kind: err.kind(),
            message: err.to_string().into(),
        }
    }
}

/// 실시간 갱신 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    Connecting,
    /// `wslc events` 구독 중.
    Connected,
    /// 구독이 끊겨 주기적으로 다시 읽는 중.
    Polling,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StoreEvent {
    /// 사용자 동작이 실패했다. 화면은 알림으로 보여 준다.
    ActionFailed {
        action: SharedString,
        error: AppError,
    },
    /// 되돌릴 수 없는 동작(삭제, 정리)이 끝났다. 화면은 결과를 알린다.
    ActionSucceeded { message: SharedString },
    /// 파일 전송 기록에 남은 동작(이미지 tar 저장·불러오기·가져오기)이 끝났다. 알림에서 그 전송을
    /// 볼 수 있다. `saved`는 저장한 파일(폴더 열기).
    TransferDone {
        message: SharedString,
        transfer: u64,
        saved: Option<std::path::PathBuf>,
    },
    /// 파일 전송 기록에 남은 동작이 실패했다.
    TransferFailed {
        action: SharedString,
        error: AppError,
        transfer: u64,
    },
    /// 상태 검사가 비정상으로 바뀐 컨테이너(이름). 화면은 경고로 알린다.
    BecameUnhealthy { names: Vec<String> },
    /// 컨테이너가 예상 밖으로 끝났다(오류 코드, 강제 종료). 잠시 모아 한 번에 보낸다. 같은
    /// 컨테이너는 [`CRASH_COOLDOWN`] 동안 다시 알리지 않는다(재시작 반복이 알림을 쏟지 않게).
    /// 문구는 활동 기록과 같다.
    Crashed { texts: Vec<String> },
}

/// 새 목록에서 비정상인데 이전 목록에서는 비정상이 아니던(또는 없던) 컨테이너 이름.
fn newly_unhealthy(before: &[Container], after: &[Container]) -> Vec<String> {
    use wslc_core::ContainerHealth::Unhealthy;
    after
        .iter()
        .filter(|c| c.health() == Some(Unhealthy))
        .filter(|c| {
            !before
                .iter()
                .any(|b| b.id == c.id && b.health() == Some(Unhealthy))
        })
        .map(|c| crate::engines::titled(&c.names))
        .collect()
}

pub struct Store {
    backend: Arc<dyn Backend>,
    pub containers: Vec<Container>,
    /// 목록을 읽는 중.
    pub loading: bool,
    /// 첫 목록 읽기가 끝났다(성공이든 실패든). 그 전에는 빈 목록을 "없음"으로 보여 주지 않는다.
    pub loaded: bool,
    /// 목록 읽기가 한 번이라도 성공했다. 상태 검사 알림의 기준이 된다.
    health_baseline: bool,
    /// 컨테이너 목록이 실제로 바뀔 때마다 오른다. 화면은 이것이 그대로면 표를 다시 만들지
    /// 않는다(자원 사용량만 바뀐 알림이 3초마다 오기 때문).
    pub containers_version: u64,
    /// 마지막 목록 읽기 실패. 성공하면 지워진다.
    pub load_error: Option<AppError>,
    /// 동작이 진행 중인 컨테이너 ID.
    pub busy: BTreeSet<String>,
    /// 중지된 컨테이너 정리가 진행 중.
    pub pruning: bool,
    pub live: Live,
    /// 컨테이너별 변경 번호. 그 컨테이너의 이벤트를 받을 때마다 오른다.
    /// 상세 패널처럼 한 컨테이너만 보는 화면이 다시 읽을 때를 정하는 데 쓴다.
    revisions: HashMap<String, u64>,
    poll_interval: Duration,
    refresh_again: bool,
    refresh_scheduled: bool,
    _live_task: Option<Task<()>>,
    _freshen_task: Option<Task<()>>,
    /// 실행 중인 컨테이너의 마지막 자원 사용량.
    pub stats: HashMap<String, ContainerStats>,
    /// 컨테이너별 자원 사용량 기록(오래된 것부터).
    pub stats_history: HashMap<String, VecDeque<StatsSample>>,
    /// 자원 사용량을 읽을지. 보는 화면이 없을 때는 꺼서 프로세스를 띄우지 않는다.
    stats_enabled: bool,
    _stats_task: Option<Task<()>>,
    /// 이미지 관련 이벤트(이미지 받기·삭제, 컨테이너 생성·삭제)를 받은 횟수.
    /// 이미지 목록([`crate::resource_store::ResourceStore`])이 다시 읽을 때를 정하는 데 쓴다.
    pub image_activity: u64,
    /// 볼륨 이벤트를 받은 횟수.
    pub volume_activity: u64,
    /// 네트워크 이벤트를 받은 횟수.
    pub network_activity: u64,
    /// 터미널에서 띄울 셸(컨테이너 안의 경로).
    pub terminal_shell: String,
    /// 활동 기록(오래된 것부터, 최근 [`wslc_core::activity::MAX_ENTRIES`]개).
    pub activity: VecDeque<Activity>,
    /// 활동 기록이 바뀔 때마다 오른다.
    pub activity_version: u64,
    /// 활동 기록 파일. 없으면(테스트) 메모리에만 둔다.
    activity_path: Option<PathBuf>,
    activity_save_scheduled: bool,
    /// 아직 파일에 쓰지 않은 바뀜이 있다.
    activity_dirty: bool,
    /// 저장할 때마다 오르는 번호.
    activity_generation: u64,
    /// 활동 기록 저장의 순서를 지킨다(저장 번호와 짝).
    activity_gate: std::sync::Arc<wslc_core::jsonl_log::SaveGate>,
    activity_tracker: wslc_core::activity::Tracker,
    /// 활동 화면을 마지막으로 본 뒤 기록된 문제 수(되풀이로 합쳐진 것도 하나씩 센다).
    /// 시각으로 견주면 합쳐진 줄·같은 초의 문제를 놓쳐서 따로 센다.
    unseen_problems: usize,
    /// 모아 두는 예상 밖 종료 문구와 컨테이너별 마지막 알림 시각.
    pending_crashes: Vec<String>,
    crash_notified: HashMap<String, i64>,
    /// 실시간 연결이 끊긴 시각(다시 이어지면 끊김 줄에 쓴다).
    disconnected_at: Option<i64>,
    _quit: Option<Subscription>,
}

impl EventEmitter<StoreEvent> for Store {}

impl Store {
    pub fn new(backend: Arc<dyn Backend>, poll_interval: Duration, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            backend,
            containers: Vec::new(),
            loading: false,
            loaded: false,
            health_baseline: false,
            containers_version: 0,
            load_error: None,
            busy: BTreeSet::new(),
            pruning: false,
            live: Live::Connecting,
            revisions: HashMap::new(),
            poll_interval,
            refresh_again: false,
            refresh_scheduled: false,
            _live_task: None,
            _freshen_task: None,
            stats: HashMap::new(),
            stats_history: HashMap::new(),
            stats_enabled: true,
            _stats_task: None,
            image_activity: 0,
            volume_activity: 0,
            network_activity: 0,
            terminal_shell: DEFAULT_SHELL.into(),
            activity: VecDeque::new(),
            activity_version: 0,
            activity_path: None,
            activity_save_scheduled: false,
            activity_dirty: false,
            activity_generation: 0,
            activity_gate: Default::default(),
            activity_tracker: Default::default(),
            unseen_problems: 0,
            pending_crashes: Vec::new(),
            crash_notified: HashMap::new(),
            disconnected_at: None,
            _quit: None,
        };
        // 끝날 때 아직 쓰지 않은 활동을 마저 쓴다(모아 쓰는 2초 사이의 것을 잃지 않게).
        this._quit = Some(cx.on_app_quit(|this, _| {
            let save = this.take_activity_save();
            async move {
                if let Some(save) = save {
                    save();
                }
            }
        }));
        this.refresh(cx);
        this.start_live_updates(cx);
        this.start_freshening(cx);
        this.start_stats_polling(cx);
        this
    }

    pub fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    /// 활동 기록 파일을 정하고 지난 기록을 읽는다. 앱을 시작할 때 한 번 부른다. 지난 기록이
    /// 있으면 앱이 꺼져 있던 사이를 끊김으로 남긴다(그 사이의 이벤트는 다시 받을 수 없다).
    /// 파일을 읽지 못하면(잠김 등) 덮어쓰지 않도록 이번에는 파일에 쓰지 않는다.
    pub fn set_activity_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let mut loaded = match wslc_core::activity::load(&path) {
            Ok(loaded) => loaded,
            Err(err) => {
                diag::warn(&format!("활동 기록을 읽지 못해 이번에는 쓰지 않음: {err}"));
                return;
            }
        };
        if let Some(last) = loaded.back().map(|a| a.time) {
            wslc_core::activity::push(&mut loaded, Activity::gap(last, now_secs()));
        }
        // 읽기 전에 받은 것은 뒤에 붙인다(이미 세었다). 지난번에 있던 문제는 세지 않는다.
        for activity in self.activity.drain(..) {
            wslc_core::activity::push(&mut loaded, activity);
        }
        self.activity = loaded;
        self.activity_path = Some(path);
        self.activity_version += 1;
        self.save_activity_soon(cx);
        cx.notify();
    }

    /// 활동 화면을 봤다. 그때까지의 문제는 사이드바에 세지 않는다.
    pub fn mark_activity_seen(&mut self, cx: &mut Context<Self>) {
        if self.unseen_problems > 0 {
            self.unseen_problems = 0;
            cx.notify();
        }
    }

    /// 활동 화면을 마지막으로 본 뒤 생긴 문제 수.
    pub fn unseen_problems(&self) -> usize {
        self.unseen_problems
    }

    /// 활동 기록을 모두 지운다(파일도 비운다).
    pub fn clear_activity(&mut self, cx: &mut Context<Self>) {
        self.activity.clear();
        self.unseen_problems = 0;
        self.activity_version += 1;
        self.save_activity_soon(cx);
        cx.notify();
    }

    /// 이벤트 하나를 기록한다(기록할 것이 아니면 무시).
    fn record_event(&mut self, event: &wslc_core::Event, cx: &mut Context<Self>) {
        if let Some(activity) = self.activity_tracker.record(event, now_secs()) {
            // 비정상 전환은 목록 비교(BecameUnhealthy)가 따로 알린다. 메모리 부족은 뒤따르는
            // 137 종료가 알린다(두 번 알리지 않게).
            use wslc_core::activity::ActivityKind;
            if activity.is_problem()
                && !matches!(
                    activity.kind,
                    ActivityKind::Unhealthy | ActivityKind::OutOfMemory
                )
            {
                self.queue_crash(&activity, cx);
            }
            self.record_activity(activity, cx);
        }
    }

    /// 예상 밖 종료를 모은다. 같은 컨테이너는 한동안 다시 알리지 않고, 잠시 모아 한 번에 보낸다
    /// (WSL이 멈춰 모두 한꺼번에 끝나는 경우).
    fn queue_crash(&mut self, activity: &Activity, cx: &mut Context<Self>) {
        let now = now_secs();
        let last = self.crash_notified.get(&activity.subject).copied();
        if last.is_some_and(|t| now - t < CRASH_COOLDOWN.as_secs() as i64) {
            return;
        }
        self.crash_notified.insert(activity.subject.clone(), now);
        self.pending_crashes
            .push(crate::activity_view::describe(activity));
        if self.pending_crashes.len() > 1 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CRASH_BATCH).await;
            this.update(cx, |this, cx| {
                let texts = std::mem::take(&mut this.pending_crashes);
                if !texts.is_empty() {
                    cx.emit(StoreEvent::Crashed { texts });
                }
            })
            .ok();
        })
        .detach();
    }

    /// 활동을 하나 더한다(되풀이는 합친다). 파일에는 잠시 모았다가 한 번에 쓴다.
    pub fn record_activity(&mut self, activity: Activity, cx: &mut Context<Self>) {
        if activity.is_problem() {
            self.unseen_problems += 1;
        }
        wslc_core::activity::push(&mut self.activity, activity);
        self.activity_version += 1;
        self.save_activity_soon(cx);
        cx.notify();
    }

    /// 지금 내용을 파일에 쓸 차례를 잡는다. 쓰기는 모두 이 길로만 하고, 저장마다 번호를 매겨
    /// 늦게 끝난 옛 저장이 새 내용을 덮지 못하게 한다.
    fn save_activity_soon(&mut self, cx: &mut Context<Self>) {
        self.activity_dirty = true;
        if self.activity_path.is_none() || self.activity_save_scheduled {
            return;
        }
        self.activity_save_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ACTIVITY_SAVE_DELAY).await;
            let Ok(Some(save)) = this.update(cx, |this, _| {
                this.activity_save_scheduled = false;
                this.take_activity_save()
            }) else {
                return;
            };
            cx.background_executor().spawn(async move { save() }).await;
        })
        .detach();
    }

    /// 쓸 것이 있으면 저장 작업을 만든다(번호를 올린다).
    fn take_activity_save(&mut self) -> Option<impl FnOnce() + Send + 'static> {
        if !self.activity_dirty {
            return None;
        }
        let path = self.activity_path.clone()?;
        self.activity_dirty = false;
        self.activity_generation += 1;
        let (entries, generation) = (self.activity.clone(), self.activity_generation);
        let gate = self.activity_gate.clone();
        Some(move || {
            if let Err(err) = wslc_core::activity::save(&path, &entries, generation, &gate) {
                diag::warn(&format!("활동 기록 저장 실패: {err}"));
            }
        })
    }
    /// 다음 주기 갱신부터 쓰인다.
    pub fn set_poll_interval(&mut self, interval: Duration, cx: &mut Context<Self>) {
        if self.poll_interval != interval {
            self.poll_interval = interval;
            cx.notify();
        }
    }

    /// 함께 보는 엔진이 바뀌었다. 실시간 연결을 새로 맺고 모든 목록을 다시 읽는다.
    pub fn engines_changed(&mut self, cx: &mut Context<Self>) {
        self.start_live_updates(cx);
        self.refresh(cx);
        self.touch_resources(cx);
    }

    /// 이미지·볼륨·네트워크 목록을 다시 읽게 한다(각 [`crate::resource_store::ResourceStore`]가 본다).
    fn touch_resources(&mut self, cx: &mut Context<Self>) {
        self.image_activity += 1;
        self.volume_activity += 1;
        self.network_activity += 1;
        cx.notify();
    }

    /// 목록을 다시 읽는다. 읽는 중에 다시 불리면 끝난 뒤 한 번 더 읽는다.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.refresh_again = true;
            return;
        }
        self.loading = true;
        cx.notify();

        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.list_containers() })
                .await;
            this.update(cx, |this, cx| {
                this.loading = false;
                this.loaded = true;
                match result {
                    Ok(containers) => {
                        // 처음 성공한 읽기에서 이미 비정상인 것은 목록의 빨간 표시로 충분하다.
                        // 그 뒤로 비정상이 된 것만 알린다. 첫 읽기가 실패해 빈 목록이었어도
                        // 기준은 성공한 읽기로 잡아, 이미 비정상인 것을 한꺼번에 알리지 않는다.
                        let newly = if this.health_baseline {
                            newly_unhealthy(&this.containers, &containers)
                        } else {
                            Vec::new()
                        };
                        this.health_baseline = true;
                        if this.containers != containers {
                            this.containers = containers;
                            this.containers_version += 1;
                        }
                        if !newly.is_empty() {
                            cx.emit(StoreEvent::BecameUnhealthy { names: newly });
                        }
                        this.load_error = None;
                    }
                    Err(err) => this.load_error = Some(err.into()),
                }
                cx.notify();
                if std::mem::take(&mut this.refresh_again) {
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// 잠시 기다렸다가 한 번 다시 읽는다. 그 사이에 또 불리면 무시한다.
    fn schedule_refresh(&mut self, cx: &mut Context<Self>) {
        if self.refresh_scheduled {
            return;
        }
        self.refresh_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| {
                this.refresh_scheduled = false;
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    fn set_live(&mut self, live: Live, cx: &mut Context<Self>) {
        if self.live != live {
            self.live = live;
            cx.notify();
        }
    }

    /// 이벤트 구독 → 끊기면 주기 갱신 → 재연결을 반복한다. Store가 사라지면 함께 끝난다.
    /// 컨테이너 목록은 실시간 연결 중에만 [`FRESHEN_INTERVAL`]마다 다시 읽는다(주기 갱신 중에는
    /// 그쪽이 읽는다). 이미지·볼륨·네트워크는 이벤트가 빠지거나 끊긴 사이에 바뀐 것도 사이드바
    /// 개수에 맞도록 연결 상태와 상관없이 같은 간격으로 다시 읽게 한다.
    fn start_freshening(&mut self, cx: &mut Context<Self>) {
        self._freshen_task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(FRESHEN_INTERVAL).await;
            let alive = this.update(cx, |this, cx| {
                if this.live == Live::Connected {
                    this.refresh(cx);
                }
                this.touch_resources(cx);
            });
            if alive.is_err() {
                return;
            }
        }));
    }

    fn start_live_updates(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        self._live_task = Some(cx.spawn(async move |this, cx| {
            let mut first = true;
            loop {
                if this
                    .update(cx, |this, cx| this.set_live(Live::Connecting, cx))
                    .is_err()
                {
                    return;
                }
                let subscribe = backend.clone();
                let stream = cx
                    .background_executor()
                    .spawn(async move { subscribe.events() })
                    .await;
                match stream {
                    Ok(stream) => {
                        let connected = this.update(cx, |this, cx| {
                            this.set_live(Live::Connected, cx);
                            // 끊겨 있던 사이의 변화를 맞춘다. 첫 연결은 생성 시 이미 읽었다.
                            if !first {
                                this.refresh(cx);
                                this.touch_resources(cx);
                                // 그 사이의 활동은 기록에 없다고 남긴다.
                                let now = now_secs();
                                let since = this.disconnected_at.take().unwrap_or(now);
                                this.record_activity(Activity::gap(since, now), cx);
                            }
                        });
                        if connected.is_err() {
                            return;
                        }
                        while let Some(item) = stream.next().await {
                            match item {
                                StreamItem::Item(event) => {
                                    let containers = event.affects_container_list();
                                    let images = event.affects_images();
                                    let volumes = event.affects_volumes();
                                    let networks = event.affects_networks();
                                    // 활동 기록은 모든 이벤트를 본다(기록할 것만 남긴다).
                                    if this
                                        .update(cx, |this, cx| {
                                            this.record_event(&event, cx);
                                            if containers && !this.same_health(&event) {
                                                *this
                                                    .revisions
                                                    .entry(event.actor.id.clone())
                                                    .or_default() += 1;
                                                this.schedule_refresh(cx);
                                            }
                                            if images {
                                                this.image_activity += 1;
                                            }
                                            if volumes {
                                                this.volume_activity += 1;
                                            }
                                            if networks {
                                                this.network_activity += 1;
                                            }
                                            if images || volumes || networks {
                                                cx.notify();
                                            }
                                        })
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                                StreamItem::Ended(end) => {
                                    if let Err(err) = end {
                                        diag::warn(&format!("events 구독 끊김: {err}"));
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    Err(err) => diag::warn(&format!("events 구독 실패: {err}")),
                }
                first = false;

                if this
                    .update(cx, |this, cx| {
                        this.disconnected_at.get_or_insert_with(now_secs);
                        this.set_live(Live::Polling, cx)
                    })
                    .is_err()
                {
                    return;
                }
                for _ in 0..RECONNECT_AFTER_POLLS {
                    // 설정에서 바꾼 주기가 바로 쓰이도록 매번 읽는다.
                    let Ok(poll) = this.read_with(cx, |this, _| this.poll_interval) else {
                        return;
                    };
                    cx.background_executor().timer(poll).await;
                    if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                        return;
                    }
                }
            }
        }));
    }

    /// 상태 검사 결과 이벤트인데 목록의 값과 같은가. Docker는 검사할 때마다 결과를 보내므로
    /// 바뀌지 않았으면 목록을 다시 읽지 않는다.
    fn same_health(&self, event: &wslc_core::Event) -> bool {
        let Some(value) = event.action.strip_prefix("health_status:") else {
            return false;
        };
        self.container(&event.actor.id)
            .is_some_and(|c| c.health_status == value.trim())
    }

    pub fn container(&self, id: &str) -> Option<&Container> {
        self.containers.iter().find(|c| c.id == id)
    }

    /// 컨테이너의 변경 번호. 이벤트를 받은 적이 없으면 0.
    pub fn revision(&self, id: &str) -> u64 {
        self.revisions.get(id).copied().unwrap_or(0)
    }

    pub fn display_name(&self, id: &str) -> String {
        self.container(id)
            .map(|c| crate::engines::titled(&c.names))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| crate::engines::name(id).chars().take(12).collect())
    }

    /// 여러 컨테이너에 같은 동작을 한다. 이미 다른 동작이 진행 중인 컨테이너는 건너뛴다.
    ///
    /// 컨테이너마다 따로, 동시에 실행한다. 하나가 끝날 때마다 그 컨테이너의 진행 표시를
    /// 풀고, 모두 끝나면 실패를 한 번에 알린다([`StoreEvent::ActionFailed`]). 삭제가 하나라도
    /// 성공하면 [`StoreEvent::ActionSucceeded`].
    pub fn run_action(&mut self, action: Action, ids: Vec<String>, cx: &mut Context<Self>) {
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| !self.busy.contains(id))
            .collect();
        if ids.is_empty() {
            return;
        }
        self.busy.extend(ids.iter().cloned());
        cx.notify();

        let batch = Rc::new(RefCell::new(Batch {
            action,
            remaining: ids.len(),
            succeeded: 0,
            failures: Vec::new(),
        }));
        for id in ids {
            let name = self.display_name(&id);
            let backend = self.backend.clone();
            let batch = batch.clone();
            cx.spawn(async move |this, cx| {
                let target = id.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move { action.run(backend.as_ref(), &target) })
                    .await;
                this.update(cx, |this, cx| {
                    this.busy.remove(&id);
                    let mut batch = batch.borrow_mut();
                    match result {
                        Ok(()) => batch.succeeded += 1,
                        Err(err) => batch.failures.push((name, err.into())),
                    }
                    batch.remaining -= 1;
                    if batch.remaining == 0 {
                        for event in batch.summary() {
                            cx.emit(event);
                        }
                        this.refresh(cx);
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// 중지된 컨테이너를 모두 지운다. 결과는 CLI 출력 그대로 알린다.
    pub fn prune(&mut self, cx: &mut Context<Self>) {
        if self.pruning {
            return;
        }
        self.pruning = true;
        cx.notify();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.prune_containers() })
                .await;
            this.update(cx, |this, cx| {
                this.pruning = false;
                match result {
                    Ok(output) => cx.emit(StoreEvent::ActionSucceeded {
                        message: if output.is_empty() {
                            tr(
                                "중지된 컨테이너를 정리했습니다.",
                                "Pruned stopped containers.",
                            )
                            .into()
                        } else {
                            output.into()
                        },
                    }),
                    Err(err) => cx.emit(StoreEvent::ActionFailed {
                        action: tr(
                            "중지된 컨테이너를 정리하지 못했습니다",
                            "Couldn't prune stopped containers",
                        )
                        .into(),
                        error: err.into(),
                    }),
                }
                cx.notify();
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    pub fn set_stats_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.stats_enabled != enabled {
            self.stats_enabled = enabled;
            cx.notify();
        }
    }

    /// 실행 중인 컨테이너가 있고 켜져 있을 때만 [`STATS_INTERVAL`]마다 `stats`를 읽는다.
    fn start_stats_polling(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        self._stats_task = Some(cx.spawn(async move |this, cx| {
            let mut warned = false;
            loop {
                cx.background_executor().timer(STATS_INTERVAL).await;
                let Ok(wanted) = this.read_with(cx, |store, _| {
                    store.stats_enabled && store.containers.iter().any(Container::is_running)
                }) else {
                    return;
                };
                if !wanted {
                    let cleared = this.update(cx, |store, cx| {
                        if !store.stats.is_empty() {
                            store.stats.clear();
                            cx.notify();
                        }
                    });
                    if cleared.is_err() {
                        return;
                    }
                    continue;
                }
                let backend = backend.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move { backend.stats() })
                    .await;
                let applied = this.update(cx, |store, cx| match result {
                    Ok(list) => {
                        store.apply_stats(list);
                        cx.notify();
                    }
                    Err(err) if !warned => {
                        warned = true;
                        diag::warn(&format!("stats 읽기 실패: {err}"));
                    }
                    Err(_) => {}
                });
                if applied.is_err() {
                    return;
                }
            }
        }));
    }

    fn apply_stats(&mut self, list: Vec<ContainerStats>) {
        let current: HashMap<String, ContainerStats> =
            list.into_iter().map(|s| (s.id.clone(), s)).collect();
        for (id, stats) in &current {
            let sample = StatsSample {
                cpu_percent: stats.cpu_percent().unwrap_or(0.0),
                mem_bytes: stats.mem_used_bytes().unwrap_or(0),
                mem_percent: stats.mem_percent().unwrap_or(0.0),
            };
            let history = self.stats_history.entry(id.clone()).or_default();
            if history.len() == STATS_HISTORY {
                history.pop_front();
            }
            history.push_back(sample);
        }
        // 사라진 컨테이너의 기록은 버린다. 멈춘 컨테이너의 기록은 다시 시작할 때까지 둔다.
        let known: std::collections::HashSet<&str> =
            self.containers.iter().map(|c| c.id.as_str()).collect();
        self.stats_history
            .retain(|id, _| known.contains(id.as_str()));
        self.stats = current;
    }

    /// 컨테이너 로그를 따라간다.
    pub fn logs(
        &self,
        id: String,
        tail: usize,
        cx: &mut Context<Self>,
    ) -> Task<Result<Stream<LogLine>, AppError>> {
        let backend = self.backend.clone();
        cx.background_executor()
            .spawn(async move { backend.logs(&id, tail, true).map_err(AppError::from) })
    }

    /// 같은 wslc를 쓰는 다른 저장소(이미지 등)를 만들 때 쓴다.
    pub fn backend(&self) -> Arc<dyn Backend> {
        self.backend.clone()
    }

    /// 컨테이너 상세를 읽는다.
    /// 새 콘솔 창에서 컨테이너 셸을 연다. 실패하면 [`StoreEvent::ActionFailed`].
    pub fn open_terminal(&mut self, id: String, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let shell = self.terminal_shell.clone();
        let name = self.display_name(&id);
        cx.spawn(async move |this, cx| {
            let target = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move { backend.open_terminal(&target, &shell) })
                .await;
            if let Err(err) = result {
                this.update(cx, |_, cx| {
                    cx.emit(StoreEvent::ActionFailed {
                        action: tr!(
                            "{name}의 터미널을 열지 못했습니다",
                            "Couldn't open a terminal for {name}"
                        )
                        .into(),
                        error: err.into(),
                    })
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn inspect(
        &self,
        id: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<ContainerDetail, AppError>> {
        let backend = self.backend.clone();
        cx.background_executor()
            .spawn(async move { backend.inspect_container(&id).map_err(AppError::from) })
    }
}

/// 한 번의 일괄 동작 진행 상황.
struct Batch {
    action: Action,
    remaining: usize,
    succeeded: usize,
    failures: Vec<(String, AppError)>,
}

/// 실패 알림에 이름을 몇 개까지 적을지.
const MAX_LISTED_FAILURES: usize = 5;

impl Batch {
    /// 끝났을 때 알릴 것. 실패가 여럿이면 알림 하나로 묶는다.
    fn summary(&self) -> Vec<StoreEvent> {
        let verb = self.action.verb();
        let mut events = Vec::new();
        match self.failures.as_slice() {
            [] => {}
            [(name, error)] => events.push(StoreEvent::ActionFailed {
                action: tr!(
                    "{name}을(를) {verb}하지 못했습니다",
                    "Couldn't {verb} {name}"
                )
                .into(),
                error: error.clone(),
            }),
            failures @ [(_, first), ..] => {
                let mut lines: Vec<String> = failures
                    .iter()
                    .take(MAX_LISTED_FAILURES)
                    .map(|(name, error)| format!("{name}: {}", error.message))
                    .collect();
                if failures.len() > MAX_LISTED_FAILURES {
                    lines.push(tr!(
                        "외 {}개",
                        "and {} more",
                        failures.len() - MAX_LISTED_FAILURES
                    ));
                }
                events.push(StoreEvent::ActionFailed {
                    action: tr!(
                        "컨테이너 {}개를 {verb}하지 못했습니다",
                        "Couldn't {verb} {} containers",
                        failures.len()
                    )
                    .into(),
                    error: AppError {
                        kind: first.kind,
                        message: lines.join("\n").into(),
                    },
                });
            }
        }
        if self.succeeded > 0 && matches!(self.action, Action::Remove { .. }) {
            events.push(StoreEvent::ActionSucceeded {
                message: if self.succeeded == 1 {
                    tr!(
                        "컨테이너 {}개를 삭제했습니다.",
                        "Removed {} container.",
                        self.succeeded
                    )
                } else {
                    tr!(
                        "컨테이너 {}개를 삭제했습니다.",
                        "Removed {} containers.",
                        self.succeeded
                    )
                }
                .into(),
            });
        }
        events
    }
}

/// 컨테이너에 하는 동작.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
    Kill,
    Remove { volumes: bool, force: bool },
}

impl Action {
    /// "~하지 못했습니다"에 들어갈 말.
    pub fn verb(&self) -> &'static str {
        match self {
            Action::Start => tr("시작", "start"),
            Action::Stop => tr("중지", "stop"),
            Action::Restart => tr("재시작", "restart"),
            Action::Kill => tr("강제 종료", "kill"),
            Action::Remove { .. } => tr("삭제", "remove"),
        }
    }

    fn run(&self, backend: &dyn Backend, id: &str) -> wslc_core::Result<()> {
        match *self {
            Action::Start => backend.start(id),
            Action::Stop => backend.stop(id),
            Action::Restart => backend.restart(id),
            Action::Kill => backend.kill(id),
            Action::Remove { volumes, force } => backend.remove(id, volumes, force),
        }
    }
}
