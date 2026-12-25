//! 이미지 목록. 목록·이벤트·결과 알림은 [`ResourceStore`]를 그대로 쓰고, 이미지에만 있는
//! 동작(강제 삭제, 태그, 받기, 컨테이너 실행)만 여기에 둔다.

use gpui_kit::{Context, Task};
use wslc_core::i18n::tr;
use wslc_core::transfers::{Direction, Replace, TransferItem, TransferKind};
use wslc_core::{tr, BuildForm, Image, LoginForm, RunSpec, Stream};

use crate::resource_store::{ResourceStore, TransferNote};
use crate::store::AppError;

pub type ImageStore = ResourceStore<Image>;

impl ResourceStore<Image> {
    /// 이미지를 지운다. 진행 표시는 `image_id`로 하고, 삭제는 `target`(저장소:태그, 태그가
    /// 없으면 ID)으로 한다. 같은 이미지에 태그가 여럿이면 참조로 지워야 그 태그만 지워진다.
    pub fn remove_image(
        &mut self,
        image_id: String,
        target: String,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let name = target.clone();
        self.run(
            Some(image_id),
            tr!(
                "{name} 이미지를 삭제하지 못했습니다",
                "Couldn't remove image {name}"
            ),
            move |b| b.remove_image(&target, force),
            move |_| {
                Some(tr!(
                    "{name} 이미지를 삭제했습니다.",
                    "Removed image {name}."
                ))
            },
            cx,
        );
    }

    pub fn tag(&mut self, source: String, target: String, cx: &mut Context<Self>) {
        let (s, t) = (source.clone(), target.clone());
        self.run(
            None,
            tr!(
                "{source}에 태그를 붙이지 못했습니다",
                "Couldn't tag {source}"
            ),
            move |b| b.tag_image(&s, &t),
            move |()| Some(tr!("{target} 태그를 붙였습니다.", "Tagged as {target}.")),
            cx,
        );
    }

    /// 컨테이너를 만들어 시작한다. 이미지가 없으면 먼저 받으므로 오래 걸릴 수 있어,
    /// 끝날 때까지 [`ResourceStore::starting`]을 올려 둔다. 끝나면 컨테이너 목록도 다시 읽는다.
    pub fn run_container(&mut self, spec: RunSpec, cx: &mut Context<Self>) {
        // 알림에는 `nginx:1.27-alpine · Ubuntu-24.04`처럼 이미지와 엔진을 나눠 보인다.
        let image = crate::engines::titled(&spec.image);
        self.starting += 1;
        self.run_then(
            None,
            tr!(
                "{image}로 컨테이너를 시작하지 못했습니다",
                "Couldn't start a container from {image}"
            ),
            move |b| b.run_container(&spec),
            move |id| {
                let short = crate::engines::short_id(&id);
                Some(tr!(
                    "{image}로 컨테이너를 시작했습니다({short}).",
                    "Started a container from {image} ({short})."
                ))
            },
            |this, cx| {
                this.starting -= 1;
                this.store.update(cx, |store, cx| store.refresh(cx));
            },
            cx,
        );
    }

    /// 이미지를 받기 시작한다. 진행 상황은 스트림으로 받는다.
    pub fn pull(
        &self,
        reference: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<Stream<String>, AppError>> {
        let backend = self.backend();
        cx.background_executor()
            .spawn(async move { backend.pull(&reference).map_err(AppError::from) })
    }

    /// 이미지를 빌드하기 시작한다.
    pub fn build(
        &self,
        form: BuildForm,
        cx: &mut Context<Self>,
    ) -> Task<Result<Stream<String>, AppError>> {
        // 빌드는 고른 엔진에서 한다.
        let backend = self.target_backend(cx);
        cx.background_executor()
            .spawn(async move { backend.and_then(|b| b.build(&form)).map_err(AppError::from) })
    }

    /// 레지스트리로 올리기 시작한다.
    pub fn push(
        &self,
        reference: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<Stream<String>, AppError>> {
        let backend = self.backend();
        cx.background_executor()
            .spawn(async move { backend.push(&reference).map_err(AppError::from) })
    }

    pub fn save(
        &mut self,
        image_id: String,
        reference: String,
        path: String,
        cx: &mut Context<Self>,
    ) {
        // 같은 이미지에 다른 작업(저장·삭제·태그)이 돌고 있으면 run_then이 아무것도 하지 않으므로,
        // 목록에 "진행 중"만 남지 않게 먼저 거른다.
        if self.busy.contains(&image_id) {
            return;
        }
        let (r, p) = (reference.clone(), path.clone());
        // 파일 전송 기록에 남긴다. 저장 창이 덮어쓸지 이미 물었다. 있던 파일인지와 크기는 작업에서
        // 보고(디스크는 뒤에서), 결과는 끝난 뒤에 옮겨 적는다.
        let item = TransferItem::new(reference.clone(), path.clone(), Some(Replace::Unknown))
            .with_dir(Some(false));
        let (entry, record, outcome) = begin_record(
            TransferKind::ImageSave,
            Direction::Down,
            reference.clone(),
            item,
            cx,
        );
        let saved = std::path::PathBuf::from(&path);
        self.run_transfer(
            Some(image_id),
            tr!(
                "{reference} 이미지를 저장하지 못했습니다",
                "Couldn't save image {reference}"
            ),
            move |b| {
                let target = std::path::Path::new(&p);
                let existed = target.exists();
                let result = b.save_image(&r, &p);
                let size = crate::transfers::file_size(target);
                record
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .set(&result, size, Some(existed));
                result
            },
            move |()| {
                Some(tr!(
                    "{reference} 이미지를 {path}에 저장했습니다.",
                    "Saved image {reference} to {path}."
                ))
            },
            move |_, cx| finish_record(entry, &outcome, cx),
            TransferNote {
                id: entry,
                saved: Some(saved),
            },
            cx,
        );
    }

    /// "만들 곳"에서 고른 엔진으로 tar를 불러온다.
    pub fn load(&mut self, path: String, cx: &mut Context<Self>) {
        let engine = self.effective_target(cx);
        self.load_in(path, engine, cx);
    }

    /// 정한 엔진(`None`이면 wslc)으로 tar를 불러온다. 다시 하기는 처음 엔진으로 한다.
    pub fn load_in(&mut self, path: String, engine: Option<String>, cx: &mut Context<Self>) {
        let p = path.clone();
        let target = crate::engines::backend_for(engine.as_deref(), self.backend().clone(), cx);
        // 대상은 tar 파일 이름(기록에는 화면 말을 넣지 않는다 — 언어를 바꿔도 맞게).
        let file_name = std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (entry, record, outcome) =
            record_upload(TransferKind::ImageLoad, &path, file_name, engine, cx);
        self.run_transfer(
            None,
            tr!(
                "{path}에서 이미지를 불러오지 못했습니다",
                "Couldn't load images from {path}"
            ),
            move |_| {
                let size = crate::transfers::file_size(std::path::Path::new(&p));
                let result = target.and_then(|b| b.load_image(&p));
                record
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .set(&result, size, None);
                result
            },
            |output| {
                Some(if output.is_empty() {
                    tr("이미지를 불러왔습니다.", "Loaded images.").to_string()
                } else {
                    output
                })
            },
            move |_, cx| finish_record(entry, &outcome, cx),
            TransferNote {
                id: entry,
                saved: None,
            },
            cx,
        );
    }

    /// 파일 시스템 tar로 이미지를 만든다. `name`이 비면 이름 없는 이미지.
    pub fn import(&mut self, path: String, name: String, cx: &mut Context<Self>) {
        let engine = self.effective_target(cx);
        self.import_in(path, name, engine, cx);
    }

    /// 정한 엔진(`None`이면 wslc)으로 가져온다. 다시 하기는 처음 엔진으로 한다.
    pub fn import_in(
        &mut self,
        path: String,
        name: String,
        engine: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // 큰 파일은 몇 분 걸린다. 그동안 버튼을 잠가 두 번 시작하지 않게 한다.
        if self.importing {
            return;
        }
        self.importing = true;
        let (p, n) = (path.clone(), name.clone());
        let target = crate::engines::backend_for(engine.as_deref(), self.backend().clone(), cx);
        // 이름이 없으면 대상을 비운다(화면이 "이름 없는 이미지"로 보인다).
        let (entry, record, outcome) =
            record_upload(TransferKind::Import, &path, name.clone(), engine, cx);
        self.run_transfer(
            None,
            tr!(
                "{path}에서 이미지를 가져오지 못했습니다",
                "Couldn't import an image from {path}"
            ),
            move |_| {
                let size = crate::transfers::file_size(std::path::Path::new(&p));
                let result = target
                    .and_then(|b| b.import_image(&p, Some(n.as_str()).filter(|n| !n.is_empty())));
                record
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .set(&result, size, None);
                result
            },
            move |id| {
                Some(if name.is_empty() {
                    tr!("이미지를 가져왔습니다({id}).", "Imported an image ({id}).")
                } else {
                    tr!(
                        "{name} 이미지를 가져왔습니다({id}).",
                        "Imported image {name} ({id})."
                    )
                })
            },
            move |this, cx| {
                this.importing = false;
                finish_record(entry, &outcome, cx);
            },
            TransferNote {
                id: entry,
                saved: None,
            },
            cx,
        );
    }

    pub fn login(&mut self, form: LoginForm, cx: &mut Context<Self>) {
        let server = if form.server.trim().is_empty() {
            tr("기본 레지스트리", "the default registry").to_string()
        } else {
            form.server.trim().to_string()
        };
        self.run(
            None,
            tr!(
                "{server}에 로그인하지 못했습니다",
                "Couldn't sign in to {server}"
            ),
            {
                let target = self.target_backend(cx);
                move |_| target.and_then(|b| b.registry_login(&form))
            },
            move |output| {
                Some(if output.is_empty() {
                    tr!("{server}에 로그인했습니다.", "Signed in to {server}.")
                } else {
                    output
                })
            },
            cx,
        );
    }

    pub fn logout(&mut self, server: String, cx: &mut Context<Self>) {
        let s = server.clone();
        self.run(
            None,
            tr("로그아웃하지 못했습니다", "Couldn't sign out").into(),
            {
                let target = self.target_backend(cx);
                move |_| target.and_then(|b| b.registry_logout(&s))
            },
            |output| {
                Some(if output.is_empty() {
                    tr("로그아웃했습니다.", "Signed out.").to_string()
                } else {
                    output
                })
            },
            cx,
        );
    }
}

/// 작업 스레드가 알아낸 것(결과, 받은·보낸 파일 크기, 저장할 파일이 있었는지)을 화면 스레드로 넘긴다.
#[derive(Default)]
struct JobRecord {
    result: Option<Result<Option<u64>, String>>,
    existed: Option<bool>,
}

impl JobRecord {
    fn set<T>(&mut self, result: &wslc_core::Result<T>, size: Option<u64>, existed: Option<bool>) {
        self.result = Some(result.as_ref().map(|_| size).map_err(|e| e.to_string()));
        self.existed = existed;
    }
}

type Outcome = std::sync::Arc<std::sync::Mutex<JobRecord>>;

/// 항목 하나짜리 전송을 시작한다.
fn begin_record(
    kind: TransferKind,
    direction: Direction,
    target: String,
    item: TransferItem,
    cx: &mut gpui_kit::App,
) -> (u64, Outcome, Outcome) {
    let transfers = crate::transfers::Transfers::get(cx);
    let entry = transfers.update(cx, |t, cx| {
        t.begin(kind, direction, target, None, vec![item], cx)
    });
    let outcome: Outcome = Default::default();
    (entry, outcome.clone(), outcome)
}

/// Windows tar를 wslc로 보내는 일(불러오기·가져오기). 덮을 파일이 없어 덮어쓰기는 해당 없음.
/// 크기는 작업에서 본다(디스크는 뒤에서).
fn record_upload(
    kind: TransferKind,
    path: &str,
    target: String,
    engine: Option<String>,
    cx: &mut gpui_kit::App,
) -> (u64, Outcome, Outcome) {
    let item = TransferItem::new(path, String::new(), None).with_dir(Some(false));
    let record = begin_record(kind, Direction::Up, target, item, cx);
    let transfers = crate::transfers::Transfers::get(cx);
    transfers.update(cx, |t, cx| t.set_engine(record.0, engine, cx));
    record
}

/// 작업이 끝났다: 있던 파일이었는지(덮어씀/새로)와 결과를 적는다.
fn finish_record(entry: u64, outcome: &Outcome, cx: &mut gpui_kit::App) {
    let JobRecord { result, existed } =
        std::mem::take(&mut *outcome.lock().unwrap_or_else(|e| e.into_inner()));
    let result = result.unwrap_or_else(|| {
        Err(tr("작업이 끝나지 않았습니다", "The job didn't finish").to_string())
    });
    let transfers = crate::transfers::Transfers::get(cx);
    let replace = existed.map(|existed| {
        if existed {
            Replace::Overwrote
        } else {
            Replace::New
        }
    });
    transfers.update(cx, |t, cx| t.finish_one(entry, result, replace, cx));
}
