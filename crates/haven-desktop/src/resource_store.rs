//! 이미지·볼륨·네트워크처럼 컨테이너 밖의 목록을 다루는 공통 저장소.
//!
//! 화면을 처음 열 때부터 읽고([`ResourceStore::activate`]), 그 뒤로는 컨테이너 저장소가
//! 받은 해당 종류의 이벤트 수가 바뀌면 다시 읽는다. 동작은 [`ResourceStore::run`]으로
//! 한 번 실행하고 결과를 알린 뒤 목록을 다시 읽는다.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::{Context, Entity, EventEmitter, Subscription};
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::{Backend, Image, Network, Volume};

use crate::store::{AppError, Store, StoreEvent};

/// 저장소가 다루는 종류.
pub trait Resource: Clone + PartialEq + Send + 'static {
    /// 알림에 쓰는 이름. 예: "볼륨"
    fn noun() -> &'static str;
    fn list(backend: &dyn Backend) -> wslc_core::Result<Vec<Self>>;
    fn remove(backend: &dyn Backend, key: &str) -> wslc_core::Result<()>;
    fn prune(backend: &dyn Backend, all: bool) -> wslc_core::Result<String>;
    fn inspect(backend: &dyn Backend, key: &str) -> wslc_core::Result<String>;
    /// 컨테이너 저장소가 센 이 종류의 이벤트 수.
    fn activity(store: &Store) -> u64;
}

impl Resource for Image {
    fn noun() -> &'static str {
        tr("이미지", "image")
    }
    fn list(b: &dyn Backend) -> wslc_core::Result<Vec<Self>> {
        b.list_images()
    }
    /// 강제하지 않고 지운다. 강제 삭제는 화면이 [`ResourceStore::run`]으로 직접 한다.
    fn remove(b: &dyn Backend, key: &str) -> wslc_core::Result<()> {
        b.remove_image(key, false).map(drop)
    }
    fn prune(b: &dyn Backend, all: bool) -> wslc_core::Result<String> {
        b.prune_images(all)
    }
    fn inspect(b: &dyn Backend, key: &str) -> wslc_core::Result<String> {
        b.inspect_image(key)
    }
    fn activity(store: &Store) -> u64 {
        store.image_activity
    }
}

impl Resource for Volume {
    fn noun() -> &'static str {
        tr("볼륨", "volume")
    }
    fn list(b: &dyn Backend) -> wslc_core::Result<Vec<Self>> {
        b.list_volumes()
    }
    fn remove(b: &dyn Backend, key: &str) -> wslc_core::Result<()> {
        b.remove_volume(key)
    }
    fn prune(b: &dyn Backend, all: bool) -> wslc_core::Result<String> {
        b.prune_volumes(all)
    }
    fn inspect(b: &dyn Backend, key: &str) -> wslc_core::Result<String> {
        b.inspect_volume(key)
    }
    fn activity(store: &Store) -> u64 {
        store.volume_activity
    }
}

impl Resource for Network {
    fn noun() -> &'static str {
        tr("네트워크", "network")
    }
    fn list(b: &dyn Backend) -> wslc_core::Result<Vec<Self>> {
        b.list_networks()
    }
    fn remove(b: &dyn Backend, key: &str) -> wslc_core::Result<()> {
        b.remove_network(key)
    }
    /// 네트워크 정리에는 `all` 구분이 없다.
    fn prune(b: &dyn Backend, _: bool) -> wslc_core::Result<String> {
        b.prune_networks()
    }
    fn inspect(b: &dyn Backend, key: &str) -> wslc_core::Result<String> {
        b.inspect_network(key)
    }
    fn activity(store: &Store) -> u64 {
        store.network_activity
    }
}

pub struct ResourceStore<R: Resource> {
    backend: Arc<dyn Backend>,
    pub(crate) store: Entity<Store>,
    pub items: Vec<R>,
    pub loading: bool,
    pub loaded: bool,
    pub load_error: Option<AppError>,
    /// 동작이 진행 중인 항목(이름).
    pub busy: BTreeSet<String>,
    pub pruning: bool,
    /// 만들고 있는 개수(이미지 화면의 컨테이너 실행처럼 오래 걸리는 생성).
    pub starting: usize,
    /// 파일 시스템을 가져오는 중(이미지 화면의 가져오기 버튼을 잠근다).
    pub importing: bool,
    /// 새로 만들 곳(받기·빌드·만들기 등): `None`이면 wslc, 아니면 Docker 배포판.
    pub target: Option<String>,
    active: bool,
    refresh_again: bool,
    seen_activity: u64,
    _subscription: Subscription,
}

impl<R: Resource> EventEmitter<StoreEvent> for ResourceStore<R> {}

impl<R: Resource> ResourceStore<R> {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        let backend = store.read(cx).backend();
        let seen_activity = R::activity(store.read(cx));
        let subscription = cx.observe(&store, |this, store, cx| {
            let activity = R::activity(store.read(cx));
            if activity != this.seen_activity {
                this.seen_activity = activity;
                if this.active {
                    this.refresh(cx);
                }
            }
        });
        Self {
            backend,
            store,
            items: Vec::new(),
            loading: false,
            loaded: false,
            load_error: None,
            busy: BTreeSet::new(),
            pruning: false,
            starting: 0,
            importing: false,
            target: None,
            active: false,
            refresh_again: false,
            seen_activity,
            _subscription: subscription,
        }
    }

    pub fn backend(&self) -> Arc<dyn Backend> {
        self.backend.clone()
    }

    /// 새로 만들 곳([`Self::target`])의 백엔드. 엔진 전역이 없으면(테스트) 이 저장소의 백엔드.
    pub fn target_backend(&self, cx: &gpui_kit::App) -> wslc_core::Result<Arc<dyn Backend>> {
        let target = self.effective_target(cx);
        crate::engines::backend_for(target.as_deref(), self.backend.clone(), cx)
    }

    /// 새로 만들 곳. 고른 배포판을 그 뒤 설정에서 껐으면 wslc로 본다(고르기도 wslc로 보인다).
    pub fn effective_target(&self, cx: &gpui_kit::App) -> Option<String> {
        crate::engines::effective(self.target.as_deref(), cx)
    }

    /// 새로 만들 곳을 바꾼다.
    pub fn set_target(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        if self.target != target {
            self.target = target;
            cx.notify();
        }
    }

    pub fn activate(&mut self, cx: &mut Context<Self>) {
        if !self.active {
            self.active = true;
            self.refresh(cx);
        }
    }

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
                .spawn(async move { R::list(backend.as_ref()) })
                .await;
            this.update(cx, |this, cx| {
                this.loading = false;
                this.loaded = true;
                match result {
                    Ok(items) => {
                        this.items = items;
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

    /// 한 번 실행하고 성공·실패를 알린 뒤 목록을 다시 읽는다.
    ///
    /// `busy_key`가 있으면 그 항목에 진행 표시를 한다. `success`는 성공 알림 문구를 만든다.
    pub fn run<T: Send + 'static>(
        &mut self,
        busy_key: Option<String>,
        failure: String,
        job: impl FnOnce(&dyn Backend) -> wslc_core::Result<T> + Send + 'static,
        success: impl FnOnce(T) -> Option<String> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.run_then(busy_key, failure, job, success, |_, _| {}, cx);
    }

    /// [`ResourceStore::run`]과 같고, 끝나면(성공·실패 모두) `finish`를 부른다.
    pub fn run_then<T: Send + 'static>(
        &mut self,
        busy_key: Option<String>,
        failure: String,
        job: impl FnOnce(&dyn Backend) -> wslc_core::Result<T> + Send + 'static,
        success: impl FnOnce(T) -> Option<String> + 'static,
        finish: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.run_inner(busy_key, failure, job, success, finish, None, cx)
    }

    /// [`Self::run_then`]과 같되, 결과를 파일 전송 알림으로 보낸다(알림에서 그 전송을 본다).
    /// 지켜야 할 것은 [`TransferNote`]에.
    #[allow(clippy::too_many_arguments)]
    pub fn run_transfer<T: Send + 'static>(
        &mut self,
        busy_key: Option<String>,
        failure: String,
        job: impl FnOnce(&dyn Backend) -> wslc_core::Result<T> + Send + 'static,
        success: impl FnOnce(T) -> Option<String> + 'static,
        finish: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        transfer: TransferNote,
        cx: &mut Context<Self>,
    ) {
        self.run_inner(busy_key, failure, job, success, finish, Some(transfer), cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_inner<T: Send + 'static>(
        &mut self,
        busy_key: Option<String>,
        failure: String,
        job: impl FnOnce(&dyn Backend) -> wslc_core::Result<T> + Send + 'static,
        success: impl FnOnce(T) -> Option<String> + 'static,
        finish: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        transfer: Option<TransferNote>,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = &busy_key {
            if !self.busy.insert(key.clone()) {
                if let Some(TransferNote { id, .. }) = transfer {
                    let list = crate::transfers::Transfers::get(cx);
                    list.update(cx, |t, cx| t.finish(id, cx));
                }
                return;
            }
        }
        cx.notify();
        let backend = self.backend.clone();
        // 파일 전송이면 전송 화면에서 취소할 수 있게 한다.
        let token = transfer.as_ref().map(|note| {
            crate::transfers::Transfers::get(cx).update(cx, |t, _| t.cancel_token(note.id))
        });
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match token {
                        Some(token) => wslc_core::cancel::scope(&token, || job(backend.as_ref())),
                        None => job(backend.as_ref()),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if let Some(key) = &busy_key {
                    this.busy.remove(key);
                }
                finish(this, cx);
                match (result, transfer) {
                    (Ok(value), transfer) => {
                        if let Some(message) = success(value) {
                            cx.emit(match transfer {
                                Some(TransferNote { id, saved }) => StoreEvent::TransferDone {
                                    message: message.into(),
                                    transfer: id,
                                    saved,
                                },
                                None => StoreEvent::ActionSucceeded {
                                    message: message.into(),
                                },
                            });
                        }
                    }
                    (Err(err), Some(TransferNote { id, .. })) => {
                        cx.emit(StoreEvent::TransferFailed {
                            action: failure.into(),
                            error: err.into(),
                            transfer: id,
                        })
                    }
                    (Err(err), None) => cx.emit(StoreEvent::ActionFailed {
                        action: failure.into(),
                        error: err.into(),
                    }),
                }
                this.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn remove(&mut self, key: String, cx: &mut Context<Self>) {
        let (noun, target) = (R::noun(), key.clone());
        // 보일 이름: Docker 엔진 것은 `이름 · 배포판`.
        let name = crate::engines::titled(&key);
        let done = name.clone();
        self.run(
            Some(key.clone()),
            tr!(
                "{name} {noun}을(를) 삭제하지 못했습니다",
                "Couldn't remove {noun} {name}"
            ),
            move |b| R::remove(b, &target),
            move |()| {
                Some(tr!(
                    "{done} {noun}을(를) 삭제했습니다.",
                    "Removed {noun} {done}."
                ))
            },
            cx,
        );
    }

    /// 여러 개를 차례로 지운다. 하나가 실패해도 나머지는 계속하고, 끝나면 성공과 실패를 한 번씩
    /// 모아 알린다. `items`는 (진행 표시 열쇠, 지울 대상). 이미 진행 중인 항목은 건너뛴다.
    pub fn remove_many(&mut self, items: Vec<(String, String)>, cx: &mut Context<Self>) {
        let mut keys = Vec::new();
        let mut targets = Vec::new();
        // 다른 작업(삭제·저장·태그)이 돌고 있는 항목. 건너뛰고 알린다.
        let mut skipped_busy = Vec::new();
        for (key, target) in items {
            // 같은 열쇠(한 이미지의 여러 태그)는 진행 표시를 한 번만 건다.
            if self.busy.insert(key.clone()) {
                keys.push(key);
            } else if !keys.contains(&key) {
                skipped_busy.push(target);
                continue;
            }
            targets.push(target);
        }
        let noun = R::noun();
        if !skipped_busy.is_empty() {
            let what = crate::check_column::counted(noun, skipped_busy.len());
            cx.emit(StoreEvent::ActionFailed {
                action: tr!(
                    "{what}는 다른 작업 중이라 건너뛰었습니다",
                    "Skipped {what} busy with another job"
                )
                .into(),
                error: AppError {
                    kind: wslc_core::ErrorKind::Cli,
                    message: skipped_busy.join(", ").into(),
                },
            });
        }
        if targets.is_empty() {
            return;
        }
        cx.notify();
        let backend = self.backend.clone();
        let job_targets = targets.clone();
        let total = targets.len();
        cx.spawn(async move |this, cx| {
            let failures = cx
                .background_executor()
                .spawn(async move {
                    let mut failures = Vec::new();
                    for target in &job_targets {
                        if let Err(err) = R::remove(backend.as_ref(), target) {
                            failures.push((target.clone(), err));
                        }
                    }
                    failures
                })
                .await;
            this.update(cx, |this, cx| {
                for key in &keys {
                    this.busy.remove(key);
                }
                let done = total - failures.len();
                if done > 0 {
                    let what = crate::check_column::counted(noun, done);
                    cx.emit(StoreEvent::ActionSucceeded {
                        message: tr!("{what}를 삭제했습니다.", "Removed {what}.").into(),
                    });
                }
                if !failures.is_empty() {
                    // 실패한 것을 모두 이름으로 보이고, 까닭은 줄마다 붙인다.
                    let what = crate::check_column::counted(noun, failures.len());
                    let lines: Vec<String> = failures
                        .iter()
                        .map(|(name, err)| format!("· {}: {err}", crate::engines::titled(name)))
                        .collect();
                    cx.emit(StoreEvent::ActionFailed {
                        action: tr!("{what}를 삭제하지 못했습니다", "Couldn't remove {what}")
                            .into(),
                        error: AppError {
                            kind: wslc_core::ErrorKind::Cli,
                            message: lines.join("\n").into(),
                        },
                    });
                }
                this.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    pub fn prune(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.pruning {
            return;
        }
        self.pruning = true;
        let noun = R::noun();
        self.run_then(
            None,
            tr!("{noun}을(를) 정리하지 못했습니다", "Couldn't prune {noun}s"),
            move |b| R::prune(b, all),
            move |output| {
                Some(if output.is_empty() {
                    tr!(
                        "쓰지 않는 {noun}을(를) 정리했습니다.",
                        "Pruned unused {noun}s."
                    )
                } else {
                    output
                })
            },
            |this, _| this.pruning = false,
            cx,
        );
    }

    /// 원본 JSON을 읽는다.
    pub fn inspect(
        &self,
        key: String,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Task<Result<String, AppError>> {
        let backend = self.backend.clone();
        cx.background_executor()
            .spawn(async move { R::inspect(backend.as_ref(), &key).map_err(AppError::from) })
    }
}

/// [`ResourceStore::run_transfer`]가 알림에 싣는 전송: 기록 번호와 저장한 파일(성공 알림의 폴더 열기).
///
/// 부르는 쪽은 전송을 먼저 기록하고(`Transfers::begin`) 끝 기록은 `finish`에서 한다. `busy_key`가
/// 이미 돌고 있어 시작하지 않으면 `run_transfer`가 그 전송을 중단됨으로 닫는다.
pub struct TransferNote {
    pub id: u64,
    pub saved: Option<std::path::PathBuf>,
}
