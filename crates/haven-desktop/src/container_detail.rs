//! 컨테이너 상세 패널(`wslc inspect`).
//!
//! 환경 변수에는 암호나 토큰이 들어 있는 경우가 많아 값을 기본으로 가린다.
//! 원본 JSON 보기에서도 같은 설정을 따른다.

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    menu::{DropdownMenu as _, PopupMenuItem},
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::transfers::{Direction, Replace, TransferItem, TransferKind};
use wslc_core::{command_line, format_bytes, mask_env, ContainerDetail, RestartPolicy};

use crate::container_logs::LogView;
use crate::store::{AppError, StatsSample, Store};
use crate::style;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;

pub const DETAIL_ID: &str = "container-detail";
pub const DETAIL_CLOSE_ID: &str = "detail-close";
pub const DETAIL_TERMINAL_ID: &str = "detail-terminal";
pub const DETAIL_FILES_ID: &str = "detail-files";
pub const DETAIL_EXPORT_ID: &str = "detail-export";
pub const DETAIL_EXTERNAL_TERMINAL_ID: &str = "detail-external-terminal";
pub const DETAIL_HEALTH_ID: &str = "detail-health";
pub const DETAIL_MORE_ID: &str = "detail-more";
pub const DETAIL_COPY_ID: &str = "detail-copy-id";
pub const DETAIL_COPY_IMAGE_ID: &str = "detail-copy-image";
pub const DETAIL_COPY_COMMAND_ID: &str = "detail-copy-command";
pub const REVEAL_ENV_ID: &str = "reveal-env";
pub const SHOW_RAW_ID: &str = "show-raw";
pub const ENV_LIST_ID: &str = "env-list";
pub const RAW_JSON_ID: &str = "raw-json";
pub const USAGE_ID: &str = "usage";
pub const DETAIL_RESIZE_ID: &str = "detail-resize";
/// 실행 중인데 사용량 첫 값을 아직 받지 못했을 때의 안내.
pub const USAGE_WAITING_ID: &str = "usage-waiting";

/// 엔진이 값을 주지 않은 칸은 빈칸 대신 `—`.
fn or_dash(value: &str) -> String {
    if value.trim().is_empty() {
        "—".to_string()
    } else {
        value.to_string()
    }
}

/// 상세 패널의 기본 폭: 가장 넓은 탭(로그)에 맞춘다. 탭을 바꿔도 폭은 그대로다.
pub const DETAIL_DEFAULT_WIDTH: f32 = 640.;
/// 끌어서 줄일 수 있는 가장 좁은 폭(정보·사용량 탭이 읽히는 폭).
pub const DETAIL_MIN_WIDTH: f32 = 380.;
/// 패널 왼쪽에 남겨 둘 폭: 사이드바(188)와, 컨테이너 목록의 머리글(제목·찾기·버튼)이 잘리지
/// 않는 최소 폭.
const DETAIL_KEEP_LEFT: f32 = crate::workspace::SIDEBAR_WIDTH + 620.;

/// 상세 패널 옆에 남아야 하는 목록의 최소 폭. 이보다 좁아지면 이름이 보이지 않아 목록을 쓸 수
/// 없으므로, 패널을 목록 옆에 두지 않고 목록 위에 겹쳐 띄운다([`overlays`]).
pub const LIST_MIN_WIDTH: f32 = 440.;

/// 이 창 폭에서 상세 패널을 목록 위에 겹쳐 띄우는가. 좁은 창(예: 800px)에서는 패널을 옆에
/// 두면 목록이 200px 남짓만 남는다. 겹쳐 띄우면 목록은 원래 폭을 그대로 쓴다.
pub fn overlays(panel: f32, viewport: f32) -> bool {
    viewport - crate::workspace::SIDEBAR_WIDTH - panel < LIST_MIN_WIDTH
}

/// 창 폭에 맞춘 상세 패널 폭. 창이 좁으면 목록 몫을 남기고 줄이되 최소 폭 밑으로는 줄이지 않는다.
pub fn fit_width(width: f32, viewport: f32) -> f32 {
    let max = (viewport - DETAIL_KEEP_LEFT).max(DETAIL_MIN_WIDTH);
    width.clamp(DETAIL_MIN_WIDTH, max)
}

/// 설정에 남긴 상세 패널 폭(설정이 없으면 기본값).
pub fn saved_width(cx: &App) -> f32 {
    cx.try_global::<crate::settings::AppSettings>()
        .map(|_| crate::settings::AppSettings::get(cx).detail_width)
        .filter(|w| w.is_finite() && *w > 0.)
        .unwrap_or(DETAIL_DEFAULT_WIDTH)
}

/// 상세 패널 가장자리를 끄는 중임을 나타내는 끌기 값.
#[derive(Clone)]
struct ResizeDetail;

impl Render for ResizeDetail {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// 상세 패널을 닫아 달라는 요청.
pub struct CloseDetail;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Info,
    Logs,
    Usage,
}

impl DetailTab {
    pub const ALL: [DetailTab; 3] = [DetailTab::Info, DetailTab::Logs, DetailTab::Usage];

    pub fn tab_id(self) -> &'static str {
        match self {
            DetailTab::Info => "tab-info",
            DetailTab::Logs => "tab-logs",
            DetailTab::Usage => "tab-usage",
        }
    }

    fn label(self) -> &'static str {
        match self {
            DetailTab::Info => tr("정보", "Info"),
            DetailTab::Logs => tr("로그", "Logs"),
            DetailTab::Usage => tr("사용량", "Usage"),
        }
    }
}

pub enum DetailState {
    Loading,
    Loaded(Box<ContainerDetail>),
    Failed(AppError),
}

pub struct ContainerDetailView {
    store: Entity<Store>,
    pub(crate) id: String,
    pub(crate) state: DetailState,
    pub(crate) reveal_env: bool,
    pub(crate) show_raw: bool,
    pub(crate) tab: DetailTab,
    /// 로그 탭을 처음 열 때 만든다. 패널이 닫히면 함께 사라지며 `logs -f`도 끝난다.
    pub(crate) logs: Option<Entity<LogView>>,
    /// 마지막으로 읽었을 때의 (실행 상태, 변경 번호). 바뀌면 다시 읽는다.
    /// "Up 3 minutes" 같은 상세 문구는 시간이 지나면 저절로 바뀌므로 비교하지 않는다.
    seen: Option<(String, u64)>,
    /// 끌어서 바꾼 폭을 잠시 뒤에 한 번만 저장한다.
    _save_width: Option<Task<()>>,
    _load: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CloseDetail> for ContainerDetailView {}

fn fingerprint(store: &Store, id: &str) -> Option<(String, u64)> {
    store
        .container(id)
        .map(|c| (c.state.clone(), store.revision(id)))
}

impl ContainerDetailView {
    pub fn new(store: Entity<Store>, id: String, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&store, |this, store, cx| {
            let now = fingerprint(store.read(cx), &this.id);
            if now.is_some() && now != this.seen {
                this.load(cx);
            }
        });
        let mut this = Self {
            store,
            id,
            state: DetailState::Loading,
            reveal_env: false,
            show_raw: false,
            tab: DetailTab::Info,
            logs: None,
            seen: None,
            _save_width: None,
            _load: None,
            _subscriptions: vec![subscription],
        };
        this.load(cx);
        this
    }

    /// 파일 시스템을 tar로 내보낼 곳을 묻는다. wslc는 실행 중인 컨테이너를 내보내지 않는다.
    fn pick_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.store.read(cx).display_name(&self.id);
        let directory = crate::local_files::default_dir().unwrap_or_else(std::env::temp_dir);
        // 이미지 tar와 헷갈리지 않게 `-fs`를 붙인다.
        let suggested = crate::images_view::suggested_tar_name(&format!("{name}-fs"));
        let path = crate::file_prompt::new_path(cx, &directory, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = path.await {
                this.update_in(cx, |this, window, cx| this.export_to(path, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// 파일 시스템을 `path`로 내보낸다. 파일 전송 기록에 남기고, 창이 닫혀도 끝까지 한다.
    /// 컨테이너 목록의 진행 표시(`busy`)를 걸어, 그동안 같은 컨테이너를 다시 내보내거나 시작·삭제하지
    /// 못하게 한다(패널을 닫았다 열어도).
    pub fn export_to(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.id.clone();
        let store_handle = self.store.clone();
        if !store_handle.update(cx, |s, cx| {
            let fresh = s.busy.insert(id.clone());
            cx.notify();
            fresh
        }) {
            return;
        }
        cx.notify();
        let (backend, name) = {
            let store = self.store.read(cx);
            (store.backend(), store.display_name(&self.id))
        };
        let busy_id = id.clone();
        // 파일 전송 기록에 남긴다. 저장 창이 덮어쓸지 이미 물었다. 있던 파일인지와 크기는 뒤에서 본다.
        // 보낸 쪽은 컨테이너 파일 시스템 전체라 경로가 없다(화면이 종류로 말한다).
        let transfers = crate::transfers::Transfers::get(cx);
        let item = TransferItem::new("", path.display().to_string(), Some(Replace::Unknown))
            .with_dir(Some(false));
        let entry = transfers.update(cx, |t, cx| {
            t.begin(
                TransferKind::Export,
                Direction::Down,
                name.clone(),
                Some(id.clone()),
                vec![item],
                cx,
            )
        });
        let token = transfers.update(cx, |t, _| t.cancel_token(entry));
        let size_path = path.clone();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let target = path.display().to_string();
            let job_target = target.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let existed = size_path.exists();
                    // 취소해도 임시 파일에 쓰므로 있던 파일은 그대로다.
                    let result = wslc_core::cancel::scope(&token, || {
                        backend.export_container(&id, &job_target)
                    });
                    let size = crate::transfers::file_size(&size_path);
                    (result, size, existed)
                })
                .await;
            let (result, size, existed) = result;
            let outcome = result.as_ref().map(|_| size).map_err(|e| e.to_string());
            let replace = if existed {
                Replace::Overwrote
            } else {
                Replace::New
            };
            cx.update(|cx| {
                transfers.update(cx, |t, cx| t.finish_one(entry, outcome, Some(replace), cx))
            });
            let _ = window_handle.update(cx, |_, window, cx| match result {
                Ok(()) => crate::ui::notify_saved(
                    window,
                    cx,
                    tr!(
                        "{name}의 파일 시스템을 {target}에 내보냈습니다.",
                        "Exported the filesystem of {name} to {target}."
                    ),
                    path.clone(),
                    Some(entry),
                ),
                Err(err) => crate::ui::notify_transfer_error(
                    window,
                    cx,
                    tr!("{name}을(를) 내보내지 못했습니다", "Couldn't export {name}"),
                    &err.into(),
                    entry,
                ),
            });
            cx.update(|cx| {
                store_handle.update(cx, |s, cx| {
                    s.busy.remove(&busy_id);
                    cx.notify();
                })
            });
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// 앱 창으로 컨테이너 셸을 연다.
    /// 덜 쓰는 일과 wslc에 없어 세션 Docker로 하는 일을 모은 메뉴.
    fn more_menu(
        &self,
        running: bool,
        paused: bool,
        limits: (Option<String>, Option<String>),
    ) -> impl IntoElement {
        let (store, id) = (self.store.clone(), self.id.clone());
        Button::new(DETAIL_MORE_ID)
            .small()
            .outline()
            .icon(style::icon(IconName::Ellipsis))
            .tooltip(tr(
                "더 보기: 연결, 일시 중지, 프로세스, 바뀐 파일, 이미지로 만들기, 자원 제한",
                "More: attach, pause, processes, changed files, save as image, limits",
            ))
            .accessibility_label(tr("더 보기", "More"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let s = || (store.clone(), id.clone());
                let (a, b, c, d, e, f, g) = (s(), s(), s(), s(), s(), s(), s());
                let limits = limits.clone();
                menu.item(
                    PopupMenuItem::new(tr("연결(attach)", "Attach"))
                        .icon(style::icon(IconName::Plug))
                        .disabled(!running)
                        .on_click(move |_, window, cx| {
                            crate::container_tools::attach(&a.0, &a.1, window, cx)
                        }),
                )
                .item(
                    PopupMenuItem::new(if paused {
                        tr("다시 계속", "Resume")
                    } else {
                        tr("일시 중지", "Pause")
                    })
                    .icon(style::icon(if paused {
                        IconName::Play
                    } else {
                        IconName::Pause
                    }))
                    .disabled(!running)
                    .on_click(move |_, window, cx| {
                        crate::container_tools::toggle_pause(&b.0, &b.1, paused, window, cx)
                    }),
                )
                .item(
                    PopupMenuItem::new(tr("프로세스 보기", "Show processes"))
                        .icon(style::icon(IconName::Cpu))
                        .disabled(!running)
                        .on_click(move |_, window, cx| {
                            crate::container_tools::show_processes(&c.0, &c.1, window, cx)
                        }),
                )
                .item(
                    PopupMenuItem::new(tr("바뀐 파일 보기", "Show changed files"))
                        .icon(style::icon(IconName::FileDiff))
                        .on_click(move |_, window, cx| {
                            crate::container_tools::show_changes(&d.0, &d.1, window, cx)
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new(tr(
                        "같은 설정으로 다시 만들기",
                        "Recreate with the same settings",
                    ))
                    .icon(style::icon(IconName::RotateCw))
                    .on_click(move |_, window, cx| {
                        crate::container_tools::open_recreate(&g.0, &g.1, window, cx)
                    }),
                )
                .item(
                    PopupMenuItem::new(tr("이미지로 만들기", "Save as image"))
                        .icon(style::icon(IconName::ImagePlus))
                        .on_click(move |_, window, cx| {
                            crate::container_tools::open_commit(&e.0, &e.1, window, cx)
                        }),
                )
                .item(
                    PopupMenuItem::new(tr("자원 제한 바꾸기", "Change resource limits"))
                        .icon(style::icon(IconName::Gauge))
                        .on_click(move |_, window, cx| {
                            crate::container_tools::open_limits(
                                &f.0,
                                &f.1,
                                limits.clone(),
                                window,
                                cx,
                            )
                        }),
                )
            })
    }

    pub fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, shell, backend) = {
            let store = self.store.read(cx);
            (
                store.display_name(&self.id),
                store.terminal_shell.clone(),
                store.backend(),
            )
        };
        match backend.terminal_command(&self.id, &shell) {
            Ok(command) => {
                let title = name.clone();
                crate::terminal::open_or_notify(&title, name, command, window, cx);
            }
            Err(err) => {
                let title = crate::terminal::open_failed(&name);
                crate::ui::notify_error(window, cx, title, &AppError::from(err));
            }
        }
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.seen = fingerprint(self.store.read(cx), &self.id);
        if !matches!(self.state, DetailState::Loaded(_)) {
            self.state = DetailState::Loading;
        }
        let task = self
            .store
            .update(cx, |store, cx| store.inspect(self.id.clone(), cx));
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.state = match result {
                    Ok(detail) => DetailState::Loaded(Box::new(detail)),
                    Err(err) => DetailState::Failed(err),
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub fn show_tab(&mut self, tab: DetailTab, window: &mut Window, cx: &mut Context<Self>) {
        if tab == DetailTab::Logs && self.logs.is_none() {
            let store = self.store.clone();
            let id = self.id.clone();
            self.logs = Some(cx.new(|cx| LogView::new(store, id, window, cx)));
        }
        self.tab = tab;
        cx.notify();
    }

    fn render_usage(&self, theme: &gpui_kit::component::Theme, cx: &App) -> AnyElement {
        let store = self.store.read(cx);
        let muted = theme.muted_foreground;
        let Some(stats) = store.stats.get(&self.id) else {
            // 실행 중이면 첫 값을 기다리는 중이다(몇 초마다 읽는다).
            let running = store.container(&self.id).is_some_and(|c| c.is_running());
            return div()
                .id(USAGE_ID)
                .child(
                    style::card(cx)
                        .p_6()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .text_color(muted)
                        .when(running, |c| {
                            c.child(style::icon(IconName::LoaderCircle).size_5()).child(
                                div()
                                    .id(USAGE_WAITING_ID)
                                    .child(tr("사용량을 읽는 중입니다…", "Reading usage…"))
                                    .test_support(),
                            )
                        })
                        .when(!running, |c| {
                            c.child(style::icon(IconName::Gauge).size_5()).child(tr(
                                "실행 중일 때만 사용량을 볼 수 있습니다.",
                                "Usage is available only while running.",
                            ))
                        }),
                )
                .test_support()
                .into_any_element();
        };
        let history: Vec<StatsSample> = store
            .stats_history
            .get(&self.id)
            .map(|h| h.iter().copied().collect())
            .unwrap_or_default();
        let mem = stats
            .mem_used_bytes()
            .map(format_bytes)
            .unwrap_or_else(|| stats.mem_usage.clone());
        let cpu_values: Vec<f32> = history.iter().map(|s| s.cpu_percent).collect();
        let mem_values: Vec<f32> = history.iter().map(|s| s.mem_percent).collect();
        let cpu_max = cpu_values.iter().copied().fold(1.0_f32, f32::max);
        let mem_max = mem_values.iter().copied().fold(1.0_f32, f32::max);
        div()
            .id(USAGE_ID)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_2p5()
                    .child(
                        style::card(cx)
                            .flex_1()
                            .min_w_0()
                            .p_3()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .justify_between()
                                    .gap_2()
                                    .child(div().text_xs().text_color(muted).child("CPU"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("max {cpu_max:.1}%")),
                                    ),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .font_family(style::mono_font())
                                    .child(stats.cpu_perc.clone()),
                            )
                            .child(sparkline(&cpu_values, theme.chart_1, theme.sidebar)),
                    )
                    .child(
                        style::card(cx)
                            .flex_1()
                            .min_w_0()
                            .p_3()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(tr("메모리", "Memory")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("max {mem_max:.1}%")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .font_family(style::mono_font())
                                            .truncate()
                                            .child(mem),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(stats.mem_perc.clone()),
                                    ),
                            )
                            .child(sparkline(&mem_values, theme.chart_2, theme.sidebar)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2p5()
                    .child(
                        style::card(cx)
                            .flex_1()
                            .min_w_0()
                            .p_3()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(tr("네트워크 (받음 / 보냄)", "Network (in / out)")),
                            )
                            .child(style::mono(or_dash(&stats.net_io)).text_sm()),
                    )
                    .child(
                        style::card(cx)
                            .flex_1()
                            .min_w_0()
                            .p_3()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(tr("디스크 (읽음 / 씀)", "Disk (read / write)")),
                            )
                            .child(style::mono(or_dash(&stats.block_io)).text_sm()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_1()
                    .text_xs()
                    .text_color(muted)
                    .child(tr!("프로세스 수: {}", "Processes: {}", stats.pids))
                    .child(tr!(
                        "최근 {}회, {}초마다",
                        "Last {} samples, every {}s",
                        history.len(),
                        crate::store::STATS_INTERVAL.as_secs()
                    )),
            )
            .test_support()
            .into_any_element()
    }
}

/// 시계열 막대 차트: 오른쪽 끝에 최신 값이 오도록 배치한다(적은 샘플도 진행률 바처럼 보이지 않게).
fn sparkline(values: &[f32], color: Hsla, background: Hsla) -> Div {
    const HEIGHT: f32 = 36.;
    const SLOTS: usize = 28;
    let max = values.iter().copied().fold(1.0_f32, f32::max);
    let recent = &values[values.len().saturating_sub(SLOTS)..];
    let last_ix = recent.len().saturating_sub(1);
    div()
        .flex()
        .items_end()
        .justify_end()
        .gap(px(2.))
        .h(px(HEIGHT))
        .w_full()
        .px_1p5()
        .pt_1()
        .bg(background)
        .rounded_sm()
        .children(recent.iter().enumerate().map(|(ix, v)| {
            let h = (v / max * (HEIGHT - 4.)).clamp(2.0, HEIGHT - 4.);
            let bar_color = if ix == last_ix {
                color
            } else {
                color.opacity(0.65)
            };
            div().w(px(5.)).h(px(h)).rounded_t(px(2.)).bg(bar_color)
        }))
}

fn section(title: &'static str, body: impl IntoElement, muted: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().text_color(muted).child(title))
        .child(body)
}

/// 게시한 포트. 실행 중이면 줄마다 브라우저로 열기·주소 복사 버튼.
fn ports(id: &str, d: &ContainerDetail, running: bool) -> Div {
    let endpoints = d.endpoints();
    if !running || endpoints.is_empty() {
        return lines(
            d.published_ports(),
            tr("게시한 포트 없음", "No published ports"),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .children(endpoints.iter().map(|e| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().truncate().child(format!(
                    "{} → {}",
                    e.address(),
                    e.target()
                )))
                .child(crate::endpoints_view::endpoint_actions(id, e))
        }))
}

fn lines(items: Vec<String>, empty: &'static str) -> Div {
    if items.is_empty() {
        return div().child(empty);
    }
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .children(items.into_iter().map(|line| div().child(line)))
}

/// 재시작 정책과 그 정책이 다시 시작한 횟수. 정책이 없으면 `None`. wslc는 횟수를 3.1.0부터 준다.
fn restart_line(detail: &ContainerDetail) -> Option<String> {
    let policy = RestartPolicy::from_inspect(detail.host_config.restart_policy.as_ref()?);
    if policy == RestartPolicy::No {
        return None;
    }
    let label = crate::run_form::restart_label(policy);
    Some(match detail.restart_count {
        0 => tr!("재시작 정책: {label}", "Restart policy: {label}"),
        n => tr!(
            "재시작 정책: {label} · 지금까지 {n}번 다시 시작",
            "Restart policy: {label} · restarts so far: {n}"
        ),
    })
}

#[cfg(test)]
mod restart_tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn restart_policy_and_count_are_shown_only_when_set() {
        let line = |v: serde_json::Value| restart_line(&ContainerDetail::from_value(v).unwrap());
        assert_eq!(line(serde_json::json!({})), None);
        assert_eq!(
            line(serde_json::json!({"HostConfig": {"RestartPolicy": {"Name": "no"}}})),
            None
        );
        // 3.1.0 전에는 횟수가 오지 않는다.
        let old = line(serde_json::json!({"HostConfig": {"RestartPolicy": {"Name": "always"}}}));
        assert!(old.is_some_and(|l| !l.contains('·')));
        let new = line(serde_json::json!({
            "RestartCount": 7,
            "HostConfig": {"RestartPolicy": {"Name": "on-failure", "MaximumRetryCount": 9}}
        }));
        assert!(new.is_some_and(|l| l.contains('7') && l.contains('9')));
    }
}

/// RFC 3339 시각을 이 PC의 시간대로 초까지: `2026-11-17 09:30:22`. 시간대로 바꾸지 못하면
/// 끝에 ` UTC`. 읽을 수 없거나 Docker의 "없음"(`0001-01-01…`)이면 `None`.
fn local_time(text: &str) -> Option<String> {
    wslc_core::files::parse_rfc3339(text).map(|secs| {
        let (date, time, utc) = wslc_core::files::local_date_time(secs);
        format!("{date} {time}{}", if utc { " UTC" } else { "" })
    })
}

/// 상태 검사 시각(`2026-11-17T00:30:22.98Z`)을 초까지만, 시작 시각과 같은 시간대로.
fn short_time(text: &str) -> String {
    if let Some(local) = local_time(text) {
        return local;
    }
    // 읽지 못하면 소수 초만 뗀다.
    let utc = text.ends_with('Z');
    let base = text.trim_end_matches('Z');
    let trimmed = base.split('.').next().unwrap_or(base).replace('T', " ");
    if utc {
        format!("{trimmed} UTC")
    } else {
        trimmed
    }
}

/// 최근에 보일 상태 검사 기록 수.
const HEALTH_LOG_SHOWN: usize = 3;

/// 상태 검사 구역: 결과, 검사 명령과 주기, 최근 기록. 상태 검사가 없으면 `None`.
fn health_section(
    d: &ContainerDetail,
    theme: &gpui_kit::component::Theme,
    cx: &App,
) -> Option<AnyElement> {
    use wslc_core::{format_nanos, ContainerHealth};
    let state = d.state.health.as_ref();
    let check = d.config.healthcheck.as_ref();
    let command = check.and_then(|c| c.command());
    if state.is_none() && command.is_none() {
        return None;
    }
    let health = state.and_then(|s| s.health()).filter(|_| d.state.running);
    let result = match (health, state) {
        (Some(h), Some(s)) if s.failing_streak > 0 => tr!(
            "{} (연속 실패 {}회)",
            "{} ({} failures in a row)",
            crate::container_rows::health_label(h),
            s.failing_streak
        ),
        (Some(h), _) => crate::container_rows::health_label(h).to_string(),
        // 멈췄거나 일시 정지한 컨테이너. 아래 기록은 지난 실행 때의 것이다.
        (None, _) => tr(
            "지금은 검사하지 않음(실행 중이 아님). 아래는 지난 기록입니다.",
            "Not checking now (not running). Results below are from before.",
        )
        .to_string(),
    };
    let result_color = match health {
        Some(ContainerHealth::Unhealthy) => theme.danger,
        Some(ContainerHealth::Starting) => theme.warning,
        Some(ContainerHealth::Healthy) => theme.success,
        None => theme.muted_foreground,
    };

    let mut timing = Vec::new();
    if let Some(c) = check {
        if let Some(v) = c.interval.and_then(format_nanos) {
            timing.push(tr!("간격 {v}", "every {v}"));
        }
        if let Some(v) = c.timeout.and_then(format_nanos) {
            timing.push(tr!("제한 {v}", "timeout {v}"));
        }
        if let Some(v) = c.retries.filter(|r| *r > 0) {
            timing.push(tr!("{v}번 실패 시 비정상", "unhealthy after {v} failures"));
        }
        if let Some(v) = c.start_period.and_then(format_nanos) {
            timing.push(tr!("시작 유예 {v}", "start period {v}"));
        }
    }

    // 최근 기록(새것부터). 출력은 첫 줄만.
    let recent: Vec<String> = state
        .map(|s| {
            s.log
                .iter()
                .rev()
                .take(HEALTH_LOG_SHOWN)
                .map(|entry| {
                    let verdict = if entry.exit_code == 0 {
                        tr("성공", "passed").to_string()
                    } else {
                        tr!("실패(코드 {})", "failed (code {})", entry.exit_code)
                    };
                    let output = entry.output.lines().next().unwrap_or("").trim();
                    let output: String = output.chars().take(80).collect();
                    if output.is_empty() {
                        format!("{} · {verdict}", short_time(&entry.start))
                    } else {
                        format!("{} · {verdict} · {output}", short_time(&entry.start))
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let muted = theme.muted_foreground;
    Some(
        style::card(cx)
            .id(DETAIL_HEALTH_ID)
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(muted)
                            .child(tr("상태 검사", "Health check")),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(result_color.opacity(0.12))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(result_color)
                            .child(result),
                    ),
            )
            .children(command.map(|c| {
                div()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(theme.sidebar)
                    .border_1()
                    .border_color(theme.border)
                    .child(style::mono(c).text_xs())
            }))
            .children(
                (!timing.is_empty())
                    .then(|| div().text_xs().text_color(muted).child(timing.join(" · "))),
            )
            .children((!recent.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .pt_1p5()
                    .border_t_1()
                    .border_color(theme.border)
                    .children(
                        recent
                            .into_iter()
                            .map(|line| div().text_xs().text_color(muted).child(line)),
                    )
            }))
            .test_support()
            .into_any_element(),
    )
}

impl ContainerDetailView {
    /// 패널 폭을 바꾼다. 끄는 동안은 메모리에서만 바꾸고, 멈추고 잠시 뒤 한 번 저장한다.
    pub(crate) fn resize(&mut self, width: f32, cx: &mut Context<Self>) {
        if (saved_width(cx) - width).abs() < 0.5 {
            return;
        }
        crate::settings::AppSettings::set(cx, |s| s.detail_width = width);
        cx.notify();
        self._save_width = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            cx.update(|cx| crate::settings::AppSettings::save(cx));
        }));
    }
}

impl Render for ContainerDetailView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let container = self.store.read(cx).container(&self.id).cloned();
        let state = container
            .as_ref()
            .map(|c| c.state.clone())
            .unwrap_or_default();
        // 일시 중지도 실행 중으로 본다(Docker Engine은 상태를 `paused`로 따로 보고한다).
        let running = container.as_ref().is_some_and(|c| c.is_running());
        let paused = container.as_ref().is_some_and(|c| c.is_paused());
        // 멈춰 있는 프로세스에는 셸을 띄울 수 없다.
        let can_exec = container.as_ref().is_some_and(|c| c.can_exec());
        // 지금 자원 제한(상세를 읽었으면). 바꾸기 대화 상자에 채운다.
        let limits = match &self.state {
            DetailState::Loaded(d) => current_limits(&d.host_config),
            _ => (None, None),
        };
        // wslc는 멈춘(exited)·만들기만 한(created) 컨테이너만 내보낸다.
        let exportable = matches!(state.as_str(), "exited" | "created");
        let exporting = self.store.read(cx).busy.contains(&self.id);
        let (state_label, state_color) = match &container {
            Some(c) => style::container_status(c, cx),
            None => {
                let (label, color) = style::container_state(&state, cx);
                (label.to_string(), color)
            }
        };

        // 위 줄: 이름과 상태, 새로 고침·닫기. 아래 줄: 동작 버튼. 버튼이 늘어도 이름이 잘리지 않는다.
        let title_row = div()
            .flex()
            .items_start()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(match &self.state {
                                DetailState::Loaded(d) => {
                                    crate::engines::titled(d.name.trim_start_matches('/'))
                                }
                                _ => crate::engines::short_id(&self.id),
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(style::status_dot(state_label, state_color))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(style::mono(crate::engines::short_id(&self.id)))
                                    .child(style::copy_icon_button(
                                        DETAIL_COPY_ID,
                                        crate::engines::short_id(&self.id),
                                        tr("ID 복사", "Copy ID"),
                                        tr("컨테이너 ID를 복사했습니다.", "Copied container ID."),
                                    )),
                            ),
                    ),
            )
            // 상세 패널이 좁아 단추 줄 대신 제목 줄의 아이콘들 곁에 둔다.
            .child(self.more_menu(running, paused, limits))
            .child(
                style::tool_button(
                    "detail-refresh",
                    IconName::RefreshCw,
                    tr("새로 고침", "Refresh"),
                )
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            )
            .child(
                style::tool_button(DETAIL_CLOSE_ID, IconName::Close, tr("닫기", "Close"))
                    .small()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(CloseDetail))),
            );

        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                Button::new(DETAIL_TERMINAL_ID)
                    .small()
                    .outline()
                    .icon(style::icon(IconName::SquareTerminal))
                    .label(tr("터미널", "Terminal"))
                    .tooltip(tr(
                        "앱 창에서 컨테이너 셸을 엽니다",
                        "Open a container shell in an app window",
                    ))
                    .disabled(!can_exec)
                    .on_click(cx.listener(|this, _, window, cx| this.open_terminal(window, cx))),
            )
            .child(
                Button::new(DETAIL_FILES_ID)
                    .small()
                    .outline()
                    .icon(style::icon(IconName::Folder))
                    .label(tr("파일", "Files"))
                    .tooltip(tr(
                        "Windows 폴더와 나란히 놓고 파일을 주고받는 창을 엽니다",
                        "Open a window to browse files and transfer them to and from Windows",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        crate::file_transfer::open(this.store.clone(), this.id.clone(), window, cx)
                    })),
            )
            .child(
                Button::new(DETAIL_EXTERNAL_TERMINAL_ID)
                    .small()
                    .outline()
                    .icon(style::icon(IconName::ExternalLink))
                    .label(tr("콘솔", "Console"))
                    .tooltip(tr(
                        "Windows 콘솔 창에서 셸을 엽니다",
                        "Open a shell in a Windows console window",
                    ))
                    .disabled(!can_exec)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let id = this.id.clone();
                        this.store
                            .update(cx, |store, cx| store.open_terminal(id, cx));
                    })),
            )
            .child(
                Button::new(DETAIL_EXPORT_ID)
                    .small()
                    .outline()
                    .icon(style::icon(IconName::Archive))
                    .label(tr("내보내기", "Export"))
                    .tooltip(if exportable {
                        tr(
                            "파일 시스템을 tar로 내보냅니다",
                            "Export the filesystem as a tar",
                        )
                    } else {
                        tr(
                            "멈춘 컨테이너만 내보낼 수 있습니다",
                            "Only a stopped container can be exported",
                        )
                    })
                    .loading(exporting)
                    .disabled(!exportable || exporting)
                    .on_click(cx.listener(|this, _, window, cx| this.pick_export(window, cx))),
            );
        let header = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(title_row)
            .child(actions);

        // 탭은 한 덩어리(세그먼트)로 묶어 보여 준다.
        let tabs = div()
            .flex()
            .gap_0p5()
            .p_0p5()
            .rounded_md()
            .bg(theme.muted)
            .children(DetailTab::ALL.into_iter().map(|tab| {
                let current = self.tab == tab;
                Button::new(tab.tab_id())
                    .small()
                    .ghost()
                    .flex_1()
                    .label(tab.label())
                    .selected(current)
                    .when(current, |b| b.bg(style::segment_fill(cx)).shadow_xs())
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.show_tab(tab, window, cx)),
                    )
            }));

        let content: AnyElement = match self.tab {
            DetailTab::Logs => match &self.logs {
                Some(logs) => logs.clone().into_any_element(),
                None => div().into_any_element(),
            },
            DetailTab::Usage => div()
                .id("detail-scroll")
                .flex_1()
                .overflow_y_scroll()
                .child(self.render_usage(&theme, cx))
                .into_any_element(),
            DetailTab::Info => div()
                .id("detail-scroll")
                .flex_1()
                .overflow_y_scroll()
                .child(self.render_info(&theme, cx))
                .into_any_element(),
        };

        div()
            .id(DETAIL_ID)
            .flex()
            .flex_col()
            .gap_3()
            .h_full()
            // 폭은 탭과 상관없이 같다(가장 넓은 로그 탭 기준). 왼쪽 가장자리를 끌어 바꾸고,
            // 두 번 누르면 기본 폭으로 돌아간다. 창이 좁으면 목록 몫을 남기고 줄인다.
            .w(px(fit_width(
                saved_width(cx),
                f32::from(window.viewport_size().width),
            )))
            .relative()
            .flex_shrink_0()
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ResizeDetail>, window, cx| {
                    let viewport = f32::from(window.viewport_size().width);
                    let width = viewport - f32::from(event.event.position.x);
                    this.resize(fit_width(width, viewport), cx);
                }),
            )
            .child(
                gpui_kit::component::resizable::resize_handle::<ResizeDetail, ResizeDetail>(
                    DETAIL_RESIZE_ID,
                    Axis::Horizontal,
                )
                .inside(gpui_kit::component::resizable::HandleEdge::Leading)
                .on_drag(ResizeDetail, |drag, _, _, cx| cx.new(|_| drag.clone()))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    if event.click_count() >= 2 {
                        this.resize(DETAIL_DEFAULT_WIDTH, cx)
                    }
                })),
            )
            .p_4()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            // 목록 위에 겹쳐 뜰 때는 그림자로 목록과 떨어져 보이게 한다.
            .when(
                {
                    let viewport = f32::from(window.viewport_size().width);
                    overlays(fit_width(saved_width(cx), viewport), viewport)
                },
                |d| d.shadow_lg(),
            )
            .text_sm()
            .child(header)
            .child(tabs)
            .child(div().flex().flex_col().flex_1().min_h_0().child(content))
            .test_support()
    }
}

impl ContainerDetailView {
    fn render_info(&self, theme: &gpui_kit::component::Theme, cx: &mut Context<Self>) -> Div {
        let muted = theme.muted_foreground;
        match &self.state {
            DetailState::Loading => div()
                .text_color(muted)
                .child(tr("불러오는 중…", "Loading…")),
            DetailState::Failed(err) => div()
                .text_color(theme.danger)
                .child(err.message.clone())
                .children(err.hint().map(|hint| div().child(hint))),
            DetailState::Loaded(d) => {
                let state = &d.state;
                let running = state.running;
                let mut status = vec![if state.running {
                    crate::container_rows::state_label(&state.status).to_string()
                } else {
                    tr!(
                        "{} (종료 코드 {})",
                        "{} (exit code {})",
                        crate::container_rows::state_label(&state.status),
                        state.exit_code
                    )
                }];
                // 이 PC의 시간대로. 시작한 적 없으면 Docker는 `0001-01-01…`을 쓰므로 뺀다.
                if let Some(started) = local_time(&state.started_at) {
                    status.push(tr!("시작: {}", "Started: {}", started));
                }
                if !state.running {
                    if let Some(finished) = local_time(&state.finished_at) {
                        status.push(tr!("종료: {}", "Finished: {}", finished));
                    }
                }
                status.extend(restart_line(d));
                let command = [
                    command_line(&d.config.entrypoint),
                    command_line(&d.config.cmd),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
                let mounts = d
                    .mounts
                    .iter()
                    .map(|m| {
                        format!(
                            "[{}] {} → {}{}",
                            m.kind,
                            if m.source.is_empty() {
                                crate::engines::name(&m.name)
                            } else {
                                &m.source
                            },
                            m.destination,
                            if m.read_write {
                                ""
                            } else {
                                tr(" (읽기 전용)", " (read-only)")
                            }
                        )
                    })
                    .collect();
                let networks = d
                    .network_settings
                    .networks
                    .iter()
                    .map(|(name, ep)| format!("{}: {}", crate::engines::name(name), ep.ip_address))
                    .collect();
                let env: Vec<String> = d
                    .config
                    .env
                    .iter()
                    .flatten()
                    .map(|entry| {
                        if self.reveal_env {
                            entry.clone()
                        } else {
                            mask_env(entry)
                        }
                    })
                    .collect();
                let labels = d
                    .config
                    .labels
                    .iter()
                    .flatten()
                    // wslc 내부용 메타데이터는 길고 사람이 읽을 일이 없어 숨긴다.
                    .filter(|(key, _)| !key.starts_with("com.microsoft.wsl."))
                    // Compose 프로젝트 값에는 엔진 접두어가 붙어 있다.
                    .map(|(key, value)| format!("{key}={}", crate::engines::name(value)))
                    .collect();

                let image_name = {
                    let image = crate::engines::name(&d.config.image);
                    image.strip_prefix("sha256:").unwrap_or(image).to_string()
                };
                let kv = |label: &'static str, body: AnyElement| {
                    div()
                        .flex()
                        .items_start()
                        .gap_3()
                        .child(
                            div()
                                .w(px(76.))
                                .flex_shrink_0()
                                .text_xs()
                                .pt_0p5()
                                .text_color(muted)
                                .child(label),
                        )
                        .child(div().flex_1().min_w_0().child(body))
                };
                let overview_card = style::card(cx)
                    .p_3()
                    .gap_2()
                    .child(kv(
                        tr("상태", "State"),
                        lines(status, "").into_any_element(),
                    ))
                    .child(kv(
                        tr("이미지", "Image"),
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(style::mono(image_name.clone()).flex_1().min_w_0())
                            .child(style::copy_icon_button(
                                DETAIL_COPY_IMAGE_ID,
                                image_name,
                                tr("이미지 이름 복사", "Copy image name"),
                                tr("이미지 이름을 복사했습니다.", "Copied image name."),
                            ))
                            .into_any_element(),
                    ));
                let runtime_card = style::card(cx)
                    .p_3()
                    .gap_2p5()
                    .child(section(
                        tr("명령", "Command"),
                        if command.is_empty() {
                            div().text_color(muted).child("—").into_any_element()
                        } else {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .bg(theme.sidebar)
                                .border_1()
                                .border_color(theme.border)
                                .child(style::mono(command.clone()).text_xs().flex_1().min_w_0())
                                .child(style::copy_icon_button(
                                    DETAIL_COPY_COMMAND_ID,
                                    command,
                                    tr("명령 복사", "Copy command"),
                                    tr("실행 명령을 복사했습니다.", "Copied command."),
                                ))
                                .into_any_element()
                        },
                        muted,
                    ))
                    .child(section(
                        tr("포트", "Ports"),
                        ports(&self.id, d, running),
                        muted,
                    ))
                    .child(section(
                        tr("마운트", "Mounts"),
                        lines(mounts, tr("없음", "None")),
                        muted,
                    ))
                    .child(section(
                        tr("네트워크", "Networks"),
                        lines(networks, tr("없음", "None")),
                        muted,
                    ));
                let env_card = style::card(cx)
                    .p_3()
                    .gap_2p5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(tr("환경 변수", "Environment variables")),
                                    )
                                    .child(
                                        Button::new(REVEAL_ENV_ID)
                                            .xsmall()
                                            .outline()
                                            .icon(style::icon(if self.reveal_env {
                                                IconName::EyeOff
                                            } else {
                                                IconName::Eye
                                            }))
                                            .label(if self.reveal_env {
                                                tr("값 숨기기", "Hide values")
                                            } else {
                                                tr("값 보기", "Show values")
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reveal_env = !this.reveal_env;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                lines(env, tr("없음", "None"))
                                    .id(ENV_LIST_ID)
                                    .p_2()
                                    .rounded_md()
                                    .bg(theme.sidebar)
                                    .border_1()
                                    .border_color(theme.border)
                                    .font_family(crate::style::mono_font())
                                    .text_xs()
                                    .test_support(),
                            ),
                    )
                    .child(section(
                        tr("라벨", "Labels"),
                        lines(labels, tr("없음", "None")),
                        muted,
                    ));

                div()
                    .flex()
                    .flex_col()
                    .gap_2p5()
                    .child(overview_card)
                    .children(health_section(d, theme, cx))
                    .child(runtime_card)
                    .child(env_card)
                    .child(
                        div().flex().child(
                            Button::new(SHOW_RAW_ID)
                                .xsmall()
                                .outline()
                                .icon(style::icon(IconName::FileText))
                                .label(if self.show_raw {
                                    tr("원본 JSON 닫기", "Hide raw JSON")
                                } else {
                                    tr("원본 JSON 보기", "Show raw JSON")
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_raw = !this.show_raw;
                                    cx.notify();
                                })),
                        ),
                    )
                    .children(self.show_raw.then(|| {
                        div()
                            .id(RAW_JSON_ID)
                            .p_2()
                            .rounded_md()
                            .bg(style::card_bg(cx))
                            .border_1()
                            .border_color(theme.border)
                            .font_family(crate::style::mono_font())
                            .text_xs()
                            .child(d.raw_json(self.reveal_env))
                            .test_support()
                    }))
            }
        }
    }
}

#[cfg(test)]
mod short_time_tests {
    #[test]
    fn same_format_with_or_without_fraction() {
        // 이 PC의 시간대로 바뀌므로 값 대신 꼴을 본다.
        let a = super::short_time("2026-11-17T00:30:22.98Z");
        assert_eq!(a, super::short_time("2026-11-17T00:30:22Z"));
        assert_eq!(a, super::short_time("2026-11-17T09:30:22+09:00"));
        assert!(a.ends_with(":22") || a.ends_with(":22 UTC"), "{a}");
        // 시간대가 없어 읽지 못하면 소수 초만 뗀다.
        assert_eq!(
            super::short_time("2026-11-17T00:30:22.5"),
            "2026-11-17 00:30:22"
        );
        assert_eq!(super::local_time("0001-01-01T00:00:00Z"), None);
    }
}

/// 상세의 자원 제한을 양식 값으로(`2g`, `512m`, `1.5`). 제한이 없으면 비운다.
fn current_limits(host: &wslc_core::HostConfig) -> (Option<String>, Option<String>) {
    const MIB: i64 = 1024 * 1024;
    let memory = match host.memory {
        m if m <= 0 => None,
        m if m % (1024 * MIB) == 0 => Some(format!("{}g", m / (1024 * MIB))),
        m if m % MIB == 0 => Some(format!("{}m", m / MIB)),
        m => Some(format!("{}k", m / 1024)),
    };
    let cpus = (host.nano_cpus > 0).then(|| {
        let text = format!("{:.2}", host.nano_cpus as f64 / 1e9);
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    });
    (memory, cpus)
}

#[cfg(test)]
mod limit_tests {
    #[test]
    fn limits_become_form_values() {
        let host = |memory, nano_cpus| wslc_core::HostConfig {
            memory,
            nano_cpus,
            ..Default::default()
        };
        assert_eq!(super::current_limits(&host(0, 0)), (None, None));
        assert_eq!(
            super::current_limits(&host(2 << 30, 1_500_000_000)),
            (Some("2g".into()), Some("1.5".into()))
        );
        assert_eq!(
            super::current_limits(&host(512 << 20, 2_000_000_000)),
            (Some("512m".into()), Some("2".into()))
        );
    }
}
