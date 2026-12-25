//! 설정 → Docker 엔진: wslc와 함께 볼 WSL 배포판의 Docker Engine을 고른다.
//!
//! 배포판 목록은 `wsl.exe --list`로 읽고(배포판을 켜지 않는다), 실행 중인 배포판과 이미 켠
//! 배포판만 Docker를 확인한다. 멈춘 배포판은 "확인"을 눌러야 켜서 확인한다.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    switch::Switch,
    ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::docker::{self, DockerStatus};
use wslc_core::i18n::tr;

use crate::engines;
use crate::store::Store;
use crate::style;

pub const ENGINES_REFRESH_ID: &str = "engines-refresh";

/// (모든 배포판, 실행 중인 배포판).
pub type DistroLists = (Vec<String>, Vec<String>);

/// 배포판 찾기·확인 방법. 테스트와 스크린샷은 실제 `wsl.exe` 대신 이것을 전역으로 둔다.
#[derive(Clone, Copy)]
pub struct DistroProbe {
    /// (모든 배포판, 실행 중인 배포판).
    pub list: fn() -> wslc_core::Result<DistroLists>,
    pub probe: fn(&str) -> DockerStatus,
}

impl Global for DistroProbe {}

impl DistroProbe {
    fn real() -> Self {
        Self {
            list: || Ok((docker::list_distros(false)?, docker::list_distros(true)?)),
            probe: docker::probe,
        }
    }

    fn get(cx: &App) -> Self {
        cx.try_global::<DistroProbe>()
            .copied()
            .unwrap_or_else(Self::real)
    }
}

pub fn engine_switch_id(distro: &str) -> ElementId {
    SharedString::from(format!("engine-switch-{distro}")).into()
}

pub fn engine_check_id(distro: &str) -> ElementId {
    SharedString::from(format!("engine-check-{distro}")).into()
}

#[derive(Debug, Clone, PartialEq)]
pub struct DistroRow {
    pub name: String,
    pub running: bool,
    /// 확인한 Docker 상태. 확인하지 않았으면 `None`.
    pub status: Option<DockerStatus>,
    pub checking: bool,
}

pub struct EngineSettings {
    store: Entity<Store>,
    pub(crate) rows: Vec<DistroRow>,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    loaded: bool,
}

impl EngineSettings {
    pub fn new(store: Entity<Store>) -> Self {
        Self {
            store,
            rows: Vec::new(),
            loading: false,
            error: None,
            loaded: false,
        }
    }

    /// 처음 볼 때 한 번 읽는다.
    pub fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if !self.loaded {
            self.reload(cx);
        }
    }

    /// 배포판 목록을 다시 읽고, 실행 중이거나 켜 둔 배포판의 Docker를 확인한다.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.loaded = true;
        self.error = None;
        cx.notify();
        let list = DistroProbe::get(cx).list;
        cx.spawn(async move |this, cx| {
            let listed = cx.background_executor().spawn(async move { list() }).await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match listed {
                    Ok((all, running)) => {
                        let enabled = engines::docker_distros(cx);
                        // 켜 두었지만 지금 목록에 없는 배포판(지워짐)도 끌 수 있게 남긴다.
                        let mut names = all;
                        for name in &enabled {
                            if !names.contains(name) {
                                names.push(name.clone());
                            }
                        }
                        let previous = std::mem::take(&mut this.rows);
                        this.rows = names
                            .into_iter()
                            .map(|name| DistroRow {
                                running: running.contains(&name),
                                status: previous
                                    .iter()
                                    .find(|r| r.name == name)
                                    .and_then(|r| r.status.clone()),
                                checking: false,
                                name,
                            })
                            .collect();
                        let to_check: Vec<String> = this
                            .rows
                            .iter()
                            .filter(|r| r.running || enabled.contains(&r.name))
                            .map(|r| r.name.clone())
                            .collect();
                        for name in to_check {
                            this.check(name, false, cx);
                        }
                    }
                    Err(err) => this.error = Some(err.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 배포판의 Docker를 확인한다(멈춰 있으면 켠다). `enable_if_ready`면 쓸 수 있을 때 켠다.
    pub fn check(&mut self, name: String, enable_if_ready: bool, cx: &mut Context<Self>) {
        let Some(row) = self.rows.iter_mut().find(|r| r.name == name) else {
            return;
        };
        if row.checking {
            return;
        }
        row.checking = true;
        cx.notify();
        let probe = DistroProbe::get(cx).probe;
        cx.spawn(async move |this, cx| {
            let probe_name = name.clone();
            let status = cx
                .background_executor()
                .spawn(async move { probe(&probe_name) })
                .await;
            this.update(cx, |this, cx| {
                let ready = status.is_ready();
                if let Some(row) = this.rows.iter_mut().find(|r| r.name == name) {
                    row.checking = false;
                    // 확인하느라 배포판이 켜졌다.
                    row.running = row.running || !matches!(status, DockerStatus::Failed(_));
                    row.status = Some(status);
                }
                if enable_if_ready && ready {
                    this.set_enabled(&name, true, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 배포판을 함께 보기에 넣거나 뺀다. 목록과 실시간 연결을 다시 시작한다.
    pub fn set_enabled(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        let mut distros = engines::docker_distros(cx);
        let had = distros.iter().any(|d| d == name);
        if on == had {
            return;
        }
        if on {
            distros.push(name.to_string());
        } else {
            distros.retain(|d| d != name);
        }
        engines::set_docker_distros(distros, cx);
        self.store.update(cx, |store, cx| store.engines_changed(cx));
        cx.notify();
    }

    fn toggle(&mut self, name: String, on: bool, cx: &mut Context<Self>) {
        let ready = self
            .rows
            .iter()
            .find(|r| r.name == name)
            .and_then(|r| r.status.as_ref())
            .is_some_and(DockerStatus::is_ready);
        if on && !ready {
            // 확인한 적이 없거나 쓸 수 없던 배포판: 먼저 확인하고 쓸 수 있으면 켠다.
            self.check(name, true, cx);
        } else {
            self.set_enabled(&name, on, cx);
        }
    }
}

impl Render for EngineSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let enabled = engines::docker_distros(cx);
        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .map(|row| {
                let on = enabled.contains(&row.name);
                let (status_text, status_color) = match (&row.status, row.checking) {
                    (_, true) => (tr("확인하는 중…", "Checking…").to_string(), muted),
                    (Some(DockerStatus::Ready { version }), _) => {
                        (format!("Docker Engine {version}"), theme.success)
                    }
                    // 설치되지 않은 것은 문제가 아니다. 쓰려다 막힌 경우만 경고 색.
                    (Some(DockerStatus::NotInstalled), _) => {
                        (DockerStatus::NotInstalled.describe(), muted)
                    }
                    (Some(other), _) => (other.describe(), theme.warning),
                    (None, _) if !row.running => (
                        tr(
                            "멈춰 있음. '확인'을 누르면 배포판을 켜서 확인합니다.",
                            "Stopped. Select Check to start the distribution and check it.",
                        )
                        .to_string(),
                        muted,
                    ),
                    (None, _) => (tr("확인하지 않음", "Not checked").to_string(), muted),
                };
                let name = row.name.clone();
                let check_name = row.name.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().text_sm().child(row.name.clone()))
                                    .when(row.running, |d| {
                                        d.child(
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(theme.success.opacity(0.14))
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.success)
                                                .child(tr("실행 중", "running")),
                                        )
                                    }),
                            )
                            .child(div().text_xs().text_color(status_color).child(status_text)),
                    )
                    .child(
                        Button::new(engine_check_id(&row.name))
                            .small()
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr("Docker 확인", "Check Docker"))
                            // 멈춘 배포판의 안내가 이 단추를 '확인'이라 부른다.
                            .when(!row.running && row.status.is_none(), |b| {
                                b.label(tr("확인", "Check"))
                            })
                            .loading(row.checking)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.check(check_name.clone(), false, cx)
                            })),
                    )
                    .child(
                        Switch::new(engine_switch_id(&row.name))
                            .small()
                            .checked(on)
                            .disabled(row.checking)
                            .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                this.toggle(name.clone(), *value, cx)
                            })),
                    )
                    .into_any_element()
            })
            .collect();

        crate::style::card(cx)
            .id("engine-settings")
            .p_4()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Docker 엔진", "Docker engines")),
            )
            .child(div().text_xs().text_color(muted).child(tr(
                "WSL 배포판에 설치한 Docker Engine의 컨테이너·이미지·볼륨·네트워크를 wslc 것과 함께 보여 줍니다. 켠 배포판은 앱이 쓸 때 켜집니다. Docker Desktop은 대상이 아닙니다.",
                "Shows the containers, images, volumes and networks of Docker Engine installed in a WSL distribution together with wslc's. A distribution you turn on here starts when the app uses it. Docker Desktop isn't supported.",
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(muted)
                            .child(tr("배포판", "Distributions")),
                    )
                    .child(
                        style::header_button(
                            ENGINES_REFRESH_ID,
                            IconName::RefreshCw,
                            tr("다시 찾기", "Find again"),
                        )
                        .small()
                        .loading(self.loading)
                        .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                    ),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(theme.danger).child(e))
            })
            .when(
                self.rows.is_empty() && !self.loading && self.error.is_none(),
                |d| {
                    d.child(div().text_sm().text_color(muted).child(tr(
                        "WSL 배포판이 없습니다.",
                        "No WSL distributions.",
                    )))
                },
            )
            .children(rows)
            .child(div().text_xs().text_color(muted).child(tr(
                "Docker는 Docker, Inc.의 상표입니다. 이 앱은 Docker, Inc.와 관계가 없으며 Docker Engine을 설치하거나 바꾸지 않습니다.",
                "Docker is a trademark of Docker, Inc. This app isn't affiliated with Docker, Inc. and doesn't install or change Docker Engine.",
            )))
    }
}
