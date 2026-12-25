//! 이미지 새 버전 확인 대화 상자: 고른 이미지(없으면 태그가 있는 모든 이미지)마다 레지스트리에
//! 태그의 지금 digest를 묻고, 받아 온 것과 다르면 "받기"를 보인다. 누를 때만 돈다.
//!
//! 레지스트리 묻기는 [`wslc_core::registry`]가 한다. 이미지 하나씩 차례로 묻는다(레지스트리의
//! 요청 횟수 제한을 아끼려고).

use std::sync::Arc;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    dialog::{DialogClose, DialogFooter},
    ActiveTheme as _, Sizable as _, WindowExt as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::registry::{Http, UpdateCheck};
use wslc_core::{tr, Backend};

use crate::images_view::{ImagesView, JobFinished, JobKind};
use crate::style;

pub const UPDATES_VIEW_ID: &str = "image-updates";
pub const UPDATES_PULL_ALL_ID: &str = "image-updates-pull-all";

pub fn update_pull_id(reference: &str) -> ElementId {
    SharedString::from(format!("image-update-pull-{reference}")).into()
}

pub fn update_row_id(reference: &str) -> ElementId {
    SharedString::from(format!("image-update-{reference}")).into()
}

/// 레지스트리에 묻는 HTTP. 앱은 WinHTTP, 테스트는 가짜를 넣는다.
pub struct RegistryHttp(pub Arc<dyn Http>);
impl Global for RegistryHttp {}

fn http(cx: &App) -> Arc<dyn Http> {
    if let Some(global) = cx.try_global::<RegistryHttp>() {
        return global.0.clone();
    }
    #[cfg(not(test))]
    {
        Arc::new(wslc_core::http::WinHttp)
    }
    // 테스트가 실제 레지스트리에 묻는 일이 없게 한다.
    #[cfg(test)]
    {
        struct Offline;
        impl Http for Offline {
            fn request(
                &self,
                _: &str,
                _: &str,
                _: &[(&str, &str)],
            ) -> Result<wslc_core::registry::HttpResponse, String> {
                Err("테스트에서는 레지스트리에 묻지 않습니다.".into())
            }
        }
        Arc::new(Offline)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    Waiting,
    Checking,
    Done(UpdateCheck),
    /// "모두 받기"로 받기를 기다린다.
    Queued,
    /// 받기를 시작했다. 끝나면 다시 확인한다.
    Pulling,
    /// 받기가 실패했다.
    PullFailed(String),
}

/// 한 번에 확인하는 이미지 수(레지스트리를 아끼면서 오래 걸리지 않게).
const PARALLEL: usize = 3;

pub struct UpdatesView {
    pub rows: Vec<(String, RowState)>,
    images: WeakEntity<ImagesView>,
    backend: Arc<dyn Backend>,
    http: Arc<dyn Http>,
    /// 같은 저장소의 토큰은 다시 받지 않는다.
    tokens: wslc_core::registry::TokenCache,
    _subscription: Option<Subscription>,
}

impl UpdatesView {
    fn new(
        references: Vec<String>,
        backend: Arc<dyn Backend>,
        images: WeakEntity<ImagesView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // 받기가 끝나면 그 줄을 다시 확인하고, 줄 서 있는 다음 것을 받는다.
        let subscription = images.upgrade().map(|images| {
            cx.subscribe_in(
                &images,
                window,
                |this, _, event: &JobFinished, window, cx| this.on_job_finished(event, window, cx),
            )
        });
        let mut this = Self {
            rows: references
                .into_iter()
                .map(|r| (r, RowState::Waiting))
                .collect(),
            images,
            backend,
            http: http(cx),
            tokens: Default::default(),
            _subscription: subscription,
        };
        let all: Vec<usize> = (0..this.rows.len()).collect();
        this.check(all, cx);
        this
    }

    /// 줄들을 [`PARALLEL`]개씩 확인한다.
    fn check(&mut self, indices: Vec<usize>, cx: &mut Context<Self>) {
        let (backend, http) = (self.backend.clone(), self.http.clone());
        let task = cx.spawn(async move |this, cx| {
            for chunk in indices.chunks(PARALLEL) {
                // 없는 줄 번호는 건너뛴다(줄은 창을 열 때 정해지지만, 번호를 믿지 않는다).
                let started = this.update(cx, |this, cx| {
                    let tokens = this.tokens.clone();
                    let started = chunk
                        .iter()
                        .filter_map(|&ix| {
                            let (reference, state) = this.rows.get_mut(ix)?;
                            *state = RowState::Checking;
                            Some((ix, reference.clone(), tokens.clone()))
                        })
                        .collect::<Vec<_>>();
                    cx.notify();
                    started
                });
                let Ok(started) = started else { return };
                let tasks: Vec<_> = started
                    .into_iter()
                    .map(|(ix, reference, mut tokens)| {
                        let (backend, http) = (backend.clone(), http.clone());
                        let task = cx.background_executor().spawn(async move {
                            let digests = match backend.inspect_image(&reference) {
                                Ok(json) => wslc_core::registry::repo_digests(&json),
                                Err(err) => return (UpdateCheck::Failed(err.to_string()), tokens),
                            };
                            // 레지스트리에는 엔진 접두어 없는 원래 참조로 묻는다.
                            let result = wslc_core::registry::check_cached(
                                http.as_ref(),
                                wslc_core::engine::display(&reference),
                                &digests,
                                &mut tokens,
                            );
                            (result, tokens)
                        });
                        (ix, task)
                    })
                    .collect();
                for (ix, task) in tasks {
                    let (result, tokens) = task.await;
                    if this
                        .update(cx, |this, cx| {
                            this.tokens.extend(tokens);
                            if let Some((_, state)) = this.rows.get_mut(ix) {
                                *state = RowState::Done(result);
                            }
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            }
        });
        // 창을 닫으면(뷰가 사라지면) 다음 갱신에서 멈춘다. 쥐고 있을 필요가 없어 쌓지 않는다.
        task.detach();
    }

    /// 한 줄 받기. 다른 작업이 돌고 있으면 줄을 서서 그 뒤에 받는다.
    fn pull(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((reference, state)) = self.rows.get_mut(ix) else {
            return;
        };
        *state = RowState::Queued;
        let reference = reference.clone();
        self.images
            .update(cx, |images, cx| {
                images.queue_pulls(vec![reference], window, cx)
            })
            .ok();
        self.sync_with_images(cx);
        cx.notify();
    }

    /// 바뀐 것(받지 못한 것 포함)을 모두 차례로 받는다. 줄은 이미지 화면이 들고 있어서
    /// 이 창을 닫아도 이어진다.
    pub fn pull_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut references = Vec::new();
        for (reference, state) in &mut self.rows {
            if can_pull(state) {
                *state = RowState::Queued;
                references.push(reference.clone());
            }
        }
        self.images
            .update(cx, |images, cx| images.queue_pulls(references, window, cx))
            .ok();
        self.sync_with_images(cx);
        cx.notify();
    }

    /// 이미지 화면의 받기 줄에 맞춰 "기다림/받는 중"을 고친다. 줄에서 사라진 것은 다시 확인한다.
    fn sync_with_images(&mut self, cx: &mut Context<Self>) {
        let Some(images) = self.images.upgrade() else {
            return;
        };
        let images = images.read(cx);
        let running = images.running_pull().map(str::to_string);
        let mut lost = Vec::new();
        for (ix, (reference, state)) in self.rows.iter_mut().enumerate() {
            if !matches!(state, RowState::Queued | RowState::Pulling) {
                continue;
            }
            if running.as_deref() == Some(reference.as_str()) {
                *state = RowState::Pulling;
            } else if images.is_queued(reference) {
                *state = RowState::Queued;
            } else {
                *state = RowState::Checking;
                lost.push(ix);
            }
        }
        if !lost.is_empty() {
            self.check(lost, cx);
        }
    }

    fn on_job_finished(&mut self, event: &JobFinished, _: &mut Window, cx: &mut Context<Self>) {
        let finished = (event.kind == JobKind::Pull)
            .then(|| {
                self.rows.iter().position(|(r, s)| {
                    *r == event.target && matches!(s, RowState::Pulling | RowState::Queued)
                })
            })
            .flatten();
        if let Some(ix) = finished {
            let failed = match &event.error {
                Some(message) if !event.stopped => Some(short_error(message)),
                // 받았거나 멈췄으면 다시 확인한다(받았으면 대개 "최신").
                _ => None,
            };
            let recheck = failed.is_none();
            if let Some((_, state)) = self.rows.get_mut(ix) {
                *state = match failed {
                    Some(message) => RowState::PullFailed(message),
                    None => RowState::Checking,
                };
            }
            if recheck {
                self.check(vec![ix], cx);
            }
        }
        // 다른 작업이 끝나 줄 선 받기가 시작됐을 수도, 멈춰서 줄이 비었을 수도 있다.
        self.sync_with_images(cx);
        cx.notify();
    }
}

/// 받기 버튼을 보일 상태: 바뀌었거나, 받다가 실패했다.
fn can_pull(state: &RowState) -> bool {
    matches!(
        state,
        RowState::Done(UpdateCheck::NewVersion { .. }) | RowState::PullFailed(_)
    )
}

/// 여러 줄 오류에서 마지막 줄만 짧게(원인은 대개 마지막 줄에 있다).
fn short_error(message: &str) -> String {
    let line = message
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    crate::toast::shorten(line)
}
/// 상태를 사람이 읽는 말과 색으로.
fn describe(state: &RowState, cx: &App) -> (String, Hsla) {
    let theme = cx.theme();
    match state {
        RowState::Waiting => (tr("기다리는 중", "Waiting").into(), theme.muted_foreground),
        RowState::Checking => (tr("확인 중…", "Checking…").into(), theme.info),
        RowState::Queued => (
            tr("받기를 기다리는 중", "Waiting to pull").into(),
            theme.muted_foreground,
        ),
        RowState::PullFailed(message) => (
            tr!("받지 못함: {message}", "Couldn't pull: {message}"),
            theme.danger,
        ),
        RowState::Pulling => (
            tr(
                "받는 중(진행은 이미지 화면 위쪽). 끝나면 다시 확인합니다.",
                "Pulling (progress at the top of Images). Checked again when it finishes.",
            )
            .into(),
            theme.info,
        ),
        RowState::Done(check) => match check {
            UpdateCheck::UpToDate => (tr("최신", "Up to date").into(), theme.success),
            UpdateCheck::NewVersion { .. } => (
                tr(
                    "레지스트리의 태그가 바뀜",
                    "The tag changed in the registry",
                )
                .into(),
                // 누르는 글자(링크)처럼 보이지 않게 파랑 대신 주의 색.
                theme.warning,
            ),
            UpdateCheck::NotFromRegistry => (
                tr(
                    "이 이름으로 받아 온 기록 없음(이 PC에서 빌드·불러왔거나 이름만 붙인 이미지)",
                    "Not pulled under this name (built, loaded or re-tagged here)",
                )
                .into(),
                theme.muted_foreground,
            ),
            UpdateCheck::NotCheckable => (
                tr(
                    "확인할 수 없음(digest로 고정)",
                    "Can't check (pinned by digest)",
                )
                .into(),
                theme.muted_foreground,
            ),
            UpdateCheck::NeedsLogin => (
                tr(
                    "로그인이 필요한 레지스트리라 확인할 수 없음",
                    "Can't check: the registry needs a sign-in",
                )
                .into(),
                theme.warning,
            ),
            UpdateCheck::TagGone => (
                tr(
                    "레지스트리에 이 태그가 없음",
                    "The registry no longer has this tag",
                )
                .into(),
                theme.warning,
            ),
            UpdateCheck::Failed(message) => (
                tr!("확인하지 못함: {message}", "Couldn't check: {message}"),
                theme.danger,
            ),
        },
    }
}

impl Render for UpdatesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        div()
            .id(UPDATES_VIEW_ID)
            .flex()
            .flex_col()
            .gap_2()
            .max_h(px(460.))
            .overflow_y_scroll()
            .child(div().text_sm().text_color(muted).child(tr(
                "Docker Hub 등 각 이미지의 레지스트리에 이미지 이름을 보내 태그의 지금 내용을 묻습니다(받지는 않습니다). 로그인 없이 볼 수 있는 이미지만 확인합니다. 여러 플랫폼용 이미지는 이 PC용 내용이 그대로여도 바뀜으로 보일 수 있습니다.",
                "Sends each image name to its registry, such as Docker Hub, to ask what the tag points to now (nothing is downloaded). Only public images are checked. For multi-platform images a change may not affect this PC.",
            )))
            .child({
                let done = self
                    .rows
                    .iter()
                    .filter(|(_, s)| !matches!(s, RowState::Waiting | RowState::Checking))
                    .count();
                let changed = self
                    .rows
                    .iter()
                    .filter(|(_, s)| matches!(s, RowState::Done(UpdateCheck::NewVersion { .. })))
                    .count();
                let pullable = self.rows.iter().filter(|(_, s)| can_pull(s)).count();
                let total = self.rows.len();
                let busy = self
                    .rows
                    .iter()
                    .any(|(_, s)| matches!(s, RowState::Pulling | RowState::Queued));
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().text_sm().child(tr!(
                        "{done}/{total}개 확인 · 바뀐 것 {changed}개",
                        "{done} of {total} checked · {changed} changed"
                    )))
                    .children((pullable > 1 && !busy).then(|| {
                        Button::new(UPDATES_PULL_ALL_ID)
                            .small()
                            .primary()
                            .label(tr!("바뀐 것 모두 받기({pullable})", "Pull all changed ({pullable})"))
                            .on_click(cx.listener(|this, _, window, cx| this.pull_all(window, cx)))
                    }))
            })
            .children(self.rows.iter().enumerate().map(|(ix, (reference, state))| {
                let (text, color) = describe(state, cx);
                let can_pull = can_pull(state);
                div()
                    .id(update_row_id(reference))
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        style::mono(crate::engines::titled(reference))
                            .w(px(240.))
                            .flex_shrink_0()
                            .text_sm(),
                    )
                    .child(div().flex_1().min_w_0().text_sm().text_color(color).child(text))
                    .children(can_pull.then(|| {
                        Button::new(update_pull_id(reference))
                            .small()
                            .primary()
                            .label(tr("받기", "Pull"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pull(ix, window, cx)
                            }))
                    }))
                    .test_support()
            }))
            .test_support()
    }
}

#[cfg(test)]
struct LastOpened(WeakEntity<UpdatesView>);
#[cfg(test)]
impl Global for LastOpened {}

/// 테스트: 마지막으로 연 확인 창.
#[cfg(test)]
pub fn last_opened(cx: &App) -> Option<Entity<UpdatesView>> {
    cx.try_global::<LastOpened>()?.0.upgrade()
}

/// 확인 대화 상자를 연다. `references`가 비면 알리고 열지 않는다.
pub fn open(
    references: Vec<String>,
    backend: Arc<dyn Backend>,
    images: WeakEntity<ImagesView>,
    window: &mut Window,
    cx: &mut App,
) {
    if references.is_empty() {
        crate::ui::notify_warning(
            window,
            cx,
            tr("확인할 이미지가 없습니다", "No images to check"),
            tr(
                "태그가 있는 이미지만 확인할 수 있습니다.",
                "Only images with a tag can be checked.",
            ),
        );
        return;
    }
    let view = cx.new(|cx| UpdatesView::new(references, backend, images, window, cx));
    #[cfg(test)]
    cx.set_global(LastOpened(view.downgrade()));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(crate::ui::dialog_title(tr(
                "새 버전 확인",
                "Check for updates",
            )))
            .w(px(720.))
            .child(view.clone())
            .footer(DialogFooter::new().child(crate::ui::footer_slot(
                DialogClose::new().trigger(|b| b.label(tr("닫기", "Close"))),
            )))
    });
}
