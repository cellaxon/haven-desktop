//! 파일 전송 기록: Windows 파일과 wslc 사이에서 옮긴 것(컨테이너 파일 올리기·내려받기, 이미지 tar
//! 저장·불러오기, 파일 시스템 내보내기·가져오기)을 남긴다.
//!
//! 사용자 동작 한 번(단추·끌어 놓기 한 번)이 [`Transfer`] 하나, 그 안의 원본 경로 하나(`wslc` 명령
//! 한 번)가 [`TransferItem`] 하나다. 덮어쓰기 값은 사용자가 확인한 때 기준이다(확인과 복사 사이에
//! 바뀐 것은 알 수 없다).
//!
//! 경로에는 Windows 사용자 이름이 들어가므로 로컬 데이터 폴더(로밍하지 않음)에만 둔다. 경로와
//! 실패 글([`Status::Failed`], `wslc cp`의 글이라 경로가 든다)은 진단 로그에 쓰지 않는다.
//!
//! 형식: 필드는 더하기만 하고 모두 기본값을 둔다. 모르는 값(새 판이 더한 종류·상태·방향)은 읽을 수
//! 있는 값으로 바꿔 읽는다 — 앱은 기록을 통째로 다시 쓰므로, 읽지 못한 줄은 다음 저장에서 사라지기
//! 때문이다. 그래서 새 판의 기록을 옛 판이 다시 쓰면 모르는 값과 필드는 잃는다(`v`는 알림용).

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};

use crate::jsonl_log::{self, SaveGate};

/// 파일과 화면에 두는 최대 전송 수(오래된 것부터 버린다).
pub const MAX_TRANSFERS: usize = 500;
/// 전송 하나에 남기는 최대 항목 수. 넘는 것은 수만 센다([`Overflow`]).
pub const MAX_ITEMS: usize = 1000;
/// 기록 형식 판.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Windows → wslc.
    Up,
    /// wslc → Windows.
    Down,
    /// 새 판이 더한 방향.
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferKind {
    /// 컨테이너 파일·폴더 올리기·내려받기.
    Files,
    /// 이미지를 tar로 저장.
    ImageSave,
    /// 이미지 tar 불러오기.
    ImageLoad,
    /// 컨테이너 파일 시스템 내보내기.
    Export,
    /// 파일 시스템 tar를 이미지로 가져오기.
    Import,
    /// 옛 기록에서 옮겨 와 종류를 모르는 것, 또는 새 판이 더한 종류.
    #[serde(other)]
    Other,
}

/// 같은 이름이 받는 쪽에 있었을 때 어떻게 했나.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Replace {
    /// 같은 이름이 없었다.
    New,
    /// 파일을 덮어썼다.
    Overwrote,
    /// 폴더에 합쳤다(같은 이름 파일은 덮어씀).
    Merged,
    /// 덮어쓰지 않기로 해 보내지 않았다.
    Skipped,
    /// 모른다(옛 기록, 새 판이 더한 값).
    #[serde(other)]
    Unknown,
}

/// 항목 상태. 모르는 상태(새 판)는 읽을 때 [`Status::Interrupted`]로 본다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "message", rename_all = "snake_case")]
pub enum Status {
    /// 차례를 기다린다(항목은 하나씩 차례로 옮긴다).
    Waiting,
    Running,
    Done,
    Failed(String),
    /// 진행 중에 앱이 끝났다.
    Interrupted,
    /// 사용자가 취소했다. 옛 판은 [`Status::Interrupted`]로 읽는다. 집계에서는 중단과 같이 센다.
    Cancelled,
}

impl<'de> Deserialize<'de> for Status {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            state: String,
            #[serde(default)]
            message: Option<serde_json::Value>,
        }
        let raw = Raw::deserialize(deserializer)?;
        Ok(match raw.state.as_str() {
            "waiting" => Status::Waiting,
            "running" => Status::Running,
            "done" => Status::Done,
            "cancelled" => Status::Cancelled,
            "failed" => Status::Failed(
                raw.message
                    .and_then(|m| m.as_str().map(str::to_string))
                    .unwrap_or_default(),
            ),
            _ => Status::Interrupted,
        })
    }
}

impl Status {
    pub fn is_pending(&self) -> bool {
        matches!(self, Status::Waiting | Status::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferItem {
    /// 보낸 쪽 전체 경로(컨테이너 경로 또는 Windows 경로).
    #[serde(default)]
    pub from: String,
    /// 받은 쪽 전체 경로. 폴더 "안으로" 복사하면 결과 경로.
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub is_dir: Option<bool>,
    /// 파일 크기. 폴더는 모르면 비운다.
    #[serde(default)]
    pub size: Option<u64>,
    /// 덮어쓰기. `None`은 해당 없음(불러오기·가져오기처럼 덮을 파일이 없다).
    #[serde(default)]
    pub replace: Option<Replace>,
    #[serde(default = "interrupted")]
    pub status: Status,
}

fn interrupted() -> Status {
    Status::Interrupted
}

impl TransferItem {
    /// 기다리는 항목. 건너뛴 것(`Skipped`)은 보내지 않으므로 바로 끝난 것으로 두고, 결과
    /// 계산([`Transfer::outcome`])에서는 [`TransferItem::sent`]로 뺀다.
    pub fn new(from: impl Into<String>, to: impl Into<String>, replace: Option<Replace>) -> Self {
        let status = if replace == Some(Replace::Skipped) {
            Status::Done
        } else {
            Status::Waiting
        };
        Self {
            from: from.into(),
            to: to.into(),
            is_dir: None,
            size: None,
            replace,
            status,
        }
    }

    pub fn with_dir(mut self, is_dir: Option<bool>) -> Self {
        self.is_dir = is_dir;
        self
    }

    pub fn with_size(mut self, size: Option<u64>) -> Self {
        self.size = size;
        self
    }

    /// 실제로 보냈다(건너뛰지 않았다).
    pub fn sent(&self) -> bool {
        self.replace != Some(Replace::Skipped)
    }
}

/// 항목 한도를 넘어 남기지 않은 항목의 집계. 보낸 것만 센다(건너뛴 것은 `skipped`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overflow {
    #[serde(default)]
    pub pending: usize,
    #[serde(default)]
    pub done: usize,
    #[serde(default)]
    pub failed: usize,
    #[serde(default)]
    pub interrupted: usize,
    #[serde(default)]
    pub skipped: usize,
}

impl Overflow {
    pub fn total(&self) -> usize {
        self.pending + self.done + self.failed + self.interrupted + self.skipped
    }
}

/// 전송 전체의 결과. 항목에서 계산한다(따로 저장하지 않아 어긋나지 않는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    InProgress,
    Done,
    /// 일부가 실패했다.
    Partial,
    Failed,
    Interrupted,
    /// 모두 건너뛰어 보낸 것이 없다.
    NothingSent,
}

/// 화면 요약용 수("2/5", "덮어씀 1 · 건너뜀 2"). 한도 밖 항목도 넣는다(덮어쓰기는 모른다).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    pub pending: usize,
    pub done: usize,
    pub failed: usize,
    pub interrupted: usize,
    pub skipped: usize,
    pub new: usize,
    pub overwrote: usize,
    pub merged: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    /// 쓴 판(알림용. 읽을 때 따지지 않는다).
    #[serde(default)]
    pub v: u32,
    pub id: u64,
    /// 시작한 때(유닉스 초).
    #[serde(default)]
    pub started: i64,
    /// 끝난 때. 중단됐거나 옛 기록에서 옮긴 것은 모른다(`None`).
    #[serde(default)]
    pub finished: Option<i64>,
    #[serde(default = "other_direction")]
    pub direction: Direction,
    #[serde(default = "other_kind")]
    pub kind: TransferKind,
    /// 보이는 이름: 컨테이너 이름 또는 이미지 참조.
    #[serde(default)]
    pub target: String,
    /// 컨테이너 파일·내보내기일 때 그 컨테이너. 이름이 같은 새 컨테이너와 헷갈리지 않게.
    #[serde(default)]
    pub container_id: Option<String>,
    /// 이미지 불러오기·가져오기를 한 Docker 엔진의 배포판. wslc면 `None`(옛 기록도).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default)]
    pub items: Vec<TransferItem>,
    /// 항목 한도를 넘어 남기지 않은 것.
    #[serde(default)]
    pub more: Overflow,
}

fn other_kind() -> TransferKind {
    TransferKind::Other
}

fn other_direction() -> Direction {
    Direction::Other
}

impl Transfer {
    /// 새 전송. 항목이 [`MAX_ITEMS`]개를 넘으면 앞의 것만 남기고 나머지는 수만 센다.
    pub fn new(
        id: u64,
        started: i64,
        direction: Direction,
        kind: TransferKind,
        target: impl Into<String>,
        mut items: Vec<TransferItem>,
    ) -> Self {
        let mut more = Overflow::default();
        for item in items.iter().skip(MAX_ITEMS) {
            match &item.status {
                _ if !item.sent() => more.skipped += 1,
                s if s.is_pending() => more.pending += 1,
                Status::Done => more.done += 1,
                Status::Failed(_) => more.failed += 1,
                _ => more.interrupted += 1,
            }
        }
        items.truncate(MAX_ITEMS);
        Self {
            v: FORMAT,
            id,
            started,
            finished: None,
            direction,
            kind,
            engine: None,
            target: target.into(),
            container_id: None,
            items,
            more,
        }
    }

    pub fn with_container(mut self, id: impl Into<String>) -> Self {
        self.container_id = Some(id.into());
        self
    }

    /// `ix`번째 항목(만들 때의 순서)의 상태를 바꾼다. 한도 밖 항목은 집계에 넣는다. 끝났으면
    /// 확정된 크기를 함께 줄 수 있다.
    pub fn set_item(&mut self, ix: usize, status: Status, size: Option<u64>) {
        if let Some(item) = self.items.get_mut(ix) {
            item.status = status;
            if size.is_some() {
                item.size = size;
            }
            return;
        }
        // 한도 밖: 기다리던 것이 끝났을 때만 옮긴다(시작은 집계를 바꾸지 않는다).
        if status.is_pending() || self.more.pending == 0 {
            return;
        }
        self.more.pending -= 1;
        match status {
            Status::Done => self.more.done += 1,
            Status::Failed(_) => self.more.failed += 1,
            _ => self.more.interrupted += 1,
        }
    }

    /// 끝냈다. 아직 끝나지 않은 항목이 남아 있으면(부르는 쪽이 빠뜨림) 중단됨으로 둔다 — 영원히
    /// "진행 중"으로 남지 않게.
    pub fn finish(&mut self, at: i64) {
        self.finished = Some(at);
        self.interrupt();
    }

    pub fn outcome(&self) -> Outcome {
        let c = self.counts();
        let sent = c.total - c.skipped;
        if c.pending > 0 {
            Outcome::InProgress
        } else if c.interrupted > 0 {
            Outcome::Interrupted
        } else if sent == 0 {
            Outcome::NothingSent
        } else if c.failed == 0 {
            Outcome::Done
        } else if c.failed == sent {
            Outcome::Failed
        } else {
            Outcome::Partial
        }
    }

    /// 아직 끝나지 않았다.
    pub fn is_running(&self) -> bool {
        self.outcome() == Outcome::InProgress
    }

    pub fn counts(&self) -> Counts {
        let more = &self.more;
        let mut c = Counts {
            total: self.items.len() + more.total(),
            pending: more.pending,
            done: more.done,
            failed: more.failed,
            interrupted: more.interrupted,
            skipped: more.skipped,
            ..Counts::default()
        };
        for item in &self.items {
            match item.replace {
                Some(Replace::Skipped) => {
                    c.skipped += 1;
                    continue;
                }
                Some(Replace::New) => c.new += 1,
                Some(Replace::Overwrote) => c.overwrote += 1,
                Some(Replace::Merged) => c.merged += 1,
                _ => {}
            }
            match &item.status {
                s if s.is_pending() => c.pending += 1,
                Status::Done => c.done += 1,
                Status::Failed(_) => c.failed += 1,
                _ => c.interrupted += 1,
            }
        }
        c
    }

    /// 끝나지 않은 항목을 중단됨으로(앱이 끝났거나 부르는 쪽이 빠뜨림).
    fn interrupt(&mut self) {
        for item in &mut self.items {
            if item.status.is_pending() {
                item.status = Status::Interrupted;
            }
        }
        self.more.interrupted += std::mem::take(&mut self.more.pending);
    }
}

/// 시험용: 기록 끝에 새 전송을 붙인다(한도를 넘으면 오래된 것을 버린다). 앱은 진행 중 수를
/// 함께 맞추는 `haven-desktop`의 `Transfers::begin`을 쓴다.
#[cfg(test)]
fn push(entries: &mut VecDeque<Transfer>, transfer: Transfer) {
    entries.push_back(transfer);
    while entries.len() > MAX_TRANSFERS {
        entries.pop_front();
    }
}

/// 읽은 기록.
#[derive(Debug)]
pub struct TransferLog {
    /// 오래된 것부터.
    pub entries: VecDeque<Transfer>,
    /// 다음 전송 번호.
    pub next_id: u64,
    /// 깨져서 건너뛴 줄 수.
    pub skipped: usize,
    /// 옛 "내려받은 파일" 기록을 어떻게 했나.
    pub migration: Migration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Migration {
    /// 옛 기록이 없었다.
    None,
    /// 옮기고 옛 파일을 지웠다(지우기에 실패했으면 다음에 다시 지운다).
    Moved(usize),
    /// 옛 파일이 깨져 옮기지 못하고 지웠다(경로가 든 파일을 로밍 폴더에 남기지 않게).
    DroppedBroken,
    /// 새 기록이 이미 있어 옛 파일만 지웠다(지난번에 옮기고 지우지 못한 것).
    RemovedLeftover,
}

/// 기록을 읽는다. 앱을 시작할 때, 저장하기 전에 한 번 부른다(옛 기록 옮기기와 저장이 겹치지 않게).
///
/// - `new`가 있으면 읽고, 남아 있는 `old`는 지운다.
/// - `new`가 없고 `old`가 있으면 옮겨 `new`를 쓰고, 다 쓴 뒤에 `old`를 지운다. 쓰기에 실패하면
///   `old`를 남기고 오류를 돌려준다(다음에 다시 한다). `old`가 깨졌으면 지우고 빈 기록으로 시작한다.
/// - 지난번에 끝나지 않은 전송은 중단됨으로 바꾼다.
///
/// 읽지 못하면(잠김 등) 오류 — 그때 빈 목록으로 덮어쓰지 않도록 부르는 쪽은 이번에 쓰지 않는다.
/// 오류 글에는 경로나 기록 내용이 들지 않는다.
pub fn load(new: &Path, old: Option<&Path>) -> io::Result<TransferLog> {
    let old = old.filter(|p| p.exists());
    let (mut entries, skipped, migration) = match old {
        Some(old) if !new.exists() => {
            let text = fs::read(old)?;
            match serde_json::from_slice::<OldSaved>(&text) {
                Ok(saved) => {
                    let entries = convert(saved);
                    jsonl_log::write(new, &entries, MAX_TRANSFERS)?;
                    let _ = fs::remove_file(old);
                    let n = entries.len();
                    (entries, 0, Migration::Moved(n))
                }
                Err(_) => {
                    let _ = fs::remove_file(old);
                    (VecDeque::new(), 0, Migration::DroppedBroken)
                }
            }
        }
        _ => {
            let lines = jsonl_log::load::<Transfer>(new, MAX_TRANSFERS)?;
            let migration = match old {
                Some(old) => {
                    let _ = fs::remove_file(old);
                    Migration::RemovedLeftover
                }
                None => Migration::None,
            };
            (lines.entries, lines.skipped, migration)
        }
    };
    for transfer in entries.iter_mut() {
        if transfer.v == 0 {
            transfer.v = FORMAT;
        }
        transfer.interrupt();
    }
    let next_id = entries.iter().map(|t| t.id).max().map_or(1, |m| m + 1);
    Ok(TransferLog {
        entries,
        next_id,
        skipped,
        migration,
    })
}

/// 최근 [`MAX_TRANSFERS`]개를 쓴다. `generation`은 저장마다 올리는 번호, `gate`는 부르는 쪽이 이
/// 기록에 하나 들고 있는 것. 더 새로운 저장이 이미 끝났으면 쓰지 않고 `false`.
///
/// 항목은 `Transfer`나 `&Transfer`(앱이 기록을 복사하지 않고 빌려 쓸 때).
pub fn save<T: Serialize>(
    path: &Path,
    entries: &VecDeque<T>,
    generation: u64,
    gate: &SaveGate,
) -> io::Result<bool> {
    jsonl_log::save(path, entries, MAX_TRANSFERS, generation, gate)
}

// --- 옛 "내려받은 파일" 기록(downloads.json) ---

#[derive(Deserialize)]
struct OldSaved {
    #[serde(default)]
    items: Vec<OldItem>,
}

#[derive(Deserialize)]
struct OldItem {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    started: i64,
    status: OldStatus,
}

#[derive(Deserialize)]
#[serde(tag = "state", content = "message", rename_all = "lowercase")]
enum OldStatus {
    Running,
    Done,
    Failed(String),
    Interrupted,
}

/// 옛 기록(새것이 앞)을 새 기록(오래된 것부터)으로. 옛 글은 언어마다 달라 종류를 가리지 않고
/// (`Other`) 덮어쓰기는 모른다. 옛 목록은 내려받기만 담았다.
fn convert(old: OldSaved) -> VecDeque<Transfer> {
    let mut entries: VecDeque<Transfer> = old
        .items
        .into_iter()
        .rev()
        .map(|item| {
            let status = match item.status {
                OldStatus::Done => Status::Done,
                OldStatus::Failed(message) => Status::Failed(message),
                OldStatus::Running | OldStatus::Interrupted => Status::Interrupted,
            };
            let mut entry = TransferItem::new(item.source, item.path, Some(Replace::Unknown));
            entry.status = status;
            Transfer::new(
                item.id,
                item.started,
                Direction::Down,
                TransferKind::Other,
                item.name,
                vec![entry],
            )
        })
        .collect();
    while entries.len() > MAX_TRANSFERS {
        entries.pop_front();
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("wslc-core-transfers-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn item(status: Status) -> TransferItem {
        let mut item = TransferItem::new("/a", r"C:\a", Some(Replace::New));
        item.status = status;
        item
    }

    fn transfer(items: Vec<TransferItem>) -> Transfer {
        Transfer::new(1, 100, Direction::Down, TransferKind::Files, "web", items)
    }

    #[test]
    fn outcome_is_computed_from_items() {
        let failed = || item(Status::Failed("x".into()));
        assert_eq!(transfer(vec![item(Status::Done)]).outcome(), Outcome::Done);
        assert_eq!(
            transfer(vec![item(Status::Done), item(Status::Waiting)]).outcome(),
            Outcome::InProgress
        );
        assert_eq!(
            transfer(vec![item(Status::Done), failed()]).outcome(),
            Outcome::Partial
        );
        assert_eq!(
            transfer(vec![failed(), failed()]).outcome(),
            Outcome::Failed
        );
        assert_eq!(
            transfer(vec![item(Status::Done), item(Status::Interrupted)]).outcome(),
            Outcome::Interrupted
        );
        // 건너뛴 것은 결과에 넣지 않는다.
        let skipped = TransferItem::new("/b", r"C:\b", Some(Replace::Skipped));
        assert_eq!(skipped.status, Status::Done);
        assert_eq!(
            transfer(vec![skipped.clone(), failed()]).outcome(),
            Outcome::Failed
        );
        assert_eq!(transfer(vec![skipped]).outcome(), Outcome::NothingSent);
        assert_eq!(transfer(vec![]).outcome(), Outcome::NothingSent);
    }

    #[test]
    fn items_over_the_limit_keep_counting() {
        let mut items: Vec<TransferItem> =
            (0..MAX_ITEMS + 3).map(|_| item(Status::Waiting)).collect();
        items.push(TransferItem::new("/s", r"C:\s", Some(Replace::Skipped)));
        let mut t = transfer(items);
        assert_eq!(t.items.len(), MAX_ITEMS);
        assert_eq!(t.more.pending, 3);
        assert_eq!(t.more.skipped, 1);
        for ix in 0..MAX_ITEMS {
            t.set_item(ix, Status::Done, None);
        }
        assert_eq!(t.outcome(), Outcome::InProgress, "한도 밖이 아직 남았다");
        t.set_item(MAX_ITEMS, Status::Done, None);
        t.set_item(MAX_ITEMS + 1, Status::Failed("x".into()), None);
        assert_eq!(t.outcome(), Outcome::InProgress);
        t.set_item(MAX_ITEMS + 2, Status::Done, None);
        assert_eq!(t.outcome(), Outcome::Partial);
        let c = t.counts();
        assert_eq!(
            (c.total, c.done, c.failed, c.skipped),
            (MAX_ITEMS + 4, MAX_ITEMS + 2, 1, 1)
        );
    }

    #[test]
    fn finishing_with_items_left_marks_them_interrupted() {
        let mut items: Vec<TransferItem> =
            (0..MAX_ITEMS + 1).map(|_| item(Status::Waiting)).collect();
        items[0].status = Status::Done;
        let mut t = transfer(items);
        t.set_item(1, Status::Running, Some(5));
        t.finish(200);
        assert_eq!(t.finished, Some(200));
        assert_eq!(t.items[1].status, Status::Interrupted);
        assert_eq!(t.items[1].size, Some(5));
        assert_eq!(t.more.interrupted, 1);
        assert_eq!(t.outcome(), Outcome::Interrupted);
    }

    #[test]
    fn counts_summarize_replacements() {
        let mut overwrote = item(Status::Done);
        overwrote.replace = Some(Replace::Overwrote);
        let mut merged = item(Status::Running);
        merged.replace = Some(Replace::Merged);
        let t = transfer(vec![
            item(Status::Done),
            overwrote,
            merged,
            TransferItem::new("/s", r"C:\s", Some(Replace::Skipped)),
        ]);
        let c = t.counts();
        assert_eq!((c.new, c.overwrote, c.merged, c.skipped), (1, 1, 1, 1));
        assert_eq!((c.total, c.done, c.pending), (4, 2, 1));
    }

    #[test]
    fn records_round_trip_and_unfinished_ones_become_interrupted() {
        let dir = TempDir::new("roundtrip");
        let path = dir.join("transfers.jsonl");
        let mut entries = VecDeque::new();
        push(
            &mut entries,
            transfer(vec![item(Status::Done)]).with_container("abc"),
        );
        let mut running = transfer(vec![item(Status::Running), item(Status::Waiting)]);
        running.id = 7;
        push(&mut entries, running);
        let gate = SaveGate::new();
        assert!(save(&path, &entries, 1, &gate).unwrap());
        let log = load(&path, None).unwrap();
        assert_eq!(log.entries[0], entries[0]);
        assert_eq!(log.next_id, 8);
        assert_eq!(log.migration, Migration::None);
        assert_eq!(log.entries[1].outcome(), Outcome::Interrupted);
    }

    #[test]
    fn older_and_newer_formats_are_read() {
        let dir = TempDir::new("formats");
        let path = dir.join("transfers.jsonl");
        // 판 번호·종류·방향·항목 필드가 빠진 옛 줄, 모르는 값과 모르는 필드가 든 새 줄들.
        fs::write(
            &path,
            concat!(
                r#"{"id":1,"items":[{"from":"/x","to":"C:\\x","status":{"state":"done"}}]}"#,
                "\n",
                r#"{"v":9,"id":2,"direction":"sideways","kind":"teleport","future":true,"items":[{"from":"C:\\y","replace":"shrunk","status":{"state":"paused_by_robot","message":{"why":"x"}}}]}"#,
                "\n",
                r#"{"id":3,"direction":"up","items":[{"status":{"state":"paused"}},{"status":{"state":"failed","message":"no"}}]}"#,
                "\n",
                "깨진 줄\n"
            ),
        )
        .unwrap();
        let log = load(&path, None).unwrap();
        assert_eq!(log.skipped, 1);
        assert_eq!(
            log.entries.len(),
            3,
            "모르는 값이 있어도 줄을 버리지 않는다"
        );
        let (a, b, c) = (&log.entries[0], &log.entries[1], &log.entries[2]);
        assert_eq!(
            (a.v, a.kind, a.direction),
            (FORMAT, TransferKind::Other, Direction::Other)
        );
        assert_eq!(a.items[0].replace, None);
        assert_eq!(
            (b.kind, b.direction),
            (TransferKind::Other, Direction::Other)
        );
        assert_eq!(b.items[0].replace, Some(Replace::Unknown));
        assert_eq!(b.items[0].status, Status::Interrupted);
        assert_eq!(c.items[0].status, Status::Interrupted);
        assert_eq!(c.items[1].status, Status::Failed("no".into()));
    }

    #[test]
    fn cancelled_items_round_trip() {
        let json = serde_json::to_string(&Status::Cancelled).unwrap();
        assert_eq!(json, r#"{"state":"cancelled"}"#);
        let back: Status = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Status::Cancelled);
        assert!(!back.is_pending());
    }

    #[test]
    fn only_the_latest_transfers_are_kept() {
        let mut entries = VecDeque::new();
        for id in 0..MAX_TRANSFERS as u64 + 3 {
            let mut t = transfer(vec![item(Status::Done)]);
            t.id = id;
            push(&mut entries, t);
        }
        assert_eq!(entries.len(), MAX_TRANSFERS);
        assert_eq!(entries.front().unwrap().id, 3);
    }

    const OLD: &str = r#"{
  "items": [
    {"id": 3, "name": "hosts", "source": "web:/etc/hosts", "path": "C:\\Users\\me\\Downloads\\hosts",
     "started": 300, "status": {"state": "failed", "message": "no such file"}},
    {"id": 2, "name": "pg.tar", "source": "이미지 postgres:16", "path": "D:\\pg.tar",
     "started": 200, "status": {"state": "running"}},
    {"id": 1, "name": "web.tar", "source": "x", "path": "D:\\web.tar",
     "started": 100, "status": {"state": "done"}}
  ]
}"#;

    #[test]
    fn old_downloads_are_moved_once() {
        let dir = TempDir::new("migrate");
        let (old, new) = (dir.join("downloads.json"), dir.join("transfers.jsonl"));
        assert_eq!(load(&new, Some(&old)).unwrap().migration, Migration::None);
        assert!(!new.exists(), "옮길 것이 없으면 쓰지 않는다");
        fs::write(&old, OLD).unwrap();
        let log = load(&new, Some(&old)).unwrap();
        assert_eq!(log.migration, Migration::Moved(3));
        assert!(!old.exists(), "다 옮긴 뒤 옛 파일을 지운다");
        assert!(new.exists());
        let ids: Vec<u64> = log.entries.iter().map(|t| t.id).collect();
        assert_eq!(ids, [1, 2, 3], "오래된 것부터");
        assert_eq!(log.next_id, 4);
        let failed = &log.entries[2];
        assert_eq!(failed.direction, Direction::Down);
        assert_eq!(failed.kind, TransferKind::Other);
        assert_eq!(failed.target, "hosts");
        assert_eq!(failed.items[0].from, "web:/etc/hosts");
        assert_eq!(failed.items[0].to, r"C:\Users\me\Downloads\hosts");
        assert_eq!(failed.items[0].replace, Some(Replace::Unknown));
        assert_eq!(failed.outcome(), Outcome::Failed);
        assert_eq!(log.entries[1].outcome(), Outcome::Interrupted);
        assert_eq!(load(&new, Some(&old)).unwrap().entries, log.entries);
        // 지우지 못하고 남은 옛 파일은 새 기록을 건드리지 않고 지운다.
        fs::write(&old, OLD).unwrap();
        let again = load(&new, Some(&old)).unwrap();
        assert_eq!(again.migration, Migration::RemovedLeftover);
        assert_eq!(again.entries.len(), 3);
        assert!(!old.exists());
    }

    #[test]
    fn a_broken_old_file_is_dropped() {
        let dir = TempDir::new("broken-old");
        let (old, new) = (dir.join("downloads.json"), dir.join("transfers.jsonl"));
        fs::write(&old, r#"{ "items": [ {"id": "C:\\Users\\me\\x"} ] }"#).unwrap();
        let log = load(&new, Some(&old)).unwrap();
        assert_eq!(log.migration, Migration::DroppedBroken);
        assert!(log.entries.is_empty());
        assert!(!old.exists(), "경로가 든 파일을 로밍 폴더에 남기지 않는다");
    }

    #[test]
    fn a_failed_migration_keeps_the_old_file() {
        let dir = TempDir::new("migrate-fail");
        let old = dir.join("downloads.json");
        fs::write(&old, OLD).unwrap();
        // 새 기록의 폴더 자리에 파일이 있어 쓸 수 없다.
        fs::write(dir.join("blocked"), "").unwrap();
        let new = dir.join("blocked").join("transfers.jsonl");
        let err = load(&new, Some(&old)).unwrap_err();
        assert!(old.exists(), "다음에 다시 옮긴다");
        assert!(!err.to_string().contains("Users"), "{err}");
    }
}
