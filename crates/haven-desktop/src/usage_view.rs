//! 사용량 화면: 세션 디스크가 Windows 드라이브를 얼마나 차지하는지, 그 안에 무엇이 있는지,
//! 그리고 wslc 세션 자원 설정(디스크 한도·메모리·CPU·유휴 종료).
//!
//! 세션 디스크(`storage.vhdx`)는 쓰는 만큼 커지지만 안에서 지워도 줄지 않는다. wslc는 아직
//! 디스크 압축 기능이 없고, 직접 압축하려면 세션을 끄고 관리자 권한이 필요하며 실패하면
//! 이미지·컨테이너를 모두 잃을 수 있어 이 앱은 압축하지 않는다. 대신 되찾을 수 있는 크기를
//! 보여 주고, 정리 기능이 있는 화면으로 안내한다.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::disk::{self, GuestDisk, SessionDisk};
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::wslc_settings::{self, SessionKey, SettingsText};
use wslc_core::{format_bytes, parse_size, ErrorKind, Image, Volume};

use crate::resource_store::ResourceStore;
use crate::store::{AppError, Store};
use crate::style;
use crate::ui::{self, Confirm};
use crate::workspace::Page;

pub const USAGE_REFRESH_ID: &str = "usage-refresh";
pub const DISK_CARD_ID: &str = "usage-disk";
pub const DISK_BAR_ID: &str = "usage-disk-bar";
pub const MEASURE_ID: &str = "usage-measure";
pub const GUEST_USAGE_ID: &str = "usage-guest";
pub const RECLAIM_ID: &str = "usage-reclaim";
pub const REVEAL_VHDX_ID: &str = "usage-reveal-vhdx";
pub const COPY_VHDX_ID: &str = "usage-copy-vhdx";

/// wslc 설정 파일과 기본 세션 이름. 보통은 이 PC의 것이다. 자동 점검의 본보기 자료 모드는 사용자의
/// 실제 설정 파일·세션 디스크를 읽거나 쓰지 않도록 점검용 폴더를 가리키는 값을 전역으로 넣는다.
#[derive(Clone, Debug, Default)]
pub struct WslcLocation {
    pub settings: Option<PathBuf>,
    pub session: Option<String>,
}

impl Global for WslcLocation {}

impl WslcLocation {
    pub fn current(cx: &App) -> Self {
        if let Some(location) = cx.try_global::<Self>() {
            return location.clone();
        }
        if cfg!(test) {
            // 테스트는 이 PC의 실제 설정 파일·세션 디스크를 건드리지 않는다(필요하면 임시 경로를 넣는다).
            Self {
                settings: None,
                session: Some("haven-desktop-test".into()),
            }
        } else {
            Self {
                settings: wslc_settings::settings_path(),
                session: wslc_core::default_session_name(),
            }
        }
    }
}
pub const CONTENT_CARD_ID: &str = "usage-content";
pub const CLEANUP_OPEN_ID: &str = "usage-cleanup";
pub const SESSION_SAVE_ID: &str = "session-settings-save";
pub const SESSION_ERROR_ID: &str = "session-settings-error";
pub const SESSION_RESTART_ID: &str = "session-restart";
pub const RESTART_NOTICE_ID: &str = "session-restart-notice";
pub const OPEN_WSLC_SETTINGS_FILE_ID: &str = "open-wslc-settings-file";

pub fn session_input_id(key: SessionKey) -> &'static str {
    match key {
        SessionKey::CpuCount => "session-cpu",
        SessionKey::MemorySize => "session-memory",
        SessionKey::MaxStorageSize => "session-max-storage",
        SessionKey::IdleTimeout => "session-idle",
        SessionKey::StoragePath => "session-storage-path",
    }
}

pub fn goto_id(page: Page) -> &'static str {
    match page {
        Page::Images => "usage-goto-images",
        Page::Volumes => "usage-goto-volumes",
        _ => "usage-goto-containers",
    }
}

/// 다른 화면으로 가 달라는 요청(정리 기능이 그 화면에 있다).
pub struct Navigate(pub Page);
impl EventEmitter<Navigate> for UsageView {}

pub struct UsageView {
    store: Entity<Store>,
    images: Entity<ResourceStore<Image>>,
    volumes: Entity<ResourceStore<Volume>>,
    /// wslc 설정 파일. 테스트에서는 임시 폴더로 바꾼다.
    pub(crate) settings_path: Option<PathBuf>,
    /// 기본 세션 이름(`wslc-cli-<사용자>`).
    session: Option<String>,
    pub(crate) disk: Option<SessionDisk>,
    pub(crate) guest: Option<Result<GuestDisk, AppError>>,
    measuring: bool,
    probing: bool,
    /// 파일에서 읽은 storagePath(없으면 기본값).
    storage_path: Option<String>,
    /// 입력란에 마지막으로 채운 파일 내용. 파일이 그대로면 다시 채우지 않아, 화면을 오가도
    /// 저장하지 않은 입력이 사라지지 않는다.
    loaded_text: Option<String>,
    inputs: Vec<(SessionKey, Entity<InputState>)>,
    pub(crate) settings_error: Option<String>,
    /// 저장했지만 세션을 아직 다시 시작하지 않음.
    pub(crate) restart_needed: bool,
    restarting: bool,
}

impl UsageView {
    pub fn new(
        store: Entity<Store>,
        images: Entity<ResourceStore<Image>>,
        volumes: Entity<ResourceStore<Volume>>,
        settings_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let inputs = SessionKey::EDITABLE
            .into_iter()
            .map(|key| {
                let placeholder = tr!("기본값: {}", "Default: {}", key.default_text());
                (
                    key,
                    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder)),
                )
            })
            .collect();
        let mut this = Self {
            store,
            images,
            volumes,
            settings_path,
            session: WslcLocation::current(cx).session,
            disk: None,
            guest: None,
            measuring: false,
            probing: false,
            storage_path: None,
            loaded_text: None,
            inputs,
            settings_error: None,
            restart_needed: false,
            restarting: false,
        };
        this.load_settings(window, cx);
        this
    }

    fn read_settings(&self) -> SettingsText {
        self.settings_path
            .as_deref()
            .and_then(|p| SettingsText::read(p).ok())
            .unwrap_or_default()
    }

    /// 설정 파일 값을 입력란에 채운다. 파일이 지난번과 같으면 그대로 둔다.
    fn load_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.read_settings();
        if self.loaded_text.as_deref() == Some(settings.text.as_str()) {
            return;
        }
        self.loaded_text = Some(settings.text.clone());
        self.storage_path = settings.get(SessionKey::StoragePath);
        for (key, input) in &self.inputs {
            let value = settings.get(*key).unwrap_or_default();
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
    }

    /// 화면을 열 때마다 부른다. 디스크 파일 크기를 다시 재고, 세션이 이미 켜져 있으면
    /// 세션 안 사용량도 잰다(꺼져 있으면 재려고 세션을 켜지 않는다).
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_settings(window, cx);
        self.images.update(cx, |s, cx| s.activate(cx));
        self.volumes.update(cx, |s, cx| s.activate(cx));
        if self.probing {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        self.probing = true;
        cx.notify();
        let storage_path = self.storage_path.clone();
        let backend = self.store.read(cx).backend();
        cx.spawn(async move |this, cx| {
            let (disk, running) = cx
                .background_executor()
                .spawn(async move {
                    let disk = SessionDisk::probe(storage_path.as_deref(), &session);
                    let running = backend
                        .info()
                        .map(|info| info.server.sessions.iter().any(|s| s.name == session))
                        .unwrap_or(false);
                    (disk, running)
                })
                .await;
            this.update(cx, |this, cx| {
                this.probing = false;
                this.disk = disk;
                if running {
                    this.measure(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 세션 안에서 `df`로 잰다. 세션이 꺼져 있으면 켜진다.
    pub fn measure(&mut self, cx: &mut Context<Self>) {
        if self.measuring {
            return;
        }
        self.measuring = true;
        cx.notify();
        let backend = self.store.read(cx).backend();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.guest_disk() })
                .await;
            this.update(cx, |this, cx| {
                this.measuring = false;
                this.guest = Some(result.map_err(AppError::from));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn fail(&mut self, message: String, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_error = Some(message.clone());
        ui::notify_error(
            window,
            cx,
            tr(
                "세션 설정을 저장할 수 없습니다",
                "Can't save session settings",
            ),
            &AppError {
                kind: ErrorKind::Cli,
                message: message.into(),
            },
        );
        cx.notify();
    }

    pub fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.settings_path.clone() else {
            return self.fail(
                tr(
                    "wslc 설정 파일 위치를 알 수 없습니다.",
                    "Can't find the wslc settings file.",
                )
                .into(),
                window,
                cx,
            );
        };
        let mut values = Vec::new();
        for (key, input) in &self.inputs {
            match key.normalize(&input.read(cx).value()) {
                Ok(value) => values.push((*key, value)),
                Err(message) => return self.fail(message, window, cx),
            }
        }
        // 한도를 지금 디스크보다 작게 잡으면 wslc가 어떻게 하는지(줄이는지, 실패하는지)
        // 확인되지 않았으므로 막는다.
        let current = self
            .disk
            .as_ref()
            .and_then(|d| d.file)
            .map(|f| f.length)
            .max(self.guest_used());
        if let (Some(Some(limit)), Some(current)) = (
            values
                .iter()
                .find(|(k, _)| *k == SessionKey::MaxStorageSize)
                .map(|(_, v)| v.as_deref().and_then(|v| wslc_settings::parse_size(v).ok())),
            current,
        ) {
            if limit < current {
                return self.fail(
                    tr!(
                        "디스크 한도는 지금 디스크 크기({})보다 작게 정할 수 없습니다.",
                        "The disk limit can't be smaller than the current disk size ({}).",
                        format_bytes(current)
                    ),
                    window,
                    cx,
                );
            }
        }

        let mut settings = match SettingsText::read(&path) {
            Ok(s) => s,
            Err(e) => {
                return self.fail(
                    tr!(
                        "설정 파일을 읽지 못했습니다: {e}",
                        "Couldn't read the settings file: {e}"
                    ),
                    window,
                    cx,
                )
            }
        };
        let before = settings.clone();
        for (key, value) in &values {
            if let Err(message) = settings.set(*key, value.as_deref()) {
                return self.fail(message, window, cx);
            }
        }
        if settings == before {
            self.settings_error = None;
            ui::notify_success(
                window,
                cx,
                tr("바뀐 설정이 없습니다.", "No changes to save."),
            );
            cx.notify();
            return;
        }
        if let Err(e) = settings.write(&path) {
            return self.fail(
                tr!(
                    "설정 파일을 쓰지 못했습니다: {e}",
                    "Couldn't write the settings file: {e}"
                ),
                window,
                cx,
            );
        }
        // 방금 쓴 내용은 입력란과 같으므로 다시 채우지 않는다.
        self.loaded_text = Some(settings.text.clone());
        wslc_core::diag::info(&format!("wslc 세션 설정 저장: {}", path.display()));
        self.settings_error = None;
        self.restart_needed = true;
        ui::notify_success(
            window,
            cx,
            tr(
                "세션 설정을 저장했습니다. 세션을 다시 시작하면 적용됩니다.",
                "Session settings saved. Restart the session to apply them.",
            ),
        );
        cx.notify();
    }

    fn guest_used(&self) -> Option<u64> {
        match &self.guest {
            Some(Ok(g)) => Some(g.used),
            _ => None,
        }
    }

    fn confirm_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let view = cx.entity().downgrade();
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("세션 다시 시작", "Restart session"),
                tr!(
                    "{session} 세션을 종료합니다. 실행 중인 컨테이너가 모두 멈추고, 다음 wslc \
                     명령 때 새 설정으로 세션이 다시 시작됩니다. 재시작 정책이 없는 컨테이너는 \
                     직접 다시 시작해야 합니다.",
                    "Ends session {session}. All running containers stop, and the session \
                     restarts with the new settings on the next wslc command. Containers \
                     without a restart policy must be started again manually."
                ),
                tr("종료하고 적용", "End and apply"),
            ),
            move |_, window, cx| {
                view.update(cx, |view, cx| view.restart(window, cx)).ok();
            },
        );
    }

    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.restarting {
            return;
        }
        self.restarting = true;
        cx.notify();
        let backend = self.store.read(cx).backend();
        cx.spawn_in(window, async move |this, cx| {
            let target = session.clone();
            let result = cx
                .background_executor()
                .spawn(async move { backend.terminate_session(&target) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.restarting = false;
                match result {
                    Ok(()) => {
                        this.restart_needed = false;
                        this.guest = None;
                        ui::notify_success(
                            window,
                            cx,
                            tr(
                                "세션을 종료했습니다. 다음 명령부터 새 설정이 적용됩니다.",
                                "Session ended. New settings apply from the next command.",
                            ),
                        );
                    }
                    Err(err) => ui::notify_error(
                        window,
                        cx,
                        tr!(
                            "{session} 세션을 종료하지 못했습니다",
                            "Couldn't end session {session}"
                        ),
                        &err.into(),
                    ),
                }
                this.store.update(cx, |store, cx| store.refresh(cx));
                this.refresh(window, cx);
            })
            .ok();
        })
        .detach();
    }
}

/// 이미지 크기 합계(바이트). 레이어를 나눠 쓰는 이미지는 겹쳐 세므로 실제보다 클 수 있다.
fn images_total(images: &[Image]) -> u64 {
    images.iter().filter_map(|i| parse_size(&i.size)).sum()
}

impl Render for UsageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let section = |title: &'static str, name: IconName| {
            style::card(cx).p_4().gap_3().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(style::icon(name).size_4().text_color(muted))
                    .child(title),
            )
        };
        let row = |label: &'static str, value: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .w(px(150.))
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        let text = |s: String| div().child(s).into_any_element();

        // ── 세션 디스크 ─────────────────────────────────────
        let limit = self
            .read_settings()
            .get(SessionKey::MaxStorageSize)
            .and_then(|v| wslc_settings::parse_size(&v).ok());
        let disk = self.disk.clone();
        let file = disk.as_ref().and_then(|d| d.file);
        let drive = disk.as_ref().and_then(|d| d.drive);
        let mut disk_card = section(tr("세션 디스크", "Session disk"), IconName::HardDrive);
        match (&disk, file) {
            (None, _) if self.probing => {
                disk_card = disk_card.child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(tr("재는 중…", "Measuring…")),
                );
            }
            (None, _) => {
                disk_card = disk_card.child(div().text_sm().text_color(muted).child(tr(
                    "세션 저장 위치를 알 수 없습니다.",
                    "Session storage location unknown.",
                )));
            }
            (Some(_), None) => {
                disk_card = disk_card.child(div().text_sm().text_color(muted).child(tr(
                    "아직 세션 디스크가 없습니다. 컨테이너나 이미지를 처음 쓸 때 만들어집니다.",
                    "No session disk yet. It's created the first time you use a container or image.",
                )));
            }
            (Some(_), Some(file)) => {
                // 3칸 수치 요약 스트립: 디스크 파일, 세션 안 사용량, 되찾기 가능 공간.
                let (guest_value, reclaim_value) = match &self.guest {
                    _ if self.measuring => (tr("재는 중…", "Measuring…").into(), "—".to_string()),
                    Some(Ok(g)) => (
                        format_bytes(g.used),
                        tr!(
                            "약 {}",
                            "About {}",
                            format_bytes(disk::reclaimable(file, *g))
                        ),
                    ),
                    Some(Err(_)) => (tr("오류", "Error").into(), "—".to_string()),
                    None => (tr("미측정", "Not measured").into(), "—".to_string()),
                };
                let kpi = |label: &'static str, value: String, sub: Option<String>| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .flex_1()
                        .min_w_0()
                        .p_2p5()
                        .rounded_md()
                        .bg(theme.sidebar)
                        .border_1()
                        .border_color(theme.border)
                        .child(div().text_xs().text_color(muted).child(label))
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .font_family(style::mono_font())
                                .truncate()
                                .child(value),
                        )
                        .children(
                            sub.map(|s| div().text_xs().text_color(muted).truncate().child(s)),
                        )
                };
                disk_card = disk_card.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(kpi(
                            tr("디스크 파일", "Disk file"),
                            format_bytes(file.allocated),
                            Some(tr!(
                                "한도 {}",
                                "limit {}",
                                limit
                                    .map(format_bytes)
                                    .unwrap_or_else(|| tr("1 TiB", "1 TiB").into())
                            )),
                        ))
                        .child(kpi(
                            tr("세션 안 사용량", "Used in session"),
                            guest_value,
                            None,
                        ))
                        .child(
                            kpi(tr("되찾기 가능", "Reclaimable"), reclaim_value, None)
                                .when(matches!(&self.guest, Some(Ok(_))), |d| {
                                    d.child(div().id(RECLAIM_ID).test_support())
                                }),
                        ),
                );
                if let Some(drive) = drive.filter(|d| d.total > 0) {
                    let total = drive.total as f32;
                    let ours = (file.allocated as f32 / total).clamp(0.0, 1.0);
                    let used = ((drive.total - drive.free) as f32 / total).clamp(ours, 1.0);
                    let low_space =
                        drive.free < (10 << 30) || (drive.free as f64 / drive.total as f64) < 0.10;
                    let danger_space = drive.free < (2 << 30);
                    let space_color = if danger_space {
                        theme.danger
                    } else {
                        theme.warning
                    };
                    disk_card = disk_card.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            // 막대는 한도가 아니라 드라이브 전체를 잰다. 바로 위의 "한도" 문구와
                            // 이어 읽혀 한도가 거의 찬 것처럼 보이지 않게 무엇을 재는지 적는다.
                            .child(
                                div()
                                    .mt_1()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(div().text_xs().text_color(muted).child(tr(
                                        "세션 디스크가 있는 드라이브",
                                        "Drive that holds the session disk",
                                    )))
                                    .children(low_space.then(|| {
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(space_color.opacity(0.14))
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(space_color)
                                            .child(tr("드라이브 여유 공간 부족", "Low drive space"))
                                    })),
                            )
                            .child(
                                div()
                                    .id(DISK_BAR_ID)
                                    .flex()
                                    .h_2()
                                    .w_full()
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(theme.muted)
                                    .child(
                                        div()
                                            .h_full()
                                            .when(file.allocated > 0, |d| d.min_w(px(6.)))
                                            .w(relative(ours.max(0.004)))
                                            .bg(theme.primary),
                                    )
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative((used - ours).max(0.0)))
                                            .bg(muted.opacity(0.45)),
                                    )
                                    .test_support(),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_4()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(legend(theme.primary, tr("세션 디스크", "Session disk")))
                                    .child(legend(
                                        muted.opacity(0.45),
                                        tr("다른 파일", "Other files"),
                                    ))
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .when(low_space, |d| {
                                                d.text_color(space_color)
                                                    .font_weight(FontWeight::MEDIUM)
                                            })
                                            .child(tr!(
                                                "드라이브 남은 공간 {} / {}",
                                                "Drive free {} / {}",
                                                format_bytes(drive.free),
                                                format_bytes(drive.total)
                                            )),
                                    ),
                            ),
                    );
                }
                let guest: AnyElement = match &self.guest {
                    _ if self.measuring => text(
                        tr(
                            "재는 중… 세션이 꺼져 있었다면 몇 초 걸립니다.",
                            "Measuring… takes a few seconds if the session was stopped.",
                        )
                        .into(),
                    ),
                    // 세션 디스크는 한도까지 늘 수 있다고 "남음"을 말하지만, 실제로는 드라이브에
                    // 남은 만큼까지만 는다. 드라이브가 더 작으면 그 값을 보이고 까닭을 붙인다.
                    Some(Ok(g)) => match drive.filter(|d| d.free < g.available) {
                        Some(d) => text(tr!(
                            "{} 사용 · {} 더 쓸 수 있음 (드라이브 남은 공간까지)",
                            "{} used · {} available (limited by drive free space)",
                            format_bytes(g.used),
                            format_bytes(d.free)
                        )),
                        None => text(tr!(
                            "{} 사용 · {} 남음",
                            "{} used · {} free",
                            format_bytes(g.used),
                            format_bytes(g.available)
                        )),
                    },
                    Some(Err(e)) => div()
                        .text_color(theme.danger)
                        .child(e.message.clone())
                        .into_any_element(),
                    // 좁은 창에서 줄바꿈되도록 flex가 아닌 글 상자로 둔다.
                    None => div()
                        .text_color(muted)
                        .child(tr(
                            "세션이 꺼져 있어 재지 않았습니다.",
                            "Not measured; the session is stopped.",
                        ))
                        .into_any_element(),
                };
                disk_card = disk_card
                    .child(
                        div()
                            .id(GUEST_USAGE_ID)
                            .child(row(tr("세션 안 사용량", "Used in session"), guest))
                            .test_support(),
                    )
                    .child(row(tr("파일 위치", "File location"), {
                        let vhdx = disk
                            .as_ref()
                            .map(|d| d.vhdx.display().to_string())
                            .unwrap_or_default();
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(style::mono(vhdx.clone()).text_xs().flex_1().min_w_0())
                            .when(!vhdx.is_empty(), |d| {
                                d.child(style::copy_icon_button(
                                    COPY_VHDX_ID,
                                    vhdx,
                                    tr("경로 복사", "Copy path"),
                                    tr("파일 위치를 복사했습니다.", "Copied file location."),
                                ))
                            })
                            .into_any_element()
                    }))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                style::header_button(
                                    MEASURE_ID,
                                    IconName::RefreshCw,
                                    tr("세션 안 사용량 재기", "Measure session usage"),
                                )
                                .small()
                                .loading(self.measuring)
                                .disabled(self.measuring)
                                .on_click(cx.listener(|this, _, _, cx| this.measure(cx))),
                            )
                            .child({
                                let path = disk.as_ref().map(|d| d.vhdx.clone());
                                style::header_button(
                                    REVEAL_VHDX_ID,
                                    IconName::FolderOpen,
                                    tr("폴더 열기", "Open folder"),
                                )
                                .small()
                                .on_click(move |_, _, cx| {
                                    if let Some(p) = &path {
                                        cx.reveal_path(p);
                                    }
                                })
                            }),
                    )
                    .child(div().text_xs().text_color(muted).child(tr(
                        "세션 안에서 이미지나 컨테이너를 지워도 Windows 쪽 파일 크기는 바로 \
                                 줄지 않습니다. wslc는 아직 디스크 압축 기능을 제공하지 않습니다.",
                        "Removing images or containers in the session doesn't shrink the file \
                         on Windows right away. wslc can't compact the disk yet.",
                    )));
            }
        }

        // ── 내용 ───────────────────────────────────────────
        // 이 카드는 wslc 세션 디스크 안의 것만 센다(Docker 엔진 것은 그 배포판의 디스크에 있다).
        let wslc = |key: &str| wslc_core::engine::distro_of(key).is_none();
        let (container_count, stopped) = {
            let store = self.store.read(cx);
            let mine: Vec<_> = store.containers.iter().filter(|c| wslc(&c.id)).collect();
            (mine.len(), mine.iter().filter(|c| !c.is_running()).count())
        };
        let (image_count, image_bytes, images_loaded) = {
            let s = self.images.read(cx);
            let mine: Vec<_> = s.items.iter().filter(|i| wslc(&i.id)).cloned().collect();
            (mine.len(), images_total(&mine), s.loaded)
        };
        let (volume_count, volumes_loaded) = {
            let s = self.volumes.read(cx);
            (s.items.iter().filter(|v| wslc(&v.name)).count(), s.loaded)
        };
        let content_row = |name: IconName, label: &'static str, value: String, page: Page| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_2()
                .py_1()
                .rounded_md()
                .hover(|s| s.bg(theme.list_hover))
                .text_sm()
                .child(style::icon(name).size_4().text_color(muted))
                .child(div().w(px(80.)).child(label))
                .child(div().flex_1().text_color(muted).child(value))
                .child(
                    Button::new(goto_id(page))
                        .small()
                        .outline()
                        .label(tr("열기", "Open"))
                        .tooltip(tr(
                            "그 화면으로 가서 보고 정리합니다",
                            "Go to that page to view and clean up",
                        ))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(Navigate(page)))),
                )
        };
        let loading = |loaded: bool, s: String| {
            if loaded {
                s
            } else {
                tr("불러오는 중…", "Loading…").into()
            }
        };
        let content_card = section(tr("디스크 안의 내용", "Disk contents"), IconName::Boxes)
            .id(CONTENT_CARD_ID)
            .child(content_row(
                IconName::Layers,
                tr("이미지", "Images"),
                loading(
                    images_loaded,
                    tr!(
                        "{image_count}개 · 합계 {}",
                        "{image_count} · {} total",
                        format_bytes(image_bytes)
                    ),
                ),
                Page::Images,
            ))
            .child(content_row(
                IconName::Container,
                tr("컨테이너", "Containers"),
                tr!(
                    "{container_count}개 · 중지됨 {stopped}개",
                    "{container_count} · {stopped} stopped"
                ),
                Page::Containers,
            ))
            .child(content_row(
                IconName::HardDrive,
                tr("볼륨", "Volumes"),
                loading(volumes_loaded, tr!("{volume_count}개", "{volume_count}")),
                Page::Volumes,
            ))
            .child(div().text_xs().text_color(muted).child(tr(
                "이미지 합계는 레이어를 나눠 쓰는 이미지를 겹쳐 세므로 실제보다 클 수 있습니다.",
                "The image total counts shared layers more than once, so it may be overstated.",
            )))
            .child(
                div().flex().child(
                    style::header_button(
                        CLEANUP_OPEN_ID,
                        IconName::Brush,
                        tr("정리할 것 고르기", "Choose what to clean up"),
                    )
                    .small()
                    .on_click(cx.listener(|this, _, window, cx| {
                        crate::cleanup::open(
                            this.store.clone(),
                            this.images.clone(),
                            this.volumes.clone(),
                            window,
                            cx,
                        )
                    })),
                ),
            )
            .test_support();

        // ── 세션 자원 설정 ─────────────────────────────────
        // 예시는 입력란 아래에 둔다. 옆에 두면 좁은 창에서 입력란이 줄어 값(`100GB`)이 잘린다.
        let field = |key: SessionKey, input: &Entity<InputState>| {
            let hint = match key {
                SessionKey::MaxStorageSize => tr(
                    "예: 200GB, 2TB (1GB = 1GiB)",
                    "e.g. 200GB, 2TB (1GB = 1GiB)",
                ),
                SessionKey::MemorySize => {
                    tr("예: 8GB, 16GB (1GB = 1GiB)", "e.g. 8GB, 16GB (1GB = 1GiB)")
                }
                SessionKey::CpuCount => tr("예: 4", "e.g. 4"),
                SessionKey::IdleTimeout => tr("예: 60", "e.g. 60"),
                SessionKey::StoragePath => "",
            };
            div()
                .flex()
                .items_start()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .w(px(110.))
                        .flex_shrink_0()
                        .pt_1p5()
                        .child(key.label()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .flex_1()
                        .min_w(px(160.))
                        .max_w(px(340.))
                        .child(Input::new(input).id(session_input_id(key)))
                        .children(
                            (!hint.is_empty())
                                .then(|| div().text_xs().text_color(muted).child(hint)),
                        ),
                )
        };
        let settings_card = section(
            tr("세션 자원 설정", "Session resources"),
            IconName::Settings,
        )
        .child(div().text_xs().text_color(muted).child(tr(
            "wslc가 컨테이너를 돌리는 세션의 한도입니다. 비워 두면 wslc 기본값을 씁니다. \
                 세션을 다시 시작해야 적용됩니다.",
            "Resource limits for the wslc session that runs your containers. Leave empty for wslc defaults. \
                 Changes apply after the session restarts.",
        )))
        .children(self.inputs.iter().map(|(key, input)| field(*key, input)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .w(px(110.))
                        .flex_shrink_0()
                        .child(tr("저장 위치", "Storage path")),
                )
                .child(
                    style::mono(self.storage_path.clone().unwrap_or_else(|| {
                        tr("%LOCALAPPDATA%(기본값)", "%LOCALAPPDATA% (default)").into()
                    }))
                    .text_xs()
                    .flex_1(),
                ),
        )
        .child(div().text_xs().text_color(muted).child(tr(
            "저장 위치를 바꾸면 기존 이미지·컨테이너를 옮기지 않고 빈 세션을 새로 만들므로 \
                 이 앱에서는 바꾸지 않습니다.",
            "Changing the storage path starts an empty session without moving existing \
                 images and containers, so Haven Desktop doesn't change it here.",
        )))
        .children(self.settings_error.clone().map(|message| {
            div()
                .id(SESSION_ERROR_ID)
                .text_sm()
                .text_color(theme.danger)
                .child(message)
                .test_support()
        }))
        .children(self.restart_needed.then(|| {
            div()
                .id(RESTART_NOTICE_ID)
                .flex()
                .items_center()
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(theme.warning.opacity(0.12))
                .text_sm()
                .child(
                    style::icon(IconName::TriangleAlert)
                        .size_4()
                        .text_color(theme.warning),
                )
                .child(div().flex_1().child(tr(
                    "저장했습니다. 세션을 다시 시작해야 적용됩니다.",
                    "Saved. Restart the session to apply.",
                )))
                .child(
                    Button::new(SESSION_RESTART_ID)
                        .small()
                        .outline()
                        .label(tr("세션 다시 시작", "Restart session"))
                        .loading(self.restarting)
                        .disabled(self.restarting)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.confirm_restart(window, cx)),
                        ),
                )
                .test_support()
        }))
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .pt_3()
                .border_t_1()
                .border_color(theme.border)
                .child({
                    let path = self.settings_path.clone();
                    style::header_button(
                        OPEN_WSLC_SETTINGS_FILE_ID,
                        IconName::FileText,
                        tr("wslc 설정 파일 열기", "Open wslc settings"),
                    )
                    .small()
                    .tooltip(tr(
                        "설정 파일이 아직 없으면 설정을 저장할 때 만들어집니다",
                        "If there's no settings file yet, saving settings creates it",
                    ))
                    .disabled(!path.as_ref().is_some_and(|p| p.exists()))
                    .on_click(move |_, _, cx| {
                        if let Some(p) = &path {
                            cx.open_with_system(p);
                        }
                    })
                })
                .child(
                    Button::new(SESSION_SAVE_ID)
                        .small()
                        .primary()
                        .label(tr("설정 저장", "Save settings"))
                        .disabled(self.settings_path.is_none())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.save_settings(window, cx)),
                        ),
                ),
        );

        div()
            .id("usage-page")
            .flex()
            .flex_col()
            .size_full()
            .p_4()
            .gap_3()
            .overflow_y_scroll()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(style::page_header(
                crate::workspace::Page::Usage,
                tr("사용량", "Usage"),
                self.session.clone().map(|s| {
                    style::mono(s)
                        .text_sm()
                        .text_color(muted)
                        .into_any_element()
                }),
                [style::tool_button(
                    USAGE_REFRESH_ID,
                    IconName::RefreshCw,
                    tr("새로 고침", "Refresh"),
                )
                .loading(self.probing)
                .on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx)))
                .into_any_element()],
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .flex_1()
                            .min_w(px(380.))
                            .child(disk_card.id(DISK_CARD_ID).test_support())
                            .child(content_card),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .flex_1()
                            .min_w(px(380.))
                            .child(settings_card),
                    ),
            )
    }
}

fn legend(color: Hsla, label: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(div().size_2().rounded_full().bg(color))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::images_total;
    use wslc_core::Image;

    #[test]
    fn image_sizes_add_up() {
        let image = |size: &str| Image {
            size: size.into(),
            ..Default::default()
        };
        assert_eq!(
            images_total(&[image("10MB"), image("1.5GB"), image("?")]),
            10 * 1000 * 1000 + 1_500 * 1000 * 1000
        );
    }
}
