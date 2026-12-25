//! 컨테이너 파일 탐색: 파일 창(`file_transfer`)의 오른쪽 칸.
//!
//! - 눌러 고르고(Ctrl·Shift로 여러 개) 두 번 눌러 폴더에 들어간다. 경로 막대로 위 폴더로 간다.
//!   목록은 실행 중인 컨테이너에서만 읽을 수 있다(`exec`). 셸이나 `stat`이 없는 이미지는 읽지 못한다.
//! - 고른 것을 왼쪽 칸으로 끌거나 가운데 버튼으로 내려받는다.
//! - 같은 이름이 이미 있으면 겹치는 것을 표로 보이고 골라서 덮어쓴다(`clash_dialog`). 장치 파일과 `/proc`·`/sys`·`/dev`는 내려받지 않는다
//!   (끝없이 읽을 수 있다).
//! - 올리기는 Windows 파일·폴더를 지금 폴더 안으로 복사한다. 탐색기나 왼쪽 칸에서 끌어 놓아도
//!   된다. 같은 이름이 있으면 먼저 묻는다(파일은 덮어쓰고, 폴더는 합쳐진다).
//!   지우기·이름 바꾸기는 하지 않는다(되돌릴 수 없는 일은 터미널에서).
//! - 줄바꿈이 든 이름은 목록에서 깨지고, UTF-8이 아닌 이름은 열거나 내려받지 못한다(드묾).

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::files::{self, FileEntry, FileKind};
use wslc_core::i18n::tr;
use wslc_core::transfers::{
    Direction as TransferDirection, Replace, Status, TransferItem, TransferKind,
};
use wslc_core::{format_bytes, tr, ErrorKind};

use crate::clash_dialog::{self, classify, ClashKind, ClashRow, Direction, Side};
use crate::path_bar::{self, Navigate, PathBar};
use crate::selection::{ListKey, Pending, Pick, Selection};
use crate::store::{AppError, Store};
use crate::style;
use crate::ui;

pub const FILES_UP_ID: &str = "files-up";
pub const FILES_PATH_ID: &str = "files-path";
pub const FILES_REFRESH_ID: &str = "files-refresh";
pub const FILES_LIST_ID: &str = "files-list";
pub const FILES_MESSAGE_ID: &str = "files-message";
pub const FILES_DROP_ID: &str = "files-drop";

/// 행 높이. 보이는 행만 그리는 목록이라 고정한다.
pub const ROW_HEIGHT: f32 = 28.;

pub fn file_row_id(name: &str) -> ElementId {
    SharedString::from(format!("file-row-{name}")).into()
}

/// 컨테이너 칸에서 끌어 온 항목들(전송 창의 왼쪽 칸에 놓으면 내려받는다).
#[derive(Debug, Clone)]
pub struct RemoteDrag {
    /// 끌기 시작한 때의 폴더 안 전체 경로들.
    pub sources: Vec<String>,
}

/// Windows 칸에서 끌어 온 항목들(컨테이너 칸에 놓으면 올린다).
#[derive(Debug, Clone)]
pub struct LocalDrag {
    pub paths: Vec<PathBuf>,
}

/// 끄는 동안 마우스 옆에 보이는 글.
pub struct DragLabel(pub SharedString);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .text_sm()
            .shadow_md()
            .child(self.0.clone())
    }
}

/// 끌 때 보일 글: 하나면 이름, 여럿이면 개수.
pub fn drag_label(names: &[String]) -> SharedString {
    match names {
        [one] => one.clone().into(),
        many => tr!("{}개 항목", "{} items", many.len()).into(),
    }
}

/// 전송 창이 알아야 하는 일.
#[derive(Debug, Clone, PartialEq)]
pub enum FilesEvent {
    /// 이 Windows 폴더 안으로 내려받기를 마쳤다(일부 실패 포함).
    Downloaded(PathBuf),
}

/// 목록 상태.
#[derive(Debug, Clone, PartialEq)]
pub enum Listing {
    Loading,
    Loaded(Vec<FileEntry>),
    Failed(AppError),
    /// 컨테이너가 실행 중이 아니라 읽지 않았다.
    NotRunning,
}

pub struct FilesView {
    store: Entity<Store>,
    id: String,
    /// 지금 보는 폴더(컨테이너 안 절대 경로, 정리된 꼴).
    pub path: String,
    /// 지금 목록을 읽은 폴더. 같은 폴더를 다시 읽으면 고른 것과 스크롤을 남긴다.
    loaded_path: Option<String>,
    path_bar: Entity<PathBar>,
    pub listing: Listing,
    /// 목록 행마다 미리 만든 표시용 글(크기·링크 대상, 수정 시각). 그릴 때마다 만들지 않는다.
    labels: Vec<(SharedString, SharedString)>,
    pub selection: Selection,
    /// 그 폴더를 읽으면 고를 이름들(다시 하기). 컨테이너가 멈춰 있으면 시작해 읽을 때까지 둔다.
    pending: Pending<String>,
    /// 복사 중이면 무엇을 하는지(버튼을 잠근다).
    pub busy: Option<SharedString>,
    /// 지금 하는 올리기·내려받기의 전송 기록 번호(취소에 쓴다).
    pub busy_transfer: Option<u64>,
    running: bool,
    /// 목록의 키보드 초점(행을 누르거나 Tab으로).
    pub(crate) focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _load: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FilesEvent> for FilesView {}

impl FilesView {
    pub fn new(
        store: Entity<Store>,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path_bar = cx.new(|cx| {
            PathBar::new(
                FILES_PATH_ID,
                tr("/로 시작하는 경로", "Path starting with /"),
                window,
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe(&path_bar, |this, _, event: &Navigate, cx| {
                this.navigate(event.0.clone(), cx);
            }),
            // 컨테이너가 시작·중지되면 목록을 맞춘다.
            cx.observe(&store, |this, _, cx| {
                let running = this.can_exec(cx);
                if running != this.running {
                    this.running = running;
                    this.load(cx);
                }
            }),
        ];
        let mut this = Self {
            store,
            id,
            path: "/".into(),
            loaded_path: None,
            path_bar,
            listing: Listing::Loading,
            labels: Vec::new(),
            selection: Selection::default(),
            pending: Pending::default(),
            busy: None,
            busy_transfer: None,
            running: false,
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            _load: None,
            _subscriptions: subscriptions,
        };
        this.running = this.can_exec(cx);
        this.load(cx);
        this
    }

    #[cfg(test)]
    pub fn store(&self) -> Entity<Store> {
        self.store.clone()
    }

    pub fn container_id(&self) -> &str {
        &self.id
    }

    pub fn is_loaded(&self) -> bool {
        matches!(self.listing, Listing::Loaded(_))
    }

    fn can_exec(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .container(&self.id)
            .is_some_and(|c| c.can_exec())
    }

    /// 다른 폴더로 옮긴다. 경로를 정리하고(`//`, `.`, `..`), 잘못됐으면 목록 자리에 이유를 보인다.
    pub fn navigate(&mut self, path: String, cx: &mut Context<Self>) {
        self.path = files::normalize(&path);
        self.load(cx);
    }

    /// 이 폴더로 옮기고, 읽고 나면 `names`를 골라 둔다(없어진 이름은 빠진다).
    pub fn show(&mut self, path: String, names: Vec<String>, cx: &mut Context<Self>) {
        self.navigate(path, cx);
        self.pending.set(self.path.clone(), names);
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.sync_bar(cx);
        if !self.running {
            self.labels.clear();
            self.selection.clear();
            self.loaded_path = None;
            self.listing = Listing::NotRunning;
            self._load = None;
            cx.notify();
            return;
        }
        let same_folder = self.loaded_path.as_deref() == Some(self.path.as_str())
            && matches!(self.listing, Listing::Loaded(_));
        // 같은 폴더를 다시 읽을 때는 지금 목록을 둔 채로 바꾼다(깜박이지 않게).
        if !same_folder {
            self.labels.clear();
            self.selection.clear();
            self.listing = Listing::Loading;
        }
        cx.notify();
        let backend = self.store.read(cx).backend();
        let (id, path) = (self.id.clone(), self.path.clone());
        self._load = Some(cx.spawn(async move |this, cx| {
            let read_path = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { backend.list_dir(&id, &read_path) })
                .await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(entries) => {
                        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
                        this.pending.apply(&path, &mut this.selection);
                        this.selection.retain(&names);
                        this.labels = entries.iter().map(labels_for).collect();
                        this.listing = Listing::Loaded(entries);
                    }
                    Err(err) => {
                        this.pending.clear();
                        this.selection.clear();
                        this.listing = Listing::Failed(err.into());
                    }
                }
                if !same_folder {
                    crate::selection::scroll_after_load(&this.scroll, &this.selection);
                }
                this.loaded_path = Some(path);
                cx.notify();
            })
            .ok();
        }));
    }

    /// 경로 막대를 지금 폴더에 맞춘다.
    fn sync_bar(&self, cx: &mut Context<Self>) {
        let (path, running) = (self.path.clone(), self.running);
        self.path_bar.update(cx, |bar, cx| {
            let segments = path_bar::container_segments(&path);
            bar.set(path, segments, cx);
            bar.set_enabled(running, cx);
        });
    }

    #[cfg(test)]
    pub fn path_bar(&self) -> Entity<PathBar> {
        self.path_bar.clone()
    }

    /// 폴더면 들어가고, 파일이면 앞부분을 읽기 전용으로 미리 본다.
    fn open_entry(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        if entry.is_dir() {
            let path = files::join(&self.path, &entry.name);
            self.navigate(path, cx);
        } else if self.can_download(entry) {
            self.preview(entry, window, cx);
        }
    }

    /// 파일 앞부분([`files::PREVIEW_LIMIT`]까지)을 읽어 대화 상자로 보인다. Windows로 복사하지 않고
    /// (임시 파일이 남지 않는다), Windows 프로그램으로 열지도 않는다(실행 파일이 실행되지 않게).
    /// 글이 아니면 그렇다고만 알린다. 파일 전송 기록에는 남기지 않는다.
    pub fn preview(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        let path = files::join(&self.path, &entry.name);
        let (backend, id, name) = (
            self.store.read(cx).backend(),
            self.id.clone(),
            entry.name.clone(),
        );
        let window_handle = window.window_handle();
        cx.spawn(async move |_, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.read_file_head(&id, &path, files::PREVIEW_LIMIT) })
                .await;
            let _ = window_handle.update(cx, |_, window, cx| match result {
                Ok(bytes) => match files::preview(&bytes, files::PREVIEW_LIMIT) {
                    files::Preview::Text { text, truncated } => {
                        let limit = format_bytes(files::PREVIEW_LIMIT as u64);
                        let summary = if truncated {
                            tr!(
                                "읽기 전용 미리 보기입니다. 앞 {limit}만 보입니다. 전체는 내려받아 여세요.",
                                "Read-only preview of the first {limit}. Download the file to see all of it."
                            )
                        } else {
                            tr(
                                "읽기 전용 미리 보기입니다. 고치려면 내려받아 고친 뒤 다시 올리세요.",
                                "Read-only preview. To change it, download, edit and upload it again.",
                            )
                            .to_string()
                        };
                        ui::show_lines(window, cx, name, Some(summary.into()), &text);
                    }
                    files::Preview::Binary => ui::notify_warning(
                        window,
                        cx,
                        tr!("{name}은(는) 미리 볼 수 없습니다", "Can't preview {name}"),
                        tr(
                            "글 파일이 아닙니다. 내려받아 알맞은 프로그램으로 여세요.",
                            "It isn't a text file. Download it and open it with a suitable program.",
                        ),
                    ),
                },
                Err(err) => ui::notify_error(
                    window,
                    cx,
                    tr!("{name}을(를) 미리 보지 못했습니다", "Couldn't preview {name}"),
                    &err.into(),
                ),
            });
        })
        .detach();
    }

    /// 내려받을 수 있는가. 장치 파일과 커널 가상 파일은 끝없이 읽을 수 있어 막는다.
    fn can_download(&self, entry: &FileEntry) -> bool {
        !matches!(entry.kind, FileKind::Other)
            && !files::is_virtual_path(&files::join(&self.path, &entry.name))
    }

    /// 고른 항목들의 전체 경로(목록 순서). 내려받을 수 없는 것이 섞였으면 `None`.
    pub fn selected_sources(&self) -> Option<Vec<String>> {
        let Listing::Loaded(entries) = &self.listing else {
            return None;
        };
        let picked: Vec<&FileEntry> = entries
            .iter()
            .filter(|e| self.selection.contains(&e.name))
            .collect();
        if picked.is_empty() || !picked.iter().all(|e| self.can_download(e)) {
            return None;
        }
        Some(
            picked
                .iter()
                .map(|e| files::join(&self.path, &e.name))
                .collect(),
        )
    }

    /// 위 폴더로. 떠나온 폴더를 골라 두어 키보드로 이어 간다.
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        if self.path == "/" || !self.running {
            return;
        }
        let came_from = base_name(&self.path);
        self.navigate(files::parent(&self.path), cx);
        if !came_from.is_empty() {
            self.pending.set(self.path.clone(), vec![came_from]);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // 목록 자체에 초점이 있을 때만(경로 칸에서 Backspace를 누르면 글자를 지우게).
        if !self.focus.is_focused(window) {
            return;
        }
        let names: Vec<&str> = match &self.listing {
            Listing::Loaded(entries) => entries.iter().map(|e| e.name.as_str()).collect(),
            _ => Vec::new(),
        };
        let Some(action) = self.selection.key(&event.keystroke, &names) else {
            return;
        };
        match action {
            ListKey::Moved(ix) => self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest),
            ListKey::All => {}
            // 누르고 있으면 반복해 오는 Enter·F5는 처음 한 번만.
            ListKey::Open(_) | ListKey::Refresh if event.is_held => {}
            // 폴더는 들어가고, 파일은 미리 본다(Windows 프로그램으로 열지 않는다).
            ListKey::Open(ix) => {
                if let Listing::Loaded(entries) = &self.listing {
                    if let Some(entry) = entries.get(ix).cloned() {
                        self.open_entry(&entry, window, cx);
                    }
                }
            }
            ListKey::Up => self.go_up(cx),
            ListKey::Refresh => self.load(cx),
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn click_row(
        &mut self,
        ix: usize,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let Listing::Loaded(entries) = &self.listing else {
            return;
        };
        let Some(entry) = entries.get(ix).cloned() else {
            return;
        };
        if event.click_count() >= 2 {
            self.open_entry(&entry, window, cx);
            return;
        }
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        let pick = Pick::from_modifiers(&event.modifiers(), cx);
        self.selection.click(ix, &names, pick);
        cx.notify();
    }

    /// 컨테이너 안 `source` 하나를 Windows 폴더 `dir` 안으로 복사한다.
    #[cfg(test)]
    pub fn download_to(
        &mut self,
        source: String,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.download_many(vec![source], dir, window, cx);
    }

    /// 컨테이너 안 경로들을 Windows 폴더 `dir` 안으로 복사한다. 같은 이름이 이미 있으면 한 번에 묻는다.
    ///
    /// `wslc cp`는 파일 위에는 덮어쓰고, 폴더 위에는 합친다. 종류가 다르면(파일 자리에 폴더 등)
    /// 있던 것을 지우고 바꿔 버리므로 아예 막는다(wslc 3.0.5에서 확인).
    pub fn download_many(
        &mut self,
        sources: Vec<String>,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() || sources.is_empty() {
            return;
        }
        let names: Vec<String> = sources.iter().map(|s| base_name(s)).collect();
        let mut bad: Vec<String> = names
            .iter()
            .filter_map(|n| files::windows_name_problem(n).map(|why| format!("{n}: {why}")))
            .collect();
        // Windows는 대소문자를 가리지 않아 README와 readme가 서로 덮는다.
        for (i, n) in names.iter().enumerate() {
            if names[..i]
                .iter()
                .any(|m| m.to_lowercase() == n.to_lowercase())
            {
                bad.push(tr!(
                    "{n}: 대소문자만 다른 이름과 겹침",
                    "{n}: clashes with a name that differs only in case"
                ));
            }
        }
        if !bad.is_empty() {
            let list = bad.join("\n");
            ui::notify_error(
                window,
                cx,
                tr("내려받을 수 없는 이름이 있습니다", "Some names can't be downloaded"),
                &AppError {
                    kind: ErrorKind::Cli,
                    message: tr!(
                        "Windows에 그대로 저장할 수 없습니다. 컨테이너 안에서 이름을 바꾼 뒤 내려받으세요.\n{list}",
                        "Windows can't store these names as they are. Rename them in the container first.\n{list}"
                    )
                    .into(),
                },
            );
            return;
        }
        if let Some(virt) = sources.iter().find(|s| files::is_virtual_path(s)) {
            ui::notify_error(
                window,
                cx,
                tr!("{virt}은(는) 내려받지 않습니다", "{virt} isn't downloaded"),
                &AppError {
                    kind: ErrorKind::Cli,
                    message: tr(
                        "/proc·/sys·/dev 아래는 끝없이 읽을 수 있는 커널 파일이라 내려받지 않습니다.",
                        "Files under /proc, /sys and /dev are kernel files that can be read forever.",
                    )
                    .into(),
                },
            );
            return;
        }
        // 겹치는 것을 표로 묻는다. 컨테이너 쪽은 지금 목록에서(끌기·버튼 모두 지금 폴더의 항목).
        let mut rows: Vec<ClashRow> = Vec::new();
        let mut clear = Vec::new();
        for (source, name) in sources.iter().zip(&names) {
            match std::fs::metadata(dir.join(name)) {
                Ok(_) => {
                    let windows = local_side(&dir.join(name));
                    // 지금 목록에 없으면(그사이 다른 폴더로 옮겼거나 컨테이너가 멈춤) 종류를 모른다.
                    // 파일로 짐작했다가 폴더였으면 Windows 쪽 파일이 지워지므로 건너뛴다.
                    let entry = self.source_entry(source);
                    let container = entry.map(remote_side).unwrap_or_default();
                    rows.push(ClashRow {
                        kind: match entry {
                            Some(_) => classify(container.is_dir, windows.is_dir),
                            None => ClashKind::Blocked,
                        },
                        name: name.clone(),
                        windows,
                        container,
                    });
                }
                Err(_) => clear.push(source.clone()),
            }
        }
        if rows.is_empty() {
            let planned = sources.into_iter().map(|s| (s, Replace::New)).collect();
            self.start_downloads(planned, dir, window, cx);
            return;
        }
        // 고른 것은 덮어쓰고(Windows 쪽이 폴더면 합쳐짐), 고르지 않은 것은 건너뛴 것으로 남긴다.
        let existing_dirs: Vec<(String, bool)> = rows
            .iter()
            .map(|r| (r.name.clone(), r.windows.is_dir))
            .collect();
        let view = cx.entity().downgrade();
        let others = clear.len();
        clash_dialog::open(
            window,
            cx,
            rows,
            others,
            Direction::Download,
            move |chosen, window, cx| {
                let planned =
                    plan_replace(&sources, &clear, &chosen, &existing_dirs, |s| base_name(s));
                let dir = dir.clone();
                view.update(cx, |this, cx| {
                    this.start_downloads(planned, dir, window, cx)
                })
                .ok();
            },
        );
    }

    /// 지금 목록에서 본 그 항목(지금 폴더 안의 것만).
    fn source_entry(&self, source: &str) -> Option<&FileEntry> {
        let Listing::Loaded(entries) = &self.listing else {
            return None;
        };
        if files::parent(source) != self.path {
            return None;
        }
        let name = base_name(source);
        entries.iter().find(|e| e.name == name)
    }

    /// 하나씩 차례로 내려받는다. 하나가 실패해도 나머지는 계속하고, 끝나면 모아 알린다.
    /// `planned`는 (컨테이너 경로, 덮어쓰기). 건너뛴 것도 파일 전송 기록에 남기고 복사하지 않는다.
    fn start_downloads(
        &mut self,
        planned: Vec<(String, Replace)>,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if planned.is_empty() {
            return;
        }
        if self.busy.is_some() {
            notify_busy(window, cx);
            return;
        }
        let backend = self.store.read(cx).backend();
        let id = self.id.clone();
        let container = self.store.read(cx).display_name(&id);
        let items: Vec<TransferItem> = planned
            .iter()
            .map(|(source, replace)| {
                let entry = self.source_entry(source);
                TransferItem::new(
                    source.clone(),
                    dir.join(base_name(source)).display().to_string(),
                    Some(*replace),
                )
                // 크기는 받은 뒤 받은 파일에서 정한다(실패하면 비워 둔다).
                .with_dir(entry.map(FileEntry::is_dir))
            })
            .collect();
        let transfers = crate::transfers::Transfers::get(cx);
        let record = transfers.update(cx, |t, cx| {
            t.begin(
                TransferKind::Files,
                TransferDirection::Down,
                container,
                Some(id.clone()),
                items,
                cx,
            )
        });
        // 건너뛴 것은 복사하지 않는다(기록에는 남겼다).
        let sources: Vec<(usize, String, Replace)> = planned
            .into_iter()
            .enumerate()
            .filter(|(_, (_, replace))| *replace != Replace::Skipped)
            .map(|(ix, (source, replace))| (ix, source, replace))
            .collect();
        if sources.is_empty() {
            transfers.update(cx, |t, cx| t.finish(record, cx));
            return;
        }
        let token = transfers.update(cx, |t, _| t.cancel_token(record));
        let total = sources.len();
        self.busy = Some(busy_text(true, 1, total, &base_name(&sources[0].1)));
        self.busy_transfer = Some(record);
        cx.notify();
        let target = dir.display().to_string();
        // 창에 묶이지 않은 작업으로 돌려, 창이나 상세 패널이 닫혀도 기록에는 결과를 남긴다.
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let mut saved = Vec::new();
            let mut failures: Vec<(String, wslc_core::Error)> = Vec::new();
            for (n, (ix, source, replace)) in sources.into_iter().enumerate() {
                let name = base_name(&source);
                if n > 0 {
                    this.update(cx, |this, cx| {
                        this.busy = Some(busy_text(true, n + 1, total, &name));
                        cx.notify();
                    })
                    .ok();
                }
                cx.update(|cx| {
                    transfers.update(cx, |t, cx| {
                        t.set_item(record, ix, Status::Running, None, cx)
                    })
                });
                let path = dir.join(&name);
                let (backend, id, copy_target) = (backend.clone(), id.clone(), target.clone());
                let (size_path, token) = (path.clone(), token.clone());
                let (result, size) = cx
                    .background_executor()
                    .spawn(async move {
                        let result = wslc_core::cancel::scope(&token, || {
                            backend.copy_from_container(&id, &source, &copy_target)
                        });
                        // 취소로 끊긴 새 파일·폴더는 지운다. 있던 것을 덮거나 합치던 중이면 사용자의
                        // 파일이 섞여 있으므로 그대로 둔다.
                        if matches!(result, Err(wslc_core::Error::Cancelled))
                            && replace == Replace::New
                        {
                            remove_partial_download(&size_path);
                        }
                        (result, crate::transfers::file_size(&size_path))
                    })
                    .await;
                let (status, size) = match &result {
                    Ok(()) => (Status::Done, size),
                    Err(e) => (Status::Failed(e.to_string()), None),
                };
                cx.update(|cx| {
                    transfers.update(cx, |t, cx| t.set_item(record, ix, status, size, cx))
                });
                match result {
                    Ok(()) => saved.push(path),
                    Err(wslc_core::Error::Cancelled) => {}
                    Err(err) => failures.push((name, err)),
                }
            }
            cx.update(|cx| transfers.update(cx, |t, cx| t.finish(record, cx)));
            let dir_for_event = dir.clone();
            let cancelled = token.is_cancelled();
            let _ = window_handle.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.busy = None;
                    this.busy_transfer = None;
                    if cancelled {
                        notify_cancelled(window, cx, record);
                    }
                    notify_downloads(window, cx, &saved, failures, &target, record);
                    cx.emit(FilesEvent::Downloaded(dir_for_event));
                    cx.notify();
                })
                .ok();
            });
            // 창이 닫혔어도 칸이 남아 있으면 잠금은 푼다.
            this.update(cx, |this, cx| {
                if this.busy.is_some() {
                    this.busy = None;
                    this.busy_transfer = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 지금 하는 올리기·내려받기를 취소한다. 도는 복사는 끝내고 남은 항목은 보내지 않는다.
    pub fn cancel_transfer(&mut self, cx: &mut Context<Self>) {
        if let Some(record) = self.busy_transfer {
            crate::transfers::Transfers::get(cx).update(cx, |t, cx| t.cancel(record, cx));
            cx.notify();
        }
    }

    /// Windows 파일·폴더들을 지금 폴더 안으로 올린다. 같은 이름이 있으면 먼저 묻는다. 목록을 읽지
    /// 못한 폴더에는 올리지 않는다(무엇을 덮어쓰는지 알 수 없다). 종류가 다른 같은 이름(파일 자리에
    /// 폴더, 폴더 자리에 파일)은 wslc가 있던 것을 지우고 바꾸므로 막는다.
    pub fn upload(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() || self.busy.is_some() {
            return;
        }
        let Listing::Loaded(entries) = &self.listing else {
            return;
        };
        // 드라이브(`D:\`)나 공유 폴더 맨 위는 이름이 없다. 통째로 올리지 않는다.
        if let Some(root) = paths.iter().find(|p| p.file_name().is_none()) {
            let shown = root.display().to_string();
            ui::notify_error(
                window,
                cx,
                tr("올릴 수 없습니다", "Can't upload"),
                &AppError {
                    kind: ErrorKind::Cli,
                    message: tr!(
                        "{shown}은(는) 드라이브나 공유 폴더 맨 위라 통째로 올리지 않습니다. 안의 폴더를 고르세요.",
                        "{shown} is a drive or share root and isn't uploaded whole. Pick folders inside it."
                    )
                    .into(),
                },
            );
            return;
        }
        // 서로 다른 폴더의 같은 이름(탐색기 창 두 개에서 끌어 놓기 등)은 뒤의 것이 앞의 것을 덮으므로
        // 올리지 않는다.
        let names: Vec<String> = paths
            .iter()
            .map(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        if let Some(dup) = names
            .iter()
            .enumerate()
            .find(|(i, n)| names[..*i].contains(n))
            .map(|(_, n)| n.clone())
        {
            ui::notify_error(
                window,
                cx,
                tr("올릴 수 없습니다", "Can't upload"),
                &AppError {
                    kind: ErrorKind::Cli,
                    message: tr!(
                        "이름이 {dup}인 것을 둘 이상 골랐습니다. 같은 폴더에 올리면 서로 덮으므로 하나씩 올리세요.",
                        "More than one item named {dup} was chosen. They would overwrite each other in one folder; upload them one at a time."
                    )
                    .into(),
                },
            );
            return;
        }
        // 겹치는 것을 표로 묻는다. Windows 쪽은 디스크에서, 컨테이너 쪽은 지금 목록에서.
        let mut rows = Vec::new();
        let mut clear = Vec::new();
        for path in &paths {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            match entries.iter().find(|e| e.name == name) {
                Some(entry) => {
                    let windows = local_side(path);
                    let container = remote_side(entry);
                    rows.push(ClashRow {
                        kind: classify(windows.is_dir, container.is_dir),
                        name,
                        windows,
                        container,
                    });
                }
                None => clear.push(path.clone()),
            }
        }
        // 확인한 폴더로 올린다. 묻는 사이에 칸이 다른 폴더로 옮겨도 그 폴더에는 올리지 않는다.
        let target = self.path.clone();
        if rows.is_empty() {
            let planned = paths.into_iter().map(|p| (p, Replace::New)).collect();
            self.start_upload(planned, target, window, cx);
            return;
        }
        // 고른 것은 덮어쓰고(컨테이너 쪽이 폴더면 합쳐짐), 고르지 않은 것은 건너뛴 것으로 남긴다.
        let existing_dirs: Vec<(String, bool)> = rows
            .iter()
            .map(|r| (r.name.clone(), r.container.is_dir))
            .collect();
        let view = cx.entity().downgrade();
        let others = clear.len();
        clash_dialog::open(
            window,
            cx,
            rows,
            others,
            Direction::Upload,
            move |chosen, window, cx| {
                let planned = plan_replace(&paths, &clear, &chosen, &existing_dirs, |p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                });
                view.update(cx, |this, cx| {
                    this.start_upload(planned, target.clone(), window, cx)
                })
                .ok();
            },
        );
    }

    /// 하나씩 올린다. 하나가 실패해도 나머지는 계속하고 모아 알린다. 창이 닫혀도 복사는 끝까지 간다.
    fn start_upload(
        &mut self,
        planned: Vec<(PathBuf, Replace)>,
        dir: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if planned.is_empty() {
            return;
        }
        if self.busy.is_some() {
            notify_busy(window, cx);
            return;
        }
        let name_of = |p: &PathBuf| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let id = self.id.clone();
        let container = self.store.read(cx).display_name(&id);
        let items: Vec<TransferItem> = planned
            .iter()
            .map(|(path, replace)| {
                // 종류·크기는 뒤에서 채운다(끊긴 네트워크 드라이브에서 화면이 멈추지 않게).
                TransferItem::new(
                    path.display().to_string(),
                    files::join(&dir, &name_of(path)),
                    Some(*replace),
                )
            })
            .collect();
        let all_paths: Vec<PathBuf> = planned.iter().map(|(p, _)| p.clone()).collect();
        let transfers = crate::transfers::Transfers::get(cx);
        let record = transfers.update(cx, |t, cx| {
            t.begin(
                TransferKind::Files,
                TransferDirection::Up,
                container,
                Some(id.clone()),
                items,
                cx,
            )
        });
        // 건너뛴 것은 보내지 않는다(기록에는 남겼다).
        let paths: Vec<(usize, PathBuf)> = planned
            .into_iter()
            .enumerate()
            .filter(|(_, (_, replace))| *replace != Replace::Skipped)
            .map(|(ix, (path, _))| (ix, path))
            .collect();
        if paths.is_empty() {
            transfers.update(cx, |t, cx| t.finish(record, cx));
            return;
        }
        let token = transfers.update(cx, |t, _| t.cancel_token(record));
        let total = paths.len();
        self.busy = Some(busy_text(false, 1, total, &name_of(&paths[0].1)));
        self.busy_transfer = Some(record);
        cx.notify();
        let backend = self.store.read(cx).backend();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            // 보낼 파일의 종류·크기(건너뛴 것 포함).
            let infos = cx
                .background_executor()
                .spawn(async move {
                    all_paths
                        .iter()
                        .map(|p| {
                            let meta = std::fs::metadata(p).ok();
                            let is_dir = meta.as_ref().map(|m| m.is_dir());
                            (is_dir, meta.filter(|m| m.is_file()).map(|m| m.len()))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            cx.update(|cx| {
                transfers.update(cx, |t, cx| {
                    for (ix, (is_dir, size)) in infos.into_iter().enumerate() {
                        t.update_item(
                            record,
                            ix,
                            |item| {
                                item.is_dir = is_dir;
                                item.size = size;
                            },
                            cx,
                        );
                    }
                })
            });
            let mut done = 0;
            let mut failures: Vec<(String, wslc_core::Error)> = Vec::new();
            for (n, (ix, path)) in paths.into_iter().enumerate() {
                let name = name_of(&path);
                if n > 0 {
                    this.update(cx, |this, cx| {
                        this.busy = Some(busy_text(false, n + 1, total, &name));
                        cx.notify();
                    })
                    .ok();
                }
                cx.update(|cx| {
                    transfers.update(cx, |t, cx| {
                        t.set_item(record, ix, Status::Running, None, cx)
                    })
                });
                let (backend, id, target) = (backend.clone(), id.clone(), dir.clone());
                let token = token.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        wslc_core::cancel::scope(&token, || {
                            backend.copy_to_container(&path.display().to_string(), &id, &target)
                        })
                    })
                    .await;
                let status = match &result {
                    Ok(()) => Status::Done,
                    Err(e) => Status::Failed(e.to_string()),
                };
                cx.update(|cx| {
                    transfers.update(cx, |t, cx| t.set_item(record, ix, status, None, cx))
                });
                match result {
                    Ok(()) => done += 1,
                    Err(wslc_core::Error::Cancelled) => {}
                    Err(err) => failures.push((name, err)),
                }
            }
            cx.update(|cx| transfers.update(cx, |t, cx| t.finish(record, cx)));
            let cancelled = token.is_cancelled();
            let _ = window_handle.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.busy = None;
                    this.busy_transfer = None;
                    if cancelled {
                        notify_cancelled(window, cx, record);
                    }
                    if done > 0 {
                        ui::notify_success(
                            window,
                            cx,
                            tr!(
                                "{done}개를 {dir}에 올렸습니다.",
                                "Uploaded {done} to {dir}."
                            ),
                        );
                    }
                    let count = failures.len();
                    if let Some((name, err)) = failures.into_iter().next() {
                        let title = if count == 1 {
                            tr!("{name}을(를) 올리지 못했습니다", "Couldn't upload {name}")
                        } else {
                            tr!(
                                "{count}개를 올리지 못했습니다(처음: {name})",
                                "Couldn't upload {count} items (first: {name})"
                            )
                        };
                        ui::notify_transfer_error(window, cx, title, &err.into(), record);
                    }
                })
                .ok();
            });
            this.update(cx, |this, cx| {
                this.busy = None;
                this.busy_transfer = None;
                // 같은 폴더를 보고 있으면 목록을 새로 읽는다.
                if this.path == dir {
                    this.load(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn render_rows(
        &mut self,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Listing::Loaded(entries) = &self.listing else {
            return Vec::new();
        };
        let cursor = self
            .selection
            .cursor()
            .filter(|_| self.focus.is_focused(window));
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let busy = self.busy.is_some();
        // 고른 행을 끌면 고른 것 모두, 아니면 그 행 하나를 끈다.
        let selected_sources: Vec<String> = entries
            .iter()
            .filter(|e| self.selection.contains(&e.name) && self.can_download(e))
            .map(|e| files::join(&self.path, &e.name))
            .collect();
        range
            .filter_map(|ix| Some((ix, entries.get(ix)?.clone(), self.labels.get(ix)?.clone())))
            .map(|(ix, entry, (detail, time))| {
                let downloadable = self.can_download(&entry);
                let selected = self.selection.contains(&entry.name);
                let is_dir = entry.is_dir();
                let row = div()
                    .id(file_row_id(&entry.name))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(ROW_HEIGHT))
                    .px_1()
                    .rounded_sm()
                    // 목록에 초점이 있으면 지금 행(Enter가 여는 행, Shift 범위가 움직이는 끝)을 테두리로.
                    .border_1()
                    .border_color(if cursor == Some(ix) {
                        theme.ring
                    } else {
                        transparent_black()
                    })
                    .when(selected, |d| d.bg(theme.list_active))
                    .when(!selected, |d| d.hover(|s| s.bg(theme.list_hover)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.click_row(ix, event, window, cx)
                    }))
                    .child(
                        style::icon(entry_icon(&entry))
                            .small()
                            .text_color(if is_dir { theme.primary } else { muted }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(entry.name.clone()),
                    )
                    .child(
                        // 파일 크기는 오른쪽 정렬로 자릿수를 맞춘다. 링크 대상(→ …)은 왼쪽 정렬.
                        div()
                            .w(px(120.))
                            .flex_shrink_0()
                            .pr_4()
                            .when(matches!(entry.kind, FileKind::File), |d| d.text_right())
                            .truncate()
                            .text_xs()
                            .text_color(muted)
                            .child(detail),
                    )
                    .child(
                        div()
                            .w(px(110.))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(muted)
                            .child(time),
                    );
                // 끌기: 고른 행이면 고른 것 모두, 아니면 그 행 하나.
                let row = if downloadable && !busy {
                    let sources = if selected {
                        selected_sources.clone()
                    } else {
                        vec![files::join(&self.path, &entry.name)]
                    };
                    let names: Vec<String> = sources.iter().map(|s| base_name(s)).collect();
                    row.on_drag(RemoteDrag { sources }, move |_, _, _, cx| {
                        let label = drag_label(&names);
                        cx.new(|_| DragLabel(label))
                    })
                } else {
                    row
                };
                row.test_support().into_any_element()
            })
            .collect()
    }
}

/// 경로의 마지막 이름.
fn base_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or_default().to_string()
}

fn busy_text(download: bool, n: usize, total: usize, name: &str) -> SharedString {
    match (download, total) {
        (true, 1) => tr!("{name} 내려받는 중…", "Downloading {name}…"),
        (true, _) => tr!(
            "내려받는 중({n}/{total}): {name}",
            "Downloading ({n}/{total}): {name}"
        ),
        (false, 1) => tr!("{name} 올리는 중…", "Uploading {name}…"),
        (false, _) => tr!(
            "올리는 중({n}/{total}): {name}",
            "Uploading ({n}/{total}): {name}"
        ),
    }
    .into()
}

/// 확인하는 사이에 다른 전송이 시작돼 이번 것을 하지 않았다고 알린다.
fn notify_busy(window: &mut Window, cx: &mut App) {
    ui::notify_error(
        window,
        cx,
        tr("보내지 않았습니다", "Nothing was sent"),
        &AppError {
            kind: ErrorKind::Cli,
            message: tr(
                "다른 전송이 진행 중입니다. 끝난 뒤 다시 하세요.",
                "Another transfer is in progress. Try again when it finishes.",
            )
            .into(),
        },
    );
}

/// 겹침 확인 결과로 항목마다 덮어쓰기를 정한다(원래 순서). 겹치지 않은 것은 새로, 고른 것은 받는 쪽이
/// 폴더면 합침·파일이면 덮어씀, 고르지 않은 것은 건너뜀.
fn plan_replace<T: Clone + PartialEq>(
    items: &[T],
    clear: &[T],
    chosen: &[String],
    existing_dirs: &[(String, bool)],
    name: impl Fn(&T) -> String,
) -> Vec<(T, Replace)> {
    items
        .iter()
        .map(|item| {
            let n = name(item);
            let replace = if clear.contains(item) {
                Replace::New
            } else if chosen.contains(&n) {
                match existing_dirs.iter().find(|(name, _)| *name == n) {
                    Some((_, true)) => Replace::Merged,
                    _ => Replace::Overwrote,
                }
            } else {
                Replace::Skipped
            };
            (item.clone(), replace)
        })
        .collect()
}

/// Windows 쪽 항목의 정보(링크·정션은 따라간다).
fn local_side(path: &std::path::Path) -> Side {
    match std::fs::metadata(path) {
        Ok(m) => Side {
            is_dir: m.is_dir(),
            size: if m.is_dir() { 0 } else { m.len() },
            modified: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64),
        },
        Err(_) => Side::default(),
    }
}

/// 컨테이너 쪽 항목의 정보(폴더를 가리키는 링크는 폴더로).
fn remote_side(entry: &FileEntry) -> Side {
    Side {
        is_dir: entry.is_dir(),
        size: entry.size,
        modified: Some(entry.modified),
    }
}
/// 내려받기 결과 알림. 하나라도 저장했으면 "폴더 열기"가 있는 성공 알림, 실패는 따로 모아 알린다.
/// 내려받다 취소로 끊긴 것(새로 만들던 파일·폴더)을 지운다. 뒤에서 부른다.
fn remove_partial_download(path: &std::path::Path) {
    let removed = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(_) => return,
    };
    if let Err(err) = removed {
        // 경로는 진단 로그에 남기지 않는다(사용자 이름이 들어간다).
        wslc_core::diag::warn(&format!("취소한 내려받기를 지우지 못함: {err}"));
    }
}

/// 전송을 취소했다는 알림. 기록에서 남은 것을 볼 수 있다.
fn notify_cancelled(window: &mut Window, cx: &mut App, record: u64) {
    ui::notify_transfer_info(
        window,
        cx,
        tr(
            "전송을 취소했습니다. 끝난 것은 그대로 두었습니다.",
            "Transfer cancelled. Items already finished were kept.",
        ),
        record,
    );
}

fn notify_downloads(
    window: &mut Window,
    cx: &mut App,
    saved: &[PathBuf],
    failures: Vec<(String, wslc_core::Error)>,
    target: &str,
    record: u64,
) {
    match saved {
        [] => {}
        [one] => {
            let name = one
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui::notify_saved(
                window,
                cx,
                tr!(
                    "{name}을(를) {target}에 저장했습니다.",
                    "Saved {name} to {target}."
                ),
                one.clone(),
                Some(record),
            );
        }
        many @ [first, ..] => {
            let n = many.len();
            ui::notify_saved(
                window,
                cx,
                tr!(
                    "{n}개를 {target}에 저장했습니다.",
                    "Saved {n} items to {target}."
                ),
                first.clone(),
                Some(record),
            );
        }
    }
    let count = failures.len();
    if let Some((name, err)) = failures.into_iter().next() {
        let title = if count == 1 {
            tr!(
                "{name}을(를) 내려받지 못했습니다",
                "Couldn't download {name}"
            )
        } else {
            tr!(
                "{count}개를 내려받지 못했습니다(처음: {name})",
                "Couldn't download {count} items (first: {name})"
            )
        };
        ui::notify_transfer_error(window, cx, title, &err.into(), record);
    }
}

/// 행에 보일 (크기 또는 링크 대상, 수정 시각).
fn labels_for(entry: &FileEntry) -> (SharedString, SharedString) {
    let detail = match &entry.kind {
        FileKind::Dir | FileKind::Other => String::new(),
        FileKind::Link { target, .. } => format!("→ {target}"),
        FileKind::File => format_bytes(entry.size),
    };
    (
        detail.into(),
        files::format_local_time(entry.modified).into(),
    )
}

fn entry_icon(entry: &FileEntry) -> IconName {
    match entry.kind {
        FileKind::Dir => IconName::Folder,
        FileKind::Link { .. } => IconName::Link,
        _ => IconName::File,
    }
}

impl Render for FilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let busy = self.busy.is_some();
        let at_root = self.path == "/";

        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                style::tool_button(
                    FILES_UP_ID,
                    IconName::CornerLeftUp,
                    tr("위 폴더", "Up one folder"),
                )
                .small()
                .disabled(at_root || !self.running)
                .on_click(cx.listener(|this, _, _, cx| this.go_up(cx))),
            )
            .child(div().flex_1().min_w_0().flex().child(self.path_bar.clone()))
            .child(
                style::tool_button(
                    FILES_REFRESH_ID,
                    IconName::RefreshCw,
                    tr("새로 고침", "Refresh"),
                )
                .small()
                .disabled(!self.running)
                .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            );

        let message = |text: SharedString, color: Hsla| {
            div()
                .id(FILES_MESSAGE_ID)
                .py_4()
                .text_sm()
                .text_color(color)
                .child(text)
                .test_support()
                .into_any_element()
        };
        let body = match &self.listing {
            Listing::NotRunning => message(
                tr(
                    "컨테이너가 실행 중일 때만 파일을 둘러볼 수 있습니다.",
                    "Files can be browsed only while the container is running.",
                )
                .into(),
                muted,
            ),
            Listing::Loading => message(tr("불러오는 중…", "Loading…").into(), muted),
            Listing::Failed(err) => message(
                tr!(
                    "이 폴더를 읽지 못했습니다: {}",
                    "Couldn't read this folder: {}",
                    err.message
                )
                .into(),
                theme.danger,
            ),
            Listing::Loaded(entries) if entries.is_empty() => {
                message(tr("빈 폴더입니다.", "This folder is empty.").into(), muted)
            }
            Listing::Loaded(entries) => uniform_list(
                FILES_LIST_ID,
                entries.len(),
                cx.processor(Self::render_rows),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .p(px(2.))
            .text_sm()
            .into_any_element(),
        };

        // 목록 자리는 놓을 곳: 탐색기의 파일이나 왼쪽 칸에서 끈 항목을 놓으면 올린다.
        let can_drop = self.is_loaded() && !busy;
        let accent = theme.primary;
        let focused = self.focus.is_focused(window);
        let drop_zone = div()
            .id(FILES_DROP_ID)
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex_1()
            .min_h_0()
            .rounded_md()
            .border_1()
            // 목록에 키보드 초점이 있으면 테두리로 보인다.
            .border_color(if focused {
                theme.ring
            } else {
                transparent_black()
            })
            .child(body)
            .when(can_drop, |d| {
                d.drag_over::<ExternalPaths>(move |s, _, _, _| {
                    s.border_color(accent).bg(accent.opacity(0.06))
                })
                .drag_over::<LocalDrag>(move |s, _, _, _| {
                    s.border_color(accent).bg(accent.opacity(0.06))
                })
                .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                    this.upload(paths.paths().to_vec(), window, cx)
                }))
                .on_drop(cx.listener(|this, drag: &LocalDrag, window, cx| {
                    this.upload(drag.paths.clone(), window, cx)
                }))
            })
            .test_support();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .size_full()
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(muted)
                    .child(div().flex_1().min_w_0().child(tr("이름", "Name")))
                    .child(
                        div()
                            .w(px(90.))
                            .flex_shrink_0()
                            .pr_4()
                            .text_right()
                            .child(tr("크기", "Size")),
                    )
                    .child(
                        div()
                            .w(px(110.))
                            .flex_shrink_0()
                            .child(tr("수정 시각", "Modified")),
                    ),
            )
            .child(drop_zone)
    }
}

#[cfg(test)]
mod plan_tests {
    use super::plan_replace;
    use wslc_core::transfers::Replace;

    #[test]
    fn replace_follows_the_clash_choice() {
        let items = ["a", "b", "c", "d"].map(String::from);
        let clear = ["a".to_string()];
        let chosen = ["b".to_string(), "c".to_string()];
        let existing = [
            ("b".to_string(), false),
            ("c".to_string(), true),
            ("d".to_string(), false),
        ];
        let planned = plan_replace(&items, &clear, &chosen, &existing, |s| s.clone());
        let replaces: Vec<Replace> = planned.into_iter().map(|(_, r)| r).collect();
        assert_eq!(
            replaces,
            [
                Replace::New,
                Replace::Overwrote,
                Replace::Merged,
                Replace::Skipped
            ]
        );
    }
}
