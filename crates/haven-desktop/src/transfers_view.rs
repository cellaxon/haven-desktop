//! 파일 전송 화면: Windows 파일과 wslc 사이에서 옮긴 것(컨테이너 파일 올리기·내려받기, 이미지 tar
//! 저장·불러오기, 파일 시스템 내보내기·가져오기)을 최근 것부터 보인다. 기록은 [`Transfers`].
//!
//! - 거르개(모두·올림·내림·실패)와 찾기(대상·경로).
//! - 줄을 고르면 오른쪽(창이 좁으면 아래)에 항목마다 보낸 경로 → 받은 경로, 크기, 덮어쓰기, 결과.
//! - 탐색기에서 보기: Windows 쪽 파일을 골라 둔 채로 연다(내림은 받은 것, 올림은 보낸 것). 있는지는
//!   뒤에서 보고, 없으면 가장 가까운 폴더를 연다([`crate::transfers::reveal`]).
//! - 키보드: 위·아래로 줄 고르기, Enter로 탐색기에서 보기, Delete로 기록 한 줄 지우기.
//! - 실패한 전송은 "다시 하기"([`crate::retry`])로 잇는다.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::Button,
    input::{Input, InputEvent, InputState},
    menu::{ContextMenuExt as _, PopupMenuItem},
    ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::transfers::{
    Direction, Outcome, Replace, Status, Transfer, TransferItem, TransferKind, MAX_TRANSFERS,
};
use wslc_core::{format_bytes, tr};

use crate::style;
use crate::transfers::{reveal, target_label, windows_path, Transfers};
use crate::ui::{self, Confirm};

pub const TRANSFERS_PAGE_ID: &str = "transfers-page";
pub const TRANSFERS_LIST_ID: &str = "transfers-list";
pub const TRANSFERS_EMPTY_ID: &str = "transfers-empty";
pub const TRANSFERS_SEARCH_ID: &str = "transfers-search";
pub const TRANSFERS_CLEAR_ID: &str = "transfers-clear";
pub const TRANSFER_DETAIL_ID: &str = "transfer-detail";
pub const TRANSFER_RETRY_ID: &str = "transfer-retry";
pub const TRANSFER_DETAIL_CANCEL_ID: &str = "transfer-detail-cancel";

/// 상세에 그리는 최대 항목 수(나머지는 수만 보인다).
const DETAIL_ITEMS: usize = 200;
/// 창이 이보다 좁으면 상세를 목록 아래에 둔다.
const NARROW: f32 = 1040.;

pub fn transfer_row_id(id: u64) -> ElementId {
    SharedString::from(format!("transfer-{id}")).into()
}
pub fn transfer_reveal_id(id: u64) -> ElementId {
    SharedString::from(format!("transfer-reveal-{id}")).into()
}
pub fn transfer_item_reveal_id(id: u64, ix: usize) -> ElementId {
    SharedString::from(format!("transfer-item-reveal-{id}-{ix}")).into()
}

/// 화면의 거르개.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Up,
    Down,
    Failed,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Up, Filter::Down, Filter::Failed];

    fn label(self) -> &'static str {
        match self {
            Filter::All => tr("모두", "All"),
            Filter::Up => tr("보냄", "Sent"),
            Filter::Down => tr("받음", "Received"),
            Filter::Failed => tr("실패", "Failed"),
        }
    }

    fn matches(self, t: &Transfer) -> bool {
        match self {
            Filter::All => true,
            Filter::Up => t.direction == Direction::Up,
            Filter::Down => t.direction == Direction::Down,
            Filter::Failed => matches!(
                t.outcome(),
                Outcome::Failed | Outcome::Partial | Outcome::Interrupted
            ),
        }
    }
}

pub fn transfer_filter_id(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "transfers-filter-all",
        Filter::Up => "transfers-filter-up",
        Filter::Down => "transfers-filter-down",
        Filter::Failed => "transfers-filter-failed",
    }
}

/// 종류를 사람이 읽는 말로.
fn kind_label(kind: TransferKind, direction: Direction) -> &'static str {
    match (kind, direction) {
        (TransferKind::Files, Direction::Up) => tr("파일 올리기", "Upload"),
        (TransferKind::Files, _) => tr("파일 내려받기", "Download"),
        (TransferKind::ImageSave, _) => tr("이미지 tar로 저장", "Save image as tar"),
        (TransferKind::ImageLoad, _) => tr("이미지 tar 불러오기", "Load image tar"),
        (TransferKind::Export, _) => tr("파일 시스템 내보내기", "Export filesystem"),
        (TransferKind::Import, _) => tr("파일 시스템 가져오기", "Import filesystem"),
        (TransferKind::Other, Direction::Up) => tr("보냄", "Sent"),
        (TransferKind::Other, _) => tr("받음", "Received"),
    }
}

/// 결과의 색. 그릴 때 정한다(테마를 바꾸면 따라가게).
fn outcome_color(outcome: Outcome, cx: &App) -> Hsla {
    let theme = cx.theme();
    match outcome {
        Outcome::InProgress => theme.info,
        Outcome::Done => theme.success,
        Outcome::NothingSent => theme.muted_foreground,
        Outcome::Partial | Outcome::Failed => theme.danger,
        Outcome::Interrupted => theme.warning,
    }
}

/// 전송 결과를 사람이 읽는 말로.
fn outcome_text(transfer: &Transfer) -> String {
    let c = transfer.counts();
    match transfer.outcome() {
        Outcome::InProgress => {
            let (done, total) = (c.done + c.failed, c.total - c.skipped);
            tr!("진행 중… {done}/{total}", "In progress… {done}/{total}")
        }
        Outcome::Done => tr("완료", "Done").to_string(),
        Outcome::NothingSent => tr("모두 건너뜀", "All skipped").to_string(),
        Outcome::Partial => {
            let failed = c.failed;
            tr!("{failed}개 실패", "{failed} failed")
        }
        Outcome::Failed => tr("실패", "Failed").to_string(),
        Outcome::Interrupted => tr("중단됨(앱이 끝남)", "Interrupted (app closed)").to_string(),
    }
}

/// 전송 결과를 사람이 읽는 말과 색으로.
pub fn describe_outcome(transfer: &Transfer, cx: &App) -> (String, Hsla) {
    (
        outcome_text(transfer),
        outcome_color(transfer.outcome(), cx),
    )
}

/// 덮어쓰기 요약("덮어씀 1 · 건너뜀 2"). 새 파일만이면 비운다.
fn replace_summary(transfer: &Transfer) -> String {
    let c = transfer.counts();
    let mut parts = Vec::new();
    if c.overwrote > 0 {
        let n = c.overwrote;
        parts.push(tr!("덮어씀 {n}", "{n} replaced"));
    }
    if c.merged > 0 {
        let n = c.merged;
        parts.push(tr!("합침 {n}", "{n} merged"));
    }
    if c.skipped > 0 {
        let n = c.skipped;
        parts.push(tr!("건너뜀 {n}", "{n} skipped"));
    }
    parts.join(" · ")
}

fn replace_label(replace: Option<Replace>) -> &'static str {
    match replace {
        None => tr("해당 없음", "Not applicable"),
        Some(Replace::New) => tr("새 파일", "New"),
        Some(Replace::Overwrote) => tr("있던 파일을 덮어씀", "Replaced an existing file"),
        Some(Replace::Merged) => tr("폴더에 합침", "Merged into folder"),
        Some(Replace::Skipped) => tr("건너뜀(덮어쓰지 않음)", "Skipped (not overwritten)"),
        Some(Replace::Unknown) => tr("모름", "Unknown"),
    }
}

fn item_status(item: &TransferItem, cx: &App) -> (String, Hsla) {
    let theme = cx.theme();
    if !item.sent() {
        return (
            tr("보내지 않음", "Not sent").to_string(),
            theme.muted_foreground,
        );
    }
    match &item.status {
        Status::Waiting => (tr("기다림", "Waiting").to_string(), theme.muted_foreground),
        Status::Running => (tr("옮기는 중…", "Copying…").to_string(), theme.info),
        Status::Done => (tr("완료", "Done").to_string(), theme.success),
        Status::Failed(message) => (
            match explain_failure(message) {
                // 원인을 풀어 쓴 줄 아래에 도구가 낸 원문을 남긴다(문의할 때 그대로 옮길 수 있게).
                Some(reason) => tr!("실패: {reason}\n{message}", "Failed: {reason}\n{message}"),
                None => tr!("실패: {message}", "Failed: {message}"),
            },
            theme.danger,
        ),
        Status::Interrupted => (tr("중단됨", "Interrupted").to_string(), theme.warning),
        Status::Cancelled => (tr("취소함", "Cancelled").to_string(), theme.warning),
    }
}

/// 복사 도구가 낸 영어 오류 중 흔한 것을 사용자 말로 푼다. 모르는 것은 `None`(원문만 보인다).
fn explain_failure(message: &str) -> Option<&'static str> {
    let m = message.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| m.contains(n));
    if has(&[
        "could not find the file",
        "no such file or directory",
        "cannot find the path",
    ]) {
        Some(tr(
            "경로를 찾을 수 없습니다. 보내는 파일과 받는 폴더가 있는지 확인하세요.",
            "The path doesn't exist. Check that the source file and the destination folder exist.",
        ))
    } else if has(&[
        "permission denied",
        "access is denied",
        "operation not permitted",
    ]) {
        Some(tr(
            "권한이 없어 읽거나 쓸 수 없습니다.",
            "Permission denied: the item can't be read or written.",
        ))
    } else if has(&["no space left", "not enough space", "disk full"]) {
        Some(tr("디스크 공간이 모자랍니다.", "Not enough disk space."))
    } else if has(&["is not running", "container not running"]) {
        Some(tr(
            "컨테이너가 실행 중이 아닙니다.",
            "The container isn't running.",
        ))
    } else {
        None
    }
}

/// 보낸 쪽 경로를 보일 말. 내보내기는 컨테이너 파일 시스템 전체라 경로가 없다.
fn shown_from(transfer: &Transfer, item: &TransferItem) -> String {
    if item.from.is_empty() && transfer.kind == TransferKind::Export {
        let name = target_label(transfer);
        return tr!("{name}의 파일 시스템", "Filesystem of {name}");
    }
    item.from.clone()
}

/// 받은 쪽 경로를 보일 말. 불러오기·가져오기는 wslc의 이미지 저장소다.
fn shown_to(transfer: &Transfer, item: &TransferItem) -> String {
    if item.to.is_empty() && transfer.direction == Direction::Up {
        return match transfer.kind {
            TransferKind::Import => {
                let name = target_label(transfer);
                tr!("이미지 {name}", "Image {name}")
            }
            _ => tr("wslc 이미지", "wslc images").to_string(),
        };
    }
    item.to.clone()
}

/// 그리기 위해 미리 만든 줄.
#[derive(Clone)]
struct Row {
    id: u64,
    when: SharedString,
    direction: Direction,
    title: SharedString,
    summary: SharedString,
    outcome: Outcome,
    replace: SharedString,
    /// 탐색기에서 보일 Windows 쪽 경로(첫 보낸 항목).
    reveal: Option<std::path::PathBuf>,
    from: Option<String>,
    to: Option<String>,
    container: Option<(Option<String>, String)>,
    /// 실패한 것을 다시 할 수 있다(`retry::can_retry`).
    retry: bool,
}

/// 파일 전송 화면이 "다시 하기"를 바란다(작업 공간이 파일 창·이미지 작업으로 잇는다).
pub struct RetryTransfer(pub u64);

/// 진행 중인 전송을 취소한다.
fn cancel_transfer(id: u64, cx: &mut App) {
    crate::transfers::Transfers::get(cx).update(cx, |t, cx| t.cancel(id, cx));
}

/// 파일 전송 화면이 "컨테이너 열기"를 바란다(작업 공간이 컨테이너 화면에서 연다).
pub struct OpenTransferContainer {
    pub id: Option<String>,
    pub name: String,
}

pub struct TransfersView {
    transfers: Entity<Transfers>,
    pub(crate) filter: Filter,
    search: Entity<InputState>,
    /// 고른 전송.
    pub(crate) selected: Option<u64>,
    rows: Vec<Row>,
    /// (기록 번호, 거르개, 찾는 말, 오늘 날짜)가 같으면 줄을 다시 만들지 않는다.
    rows_key: Option<(u64, Filter, String, String)>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<OpenTransferContainer> for TransfersView {}
impl EventEmitter<RetryTransfer> for TransfersView {}

impl TransfersView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let transfers = Transfers::get(cx);
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("대상·경로로 찾기", "Search by target, path"))
        });
        let subscriptions = vec![
            cx.observe(&transfers, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        Self {
            transfers,
            filter: Filter::All,
            search,
            selected: None,
            rows: Vec::new(),
            rows_key: None,
            scroll: UniformListScrollHandle::new(),
            // Tab으로도 목록에 올 수 있게.
            focus: cx.focus_handle().tab_stop(true),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        cx.notify();
    }

    /// 목록에 키보드 초점을 둔다(화면을 열 때).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// 이 전송을 고르고 보이게 한다. 거르개·찾는 말에 가려져 있으면 푼다. 기록에서 이미 밀려났으면
    /// 거르개는 그대로 두고 알린다.
    pub fn select(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if !self.transfers.read(cx).entries().iter().any(|t| t.id == id) {
            ui::notify_warning(
                window,
                cx,
                tr("기록이 없습니다", "Not in the log"),
                tr(
                    "이 전송은 기록에서 지워졌거나 오래되어 밀려났습니다.",
                    "This transfer was cleared from the log or pushed out by newer ones.",
                ),
            );
            return;
        }
        self.selected = Some(id);
        self.refresh_rows(cx);
        if !self.rows.iter().any(|r| r.id == id) {
            self.filter = Filter::All;
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            self.refresh_rows(cx);
        }
        if let Some(ix) = self.rows.iter().position(|r| r.id == id) {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// 지금 거르개에 맞는 전송의 번호(최근 것부터). 테스트가 본다.
    #[cfg(test)]
    pub fn visible_ids(&self, cx: &App) -> Vec<u64> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let entries = &self.transfers.read(cx).entries();
        matching(entries, self.filter, &query)
            .map(|t| t.id)
            .collect()
    }

    /// 줄을 필요할 때만 다시 만든다(기록을 복사하지 않고 빌려 만든다). 고른 전송이 기록에서
    /// 사라졌으면 고르기를 푼다.
    fn refresh_rows(&mut self, cx: &App) {
        let today = wslc_core::files::local_date_time(crate::transfers::now()).0;
        let key = (
            self.transfers.read(cx).version,
            self.filter,
            self.search.read(cx).value().to_string(),
            today.clone(),
        );
        if self.rows_key.as_ref() == Some(&key) {
            return;
        }
        let query = key.2.trim().to_lowercase();
        let entries = &self.transfers.read(cx).entries();
        self.rows = matching(entries, self.filter, &query)
            .map(|t| make_row(t, &today))
            .collect();
        if self
            .selected
            .is_some_and(|id| !entries.iter().any(|t| t.id == id))
        {
            self.selected = None;
        }
        self.rows_key = Some(key);
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let current = self
            .selected
            .and_then(|id| self.rows.iter().position(|r| r.id == id));
        let next = match current {
            None => 0,
            Some(ix) => (ix as isize + delta).clamp(0, self.rows.len() as isize - 1) as usize,
        };
        self.selected = Some(self.rows[next].id);
        self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn reveal_selected(&mut self, cx: &mut Context<Self>) {
        let path = self
            .selected
            .and_then(|id| self.rows.iter().find(|r| r.id == id))
            .and_then(|r| r.reveal.clone());
        if let Some(path) = path {
            reveal(&path, cx);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // 목록 자체에 초점이 있을 때만(찾기 칸에서 Enter를 누르면 탐색기가 열리지 않게).
        if !self.focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.move_selection(-1, cx),
            "down" => self.move_selection(1, cx),
            "enter" => self.reveal_selected(cx),
            // Ctrl·Shift와 함께 누른 것은 지우지 않는다(되돌리기가 없다).
            "delete" if !event.keystroke.modifiers.modified() => {
                if let Some(id) = self.selected {
                    self.remove(id, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// 전송 하나의 기록을 지운다(파일은 그대로, 진행 중이면 하지 않음). 고른 것을 지웠으면 다음
    /// 줄(없으면 앞 줄)을 골라 Delete를 이어 누를 수 있게 한다.
    pub fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        // 마지막으로 그린 뒤 기록이 바뀌었을 수 있다(밀려남 등).
        self.refresh_rows(cx);
        let at = self.rows.iter().position(|r| r.id == id);
        // (다음 줄 번호, 지운 뒤의 자리): 다음 줄은 한 칸 당겨지고, 앞 줄은 그대로다.
        let next = at.and_then(|ix| match self.rows.get(ix + 1) {
            Some(r) => Some((r.id, ix)),
            None => ix
                .checked_sub(1)
                .and_then(|p| self.rows.get(p))
                .map(|r| (r.id, ix - 1)),
        });
        let removed = self.transfers.update(cx, |t, cx| t.remove(id, cx));
        if removed && self.selected == Some(id) {
            self.selected = next.map(|(id, _)| id);
            if let Some((_, ix)) = next {
                self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
        }
        cx.notify();
    }

    fn confirm_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let transfers = self.transfers.clone();
        ui::confirm(
            window,
            cx,
            Confirm::danger(
                tr("파일 전송 기록 지우기", "Clear transfer log"),
                tr(
                    "끝난 전송의 기록을 지웁니다. 주고받은 파일은 지우지 않습니다. 진행 중인 것은 남깁니다.",
                    "Clears the log of finished transfers. The files themselves are kept. Transfers in progress stay.",
                ),
                tr("지우기", "Clear"),
            ),
            move |_, _, cx| transfers.update(cx, |t, cx| t.clear_finished(cx)),
        );
    }

    fn render_rows(
        &mut self,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let _ = window;
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let view = cx.entity().downgrade();
        let selected = self.selected;
        let transfers = crate::transfers::Transfers::get(cx);
        let transfers = transfers.read(cx);
        range
            .filter_map(|ix| self.rows.get(ix).cloned())
            .map(|row| {
                let id = row.id;
                let cancellable = transfers.can_cancel(id);
                let current = selected == Some(id);
                let running = row.outcome == Outcome::InProgress;
                let retry = row.retry;
                let (copy_from, copy_to, reveal_path, menu_reveal, container, view) = (
                    row.from.clone(),
                    row.to.clone(),
                    row.reveal.clone(),
                    row.reveal.clone(),
                    row.container.clone(),
                    view.clone(),
                );
                let arrow = match row.direction {
                    Direction::Up => IconName::Upload,
                    Direction::Down => IconName::Download,
                    Direction::Other => IconName::ArrowLeftRight,
                };
                div()
                    .id(transfer_row_id(id))
                    .test_support()
                    .h(px(36.))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .cursor_pointer()
                    .when(current, |d| d.bg(theme.list_active))
                    .when(!current, |d| d.hover(|s| s.bg(theme.list_hover)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected = Some(id);
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(78.))
                            .flex_shrink_0()
                            .font_family(crate::style::mono_font())
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(row.when),
                    )
                    .child(style::icon(arrow).size_4().text_color(muted))
                    .child(div().flex_1().min_w_0().truncate().child(row.title))
                    .children((!row.replace.is_empty()).then(|| {
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(theme.muted)
                            .max_w(px(88.))
                            .flex_shrink_0()
                            .truncate()
                            .text_xs()
                            .text_color(muted)
                            .child(row.replace)
                    }))
                    .child(
                        div()
                            .w(px(96.))
                            .flex_shrink_0()
                            .text_right()
                            .truncate()
                            .text_color(outcome_color(row.outcome, cx))
                            .child(row.summary),
                    )
                    .child(
                        style::row_button(
                            transfer_reveal_id(id),
                            IconName::FolderOpen,
                            tr("탐색기에서 보기", "Show in Explorer"),
                        )
                        .disabled(reveal_path.is_none())
                        .on_click(move |_, _, cx| {
                            if let Some(path) = &reveal_path {
                                reveal(path, cx);
                            }
                        }),
                    )
                    .context_menu(move |menu, _, _| {
                        let (copy_from, copy_to, menu_reveal, container, view) = (
                            copy_from.clone(),
                            copy_to.clone(),
                            menu_reveal.clone(),
                            container.clone(),
                            view.clone(),
                        );
                        let menu = match menu_reveal {
                            Some(path) => menu.item(
                                PopupMenuItem::new(tr("탐색기에서 보기", "Show in Explorer"))
                                    .icon(style::icon(IconName::FolderOpen))
                                    .on_click(move |_, _, cx| reveal(&path, cx)),
                            ),
                            None => menu,
                        };
                        let menu = match copy_from {
                            Some(text) => menu.item(
                                PopupMenuItem::new(tr("보낸 경로 복사", "Copy source path"))
                                    .icon(style::icon(IconName::Copy))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.clone(),
                                        ))
                                    }),
                            ),
                            None => menu,
                        };
                        let menu = match copy_to {
                            Some(text) => menu.item(
                                PopupMenuItem::new(tr("받은 경로 복사", "Copy destination path"))
                                    .icon(style::icon(IconName::Copy))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.clone(),
                                        ))
                                    }),
                            ),
                            None => menu,
                        };
                        let menu = match container {
                            Some((id, name)) => {
                                let view = view.clone();
                                menu.item(
                                    PopupMenuItem::new(tr("컨테이너 열기", "Open container"))
                                        .icon(style::icon(IconName::Container))
                                        .on_click(move |_, _, cx| {
                                            let (id, name) = (id.clone(), name.clone());
                                            view.update(cx, |_, cx| {
                                                cx.emit(OpenTransferContainer { id, name })
                                            })
                                            .ok();
                                        }),
                                )
                            }
                            None => menu,
                        };
                        let menu = if retry {
                            let view = view.clone();
                            menu.item(
                                PopupMenuItem::new(tr("다시 시도", "Try again"))
                                    .icon(style::icon(IconName::Redo))
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |_, cx| cx.emit(RetryTransfer(id))).ok();
                                    }),
                            )
                        } else {
                            menu
                        };
                        // 진행 중인 전송은 끝나야 지울 수 있다. 그동안은 취소할 수 있다.
                        if running {
                            return if cancellable {
                                menu.item(
                                    PopupMenuItem::new(tr("취소", "Cancel"))
                                        .icon(style::icon(IconName::CircleStop))
                                        .on_click(move |_, _, cx| cancel_transfer(id, cx)),
                                )
                            } else {
                                menu
                            };
                        }
                        menu.separator().item(
                            PopupMenuItem::new(tr("기록에서 지우기", "Remove from log"))
                                .icon(style::icon(IconName::Trash))
                                .on_click(move |_, _, cx| {
                                    view.update(cx, |this, cx| this.remove(id, cx)).ok();
                                }),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }

    fn render_detail(&self, transfer: &Transfer, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let (outcome, color) = describe_outcome(transfer, cx);
        let started = wslc_core::files::format_local_time(transfer.started);
        let finished = transfer
            .finished
            .map(wslc_core::files::format_local_time)
            .unwrap_or_else(|| tr("—", "—").to_string());
        let field = |label: &'static str, value: String| {
            div()
                .flex()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .w(px(72.))
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        let id = transfer.id;
        let shown = transfer.items.len().min(DETAIL_ITEMS);
        let hidden = transfer.counts().total - shown;
        // 스크롤 자리는 전송마다 따로(다른 전송을 고르면 맨 위부터).
        let scroll_id: ElementId = SharedString::from(format!("{TRANSFER_DETAIL_ID}-{id}")).into();
        crate::style::card(cx)
            .id(scroll_id)
            .child(div().id(TRANSFER_DETAIL_ID).test_support())
            .flex_1()
            .min_h_0()
            .gap_2p5()
            .p_4()
            .overflow_y_scroll()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(kind_label(transfer.kind, transfer.direction)),
            )
            .child(field(tr("대상", "Target"), target_label(transfer)))
            .child(field(tr("시작", "Started"), started))
            .child(field(tr("끝남", "Finished"), finished))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .text_sm()
                    .child(
                        div()
                            .w(px(72.))
                            .flex_shrink_0()
                            .text_color(muted)
                            .child(tr("결과", "Result")),
                    )
                    .child(div().flex_1().text_color(color).child(outcome)),
            )
            .when(
                crate::transfers::Transfers::get(cx).read(cx).can_cancel(id),
                |d| {
                    d.child(
                        div().flex().child(
                            Button::new(TRANSFER_DETAIL_CANCEL_ID)
                                .small()
                                .outline()
                                .label(tr("취소", "Cancel"))
                                .tooltip(tr(
                                    "지금 옮기는 것을 멈추고 남은 것은 보내지 않습니다. 끝난 것은 그대로 둡니다",
                                    "Stops the current copy and skips the rest. Finished items are kept",
                                ))
                                .on_click(move |_, _, cx| cancel_transfer(id, cx)),
                        ),
                    )
                },
            )
            .when(crate::retry::can_retry(transfer), |d| {
                d.child(
                    div().flex().child(
                        Button::new(TRANSFER_RETRY_ID)
                            .small()
                            .outline()
                            .icon(IconName::Redo)
                            .label(tr("다시 시도", "Try again"))
                            .tooltip(tr(
                                "실패한 것만 다시 합니다. 파일은 전송 창에서 골라 두고, 보내기는 직접 누릅니다.",
                                "Retries only what failed. Files are selected in the transfer window for you to send.",
                            ))
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(RetryTransfer(id)))),
                    ),
                )
            })
            .children(
                transfer
                    .items
                    .iter()
                    .take(shown)
                    .enumerate()
                    .map(|(ix, item)| {
                        let (status, status_color) = item_status(item, cx);
                        let path = windows_path(transfer, item);
                        let has_path = !path.as_os_str().is_empty();
                        let size = item.size.map(format_bytes);
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .pt_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_0p5()
                                            .child(
                                                style::mono_wrap(shown_from(transfer, item))
                                                    .text_sm(),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap_1()
                                                    .text_sm()
                                                    .text_color(muted)
                                                    .child("→")
                                                    .child(style::mono_wrap(shown_to(
                                                        transfer, item,
                                                    ))),
                                            ),
                                    )
                                    .child(
                                        style::row_button(
                                            transfer_item_reveal_id(id, ix),
                                            IconName::FolderOpen,
                                            tr("탐색기에서 보기", "Show in Explorer"),
                                        )
                                        .disabled(!has_path)
                                        .on_click(move |_, _, cx| reveal(&path, cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_x_3()
                                    .text_xs()
                                    .text_color(muted)
                                    .children(size)
                                    .child(replace_label(item.replace)),
                            )
                            // 실패 글은 길어서 줄을 바꿔 다 보인다.
                            .child(div().text_xs().text_color(status_color).child(status))
                    }),
            )
            .children((hidden > 0).then(|| {
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(tr!("외 {hidden}개", "and {hidden} more"))
            }))
            .child(div().pt_2().text_xs().text_color(muted).child(tr(
                "덮어쓰기 여부는 확인한 시점 기준입니다. 그 뒤에 바뀐 것은 알 수 없습니다.",
                "Shows what was replaced when you confirmed the transfer. Later changes aren't tracked.",
            )))
            .test_support()
            .into_any_element()
    }
}

/// 거르개와 찾는 말(이미 소문자)에 맞는 전송(최근 것부터).
fn matching<'a>(
    entries: &'a std::collections::VecDeque<std::sync::Arc<Transfer>>,
    filter: Filter,
    query: &'a str,
) -> impl Iterator<Item = &'a Transfer> + 'a {
    entries
        .iter()
        .rev()
        .map(|t| &**t)
        .filter(move |t| filter.matches(t))
        .filter(move |t| {
            query.is_empty()
                || target_label(t).to_lowercase().contains(query)
                || t.items.iter().any(|i| {
                    i.from.to_lowercase().contains(query) || i.to.to_lowercase().contains(query)
                })
        })
}

fn make_row(t: &Transfer, today: &str) -> Row {
    let (date, time, _) = wslc_core::files::local_date_time(t.started);
    let when = if date == today {
        time
    } else {
        format!("{} {time}", &date[5..])
    };
    let first = t.items.iter().find(|i| i.sent()).or(t.items.first());
    let c = t.counts();
    let target = target_label(t);
    let title = if c.total > 1 {
        let n = c.total;
        tr!("{target} · 항목 {n}개", "{target} · {n} items")
    } else {
        match first {
            // 파일 하나면 이름을 함께 보인다.
            Some(item) if t.kind == TransferKind::Files => {
                let name = windows_path(t, item)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("{target} · {name}")
            }
            _ => format!("{target} · {}", kind_label(t.kind, t.direction)),
        }
    };
    let reveal = first
        .map(|i| windows_path(t, i))
        .filter(|p| !p.as_os_str().is_empty());
    let non_empty = |s: String| (!s.is_empty()).then_some(s);
    let container = match t.kind {
        TransferKind::Files | TransferKind::Export => {
            Some((t.container_id.clone(), t.target.clone())).filter(|(_, n)| !n.is_empty())
        }
        _ => None,
    };
    Row {
        id: t.id,
        when: when.into(),
        direction: t.direction,
        title: title.into(),
        summary: outcome_text(t).into(),
        outcome: t.outcome(),
        retry: crate::retry::can_retry(t),
        replace: replace_summary(t).into(),
        reveal,
        from: first.and_then(|i| non_empty(i.from.clone())),
        to: first.and_then(|i| non_empty(i.to.clone())),
        container,
    }
}

impl Render for TransfersView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_rows(cx);
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let total = self.transfers.read(cx).entries().len();
        let finished = self
            .transfers
            .read(cx)
            .entries()
            .iter()
            .any(|t| !t.is_running());
        let meta = (total > 0).then(|| {
            div()
                .text_sm()
                .text_color(muted)
                .child(tr!(
                    "{total}개 · 최근 {MAX_TRANSFERS}개까지 보관",
                    "{total} transfers · keeps the latest {MAX_TRANSFERS}"
                ))
                .into_any_element()
        });
        let header = style::page_header(
            crate::workspace::Page::Transfers,
            tr("파일 전송", "File transfers"),
            meta,
            [style::tool_button(
                TRANSFERS_CLEAR_ID,
                IconName::Trash,
                tr("기록 지우기", "Clear log"),
            )
            .disabled(!finished)
            .on_click(cx.listener(|this, _, window, cx| this.confirm_clear(window, cx)))
            .into_any_element()],
        );
        let filters = style::segmented(
            Filter::ALL.map(|f| {
                style::segment(transfer_filter_id(f), f.label(), f == self.filter, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_filter(f, cx)))
            }),
            cx,
        );
        let toolbar = style::list_toolbar(
            filters,
            // 컨테이너 화면의 찾기 칸처럼 돋보기와 지우기 단추를 둔다.
            Input::new(&self.search)
                .id(TRANSFERS_SEARCH_ID)
                .small()
                .prefix(style::icon(IconName::Search).text_color(cx.theme().muted_foreground))
                .cleanable(true),
        );

        let list = if self.rows.is_empty() {
            let (title, detail) = if total == 0 {
                (
                    tr("아직 주고받은 파일이 없습니다", "Nothing transferred yet"),
                    tr(
                        // 한글은 글자 단위로 줄이 바뀌어 낱말 중간에서 끊기지 않게 직접 나눈다.
                        "컨테이너 상세의 파일 창에서 주고받거나,\n이미지를 tar로 저장·불러오면 여기에 남습니다.",
                        "Files you upload or download in a container's Files window, and images saved or loaded as .tar files, appear here.",
                    ),
                )
            } else {
                (
                    tr("맞는 전송이 없습니다", "No matching transfers"),
                    tr(
                        "거르개나 찾는 말을 바꿔 보세요.",
                        "Try another filter or search.",
                    ),
                )
            };
            style::empty_state(
                TRANSFERS_EMPTY_ID,
                IconName::ArrowLeftRight,
                title,
                Some(detail.into()),
                cx,
            )
            // 본문은 가로 줄(목록·상세)이라 늘려야 가운데에 온다.
            .flex_1()
            .test_support()
            .into_any_element()
        } else {
            div()
                .id(TRANSFERS_LIST_ID)
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .rounded_md()
                .bg(crate::style::card_bg(cx))
                .border_1()
                // 목록에 키보드 초점이 있으면 테두리로 보인다. 화면을 열면 늘 초점이 오므로
                // 진한 색이면 목록 전체가 강조된 것처럼 무거워 보여 옅게 둔다.
                .border_color(if self.focus.is_focused(window) {
                    theme.ring.opacity(0.45)
                } else {
                    theme.border
                })
                .child(
                    uniform_list(
                        "transfer-rows",
                        self.rows.len(),
                        cx.processor(Self::render_rows),
                    )
                    .track_scroll(&self.scroll)
                    .flex_1(),
                )
                .test_support()
                .into_any_element()
        };
        let selected = self.selected.and_then(|id| {
            self.transfers
                .read(cx)
                .entries()
                .iter()
                .rev()
                .find(|t| t.id == id)
                .cloned()
        });
        let detail = selected.map(|t| self.render_detail(&t, cx));
        // 창 안쪽의 논리 크기로 판단한다(바깥 테두리·화면 배율과 상관없이).
        let width = window.viewport_size().width;
        let narrow = width < px(NARROW);
        let detail_w = if width < px(1240.) {
            px(336.)
        } else {
            px(380.)
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .when(narrow, |d| d.flex_col())
            .child(list)
            .children(detail.map(|d| {
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .when(narrow, |w| w.h(px(280.)).flex_shrink_0())
                    .when(!narrow, |w| w.w(detail_w).flex_shrink_0())
                    .child(d)
            }));

        div()
            .id(TRANSFERS_PAGE_ID)
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .size_full()
            .p_4()
            .gap_3()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(header)
            .child(toolbar)
            .child(body)
            .test_support()
    }
}

#[cfg(test)]
mod failure_tests {
    use super::explain_failure;

    #[::core::prelude::v1::test]
    fn common_copy_errors_are_explained_and_unknown_ones_are_left_alone() {
        assert!(explain_failure("Could not find the file /docker-entrypoint-initdb.d").is_some());
        assert!(explain_failure("cp: can't create '/etc/x': Permission denied").is_some());
        assert!(explain_failure("write /data/x: no space left on device").is_some());
        assert!(explain_failure("something unexpected happened").is_none());
    }
}
