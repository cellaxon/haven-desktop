//! 파일 전송 기록(앱 전역): 컨테이너 파일 올리기·내려받기, 이미지 tar 저장·불러오기, 파일 시스템
//! 내보내기·가져오기를 남긴다. 모델과 파일 형식은 [`wslc_core::transfers`].
//!
//! - 기록 파일은 로컬 데이터 폴더의 `transfers.jsonl`(로밍하지 않는다). 처음 켤 때 설정 폴더의 옛
//!   `downloads.json`을 옮긴다.
//! - 바뀔 때마다 잠시 모았다가 뒤에서 한 번에 쓰고, 앱을 끝낼 때 남은 것을 쓴다.
//! - 경로와 실패 글(`wslc cp`의 글)은 진단 로그에 쓰지 않는다.
//!
//! 화면은 [`crate::transfers_view`].
//! 기록에는 화면 말을 넣지 않는다(언어를 바꿔도 맞게). 비어 있는 대상 등은 그릴 때 종류로 말한다.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use wslc_core::cancel::CancelToken;
use wslc_core::diag;
use wslc_core::i18n::tr;
use wslc_core::jsonl_log::SaveGate;
use wslc_core::transfers::{
    self, Direction, Replace, Status, Transfer, TransferItem, TransferKind,
};

/// "이 전송을 보여 달라"(알림의 "파일 전송에서 보기"). 작업 공간이 파일 전송 화면을 열고 고른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowTransfer(pub u64);

impl EventEmitter<ShowTransfer> for Transfers {}

/// 진행 중인 전송 수(사이드바). 기록이 아직 없으면 0.
pub fn running_count(cx: &App) -> usize {
    cx.try_global::<TransfersGlobal>()
        .map_or(0, |g| g.0.read(cx).running())
}

/// 파일 전송 화면을 열어 이 전송을 고른다.
pub fn show_transfer(id: u64, cx: &mut App) {
    Transfers::get(cx).update(cx, |_, cx| cx.emit(ShowTransfer(id)));
}

/// 바뀐 기록을 모았다가 쓰기까지 기다리는 시간.
const SAVE_DELAY: Duration = Duration::from_secs(2);

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 전송 기록. 오래된 것부터.
///
/// 전송은 `Arc`로 들고 있다. 저장할 때 기록 전체를 복사하지 않고(최대 수십 MB) 나눠 쓰고, 바꿀 때는
/// 그 전송만 복사한다(`Arc::make_mut`).
pub struct Transfers {
    /// 바꾸는 일은 `begin`·`modify`·`clear_finished`만 한다(진행 중 수를 함께 맞춘다).
    entries: VecDeque<Arc<Transfer>>,
    /// 바뀔 때마다 올린다(화면이 줄을 다시 만들지 정한다).
    pub version: u64,
    /// 진행 중인 전송 수(사이드바가 그릴 때마다 세지 않게 바뀔 때 센다).
    running: usize,
    next_id: u64,
    /// 기록 파일. 없거나(테스트) 읽지 못했으면(덮어쓰지 않게) 쓰지 않는다.
    file: Option<PathBuf>,
    dirty: bool,
    save_scheduled: bool,
    /// 뒤에서 쓰는 중.
    saving: bool,
    generation: u64,
    gate: Arc<SaveGate>,
    /// 진행 중이고 취소할 수 있는 전송의 취소 신호. 끝나면 뺀다(기록에는 남기지 않는다).
    cancels: HashMap<u64, CancelToken>,
    _quit: Option<Subscription>,
}

struct TransfersGlobal(Entity<Transfers>);
impl Global for TransfersGlobal {}

impl Transfers {
    /// 기록을 읽어(옛 `downloads.json`이 있으면 옮겨) 앱 전역으로 둔다. 앱을 시작할 때 한 번.
    pub fn init(file: Option<PathBuf>, old: Option<PathBuf>, cx: &mut App) {
        let (entries, next_id, file) = match &file {
            None => (VecDeque::new(), 1, None),
            Some(path) => match transfers::load(path, old.as_deref()) {
                Ok(log) => {
                    if log.skipped > 0 {
                        diag::warn(&format!(
                            "파일 전송 기록에서 읽지 못한 줄 {}개를 건너뜀",
                            log.skipped
                        ));
                    }
                    if log.migration != transfers::Migration::None {
                        diag::info(&format!("옛 내려받은 파일 목록: {:?}", log.migration));
                    }
                    let entries = log.entries.into_iter().map(Arc::new).collect();
                    (entries, log.next_id, file.clone())
                }
                Err(err) => {
                    // 오류 글에는 경로가 없다(wslc_core::transfers::load).
                    diag::warn(&format!(
                        "파일 전송 기록을 읽지 못해 이번에는 쓰지 않음: {}",
                        err.kind()
                    ));
                    (VecDeque::new(), 1, None)
                }
            },
        };
        let entity = cx.new(|cx: &mut Context<Transfers>| {
            // 읽은 기록에는 진행 중인 것이 없다(중단됨으로 바뀐다).
            let mut this = Transfers {
                entries,
                version: 0,
                running: 0,
                next_id,
                file,
                dirty: false,
                save_scheduled: false,
                saving: false,
                generation: 0,
                gate: Default::default(),
                cancels: HashMap::new(),
                _quit: None,
            };
            // 끝날 때 아직 쓰지 않은 것을 마저 쓴다.
            this._quit = Some(cx.on_app_quit(|this: &mut Transfers, _| {
                let save = this.take_final_save();
                async move {
                    if let Some(save) = save {
                        save();
                    }
                }
            }));
            this
        });
        cx.set_global(TransfersGlobal(entity));
    }

    /// 앱 전역 기록. 아직 없으면(테스트) 파일 없이 만든다.
    pub fn get(cx: &mut App) -> Entity<Transfers> {
        if !cx.has_global::<TransfersGlobal>() {
            Self::init(None, None, cx);
        }
        cx.global::<TransfersGlobal>().0.clone()
    }

    /// 새 전송을 남기고 번호를 돌려준다. 항목은 기다림(건너뛴 것은 끝남)으로 시작한다.
    pub fn begin(
        &mut self,
        kind: TransferKind,
        direction: Direction,
        target: String,
        container_id: Option<String>,
        items: Vec<TransferItem>,
        cx: &mut Context<Self>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut transfer = Transfer::new(id, now(), direction, kind, target, items);
        transfer.container_id = container_id;
        if transfer.is_running() {
            self.running += 1;
        }
        self.entries.push_back(Arc::new(transfer));
        while self.entries.len() > transfers::MAX_TRANSFERS {
            if let Some(gone) = self.entries.pop_front() {
                if gone.is_running() {
                    self.running = self.running.saturating_sub(1);
                }
            }
        }
        self.changed(cx);
        id
    }

    /// 전송을 한 엔진을 적는다(다시 하기가 같은 엔진에서 하도록).
    pub fn set_engine(&mut self, id: u64, engine: Option<String>, cx: &mut Context<Self>) {
        if engine.is_some() {
            self.modify(id, |t| t.engine = engine, cx);
        }
    }

    /// 번호로 전송을 찾아 고친다. 진행 중인 수는 그 전송만 보고 맞춘다(기록 전체를 다시 세지
    /// 않는다 — 항목이 바뀔 때마다 세면 큰 기록에서 느리다). 기록에서 밀려났으면 하지 않는다.
    fn modify(&mut self, id: u64, change: impl FnOnce(&mut Transfer), cx: &mut Context<Self>) {
        let Some(entry) = self.entries.iter_mut().rev().find(|t| t.id == id) else {
            return;
        };
        let transfer = Arc::make_mut(entry);
        let before = transfer.is_running();
        change(transfer);
        match (before, transfer.is_running()) {
            (true, false) => self.running = self.running.saturating_sub(1),
            (false, true) => self.running += 1,
            _ => {}
        }
        self.changed(cx);
    }

    /// `ix`번째 항목의 상태를 바꾼다(크기를 알면 함께). 기록이 한도로 밀려났으면 하지 않는다.
    pub fn set_item(
        &mut self,
        id: u64,
        ix: usize,
        status: Status,
        size: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        // 취소한 뒤의 실패는 취소 때문이다(명령을 끝냈거나 띄우지 않았다).
        let status = match status {
            Status::Failed(_) if self.cancels.get(&id).is_some_and(CancelToken::is_cancelled) => {
                Status::Cancelled
            }
            status => status,
        };
        self.modify(id, |t| t.set_item(ix, status, size), cx);
    }

    /// 끝냈다(남은 항목이 있으면 중단됨, 취소했으면 취소함).
    pub fn finish(&mut self, id: u64, cx: &mut Context<Self>) {
        let cancelled = self.take_cancel(id);
        self.modify(
            id,
            |t| {
                if cancelled {
                    cancel_pending(t);
                }
                t.finish(now())
            },
            cx,
        );
    }

    /// 이 전송을 취소할 수 있게 한다. 돌려받은 신호를 [`wslc_core::cancel::scope`]에 걸고 명령을
    /// 실행한다. 끝낼 때([`Transfers::finish`]·[`Transfers::finish_one`]) 함께 뺀다.
    pub fn cancel_token(&mut self, id: u64) -> CancelToken {
        self.cancels.entry(id).or_default().clone()
    }

    /// 진행 중인 전송을 취소한다. 도는 명령은 끝나고, 남은 항목은 보내지 않는다.
    pub fn cancel(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(token) = self.cancels.get(&id) {
            if !token.is_cancelled() {
                token.cancel();
                self.changed(cx);
            }
        }
    }

    /// 취소할 수 있다(진행 중이고 아직 취소하지 않았다).
    pub fn can_cancel(&self, id: u64) -> bool {
        self.cancels.get(&id).is_some_and(|t| !t.is_cancelled())
    }

    /// 취소 신호를 빼고, 취소했었는지 돌려준다.
    fn take_cancel(&mut self, id: u64) -> bool {
        self.cancels
            .remove(&id)
            .is_some_and(|token| token.is_cancelled())
    }

    /// 항목 하나짜리 전송의 결과를 적고 끝낸다. `replace`는 알게 된 덮어쓰기 여부(있던 파일).
    /// 한 번에 고친다(화면 갱신·저장 예약도 한 번).
    pub fn finish_one(
        &mut self,
        id: u64,
        result: Result<Option<u64>, String>,
        replace: Option<Replace>,
        cx: &mut Context<Self>,
    ) {
        let cancelled = self.take_cancel(id);
        let (status, size) = match result {
            Ok(size) => (Status::Done, size),
            Err(_) if cancelled => (Status::Cancelled, None),
            Err(message) => (Status::Failed(message), None),
        };
        self.modify(
            id,
            |t| {
                if let (Some(replace), Some(item)) = (replace, t.items.get_mut(0)) {
                    item.replace = Some(replace);
                }
                t.set_item(0, status, size);
                t.finish(now());
            },
            cx,
        );
    }

    /// 끝난 전송 하나를 기록에서 지운다(파일은 그대로). 진행 중이거나 없으면 하지 않고 `false`.
    pub fn remove(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.entries.iter().rposition(|t| t.id == id) else {
            return false;
        };
        if self.entries[ix].is_running() {
            return false;
        }
        self.entries.remove(ix);
        self.changed(cx);
        true
    }

    /// 끝난 전송을 기록에서 지운다(파일은 그대로). 진행 중인 것은 남긴다.
    pub fn clear_finished(&mut self, cx: &mut Context<Self>) {
        self.entries.retain(|t| t.is_running());
        self.running = self.entries.len();
        self.changed(cx);
    }

    /// 진행 중인 전송 수.
    pub fn running(&self) -> usize {
        debug_assert!(self.running <= self.entries.len());
        self.running
    }

    /// 기록(오래된 것부터). 읽기만 한다.
    pub fn entries(&self) -> &VecDeque<Arc<Transfer>> {
        &self.entries
    }

    /// 항목 하나를 고친다(뒤에서 알아낸 크기·종류, 덮어쓰기 등).
    pub fn update_item(
        &mut self,
        id: u64,
        ix: usize,
        change: impl FnOnce(&mut TransferItem),
        cx: &mut Context<Self>,
    ) {
        self.modify(
            id,
            |t| {
                if let Some(item) = t.items.get_mut(ix) {
                    change(item);
                }
            },
            cx,
        );
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.version += 1;
        cx.notify();
        self.schedule_save(cx);
    }

    /// 잠시 뒤 한 번에 쓴다. 쓰기에 실패하면(잠김·디스크 가득 등) 다시 쓸 차례를 잡는다.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.file.is_none() || self.save_scheduled {
            return;
        }
        self.save_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let Ok(Some(save)) = this.update(cx, |this, _| {
                this.save_scheduled = false;
                this.take_save()
            }) else {
                return;
            };
            let saved = cx.background_executor().spawn(async move { save() }).await;
            this.update(cx, |this, cx| {
                this.saving = false;
                if !saved {
                    this.dirty = true;
                    this.schedule_save(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// 쓸 것이 있으면 저장 작업을 만든다(번호를 올린다). 작업은 썼으면 true.
    fn take_save(&mut self) -> Option<impl FnOnce() -> bool + Send + 'static> {
        if !self.dirty {
            return None;
        }
        let path = self.file.clone()?;
        self.dirty = false;
        self.saving = true;
        self.generation += 1;
        // Arc만 복사한다(기록 전체를 화면 스레드에서 복사하지 않는다).
        let (entries, generation, gate) =
            (self.entries.clone(), self.generation, self.gate.clone());
        Some(move || {
            let entries: VecDeque<&Transfer> = entries.iter().map(|t| &**t).collect();
            match transfers::save(&path, &entries, generation, &gate) {
                Ok(_) => true,
                Err(err) => {
                    diag::warn(&format!("파일 전송 기록 저장 실패: {}", err.kind()));
                    false
                }
            }
        })
    }

    /// 앱을 끝낼 때: 쓰지 않은 것이 있거나 쓰는 중이었으면(그 쓰기가 끝나기 전에 앱이 끝날 수
    /// 있다) 지금 내용을 한 번 더 쓴다.
    fn take_final_save(&mut self) -> Option<impl FnOnce() -> bool + Send + 'static> {
        if self.saving {
            self.dirty = true;
        }
        self.take_save()
    }
}

/// 취소한 전송의 남은 항목(기다림·진행 중)을 취소함으로.
fn cancel_pending(transfer: &mut Transfer) {
    let pending: Vec<usize> = transfer
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.status.is_pending())
        .map(|(ix, _)| ix)
        .collect();
    for ix in pending {
        transfer.set_item(ix, Status::Cancelled, None);
    }
}

/// 파일 크기(폴더·없는 파일은 모름). 뒤에서 부른다.
pub fn file_size(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

/// 이 항목의 Windows 쪽 경로(내림은 받은 것, 올림은 보낸 것).
pub fn windows_path(transfer: &Transfer, item: &TransferItem) -> PathBuf {
    PathBuf::from(match transfer.direction {
        Direction::Up => &item.from,
        _ => &item.to,
    })
}

/// 있는지 보는 데 기다리는 최대 시간(끊긴 네트워크 드라이브는 수십 초 걸린다).
const LOCATE_LIMIT: Duration = Duration::from_secs(2);

/// 탐색기에서 보일 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// 파일·폴더가 그대로 있다(골라 보인다).
    Item(PathBuf),
    /// 없어서 있는 가장 가까운 상위 폴더를 연다.
    Folder(PathBuf),
}

/// 파일이 있으면 그것, 없으면 있는 가장 가까운 상위 폴더. 디스크를 보므로 뒤에서 부른다.
/// [`LOCATE_LIMIT`] 안에 답이 없으면 `None`.
pub fn locate(path: &Path) -> Option<Located> {
    locate_within(path, LOCATE_LIMIT)
}

fn locate_within(path: &Path, limit: Duration) -> Option<Located> {
    let path = path.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let found = if path.exists() {
            Some(Located::Item(path))
        } else {
            path.ancestors()
                .skip(1)
                .find(|p| p.is_dir())
                .map(|p| Located::Folder(p.to_path_buf()))
        };
        let _ = tx.send(found);
    });
    rx.recv_timeout(limit).ok().flatten()
}

/// 탐색기에서 저장된 항목을 골라 보여 준다. 없으면 있는 가장 가까운 상위 폴더를 열고 그렇다고
/// 알린다. 폴더도 없거나 답이 없으면(끊긴 드라이브) 알리기만 한다. 있는지는 뒤에서 보므로(화면이
/// 멈추지 않게) 조금 늦게 열린다.
pub fn reveal(path: &Path, cx: &mut App) {
    let path = path.to_path_buf();
    let found = cx.background_executor().spawn(async move { locate(&path) });
    cx.spawn(async move |cx| {
        let found = found.await;
        cx.update(|cx| {
            let notice = match &found {
                Some(Located::Item(path)) => {
                    cx.reveal_path(path);
                    None
                }
                Some(Located::Folder(dir)) => {
                    cx.open_with_system(dir);
                    Some((
                        tr("파일이 없습니다", "The file is gone"),
                        tr(
                            "파일이 옮겨졌거나 지워져 그 폴더를 엽니다.",
                            "The file was moved or deleted, so its folder is opened instead.",
                        ),
                    ))
                }
                None => Some((
                    tr("열 수 없습니다", "Can't open"),
                    tr(
                        "파일도 그 폴더도 찾지 못했습니다(지웠거나 연결이 끊긴 드라이브).",
                        "Neither the file nor its folder was found (deleted, or a disconnected drive).",
                    ),
                )),
            };
            if let Some((title, message)) = notice {
                if let Some(window) = cx.active_window() {
                    let _ = window.update(cx, |_, window, cx| {
                        crate::ui::notify_warning(window, cx, title, message)
                    });
                }
            }
        });
    })
    .detach();
}

/// 대상 이름. 비어 있으면(이름 없이 가져온 이미지 등) 종류로 말한다.
pub fn target_label(transfer: &Transfer) -> String {
    if !transfer.target.is_empty() {
        return transfer.target.clone();
    }
    match transfer.kind {
        TransferKind::Import => tr("이름 없는 이미지", "Unnamed image"),
        TransferKind::ImageLoad | TransferKind::ImageSave => tr("이미지", "Image"),
        TransferKind::Export | TransferKind::Files => tr("컨테이너", "Container"),
        TransferKind::Other => tr("이름 모름", "Unknown"),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    // gpui_kit::*를 들여오면 #[test] 이름이 겹치므로 필요한 것만.
    use super::{Transfers, TransfersGlobal};
    use std::fs;
    use wslc_core::transfers::{Direction, Outcome, Replace, Status, TransferItem, TransferKind};

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "haven-desktop-transfers-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[gpui_kit::test]
    fn cancelling_marks_the_failed_and_remaining_items_cancelled(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let list = cx.update(Transfers::get);
        list.update(cx, |t, cx| {
            let items = ["/a", "/b", "/c"]
                .map(|p| TransferItem::new(p, format!("C:/x{p}"), Some(Replace::New)))
                .to_vec();
            let id = t.begin(
                TransferKind::Files,
                Direction::Down,
                "web".into(),
                None,
                items,
                cx,
            );
            assert!(!t.can_cancel(id), "신호를 만들기 전에는 취소할 수 없음");
            let token = t.cancel_token(id);
            assert!(t.can_cancel(id));
            t.set_item(id, 0, Status::Done, None, cx);
            t.set_item(id, 1, Status::Running, None, cx);
            t.cancel(id, cx);
            assert!(token.is_cancelled());
            assert!(!t.can_cancel(id), "한 번 취소하면 단추를 끔");
            // 취소로 끝난 명령의 실패는 취소함으로, 남은 것도 끝낼 때 취소함으로.
            t.set_item(id, 1, Status::Failed("killed".into()), None, cx);
            t.finish(id, cx);
            let transfer = t.entries().back().unwrap();
            let status: Vec<_> = transfer.items.iter().map(|i| i.status.clone()).collect();
            assert_eq!(status, [Status::Done, Status::Cancelled, Status::Cancelled]);
            assert_eq!(transfer.outcome(), Outcome::Interrupted);
            assert_eq!(t.running(), 0);
            assert!(t.cancels.is_empty(), "끝나면 신호를 뺌");
        });
    }

    #[gpui_kit::test]
    fn records_survive_restart_and_running_becomes_interrupted(cx: &mut gpui_kit::TestAppContext) {
        let dir = temp_dir("restart");
        let file = dir.join("transfers.jsonl");
        let f = file.clone();
        cx.update(|cx| Transfers::init(Some(f), None, cx));
        let list = cx.update(Transfers::get);
        list.update(cx, |t, cx| {
            let a = t.begin(
                TransferKind::Files,
                Direction::Down,
                "web".into(),
                Some("abc".into()),
                vec![TransferItem::new(
                    "/a.txt",
                    r"C:\x\a.txt",
                    Some(Replace::New),
                )],
                cx,
            );
            t.finish_one(a, Ok(Some(3)), None, cx);
            t.begin(
                TransferKind::Files,
                Direction::Up,
                "web".into(),
                None,
                vec![TransferItem::new(
                    r"C:\x\b.txt",
                    "/b.txt",
                    Some(Replace::New),
                )],
                cx,
            );
        });
        // 모아 두었다가 쓴다.
        assert!(!file.exists(), "바로 쓰지 않는다");
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(3));
        cx.run_until_parked();
        assert!(file.exists(), "잠시 뒤 쓴다");
        let f = file.clone();
        cx.update(|cx| {
            cx.remove_global::<TransfersGlobal>();
            Transfers::init(Some(f), None, cx);
        });
        let list = cx.update(Transfers::get);
        list.read_with(cx, |t, _| {
            assert_eq!(t.entries.len(), 2);
            assert_eq!(t.entries[0].outcome(), Outcome::Done);
            assert_eq!(t.entries[0].items[0].size, Some(3));
            assert_eq!(t.entries[0].container_id.as_deref(), Some("abc"));
            assert_eq!(t.entries[1].outcome(), Outcome::Interrupted);
            assert!(t.next_id > t.entries[1].id);
        });
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn old_downloads_are_moved_on_start(cx: &mut gpui_kit::TestAppContext) {
        let dir = temp_dir("migrate");
        let old = dir.join("downloads.json");
        fs::write(
            &old,
            r#"{"items":[{"id":5,"name":"a","source":"web:/a","path":"C:\\a","started":1,"status":{"state":"done"}}]}"#,
        )
        .unwrap();
        let (f, o) = (dir.join("transfers.jsonl"), old.clone());
        cx.update(|cx| Transfers::init(Some(f), Some(o), cx));
        let list = cx.update(Transfers::get);
        list.read_with(cx, |t, _| {
            assert_eq!(t.entries.len(), 1);
            assert_eq!(t.entries[0].items[0].to, r"C:\a");
            assert_eq!(t.next_id, 6);
        });
        assert!(!old.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn locate_finds_the_file_or_its_nearest_folder() {
        use super::{locate_within, Located};
        // 테스트는 여럿이 함께 돌아 느릴 수 있어 넉넉히 기다린다.
        let locate = |p: &std::path::Path| locate_within(p, std::time::Duration::from_secs(30));
        let dir = temp_dir("locate");
        let file = dir.join("a.txt");
        fs::write(&file, "x").unwrap();
        assert_eq!(locate(&file), Some(Located::Item(file.clone())));
        let gone = dir.join("gone").join("b.txt");
        assert_eq!(locate(&gone), Some(Located::Folder(dir.clone())));
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn clear_keeps_running_ones(cx: &mut gpui_kit::TestAppContext) {
        let list = cx.update(Transfers::get);
        list.update(cx, |t, cx| {
            let done = t.begin(
                TransferKind::ImageSave,
                Direction::Down,
                "pg".into(),
                None,
                vec![TransferItem::new("pg", r"C:\pg.tar", Some(Replace::New))],
                cx,
            );
            t.finish_one(done, Err("x".into()), None, cx);
            t.begin(
                TransferKind::ImageLoad,
                Direction::Up,
                "now".into(),
                None,
                vec![TransferItem::new(r"C:\now.tar", "", None)],
                cx,
            );
            assert_eq!(t.running(), 1);
            assert!(matches!(t.entries[0].items[0].status, Status::Failed(_)));
            t.clear_finished(cx);
            assert_eq!(t.entries.len(), 1);
            assert_eq!(t.entries[0].target, "now");
        });
    }

    /// 항목 하나짜리 전송의 끝(덮어쓰기·결과·끝 시각)은 한 번에 바뀐다(화면 갱신·저장 예약 한 번).
    #[gpui_kit::test]
    fn finishing_a_single_item_is_one_change(cx: &mut gpui_kit::TestAppContext) {
        let list = cx.update(Transfers::get);
        list.update(cx, |t, cx| {
            let id = t.begin(
                TransferKind::ImageSave,
                Direction::Down,
                "img".into(),
                None,
                vec![TransferItem::new("img", r"C:\x.tar", None)],
                cx,
            );
            let before = t.version;
            t.finish_one(id, Ok(Some(9)), Some(Replace::Overwrote), cx);
            assert_eq!(t.version, before + 1);
            let item = &t.entries.back().unwrap().items[0];
            assert_eq!(item.replace, Some(Replace::Overwrote));
            assert_eq!(item.size, Some(9));
            assert_eq!(t.entries.back().unwrap().outcome(), Outcome::Done);
            assert_eq!(t.running(), 0);
        });
    }

    /// 지우기는 끝난 전송만: 진행 중이거나 없는(밀려난) 번호는 하지 않고 바뀐 것도 없다.
    #[gpui_kit::test]
    fn only_finished_transfers_are_removed(cx: &mut gpui_kit::TestAppContext) {
        let list = cx.update(Transfers::get);
        list.update(cx, |t, cx| {
            let item = || vec![TransferItem::new("/a", r"C:\a", None)];
            let done = t.begin(
                TransferKind::Files,
                Direction::Down,
                "c".into(),
                None,
                item(),
                cx,
            );
            t.finish_one(done, Ok(None), None, cx);
            let live = t.begin(
                TransferKind::Files,
                Direction::Down,
                "c".into(),
                None,
                item(),
                cx,
            );
            let before = t.version;
            assert!(!t.remove(live, cx), "진행 중");
            assert!(!t.remove(9999, cx), "없는 번호");
            assert_eq!(t.version, before);
            assert!(t.remove(done, cx));
            assert_eq!(t.version, before + 1);
            assert_eq!(t.running(), 1);
            assert_eq!(t.entries.len(), 1);
        });
    }
}
