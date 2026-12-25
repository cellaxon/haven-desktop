//! 이미지 화면: 목록, 받기·빌드·올리기(진행 표시·중지), 저장·불러오기, 레지스트리 로그인,
//! 실행, 태그, 삭제, 정리.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
    table::{DataTable, TableEvent, TableState},
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::{check_image_ref, tr, BuildForm, ErrorKind, Image, LoginForm, Stream, StreamItem};

use crate::image_store::ImageStore;
use crate::image_table::ImageTable;
use crate::run_form::open_run_dialog;
use crate::store::{AppError, StoreEvent};
use crate::style;
use crate::ui::{self, Confirm};
use gpui_kit::assets::IconName;
use gpui_kit::component::table::TableDelegate as _;

/// 고르기 열과 일괄 막대의 요소 ID 앞머리.
pub const MORE_ID: &str = "image-more";
pub const UPDATES_ID: &str = "image-updates-open";
pub const IMPORT_NAME_ID: &str = "image-import-name";
pub const IMPORT_SUBMIT_ID: &str = "image-import-submit";
pub const IMAGE_PREFIX: &str = "image";
pub const PULL_INPUT_ID: &str = "pull-input";
pub const PULL_ID: &str = "pull";
/// 진행 중인 받기·빌드·올리기를 멈추는 버튼.
pub const PULL_CANCEL_ID: &str = "pull-cancel";
/// 진행 중인 받기·빌드·올리기의 상태.
pub const PULL_PROGRESS_ID: &str = "pull-progress";
pub const IMAGE_PRUNE_ID: &str = "image-prune";
pub const IMAGES_REFRESH_ID: &str = "images-refresh";
pub const IMAGES_FILTER_ID: &str = "images-filter";
pub const TAG_INPUT_ID: &str = "tag-input";
pub const TAG_SUBMIT_ID: &str = "tag-submit";
pub const STARTING_ID: &str = "starting-containers";
pub const BUILD_OPEN_ID: &str = "image-build";
pub const BUILD_CONTEXT_ID: &str = "build-context";
pub const BUILD_BROWSE_ID: &str = "build-browse";
pub const BUILD_TARGET_ID: &str = "build-target";
pub const BUILD_TAG_ID: &str = "build-tag";
pub const BUILD_SUBMIT_ID: &str = "build-submit";
pub const LOGIN_SERVER_ID: &str = "login-server";
pub const LOGIN_USER_ID: &str = "login-user";
pub const LOGIN_PASSWORD_ID: &str = "login-password";
pub const LOGIN_SUBMIT_ID: &str = "login-submit";
pub const LOGOUT_ID: &str = "registry-logout";
pub const SELECTED_BAR_ID: &str = "selected-image";
pub const PUSH_ID: &str = "image-push";
pub const SAVE_ID: &str = "image-save";

fn id_with(prefix: &str, value: &str) -> ElementId {
    SharedString::from(format!("{prefix}-{value}")).into()
}
pub fn image_inspect_id(id: &str) -> ElementId {
    id_with("image-inspect", id)
}
pub fn image_history_id(id: &str) -> ElementId {
    id_with("image-history", id)
}
pub fn image_run_id(id: &str) -> ElementId {
    id_with("image-run", id)
}
pub fn image_tag_id(id: &str) -> ElementId {
    id_with("image-tag", id)
}
pub fn image_remove_id(id: &str) -> ElementId {
    id_with("image-remove", id)
}

/// 받기·빌드 같은 작업이 끝났다(새 버전 확인 창이 받기 결과를 알려고 듣는다).
/// 시작하지 못했거나, 중간에 끊겼거나, 멈춘 때도 보낸다.
#[derive(Debug, Clone)]
pub struct JobFinished {
    pub kind: JobKind,
    pub target: String,
    /// 실패했으면 까닭.
    pub error: Option<String>,
    /// 사람이 멈췄다. 줄 서 있던 받기도 함께 지워졌다.
    pub stopped: bool,
}

impl EventEmitter<JobFinished> for ImagesView {}

/// 오래 걸리는 이미지 작업.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Pull,
    Push,
    Build,
}

impl JobKind {
    /// 진행 중인 말. 한국어는 대상 뒤에, 영어는 대상 앞에 온다.
    fn doing(self) -> &'static str {
        match self {
            JobKind::Pull => tr("받는 중", "Pulling"),
            JobKind::Push => tr("올리는 중", "Pushing"),
            JobKind::Build => tr("빌드 중", "Building"),
        }
    }

    /// 대상과 진행 중인 말. 예: `nginx:1.27 받는 중`, `Pulling nginx:1.27`.
    fn in_progress(self, target: &str) -> String {
        let doing = self.doing();
        // Docker 엔진의 것이면 배포판을 붙인다.
        let target = &crate::engines::titled(target);
        tr!("{target} {doing}", "{doing} {target}")
    }

    /// 끝났다는 알림.
    fn done(self, name: &str) -> String {
        let name = &crate::engines::titled(name);
        match self {
            JobKind::Pull => tr!("{name}을(를) 받았습니다.", "Pulled {name}."),
            JobKind::Push => tr!("{name}을(를) 올렸습니다.", "Pushed {name}."),
            JobKind::Build => tr!("{name}을(를) 빌드했습니다.", "Built {name}."),
        }
    }

    fn failed(self, name: &str) -> String {
        let name = &crate::engines::titled(name);
        match self {
            JobKind::Pull => tr!("{name}을(를) 받지 못했습니다", "Couldn't pull {name}"),
            JobKind::Push => tr!("{name}을(를) 올리지 못했습니다", "Couldn't push {name}"),
            JobKind::Build => tr!("{name}을(를) 빌드하지 못했습니다", "Couldn't build {name}"),
        }
    }

    fn stopped(self, target: &str) -> String {
        let target = &crate::engines::titled(target);
        match self {
            JobKind::Pull => tr!("{target} 받기를 중지했습니다.", "Stopped pulling {target}."),
            JobKind::Push => tr!(
                "{target} 올리기를 중지했습니다.",
                "Stopped pushing {target}."
            ),
            JobKind::Build => tr!(
                "{target} 빌드를 중지했습니다.",
                "Stopped building {target}."
            ),
        }
    }
}

/// 진행 상황. 받기·올리기는 `레이어: 상태` 줄을 모아 레이어별 마지막 상태를 두고,
/// 빌드는 줄 수와 마지막 줄을 보인다.
#[derive(Debug, Clone, PartialEq)]
pub struct JobProgress {
    pub kind: JobKind,
    /// 작업 대상. 예: `nginx:1.27`
    pub target: String,
    pub layers: BTreeMap<String, String>,
    pub last_line: String,
    pub lines: usize,
    /// 최근 줄. 실패 이유를 보이는 데 쓴다.
    tail: std::collections::VecDeque<String>,
}

/// 실패했을 때 보일 최근 줄 수.
const TAIL_LINES: usize = 8;

impl JobProgress {
    pub fn new(kind: JobKind, target: impl Into<String>) -> Self {
        Self {
            kind,
            target: target.into(),
            layers: BTreeMap::new(),
            last_line: String::new(),
            lines: 0,
            tail: std::collections::VecDeque::with_capacity(TAIL_LINES),
        }
    }

    /// 최근 줄을 한 덩어리로. 줄마다 300자로 자른다.
    pub fn tail_text(&self) -> String {
        self.tail
            .iter()
            .map(|l| l.chars().take(300).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn apply(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        self.lines += 1;
        if self.kind != JobKind::Build {
            if let Some((layer, status)) = line.split_once(": ") {
                let is_layer = layer.len() >= 12 && layer.chars().all(|c| c.is_ascii_hexdigit());
                if is_layer {
                    self.layers.insert(layer.to_string(), status.to_string());
                }
            }
        }
        self.last_line = line.to_string();
        if self.tail.len() == TAIL_LINES {
            self.tail.pop_front();
        }
        self.tail.push_back(line.to_string());
    }

    pub fn completed_layers(&self) -> usize {
        const DONE: [&str; 4] = [
            "Pull complete",
            "Already exists",
            "Pushed",
            "Layer already exists",
        ];
        self.layers
            .values()
            .filter(|s| DONE.iter().any(|d| s.starts_with(d)))
            .count()
    }

    pub fn summary(&self) -> String {
        let job = self.kind.in_progress(&self.target);
        if self.kind == JobKind::Build {
            let last: String = self.last_line.chars().take(80).collect();
            let lines = self.lines;
            return tr!("{job}… {lines}줄 · {last}", "{job}… {lines} lines · {last}");
        }
        if self.layers.is_empty() {
            format!("{job}…")
        } else {
            let (total, done) = (self.layers.len(), self.completed_layers());
            tr!(
                "{job}… 레이어 {total}개 중 {done}개 완료",
                "{job}… {done} of {total} layers done"
            )
        }
    }
}

struct Job {
    progress: JobProgress,
    /// 버리면 스트림과 함께 wslc 프로세스가 끝난다.
    _task: Task<()>,
}

fn form_error(message: impl Into<SharedString>) -> AppError {
    AppError {
        kind: ErrorKind::Cli,
        message: message.into(),
    }
}

/// `nginx:1.27` → `nginx_1.27.tar`. 파일 이름에 쓸 수 없는 글자는 `_`로 바꾼다.
pub fn suggested_tar_name(reference: &str) -> String {
    let name: String = reference
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{name}.tar")
}

pub struct ImagesView {
    pub(crate) images: Entity<ImageStore>,
    table: Entity<TableState<ImageTable>>,
    pull_input: Entity<InputState>,
    filter: Entity<InputState>,
    job: Option<Job>,
    /// "바뀐 것 모두 받기"로 줄 선 받기. 작업이 끝날 때마다 하나씩 꺼낸다.
    /// 새 버전 확인 창을 닫아도 남는다.
    pull_queue: std::collections::VecDeque<String>,
    /// 줄 선 받기의 결과(이름, 성공). 줄이 비면 한 번에 알린다.
    pull_batch: Vec<(String, bool)>,
    /// 표에서 고른 이미지. 올리기·저장의 대상.
    pub(crate) selected: Option<Image>,
    _subscriptions: Vec<Subscription>,
}

impl ImagesView {
    pub fn new(images: Entity<ImageStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pull_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "받을 이미지. 예: nginx:1.27",
                "Image to pull. e.g. nginx:1.27",
            ))
        });
        let filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("이름·태그·ID로 찾기", "Filter by name, tag, ID"))
        });
        let view = cx.entity().downgrade();
        let table =
            cx.new(|cx| TableState::new(ImageTable::new(view), window, cx).col_movable(false));
        let subscriptions = vec![
            cx.subscribe_in(&filter, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = state.read(cx).value().to_string();
                    this.table.update(cx, |table, _| {
                        table.delegate_mut().set_filter(&query);
                    });
                    this.sync_selection(cx);
                    cx.notify();
                }
            }),
            // 체크 상자를 누르면 일괄 막대를 맞춘다.
            cx.observe(&table, |_, _, cx| cx.notify()),
            cx.observe(&images, |this, images, cx| {
                let store = images.read(cx);
                let (rows, busy) = (store.items.clone(), store.busy.clone());
                this.table.update(cx, |table, _| {
                    table.delegate_mut().set_rows(rows);
                    table.delegate_mut().busy = busy;
                });
                this.sync_selection(cx);
                cx.notify();
            }),
            cx.subscribe(&table, |this, table, event: &TableEvent, cx| match event {
                TableEvent::SelectRow(ix) => {
                    this.selected = table.read(cx).delegate().rows.get(*ix).cloned();
                    cx.notify();
                }
                TableEvent::ClearSelection => {
                    this.selected = None;
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(&images, window, |_, _, event, window, cx| match event {
                StoreEvent::ActionFailed { action, error } => {
                    ui::notify_error(window, cx, action.clone(), error)
                }
                StoreEvent::ActionSucceeded { message } => {
                    ui::notify_success(window, cx, message.clone())
                }
                StoreEvent::TransferDone {
                    message,
                    transfer,
                    saved,
                } => match saved {
                    Some(path) => {
                        ui::notify_saved(window, cx, message.clone(), path.clone(), Some(*transfer))
                    }
                    None => ui::notify_transfer_done(window, cx, message.clone(), *transfer),
                },
                StoreEvent::TransferFailed {
                    action,
                    error,
                    transfer,
                } => ui::notify_transfer_error(window, cx, action.clone(), error, *transfer),
                // 컨테이너 저장소만 보낸다.
                StoreEvent::BecameUnhealthy { .. } | StoreEvent::Crashed { .. } => {}
            }),
            // 창 너비가 바뀌면 열 너비를 다시 맞춘다(좁은 창에서 열이 동작 열 밑으로 숨지 않게).
            cx.observe_window_bounds(window, |this: &mut Self, window, cx| {
                this.fit_columns(window, cx)
            }),
        ];
        crate::resource_table::fit_table(&table, window, cx);
        Self {
            images,
            table,
            pull_input,
            filter,
            job: None,
            pull_queue: Default::default(),
            pull_batch: Vec::new(),
            selected: None,
            _subscriptions: subscriptions,
        }
    }

    fn sync_selection(&mut self, cx: &mut Context<Self>) {
        let selected = self.selected.clone();
        let keep = self.table.update(cx, |table, cx| {
            // 같은 이미지(ID와 참조가 모두 같음)가 다른 줄로 옮겨 갔으면 강조도 옮기고,
            // 사라졌으면 선택을 푼다. 한 이미지에 태그가 여럿이면 줄마다 참조가 다르다.
            let keep = selected.and_then(|s| {
                table
                    .delegate()
                    .rows
                    .iter()
                    .position(|i| i.id == s.id && i.reference() == s.reference())
            });
            match keep {
                Some(ix) if table.selected_row() != Some(ix) => table.set_selected_row(ix, cx),
                Some(_) => {}
                None => table.clear_selection(cx),
            }
            cx.notify();
            keep
        });
        if keep.is_none() {
            self.selected = None;
        }
    }

    pub fn inspect(&mut self, image: &Image, window: &mut Window, cx: &mut Context<Self>) {
        let reference = if image.dangling() {
            image.id.clone()
        } else {
            image.reference()
        };
        let task = self
            .images
            .update(cx, |images, cx| images.inspect(reference.clone(), cx));
        cx.spawn_in(window, async move |_, cx| {
            let result = task.await;
            cx.update(|window, cx| match result {
                Ok(json) => ui::show_text(
                    window,
                    cx,
                    tr!("{reference} 이미지", "Image {reference}"),
                    json,
                ),
                Err(error) => ui::notify_error(
                    window,
                    cx,
                    tr!(
                        "{reference} 이미지를 읽지 못했습니다",
                        "Couldn't read image {reference}"
                    ),
                    &error,
                ),
            })
            .ok();
        })
        .detach();
    }

    pub fn open_run(&mut self, image: &Image, window: &mut Window, cx: &mut Context<Self>) {
        open_run_dialog(&image.reference(), self.images.clone(), window, cx);
    }

    #[cfg(test)]
    pub fn pulling(&self) -> Option<&JobProgress> {
        self.job.as_ref().map(|job| &job.progress)
    }

    /// 표에서 그 참조의 줄을 누른 것과 같게 한다.
    #[cfg(test)]
    pub fn select_reference(&mut self, reference: &str, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            let ix = table
                .delegate()
                .rows
                .iter()
                .position(|i| i.reference() == reference)
                .expect("그 참조의 줄이 있어야 함");
            table.set_selected_row(ix, cx);
        });
    }

    /// 표에서 강조된 줄의 이미지 참조.
    #[cfg(test)]
    pub fn highlighted(&self, cx: &App) -> Option<String> {
        let table = self.table.read(cx);
        let ix = table.selected_row()?;
        table.delegate().rows.get(ix).map(Image::reference)
    }

    /// 받기를 줄 세운다. 다른 작업이 돌고 있으면 그것이 끝난 뒤에 차례로 받는다.
    pub fn queue_pulls(
        &mut self,
        references: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for reference in references {
            if self.running_pull() != Some(reference.as_str())
                && !self.pull_queue.contains(&reference)
            {
                self.pull_queue.push_back(reference);
            }
        }
        self.pump(window, cx);
        cx.notify();
    }

    /// 지금 받고 있는 이미지.
    pub fn running_pull(&self) -> Option<&str> {
        self.job
            .as_ref()
            .filter(|job| job.progress.kind == JobKind::Pull)
            .map(|job| job.progress.target.as_str())
    }

    pub fn is_queued(&self, reference: &str) -> bool {
        self.pull_queue.iter().any(|r| r == reference)
    }

    /// 돌고 있는 작업이 없으면 줄 선 받기를 하나 시작한다.
    fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        if let Some(reference) = self.pull_queue.pop_front() {
            let task = self
                .images
                .update(cx, |images, cx| images.pull(reference.clone(), cx));
            self.start_job(JobKind::Pull, reference, task, window, cx);
        }
    }

    /// 끝난 작업을 토스트로 알린다. 줄 선 받기가 남아 있으면 모아 두었다가 마지막에 한 번에
    /// 알린다("모두 받기"가 받기마다 알림을 쌓지 않게).
    #[allow(clippy::too_many_arguments)]
    fn toast_job_end(
        &mut self,
        kind: JobKind,
        name: &str,
        ok: bool,
        title: &str,
        body: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::toast::{notify, Kind};
        let batching = kind == JobKind::Pull && !self.pull_queue.is_empty();
        if !batching && self.pull_batch.is_empty() {
            notify(Kind::Job, title, body, window, cx);
            return;
        }
        self.pull_batch.push((name.to_string(), ok));
        if batching {
            return;
        }
        let batch = std::mem::take(&mut self.pull_batch);
        let failed: Vec<String> = batch
            .iter()
            .filter(|(_, ok)| !ok)
            .map(|(name, _)| name.clone())
            .collect();
        let total = batch.len();
        let title = if failed.is_empty() {
            tr!("이미지 {total}개를 받았습니다", "Pulled {total} images")
        } else {
            let n = failed.len();
            tr!(
                "이미지 {total}개 중 {n}개를 받지 못했습니다",
                "Couldn't pull {n} of {total} images"
            )
        };
        notify(
            Kind::Job,
            &title,
            &crate::toast::summarize(&failed),
            window,
            cx,
        );
    }

    /// 작업이 어떻게 끝났든 여기를 지난다: 알리고, 줄 선 다음 받기를 시작한다.
    fn end_job(
        &mut self,
        kind: JobKind,
        target: String,
        error: Option<String>,
        stopped: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.job = None;
        if stopped {
            self.pull_queue.clear();
        }
        cx.emit(JobFinished {
            kind,
            target,
            error,
            stopped,
        });
        self.pump(window, cx);
        cx.notify();
    }

    /// 새 버전 확인: 고른 이미지(없으면 태그가 있는 모든 이미지).
    pub(crate) fn open_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checked = self.table.read(cx).delegate().checked_rows();
        let source = if checked.is_empty() {
            self.table.read(cx).delegate().rows.clone()
        } else {
            checked
        };
        let mut references: Vec<String> = source
            .iter()
            .filter(|i| !i.dangling())
            .map(Image::reference)
            .collect();
        references.sort();
        references.dedup();
        let backend = self.images.read(cx).backend();
        let me = cx.entity().downgrade();
        crate::image_updates::open(references, backend, me, window, cx);
    }

    fn start_pull(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.pull_input.read(cx).value().to_string();
        match check_image_ref(&input) {
            Ok(reference) => {
                // 고른 엔진으로 받는다(Docker면 접두어를 붙여 넘긴다).
                let target = self.images.read(cx).effective_target(cx);
                let reference = crate::engines::qualify_for(target.as_deref(), reference);
                let task = self
                    .images
                    .update(cx, |images, cx| images.pull(reference.clone(), cx));
                self.start_job(JobKind::Pull, reference, task, window, cx);
            }
            Err(err) => ui::notify_error(
                window,
                cx,
                tr("이미지를 받을 수 없습니다", "Can't pull image"),
                &form_error(err.message),
            ),
        }
    }

    fn start_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(image) = self.selected.clone() else {
            return;
        };
        if image.dangling() {
            ui::notify_error(
                window,
                cx,
                tr("올릴 수 없습니다", "Can't push"),
                &form_error(tr(
                    "태그가 없는 이미지는 올릴 수 없습니다. 먼저 태그를 붙이세요.",
                    "Untagged images can't be pushed. Tag the image first.",
                )),
            );
            return;
        }
        let reference = image.reference();
        let task = self
            .images
            .update(cx, |images, cx| images.push(reference.clone(), cx));
        self.start_job(JobKind::Push, reference, task, window, cx);
    }

    pub fn start_build(&mut self, form: BuildForm, window: &mut Window, cx: &mut Context<Self>) {
        let target = if form.tag.trim().is_empty() {
            tr("이미지", "image").to_string()
        } else {
            form.tag.trim().to_string()
        };
        let task = self.images.update(cx, |images, cx| images.build(form, cx));
        self.start_job(JobKind::Build, target, task, window, cx);
    }

    /// 스트림을 따라가며 진행 상황을 갱신하고, 끝나면 결과를 알리고 목록을 다시 읽는다.
    /// 한 번에 하나만 한다.
    fn start_job(
        &mut self,
        kind: JobKind,
        target: String,
        task: Task<Result<Stream<String>, AppError>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(job) = &self.job {
            // 버튼은 막아 두지만, 대화 상자가 열린 사이에 다른 작업이 시작될 수 있다.
            let running = job.progress.kind.in_progress(&job.progress.target);
            let message = tr!(
                "{running}이(가) 끝난 뒤 다시 시도하세요.",
                "Wait for {running} to finish, then try again."
            );
            ui::notify_error(
                window,
                cx,
                tr("다른 작업이 진행 중입니다", "Another job is in progress"),
                &form_error(message),
            );
            return;
        }
        let name = target.clone();
        let job_task = cx.spawn_in(window, async move |this, cx| {
            let stream = match task.await {
                Ok(stream) => stream,
                Err(error) => {
                    this.update_in(cx, |this, window, cx| {
                        ui::notify_error(window, cx, kind.failed(&name), &error);
                        this.end_job(
                            kind,
                            name,
                            Some(error.message.to_string()),
                            false,
                            window,
                            cx,
                        );
                    })
                    .ok();
                    return;
                }
            };
            while let Some(first) = stream.next().await {
                let mut items = vec![first];
                while let Some(item) = stream.try_next() {
                    items.push(item);
                }
                let mut ended = None;
                let updated = this.update_in(cx, |this, window, cx| {
                    for item in items {
                        match item {
                            StreamItem::Item(line) => {
                                if let Some(job) = &mut this.job {
                                    job.progress.apply(&line);
                                }
                            }
                            StreamItem::Ended(end) => ended = Some(end),
                        }
                    }
                    if let Some(end) = &ended {
                        let last = this
                            .job
                            .take()
                            .map(|job| job.progress.tail_text())
                            .unwrap_or_default();
                        // 창이 앞에 없으면 토스트로도 알린다(받기·빌드는 오래 걸린다).
                        let (title, body) = match end {
                            Ok(()) => (kind.done(&name), String::new()),
                            // 오류 문구가 비면(표준 오류를 줄로 받음) 마지막 줄들을 보인다.
                            Err(err) if err.to_string().is_empty() => {
                                (kind.failed(&name), last.clone())
                            }
                            Err(err) => (kind.failed(&name), err.to_string()),
                        };
                        this.toast_job_end(kind, &name, end.is_ok(), &title, &body, window, cx);
                        match end {
                            Ok(()) => ui::notify_success(window, cx, kind.done(&name)),
                            Err(err) => {
                                // 표준 오류도 줄로 받았으므로 오류 문구가 비어 있다.
                                // 빌드 실패의 원인은 마지막 줄보다 몇 줄 위에 있곤 해서
                                // 최근 줄 여러 개를 보인다.
                                let mut error = AppError {
                                    kind: err.kind(),
                                    message: err.to_string().into(),
                                };
                                if error.message.is_empty() {
                                    error.message = last.into();
                                }
                                ui::notify_error(window, cx, kind.failed(&name), &error)
                            }
                        }
                        this.images.update(cx, |images, cx| images.refresh(cx));
                        let error = end.is_err().then(|| body.clone());
                        this.end_job(kind, name.clone(), error, false, window, cx);
                    }
                    cx.notify();
                });
                if updated.is_err() || ended.is_some() {
                    return;
                }
            }
            // 끝을 알리지 않고 스트림이 닫혔다(드묾). 갇히지 않게 끝낸다.
            this.update_in(cx, |this, window, cx| {
                let message = tr("작업이 중간에 끊겼습니다.", "The job ended unexpectedly.");
                ui::notify_error(window, cx, kind.failed(&name), &form_error(message));
                this.images.update(cx, |images, cx| images.refresh(cx));
                this.end_job(kind, name, Some(message.to_string()), false, window, cx);
            })
            .ok();
        });
        self.job = Some(Job {
            progress: JobProgress::new(kind, target),
            _task: job_task,
        });
        cx.notify();
    }

    pub(crate) fn cancel_job(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(job) = self.job.take() {
            let (kind, target) = (job.progress.kind, job.progress.target.clone());
            let message = kind.stopped(&target);
            ui::notify_success(window, cx, message.clone());
            self.images.update(cx, |images, cx| images.refresh(cx));
            // 멈추면 줄 선 받기도 함께 멈춘다.
            self.end_job(kind, target, Some(message), true, window, cx);
        }
    }

    /// 파일 선택 창에서 tar를 골라 불러온다.
    fn pick_and_load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = crate::file_prompt::paths(
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(tr("이미지 tar 파일 선택", "Select an image tar file").into()),
            },
        );
        cx.spawn_in(window, async move |this, cx| {
            if let Some(paths) = paths.await {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |this, cx| this.load_from(path, cx)).ok();
                }
            }
        })
        .detach();
    }

    /// 파일 시스템 tar를 고른 뒤 이미지 이름을 묻는다.
    fn pick_and_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = crate::file_prompt::paths(
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(
                    tr("파일 시스템 tar 파일 선택", "Select a filesystem tar file").into(),
                ),
            },
        );
        cx.spawn_in(window, async move |this, cx| {
            if let Some(paths) = paths.await {
                if let Some(path) = paths.into_iter().next() {
                    this.update_in(cx, |this, window, cx| {
                        this.open_import_dialog(path, window, cx)
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    /// 가져올 이미지의 이름을 묻는다. 비워 두면 이름 없는 이미지가 된다.
    pub fn open_import_dialog(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "이미지 이름. 예: myapp:snapshot (비워 두면 이름 없음)",
                "Image name. e.g. myapp:snapshot (leave empty for none)",
            ))
        });
        let images = self.images.clone();
        let shown = path.display().to_string();
        window.open_dialog(cx, move |dialog, _, _| {
            let input = input.clone();
            let images = images.clone();
            let path = path.clone();
            dialog
                .title(crate::ui::dialog_title(tr("파일 시스템 가져오기", "Import a filesystem")))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_sm().child(tr(
                            "컨테이너에서 내보낸 파일 시스템 tar로 새 이미지를 만듭니다. 이미지 저장으로 만든 tar는 '불러오기'를 쓰세요.",
                            "Creates a new image from a filesystem tar exported from a container. For a tar made with Save, use Load.",
                        )))
                        .child(style::mono(shown.clone()).text_sm().w_full())
                        .child(Input::new(&input).id(IMPORT_NAME_ID)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            crate::ui::footer_slot(DialogClose::new().trigger(|button| button.label(tr("취소", "Cancel")))),
                        )
                        .child(
                            crate::ui::footer_slot(DialogAction::new().child(
                                Button::new(IMPORT_SUBMIT_ID)
                                    .primary()
                                    .label(tr("가져오기", "Import")),
                            )),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_string();
                    if !name.is_empty() {
                        if let Err(err) = check_image_ref(&name) {
                            ui::notify_error(
                                window,
                                cx,
                                tr("가져올 수 없습니다", "Can't import"),
                                &form_error(err.message),
                            );
                            return false;
                        }
                    }
                    let path = path.display().to_string();
                    images.update(cx, |images, cx| images.import(path, name, cx));
                    true
                })
        });
    }

    pub fn load_from(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = path.display().to_string();
        self.images.update(cx, |images, cx| images.load(path, cx));
    }

    /// 저장할 파일 이름을 물은 뒤 고른 이미지를 저장한다.
    fn pick_and_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(image) = self.selected.clone() else {
            return;
        };
        // 다운로드 폴더가 없으면(이름을 바꾸었거나 옮김) 사용자 폴더, 그것도 없으면 임시 폴더.
        let directory = crate::local_files::default_dir().unwrap_or_else(std::env::temp_dir);
        let suggested = suggested_tar_name(crate::engines::name(&image.reference()));
        let path = crate::file_prompt::new_path(cx, &directory, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = path.await {
                this.update(cx, |this, cx| this.save_to(&image, path, cx))
                    .ok();
            }
        })
        .detach();
    }

    pub fn save_to(&mut self, image: &Image, path: PathBuf, cx: &mut Context<Self>) {
        let (id, reference) = (image.id.clone(), image.reference());
        let path = path.display().to_string();
        self.images
            .update(cx, |images, cx| images.save(id, reference, path, cx));
    }

    fn open_build_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let context = input(
            tr(
                "절대 경로. 예: C:\\src\\app",
                "Absolute path. e.g. C:\\src\\app",
            ),
            window,
            cx,
        );
        let dockerfile = input(
            tr(
                "비우면 폴더의 Dockerfile",
                "Leave empty for the folder's Dockerfile",
            ),
            window,
            cx,
        );
        let tag = input(tr("예: myapp:1.0", "e.g. myapp:1.0"), window, cx);
        let target = input(tr("예: prod", "e.g. prod"), window, cx);
        let build_args = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(tr(
                "한 줄에 하나. 예: VERSION=1.2",
                "One per line. e.g. VERSION=1.2",
            ))
        });
        let flags = std::rc::Rc::new(std::cell::Cell::new((false, false)));
        let view = cx.entity().downgrade();
        let muted = cx.theme().muted_foreground;
        window.open_dialog(cx, move |dialog, _, _| {
            let (context, dockerfile, tag, target, build_args) = (
                context.clone(),
                dockerfile.clone(),
                tag.clone(),
                target.clone(),
                build_args.clone(),
            );
            let (view, flags_read) = (view.clone(), flags.clone());
            let (no_cache_cell, pull_cell) = (flags.clone(), flags.clone());
            let browse_target = context.clone();
            dialog
                .title(crate::ui::dialog_title(tr("이미지 빌드", "Build image")))
                .width(px(560.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(crate::ui::form_field(
                            tr("빌드 폴더", "Build folder"),
                            div()
                                .flex()
                                .gap_1()
                                .child(
                                    div().flex_1().child(
                                        Input::new(&context)
                                            .id(BUILD_CONTEXT_ID)
                                            .font_family(style::mono_font()),
                                    ),
                                )
                                .child(
                                    Button::new(BUILD_BROWSE_ID)
                                        .small()
                                        .label(tr("찾아보기", "Browse"))
                                        .on_click(move |_, window, cx| {
                                            let target = browse_target.clone();
                                            let paths = crate::file_prompt::paths(
                                                cx,
                                                PathPromptOptions {
                                                    files: false,
                                                    directories: true,
                                                    multiple: false,
                                                    prompt: Some(
                                                        tr("빌드 폴더 선택", "Select build folder")
                                                            .into(),
                                                    ),
                                                },
                                            );
                                            window
                                                .spawn(cx, async move |cx| {
                                                    if let Some(paths) = paths.await {
                                                        if let Some(path) = paths.into_iter().next()
                                                        {
                                                            cx.update(|window, cx| {
                                                                target.update(cx, |state, cx| {
                                                                    state.set_value(
                                                                        path.display().to_string(),
                                                                        window,
                                                                        cx,
                                                                    )
                                                                })
                                                            })
                                                            .ok();
                                                        }
                                                    }
                                                })
                                                .detach();
                                        }),
                                ),
                            muted,
                        ))
                        .child(crate::ui::form_field(
                            tr("Dockerfile (선택)", "Dockerfile (optional)"),
                            Input::new(&dockerfile).font_family(style::mono_font()),
                            muted,
                        ))
                        .child(
                            div()
                                .flex()
                                .gap_3()
                                .child(
                                    crate::ui::form_field(
                                        tr("태그 (선택)", "Tag (optional)"),
                                        Input::new(&tag).id(BUILD_TAG_ID),
                                        muted,
                                    )
                                    .flex_1(),
                                )
                                .child(
                                    crate::ui::form_field(
                                        tr(
                                            "빌드 단계 (선택, --target)",
                                            "Target stage (optional, --target)",
                                        ),
                                        Input::new(&target).id(BUILD_TARGET_ID),
                                        muted,
                                    )
                                    .flex_1(),
                                ),
                        )
                        .child(crate::ui::form_field(
                            tr("빌드 인자 (KEY=VALUE)", "Build args (KEY=VALUE)"),
                            Textarea::new(&build_args).h_16(),
                            muted,
                        ))
                        .child(
                            Checkbox::new("build-no-cache")
                                .label(tr(
                                    "캐시를 쓰지 않음 (--no-cache)",
                                    "Don't use cache (--no-cache)",
                                ))
                                .checked(flags.get().0)
                                .on_click(move |value, window, _| {
                                    let (_, pull) = no_cache_cell.get();
                                    no_cache_cell.set((*value, pull));
                                    window.refresh();
                                }),
                        )
                        .child(
                            Checkbox::new("build-pull")
                                .label(tr(
                                    "기반 이미지를 항상 새로 받음 (--pull)",
                                    "Always pull base images (--pull)",
                                ))
                                .checked(flags.get().1)
                                .on_click(move |value, window, _| {
                                    let (no_cache, _) = pull_cell.get();
                                    pull_cell.set((no_cache, *value));
                                    window.refresh();
                                }),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .child(crate::ui::footer_slot(
                            DialogClose::new().trigger(|button| button.label(tr("취소", "Cancel"))),
                        ))
                        .child(crate::ui::footer_slot(
                            DialogAction::new().child(
                                Button::new(BUILD_SUBMIT_ID)
                                    .primary()
                                    .label(tr("빌드", "Build")),
                            ),
                        )),
                )
                .on_ok(move |_, window, cx| {
                    let (no_cache, pull) = flags_read.get();
                    let form = BuildForm {
                        context: context.read(cx).value().to_string(),
                        dockerfile: dockerfile.read(cx).value().to_string(),
                        tag: tag.read(cx).value().to_string(),
                        build_args: build_args.read(cx).value().to_string(),
                        no_cache,
                        pull,
                        target: target.read(cx).value().to_string(),
                    };
                    if let Err(err) = form.to_args() {
                        ui::notify_error(
                            window,
                            cx,
                            tr("빌드할 수 없습니다", "Can't build"),
                            &form_error(err.to_string()),
                        );
                        return false;
                    }
                    view.update(cx, |view, cx| view.start_build(form, window, cx))
                        .is_ok()
                })
        });
    }

    pub(crate) fn open_login_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "레지스트리(선택). 예: ghcr.io. 비우면 기본",
                "Registry (optional). e.g. ghcr.io. Empty for default",
            ))
        });
        let user =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("사용자 이름", "Username")));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("암호 또는 토큰", "Password or token"))
                .masked(true)
        });
        let images = self.images.clone();
        // 로그인은 "만들 곳"에서 고른 엔진에 한다. 어디에 하는지 제목에 보인다.
        let title: SharedString = match self.images.read(cx).effective_target(cx) {
            Some(d) => tr!(
                "레지스트리 로그인 · Docker · {d}",
                "Registry sign-in · Docker · {d}"
            )
            .into(),
            None => tr("레지스트리 로그인", "Registry sign-in").into(),
        };
        window.open_dialog(cx, move |dialog, _, _| {
            let (server, user, password, images) =
                (server.clone(), user.clone(), password.clone(), images.clone());
            let (logout_server, logout_images) = (server.clone(), images.clone());
            dialog
                .title(crate::ui::dialog_title(title.clone()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(Input::new(&server).id(LOGIN_SERVER_ID))
                        .child(Input::new(&user).id(LOGIN_USER_ID))
                        .child(Input::new(&password).id(LOGIN_PASSWORD_ID).mask_toggle())
                        .child(
                            div()
                                .text_xs()
                                .child(tr(
                                    "암호는 명령 줄이나 진단 로그에 남지 않도록 표준 입력으로 넘깁니다. 앱은 저장하지 않습니다.",
                                    "The password goes through standard input, so it never appears on the command line or in diagnostic logs. The app doesn't store it.",
                                )),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .child(crate::ui::footer_slot(DialogClose::new().trigger(|button| button.label(tr("취소", "Cancel")))))
                        .child(
                            Button::new(LOGOUT_ID)
                                .outline()
                                .label(tr("로그아웃", "Sign out"))
                                .on_click(move |_, window, cx| {
                                    let server = logout_server.read(cx).value().to_string();
                                    logout_images.update(cx, |images, cx| images.logout(server, cx));
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(crate::ui::footer_slot(DialogAction::new().child(
                            Button::new(LOGIN_SUBMIT_ID).primary().label(tr("로그인", "Sign in")),
                        ))),
                )
                .on_ok(move |_, window, cx| {
                    let form = LoginForm {
                        server: server.read(cx).value().to_string(),
                        username: user.read(cx).value().to_string(),
                        password: password.read(cx).value().to_string(),
                    };
                    if let Err(err) = form.to_args() {
                        ui::notify_error(window, cx, tr("로그인할 수 없습니다", "Can't sign in"), &form_error(err.to_string()));
                        return false;
                    }
                    images.update(cx, |images, cx| images.login(form, cx));
                    // 입력란의 암호를 지워 메모리에 오래 남지 않게 한다.
                    password.update(cx, |state, cx| state.set_value("", window, cx));
                    true
                })
        });
    }

    pub fn confirm_remove(&mut self, image: Image, window: &mut Window, cx: &mut Context<Self>) {
        let in_use = image.container_count();
        // 보일 이름: Docker 엔진 이미지는 `이름 · 배포판`.
        let reference = crate::engines::titled(&image.reference());
        let mut request = Confirm::danger(
            tr("이미지 삭제", "Remove image"),
            match in_use {
                0 => tr!("{reference}을(를) 삭제합니다.", "Remove {reference}?"),
                1 => tr!(
                    "{reference}을(를) 삭제합니다. 이 이미지를 쓰는 컨테이너가 {in_use}개 있어 강제로 지워야 합니다.",
                    "Remove {reference}? A container uses this image, so it must be force-removed."
                ),
                _ => tr!(
                    "{reference}을(를) 삭제합니다. 이 이미지를 쓰는 컨테이너가 {in_use}개 있어 강제로 지워야 합니다.",
                    "Remove {reference}? {in_use} containers use this image, so it must be force-removed."
                ),
            },
            tr("삭제", "Remove"),
        );
        if in_use > 0 {
            request = request.with_option(tr(
                "컨테이너가 쓰고 있어도 강제로 삭제",
                "Force remove even if containers use it",
            ));
        }
        let images = self.images.clone();
        let target = if image.dangling() {
            image.id.clone()
        } else {
            image.reference()
        };
        let busy_key = image.id.clone();
        ui::confirm(window, cx, request, move |force, _, cx| {
            let (target, busy_key) = (target.clone(), busy_key.clone());
            images.update(cx, |images, cx| {
                images.remove_image(busy_key, target, force, cx)
            });
        });
    }

    fn checked(&self, cx: &App) -> Vec<Image> {
        self.table.read(cx).delegate().checked_rows()
    }

    fn clear_checked(&mut self, cx: &mut Context<Self>) {
        self.table.update(cx, |t, cx| {
            t.delegate_mut().checked.clear();
            cx.notify();
        });
    }

    /// 고른 이미지(줄마다 태그 하나)를 지운다. 컨테이너가 쓰는 것은 강제로 지워야 하므로 여기서는
    /// 건너뛰고, 줄의 삭제 버튼으로 하나씩 지우게 한다.
    fn confirm_remove_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mut removable, mut skipped) = (Vec::new(), Vec::new());
        for image in self.checked(cx) {
            let reference = image.reference();
            let target = if image.dangling() {
                image.id.clone()
            } else {
                reference.clone()
            };
            match image.container_count() {
                0 => removable.push((image.id.clone(), target, reference)),
                n => {
                    let users = crate::check_column::counted(tr("컨테이너", "container"), n);
                    skipped.push((
                        reference,
                        tr!(
                            "{users}가 씀(강제 삭제는 줄의 삭제 버튼으로)",
                            "used by {users} (force-remove it from its row)"
                        ),
                    ))
                }
            }
        }
        let images = self.images.clone();
        crate::bulk::confirm_remove(
            window,
            cx,
            tr("이미지", "image"),
            removable,
            skipped,
            Some(
                tr(
                    "태그가 여럿인 이미지는 고른 태그만 지워지고, 마지막 태그를 지우면 이미지도 지워집니다.",
                    "For an image with several tags, only the selected tags are removed; removing the last tag removes the image.",
                )
                .into(),
            ),
            move |keys, _, cx| {
                images.update(cx, |i, cx| i.remove_many(keys, cx));
            },
        );
    }

    fn confirm_prune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let images = self.images.clone();
        let description = crate::engines::wslc_only(
            tr(
                "태그가 없는(매달린) 이미지를 삭제합니다. 되돌릴 수 없습니다.",
                "Removes untagged (dangling) images. This can't be undone.",
            ),
            cx,
        );
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("쓰지 않는 이미지 정리", "Prune unused images"),
                description,
                tr("정리", "Prune"),
            )
            .with_option(tr(
                "컨테이너가 쓰지 않는 이미지도 모두 삭제 (-a)",
                "Also remove all images no container uses (-a)",
            )),
            move |all, _, cx| images.update(cx, |images, cx| images.prune(all, cx)),
        );
    }

    pub fn open_tag_dialog(&mut self, image: Image, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "새 참조. 예: myrepo/app:1.0",
                "New reference. e.g. myrepo/app:1.0",
            ))
        });
        let images = self.images.clone();
        let source = image.reference();
        window.open_dialog(cx, move |dialog, _, _| {
            let input = input.clone();
            let images = images.clone();
            let source = source.clone();
            dialog
                .title({
                    let source = crate::engines::titled(&source);
                    crate::ui::dialog_title(tr!("{source}에 태그 붙이기", "Tag {source}"))
                })
                .child(Input::new(&input).id(TAG_INPUT_ID))
                .footer(
                    DialogFooter::new()
                        .child(crate::ui::footer_slot(
                            DialogClose::new().trigger(|button| button.label(tr("취소", "Cancel"))),
                        ))
                        .child(crate::ui::footer_slot(
                            DialogAction::new().child(
                                Button::new(TAG_SUBMIT_ID)
                                    .primary()
                                    .label(tr("태그 붙이기", "Tag")),
                            ),
                        )),
                )
                .on_ok(move |_, window, cx| {
                    let target = input.read(cx).value().trim().to_string();
                    if let Err(err) = check_image_ref(&target) {
                        // 대화 상자는 닫지 않고 이유를 알린다.
                        ui::notify_error(
                            window,
                            cx,
                            tr("태그를 붙일 수 없습니다", "Can't tag image"),
                            &form_error(err.message),
                        );
                        return false;
                    }
                    let source = source.clone();
                    images.update(cx, |images, cx| images.tag(source, target, cx));
                    true
                })
        });
    }
}

impl Render for ImagesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let store = self.images.read(cx);
        let (loading, loaded, pruning) = (store.loading, store.loaded, store.pruning);
        let starting = store.starting;
        let (shown, total) = {
            let delegate = self.table.read(cx).delegate();
            (delegate.rows.len(), delegate.all_rows.len())
        };
        let load_error = store.load_error.clone();
        let importing = store.importing;
        let job = self.job.as_ref().map(|job| job.progress.clone());
        let busy_job = job.is_some();

        let job_bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div().w(px(300.)).min_w(px(220.)).child(
                    Input::new(&self.pull_input)
                        .id(PULL_INPUT_ID)
                        .prefix(style::icon(IconName::Package).text_color(theme.muted_foreground)),
                ),
            )
            .children({
                // 받기·빌드·불러오기·가져오기·로그인을 보낼 엔진. Docker를 켰을 때만 보인다.
                // 받기 입력란 바로 뒤에 둔다: 끝에 두면 받는 동안 자리가 바뀌고 알림에 가린다.
                let images = self.images.clone();
                let target = self.images.read(cx).effective_target(cx);
                crate::engines::picker(
                    "images",
                    target.as_deref(),
                    std::rc::Rc::new(move |pick, _, cx| {
                        images.update(cx, |images, cx| images.set_target(pick, cx))
                    }),
                    cx,
                )
                .map(|picker| div().flex_shrink_0().child(picker))
            })
            .child(match &job {
                Some(_) => Button::new(PULL_CANCEL_ID)
                    .outline()
                    .icon(style::icon(IconName::CircleStop))
                    .label(tr("중지", "Stop"))
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_job(window, cx))),
                None => Button::new(PULL_ID)
                    .primary()
                    .icon(style::icon(IconName::Download))
                    .label(tr("받기", "Pull"))
                    .on_click(cx.listener(|this, _, window, cx| this.start_pull(window, cx))),
            })
            .children(job.map(|progress| {
                div()
                    .id(PULL_PROGRESS_ID)
                    .flex_1()
                    .min_w(px(140.))
                    .truncate()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(progress.summary())
                    .test_support()
            }))
            .child(
                div().ml_auto().w(px(220.)).child(
                    Input::new(&self.filter)
                        .id(IMAGES_FILTER_ID)
                        .cleanable(true)
                        .prefix(style::icon(IconName::Search).text_color(theme.muted_foreground)),
                ),
            );

        let selected_bar = self.selected.as_ref().map(|image| {
            // 이 이미지에 다른 작업(저장·삭제·태그)이 돌고 있으면 저장을 잠근다.
            let image_busy = self.images.read(cx).busy.contains(&image.id);
            div()
                .id(SELECTED_BAR_ID)
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .rounded_md()
                .bg(theme.muted)
                .child(div().text_sm().child(tr!(
                    "선택: {}",
                    "Selected: {}",
                    crate::engines::titled(&image.reference())
                )))
                .child(div().flex_1())
                .child(
                    style::header_button(
                        PUSH_ID,
                        IconName::Upload,
                        tr("레지스트리로 올리기", "Push to registry"),
                    )
                    .small()
                    .disabled(busy_job)
                    .on_click(cx.listener(|this, _, window, cx| this.start_push(window, cx))),
                )
                .child(
                    style::header_button(
                        SAVE_ID,
                        IconName::FolderOpen,
                        tr("tar로 저장", "Save as tar"),
                    )
                    .small()
                    .disabled(image_busy)
                    .on_click(cx.listener(|this, _, window, cx| this.pick_and_save(window, cx))),
                )
                .test_support()
        });

        div()
            .flex()
            .flex_col()
            .size_full()
            .p_4()
            .gap_3()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(style::page_header(
            crate::workspace::Page::Images,
                tr("이미지", "Images"),
                (starting > 0).then(|| {
                    div()
                        .id(STARTING_ID)
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(if starting == 1 {
                            tr!(
                                "컨테이너 {starting}개를 만드는 중… 이미지가 없으면 먼저 받습니다.",
                                "Creating a container… Pulls the image first if needed."
                            )
                        } else {
                            tr!(
                                "컨테이너 {starting}개를 만드는 중… 이미지가 없으면 먼저 받습니다.",
                                "Creating {starting} containers… Pulls images first if needed."
                            )
                        })
                        .test_support()
                        .into_any_element()
                })
                .or_else(|| style::count_meta_filtered(shown, total, theme.muted_foreground)),
                [
                    style::header_button(BUILD_OPEN_ID, IconName::Hammer, tr("빌드", "Build"))
                        .disabled(busy_job)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_build_dialog(window, cx)),
                        )
                        .into_any_element(),
                    style::header_button(
                        UPDATES_ID,
                        IconName::CircleArrowUp,
                        tr("새 버전 확인", "Check for updates"),
                    )
                    .tooltip(tr(
                        "고른 이미지(없으면 모든 이미지)의 태그가 레지스트리에서 바뀌었는지 봅니다",
                        "See whether the tags of the checked images (or all) changed in their registry",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.open_updates(window, cx)))
                    .into_any_element(),
                    // 덜 쓰는 것은 "더 보기"에 모은다(좁은 창에서 머리가 넘치지 않게).
                    {
                        let view = cx.entity().downgrade();
                        // 가져오는 동안에도 불러오기·로그인은 쓸 수 있게 단추는 막지 않고
                        // (가져오기 항목만 막는다) 이름으로 진행 중임을 알린다.
                        let label = if importing {
                            tr("가져오는 중…", "Importing…")
                        } else {
                            tr("더 보기", "More")
                        };
                        style::header_button(MORE_ID, IconName::Ellipsis, label)
                            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                                let (load, import, login) =
                                    (view.clone(), view.clone(), view.clone());
                                menu.item(
                                    PopupMenuItem::new(tr(
                                        "불러오기(이미지 tar)",
                                        "Load (image tar)",
                                    ))
                                    .icon(style::icon(IconName::Import))
                                    .on_click(move |_, window, cx| {
                                        load.update(cx, |v, cx| v.pick_and_load(window, cx)).ok();
                                    }),
                                )
                                .item(
                                    PopupMenuItem::new(tr(
                                        "가져오기(컨테이너에서 내보낸 파일 시스템 tar)",
                                        "Import (filesystem tar exported from a container)",
                                    ))
                                    .icon(style::icon(IconName::FileInput))
                                    .disabled(importing)
                                    .on_click(move |_, window, cx| {
                                        import
                                            .update(cx, |v, cx| v.pick_and_import(window, cx))
                                            .ok();
                                    }),
                                )
                                .separator()
                                .item(
                                    PopupMenuItem::new(tr("레지스트리 로그인", "Registry sign-in"))
                                        .icon(style::icon(IconName::LogIn))
                                        .on_click(move |_, window, cx| {
                                            login
                                                .update(cx, |v, cx| v.open_login_dialog(window, cx))
                                                .ok();
                                        }),
                                )
                            })
                            .into_any_element()
                    },                    style::header_button(IMAGE_PRUNE_ID, IconName::Brush, tr("쓰지 않는 이미지 정리", "Prune unused"))
                        .loading(pruning)
                        .disabled(pruning)
                        .on_click(cx.listener(|this, _, window, cx| this.confirm_prune(window, cx)))
                        .into_any_element(),
                    style::tool_button(
                        IMAGES_REFRESH_ID,
                        IconName::RefreshCw,
                        tr("새로 고침", "Refresh"),
                    )
                    .loading(loading)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.images.update(cx, |images, cx| images.refresh(cx))
                    }))
                    .into_any_element(),
                ],
            ))
            .child(job_bar)
            .children(selected_bar)
            .children(load_error.as_ref().map(|error| {
                div()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.danger)
                    .text_color(theme.danger)
                    .text_sm()
                    .child(error.message.clone())
            }))
            .children({
                let checked = self.checked(cx);
                let busy = {
                    let store = self.images.read(cx);
                    checked.iter().any(|i| store.busy.contains(&i.id))
                };
                (!checked.is_empty()).then(|| {
                    let (v1, v2) = (cx.entity().downgrade(), cx.entity().downgrade());
                    crate::bulk::bar(
                        IMAGE_PREFIX,
                        checked.len(),
                        busy,
                        move |window, cx| {
                            v1.update(cx, |this, cx| this.confirm_remove_checked(window, cx))
                                .ok();
                        },
                        move |_, cx| {
                            v2.update(cx, |this, cx| this.clear_checked(cx)).ok();
                        },
                        cx,
                    )
                })
            })
            .child({
                let placeholder: Option<(IconName, &'static str, Option<&'static str>)> =
                    if !loaded {
                        Some((
                            IconName::LoaderCircle,
                            tr("목록을 불러오는 중…", "Loading…"),
                            Some(tr(
                                "wslc 세션이 쉬고 있었다면 처음 한 번은 시간이 걸릴 수 있습니다.",
                                "If the wslc session was idle, the first load can take a while.",
                            )),
                        ))
                    } else if load_error.is_none() && total == 0 {
                        Some((
                            IconName::Layers,
                            tr("이미지가 없습니다", "No images"),
                            Some(tr(
                                "위 입력란에 이미지 이름(예: nginx:1.27)을 넣어 받을 수 있습니다.",
                                "Enter an image name above (e.g. nginx:1.27) to pull one.",
                            )),
                        ))
                    } else if load_error.is_none() && shown == 0 {
                        Some((
                            IconName::Search,
                            tr("일치하는 이미지가 없습니다", "No matching images"),
                            Some(tr(
                                "다른 검색어를 입력하거나 검색어를 지워 보세요.",
                                "Try a different filter or clear the search.",
                            )),
                        ))
                    } else {
                        None
                    };
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(style::table_frame(
                        self.table.read(cx).delegate().rows_count(cx),
                        DataTable::new(&self.table)
                            .with_size(crate::style::TABLE_ROW)
                            .accessibility_label(tr("이미지", "Images")),
                    ))
                    .children(placeholder.map(|(name, title, detail)| {
                        div()
                            .absolute()
                            .top(px(38.))
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .bg(theme.background)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(style::empty_state(
                                "images-placeholder",
                                name,
                                title,
                                detail.map(Into::into),
                                cx,
                            ))
                    }))
            })
    }
}

impl ImagesView {
    fn fit_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::resource_table::fit_table(&self.table, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{suggested_tar_name, JobKind, JobProgress};

    #[test]
    fn pull_progress_tracks_layers_from_real_output() {
        // 실제 `wslc pull hello-world` 출력(파이프로 받은 것).
        let output = "latest: Pulling from library/hello-world\n\
            777777777777: Pulling fs layer\n\
            777777777777: Downloading\n\
            777777777777: Download complete\n\
            777777777777: Extracting\n\
            777777777777: Pull complete\n\
            Digest: sha256:7777777777777777777777777777777777777777777777777777777777777777\n\
            Status: Downloaded newer image for hello-world:latest\n\
            docker.io/library/hello-world:latest";
        let mut progress = JobProgress::new(JobKind::Pull, "hello-world:latest");
        assert_eq!(progress.summary(), "hello-world:latest 받는 중…");
        for (i, line) in output.lines().enumerate() {
            progress.apply(line);
            if i == 2 {
                assert_eq!(progress.completed_layers(), 0);
            }
        }
        assert_eq!(
            progress.layers.len(),
            1,
            "latest:, Digest:, Status:는 레이어가 아님"
        );
        assert_eq!(progress.completed_layers(), 1);
        assert_eq!(progress.last_line, "docker.io/library/hello-world:latest");
        assert!(progress.summary().ends_with("레이어 1개 중 1개 완료"));
    }

    #[test]
    fn push_and_build_progress() {
        let mut push = JobProgress::new(JobKind::Push, "me/app:1");
        push.apply("a1b2c3d4e5f6: Preparing");
        push.apply("b2c3d4e5f6a7: Layer already exists");
        push.apply("a1b2c3d4e5f6: Pushed");
        assert_eq!(push.completed_layers(), 2);
        assert!(push.summary().contains("올리는 중"));

        let mut build = JobProgress::new(JobKind::Build, "app:1");
        build.apply("#1 [internal] load build definition from Dockerfile");
        build.apply("#5 [2/3] RUN apk add curl");
        assert!(build.layers.is_empty(), "빌드 줄은 레이어로 읽지 않음");
        assert_eq!(build.lines, 2);
        assert!(build.summary().starts_with("app:1 빌드 중… 2줄 · #5 [2/3]"));
    }

    #[test]
    fn failure_tail_keeps_the_last_lines() {
        let mut build = JobProgress::new(JobKind::Build, "app:1");
        for i in 0..20 {
            build.apply(&format!("#{i} step"));
        }
        build.apply("ERROR: failed to solve: process \"/bin/sh -c false\" did not complete");
        let tail = build.tail_text();
        assert_eq!(tail.lines().count(), 8);
        assert!(tail.starts_with("#13 step"));
        assert!(tail.ends_with("did not complete"));
    }

    #[test]
    fn tar_names_are_safe() {
        assert_eq!(suggested_tar_name("nginx:1.27"), "nginx_1.27.tar");
        assert_eq!(
            suggested_tar_name("ghcr.io/me/app:v2"),
            "ghcr.io_me_app_v2.tar"
        );
    }
}
