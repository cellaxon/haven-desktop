//! 파일 전송 창: 왼쪽은 Windows 폴더, 오른쪽은 컨테이너 폴더(FTP 프로그램처럼).
//!
//! - 칸마다 눌러 고르고(Ctrl·Shift로 여러 개), 두 번 눌러 폴더에 들어간다.
//! - 가운데 버튼이나 끌어다 놓기로 주고받는다. 오른쪽으로 보내면 지금 컨테이너 폴더 안으로 올리고,
//!   왼쪽으로 보내면 지금 Windows 폴더 안으로 내려받는다. 탐색기에서 오른쪽 칸에 놓아도 올린다.
//! - 실제 복사·덮어쓰기 확인·파일 전송 기록은 컨테이너 칸(`FilesView`)이 맡는다.
//! - 컨테이너마다 창은 하나다. 다시 열면 있던 창을 앞으로 가져온다.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::{button::Button, ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::files;
use wslc_core::i18n::tr;
use wslc_core::{format_bytes, tr};

use crate::container_files::{
    drag_label, DragLabel, FilesEvent, FilesView, LocalDrag, RemoteDrag, ROW_HEIGHT,
};
use crate::local_files::{self, LocalEntry};
use crate::path_bar::{self, Navigate, PathBar};
use crate::selection::{ListKey, Pending, Pick, Selection};
use crate::store::Store;
use crate::style;

pub const TRANSFER_ID: &str = "transfer";
pub const TRANSFER_CANCEL_ID: &str = "transfer-cancel";
pub const TRANSFER_UPLOAD_ID: &str = "transfer-upload";
pub const TRANSFER_DOWNLOAD_ID: &str = "transfer-download";
pub const LOCAL_UP_ID: &str = "local-up";
pub const LOCAL_PATH_ID: &str = "local-path";
pub const LOCAL_REFRESH_ID: &str = "local-refresh";
pub const LOCAL_EXPLORER_ID: &str = "local-explorer";
pub const LOCAL_LIST_ID: &str = "local-list";
pub const LOCAL_MESSAGE_ID: &str = "local-message";
pub const LOCAL_DROP_ID: &str = "local-drop";

pub fn local_row_id(name: &str) -> ElementId {
    SharedString::from(format!("local-row-{name}")).into()
}

/// 열린 전송 창(컨테이너 ID별)과 마지막으로 본 Windows 폴더(다음 창이 거기서 시작한다).
#[derive(Default)]
struct TransferWindows {
    open: HashMap<String, (AnyWindowHandle, WeakEntity<TransferView>)>,
    /// 여는 중인 창과, 열린 뒤 골라 둘 것. 그사이 다시 열어도 창을 더 띄우지 않는다.
    opening: HashMap<String, Option<Prepared>>,
    last_dir: Option<Option<PathBuf>>,
}
impl Global for TransferWindows {}

/// 컨테이너의 전송 창을 연다. 이미 열려 있으면 앞으로 가져온다.
pub fn open(store: Entity<Store>, id: String, window: &mut Window, cx: &mut App) {
    open_with(store, id, None, window, cx);
}

fn open_with(
    store: Entity<Store>,
    id: String,
    prepared: Option<Prepared>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some((handle, view)) = cx
        .try_global::<TransferWindows>()
        .and_then(|w| w.open.get(&id).cloned())
    {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            if let (Some(prepared), Some(view)) = (prepared, view.upgrade()) {
                prepare(&store, prepared, handle, &view, cx);
            }
            return;
        }
    }
    // 닫힌 창은 목록에서 뺀다.
    let open: Vec<(String, AnyWindowHandle)> = cx
        .try_global::<TransferWindows>()
        .map(|w| w.open.iter().map(|(k, (h, _))| (k.clone(), *h)).collect())
        .unwrap_or_default();
    for (key, handle) in open {
        if handle.update(cx, |_, _, _| ()).is_err() {
            cx.default_global::<TransferWindows>().open.remove(&key);
        }
    }
    let opening = &mut cx.default_global::<TransferWindows>().opening;
    if let Some(waiting) = opening.get_mut(&id) {
        if prepared.is_some() {
            *waiting = prepared;
        }
        return;
    }
    opening.insert(id.clone(), prepared);
    let name = store.read(cx).display_name(&id);
    let title = tr!("{name} — 파일 전송", "{name} — File transfer");
    let bounds = Bounds::centered(None, size(px(1180.), px(720.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(760.), px(360.))),
        ..Default::default()
    };
    let start = cx
        .try_global::<TransferWindows>()
        .and_then(|w| w.last_dir.clone())
        .unwrap_or_else(local_files::default_dir);
    let view_id = id.clone();
    let view_store = store.clone();
    let opened = crate::window_frame::open(title, options, cx, move |window, cx| {
        cx.new(|cx| TransferView::new(view_store, view_id, start, window, cx))
    });
    let from = window.window_handle();
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            let windows = cx.default_global::<TransferWindows>();
            let prepared = windows.opening.remove(&id).flatten();
            match opened {
                Ok((handle, view)) => {
                    windows.open.insert(id, (handle, view.downgrade()));
                    if let Some(prepared) = prepared {
                        prepare(&store, prepared, handle, &view, cx);
                    }
                }
                Err(err) => {
                    from.update(cx, |_, window, cx| {
                        crate::ui::notify_error(
                            window,
                            cx,
                            tr!(
                                "{name}의 전송 창을 열지 못했습니다",
                                "Couldn't open the transfer window for {name}"
                            ),
                            &crate::store::AppError {
                                kind: wslc_core::ErrorKind::Cli,
                                message: err.to_string().into(),
                            },
                        )
                    })
                    .ok();
                }
            }
        });
    })
    .detach();
}

/// 다시 하기로 전송 창에 미리 골라 둘 것.
pub struct Prepared {
    /// 컨테이너 ID.
    pub id: String,
    pub local_dir: PathBuf,
    pub remote_dir: String,
    pub upload: bool,
    /// 보낼 쪽(올리기면 Windows, 받기면 컨테이너) 폴더에서 고를 이름들.
    pub names: Vec<String>,
    /// 고르지 못한 실패 수(다른 폴더의 것, 기록에 이름이 남지 않은 것).
    pub left_out: usize,
}

/// 다시 하기: 전송 창을 열어(있으면 앞으로) 양쪽 폴더로 옮기고, 보낼 쪽에서 이름들을 골라 둔다.
/// 보내기는 사용자가 누른다(그사이 바뀐 것을 보고, 겹치는 이름은 평소처럼 묻는다).
pub fn open_prepared(store: Entity<Store>, prepared: Prepared, window: &mut Window, cx: &mut App) {
    open_with(store, prepared.id.clone(), Some(prepared), window, cx);
}

/// 열린 전송 창을 양쪽 폴더로 옮기고 이름들을 골라 둔 뒤, 무엇을 골랐는지 알린다.
fn prepare(
    store: &Entity<Store>,
    prepared: Prepared,
    handle: AnyWindowHandle,
    view: &Entity<TransferView>,
    cx: &mut App,
) {
    use gpui_kit::component::WindowExt as _;
    let Prepared {
        id,
        local_dir,
        remote_dir,
        upload,
        names,
        left_out,
    } = prepared;
    let running = store.read(cx).container(&id).is_some_and(|c| c.can_exec());
    let (local, remote) = {
        let v = view.read(cx);
        (v.local.clone(), v.remote.clone())
    };
    let count = names.len();
    let (local_names, remote_names) = if upload {
        (names, Vec::new())
    } else {
        (Vec::new(), names)
    };
    local.update(cx, |l, cx| l.show(local_dir, local_names, cx));
    remote.update(cx, |r, cx| r.show(remote_dir, remote_names, cx));
    // 고른 이름은 목록을 읽은 뒤 그사이 없어진 것이 빠지므로 "골라 둡니다"라고 쓴다.
    let mut message = match (upload, running) {
        (true, true) => tr!(
            "다시 올릴 {count}개를 왼쪽에 골라 둡니다(그사이 없어진 것은 빠집니다). 확인하고 \"올리기\"를 누르세요.",
            "Selecting {count} item(s) to upload again on the left (any that are gone are left out). Check them and press Upload."
        ),
        (true, false) => tr!(
            "다시 올릴 {count}개를 왼쪽에 골라 둡니다. 컨테이너를 시작한 뒤 \"올리기\"를 누르세요.",
            "Selecting {count} item(s) to upload again on the left. Start the container, then press Upload."
        ),
        (false, true) => tr!(
            "다시 받을 {count}개를 오른쪽에 골라 둡니다(그사이 없어진 것은 빠집니다). 확인하고 \"내려받기\"를 누르세요.",
            "Selecting {count} item(s) to download again on the right (any that are gone are left out). Check them and press Download."
        ),
        (false, false) => tr!(
            "컨테이너를 시작하면 다시 받을 {count}개를 오른쪽에 골라 둡니다.",
            "Start the container and {count} item(s) to download again are selected on the right."
        ),
    };
    if left_out > 0 {
        message.push(' ');
        message.push_str(&tr!(
            "다른 폴더에 있었거나 기록에 이름이 남지 않은 {left_out}개는 직접 고르세요.",
            "Pick the other {left_out} yourself: they were in another folder or their names weren't kept in the log."
        ));
    }
    handle
        .update(cx, |_, window, cx| {
            window.push_notification(
                gpui_kit::component::notification::Notification::info(message)
                    .title(tr("다시 시도", "Try again")),
                cx,
            )
        })
        .ok();
}

/// 그 컨테이너의 열린 파일 창(테스트용).
#[cfg(test)]
pub fn open_view(id: &str, cx: &App) -> Option<(AnyWindowHandle, Entity<TransferView>)> {
    let (handle, view) = cx.try_global::<TransferWindows>()?.open.get(id)?;
    Some((*handle, view.upgrade()?))
}

/// Windows 칸의 목록 상태.
#[derive(Debug, Clone, PartialEq)]
pub enum LocalListing {
    Loading,
    Loaded(Vec<LocalEntry>),
    Failed(String),
}

/// Windows 칸이 알리는 일: 컨테이너 칸에서 끈 항목을 놓았다.
pub struct DropRemote(pub Vec<String>);

/// 왼쪽 칸: Windows 폴더.
pub struct LocalPane {
    /// 지금 폴더. `None`은 내 PC(드라이브 목록).
    pub dir: Option<PathBuf>,
    loaded_dir: Option<Option<PathBuf>>,
    path_bar: Entity<PathBar>,
    pub listing: LocalListing,
    labels: Vec<(SharedString, SharedString)>,
    pub selection: Selection,
    /// 그 폴더를 읽으면 고를 이름들(다시 하기).
    pending: Pending<Option<PathBuf>>,
    /// 놓기를 받을 수 있는가(컨테이너 칸이 바쁘지 않을 때). 전송 창이 맞춘다.
    accept_drop: bool,
    /// 목록의 키보드 초점(행을 누르거나 Tab으로).
    pub(crate) focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _load: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DropRemote> for LocalPane {}

impl LocalPane {
    pub fn new(dir: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let path_bar = cx.new(|cx| {
            PathBar::new(
                LOCAL_PATH_ID,
                tr("Windows 폴더 경로", "Windows folder path"),
                window,
                cx,
            )
        });
        let subscriptions = vec![cx.subscribe_in(
            &path_bar,
            window,
            |this, _, event: &Navigate, window, cx| match local_files::parse_input(&event.0) {
                Ok(dir) => this.navigate(dir, cx),
                Err(()) => {
                    let text = event.0.clone();
                    crate::ui::notify_error(
                        window,
                        cx,
                        tr("폴더로 옮기지 못했습니다", "Couldn't go to that folder"),
                        &crate::store::AppError {
                            kind: wslc_core::ErrorKind::Cli,
                            message: tr!(
                                "{text}: C:\\로 시작하는 전체 경로를 쓰세요.",
                                "{text}: enter a full path, such as one starting with C:\\."
                            )
                            .into(),
                        },
                    );
                }
            },
        )];
        let mut this = Self {
            dir,
            loaded_dir: None,
            path_bar,
            listing: LocalListing::Loading,
            labels: Vec::new(),
            selection: Selection::default(),
            pending: Pending::default(),
            accept_drop: true,
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            _load: None,
            _subscriptions: subscriptions,
        };
        this.load(cx);
        this
    }

    pub fn navigate(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        self.dir = dir;
        self.load(cx);
    }

    /// 이 폴더로 옮기고, 읽고 나면 `names`를 골라 둔다(없어진 이름은 빠진다).
    pub fn show(&mut self, dir: PathBuf, names: Vec<String>, cx: &mut Context<Self>) {
        self.navigate(Some(dir), cx);
        self.pending.set(self.dir.clone(), names);
    }

    /// 탐색기에서 끌어 놓은 것을 연다: 폴더면 그 폴더로, 파일이면 들어 있는 폴더로 가서 고른다.
    /// 복사는 하지 않는다(Windows 폴더끼리의 복사는 탐색기가 한다).
    pub fn open_dropped(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let Some(first) = paths.first().cloned() else {
            return;
        };
        let paths = paths.to_vec();
        // 끊긴 네트워크 드라이브에서 화면이 멈추지 않게 폴더인지는 뒤에서 본다.
        cx.spawn(async move |this, cx| {
            let check = first.clone();
            let is_dir = cx
                .background_executor()
                .spawn(async move { check.is_dir() })
                .await;
            this.update(cx, |this, cx| {
                if is_dir {
                    this.navigate(Some(first), cx);
                    return;
                }
                let Some(dir) = first.parent().map(PathBuf::from) else {
                    return;
                };
                let names = paths
                    .iter()
                    .filter(|p| p.parent() == Some(dir.as_path()))
                    .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect();
                this.show(dir, names, cx);
            })
            .ok();
        })
        .detach();
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.sync_bar(cx);
        let same_folder = self.loaded_dir.as_ref() == Some(&self.dir)
            && matches!(self.listing, LocalListing::Loaded(_));
        if !same_folder {
            self.labels.clear();
            self.selection.clear();
            self.listing = LocalListing::Loading;
        }
        cx.notify();
        let dir = self.dir.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let read_dir = dir.clone();
            // 네트워크 드라이브는 몇 초씩 걸릴 수 있어 뒤에서 읽는다.
            let result = cx
                .background_executor()
                .spawn(async move {
                    match &read_dir {
                        None => Ok(local_files::drives()),
                        Some(path) => local_files::list(path),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(entries) => {
                        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
                        this.pending.apply(&dir, &mut this.selection);
                        this.selection.retain(&names);
                        this.labels = entries.iter().map(local_labels).collect();
                        this.listing = LocalListing::Loaded(entries);
                        // 읽은 폴더만 다음 창의 시작 폴더로 기억한다.
                        cx.default_global::<TransferWindows>().last_dir = Some(dir.clone());
                    }
                    Err(err) => {
                        this.pending.clear();
                        this.selection.clear();
                        this.listing = LocalListing::Failed(err.to_string());
                    }
                }
                if !same_folder {
                    crate::selection::scroll_after_load(&this.scroll, &this.selection);
                }
                this.loaded_dir = Some(dir);
                cx.notify();
            })
            .ok();
        }));
    }

    /// 지금 폴더가 내려받을 곳이 될 수 있는가(목록을 읽은 실제 폴더).
    pub fn target_dir(&self) -> Option<PathBuf> {
        match (&self.dir, &self.listing) {
            (Some(dir), LocalListing::Loaded(_)) => Some(dir.clone()),
            _ => None,
        }
    }

    /// 고른 항목들의 경로(목록 순서). 드라이브는 올리지 않는다.
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        let LocalListing::Loaded(entries) = &self.listing else {
            return Vec::new();
        };
        entries
            .iter()
            .filter(|e| !e.is_drive && !e.unreadable && self.selection.contains(&e.name))
            .map(|e| e.path.clone())
            .collect()
    }

    /// 경로 막대를 지금 폴더에 맞춘다.
    fn sync_bar(&self, cx: &mut Context<Self>) {
        let text = self
            .dir
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        let segments = path_bar::local_segments(self.dir.as_deref(), tr("내 PC", "This PC"));
        self.path_bar
            .update(cx, |bar, cx| bar.set(text, segments, cx));
    }

    #[cfg(test)]
    pub fn path_bar(&self) -> Entity<PathBar> {
        self.path_bar.clone()
    }

    /// 위 폴더로. 떠나온 폴더를 골라 두어 키보드로 이어 갈 수 있게 한다.
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        let up = local_files::parent(&dir);
        // 드라이브 맨 위에서 올라가면 내 PC 목록에서 그 드라이브(`C:\`)를 고른다.
        let came_from = match &up {
            Some(_) => dir.file_name().map(|n| n.to_string_lossy().into_owned()),
            None => Some(dir.to_string_lossy().to_uppercase()),
        };
        self.navigate(up, cx);
        if let Some(name) = came_from {
            self.pending.set(self.dir.clone(), vec![name]);
        }
    }

    /// 행을 연다(두 번 누르기·Enter): 폴더는 들어가고 파일은 연결된 프로그램으로.
    fn open_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let LocalListing::Loaded(entries) = &self.listing else {
            return;
        };
        let Some(entry) = entries.get(ix).cloned() else {
            return;
        };
        if entry.unreadable {
            return;
        }
        if entry.is_dir {
            self.navigate(Some(entry.path), cx);
        } else {
            // 탐색기에서 두 번 누른 것처럼 연결된 프로그램으로 연다.
            cx.open_with_system(&entry.path);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // 목록 자체에 초점이 있을 때만(경로 칸에서 Backspace를 누르면 글자를 지우게).
        if !self.focus.is_focused(window) {
            return;
        }
        let names: Vec<&str> = match &self.listing {
            LocalListing::Loaded(entries) => entries.iter().map(|e| e.name.as_str()).collect(),
            _ => Vec::new(),
        };
        let Some(action) = self.selection.key(&event.keystroke, &names) else {
            return;
        };
        match action {
            ListKey::Moved(ix) => self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest),
            ListKey::All => {}
            // 누르고 있으면 반복해 오는 Enter·F5는 처음 한 번만(파일이 여러 번 열리지 않게).
            ListKey::Open(_) | ListKey::Refresh if event.is_held => {}
            ListKey::Open(ix) => self.open_row(ix, cx),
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
        if event.click_count() >= 2 {
            self.open_row(ix, cx);
            return;
        }
        let LocalListing::Loaded(entries) = &self.listing else {
            return;
        };
        if ix >= entries.len() {
            return;
        }
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        self.selection
            .click(ix, &names, Pick::from_modifiers(&event.modifiers(), cx));
        cx.notify();
    }

    fn render_rows(
        &mut self,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let LocalListing::Loaded(entries) = &self.listing else {
            return Vec::new();
        };
        let cursor = self
            .selection
            .cursor()
            .filter(|_| self.focus.is_focused(window));
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let selected_paths = self.selected_paths();
        range
            .filter_map(|ix| Some((ix, entries.get(ix)?.clone(), self.labels.get(ix)?.clone())))
            .map(|(ix, entry, (detail, time))| {
                let selected = self.selection.contains(&entry.name);
                let icon = if entry.is_drive {
                    IconName::HardDrive
                } else if entry.is_dir {
                    IconName::Folder
                } else {
                    IconName::File
                };
                let row = div()
                    .id(local_row_id(&entry.name))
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
                    .cursor_pointer()
                    .when(selected, |d| d.bg(theme.list_active))
                    .when(!selected, |d| d.hover(|s| s.bg(theme.list_hover)))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.click_row(ix, event, window, cx)
                    }))
                    .child(style::icon(icon).small().text_color(if entry.is_dir {
                        theme.primary
                    } else {
                        muted
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(entry.name.clone()),
                    )
                    .child(
                        // 크기는 오른쪽 정렬로 자릿수를 맞춘다(탐색기처럼).
                        div()
                            .w(px(90.))
                            .flex_shrink_0()
                            .pr_4()
                            .text_right()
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
                let row = if entry.is_drive || entry.unreadable {
                    row.when(entry.unreadable, |d| d.opacity(0.5))
                } else {
                    let paths = if selected {
                        selected_paths.clone()
                    } else {
                        vec![entry.path.clone()]
                    };
                    let names: Vec<String> = paths
                        .iter()
                        .filter_map(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .collect();
                    row.on_drag(LocalDrag { paths }, move |_, _, _, cx| {
                        let label = drag_label(&names);
                        cx.new(|_| DragLabel(label))
                    })
                };
                row.test_support().into_any_element()
            })
            .collect()
    }
}

fn local_labels(entry: &LocalEntry) -> (SharedString, SharedString) {
    let detail = if entry.is_dir {
        String::new()
    } else {
        format_bytes(entry.size)
    };
    let time = entry
        .modified
        .map(files::format_local_time)
        .unwrap_or_default();
    (detail.into(), time.into())
}

impl Render for LocalPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                style::tool_button(
                    LOCAL_UP_ID,
                    IconName::CornerLeftUp,
                    tr("위 폴더", "Up one folder"),
                )
                .small()
                .disabled(self.dir.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.go_up(cx))),
            )
            .child(div().flex_1().min_w_0().flex().child(self.path_bar.clone()))
            .child(
                style::tool_button(
                    LOCAL_REFRESH_ID,
                    IconName::RefreshCw,
                    tr("새로 고침", "Refresh"),
                )
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            )
            .child(
                style::tool_button(
                    LOCAL_EXPLORER_ID,
                    IconName::FolderOpen,
                    tr("탐색기에서 열기", "Open in File Explorer"),
                )
                .small()
                .disabled(self.target_dir().is_none())
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(dir) = this.target_dir() {
                        cx.open_with_system(&dir);
                    }
                })),
            );

        let message = |text: SharedString, color: Hsla| {
            div()
                .id(LOCAL_MESSAGE_ID)
                .py_4()
                .text_sm()
                .text_color(color)
                .child(text)
                .test_support()
                .into_any_element()
        };
        let body = match &self.listing {
            LocalListing::Loading => message(tr("불러오는 중…", "Loading…").into(), muted),
            LocalListing::Failed(err) => message(
                tr!(
                    "이 폴더를 읽지 못했습니다: {err}",
                    "Couldn't read this folder: {err}"
                )
                .into(),
                theme.danger,
            ),
            LocalListing::Loaded(entries) if entries.is_empty() => {
                message(tr("빈 폴더입니다.", "This folder is empty.").into(), muted)
            }
            LocalListing::Loaded(entries) => uniform_list(
                LOCAL_LIST_ID,
                entries.len(),
                cx.processor(Self::render_rows),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .p(px(2.))
            .text_sm()
            .into_any_element(),
        };
        let can_drop = self.accept_drop && self.target_dir().is_some();
        let accent = theme.primary;
        let focused = self.focus.is_focused(window);
        let drop_zone = div()
            .id(LOCAL_DROP_ID)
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
            // 탐색기에서 끌어 놓으면 그 위치를 연다(내려받을 곳을 빨리 고르게).
            .drag_over::<ExternalPaths>(move |s, _, _, _| {
                s.border_color(accent).bg(accent.opacity(0.06))
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.open_dropped(paths.paths(), cx)
            }))
            .when(can_drop, |d| {
                d.drag_over::<RemoteDrag>(move |s, _, _, _| {
                    s.border_color(accent).bg(accent.opacity(0.06))
                })
                .on_drop(cx.listener(|_, drag: &RemoteDrag, _, cx| {
                    cx.emit(DropRemote(drag.sources.clone()))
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

/// 전송 창의 뿌리.
pub struct TransferView {
    store: Entity<Store>,
    pub local: Entity<LocalPane>,
    pub remote: Entity<FilesView>,
    _subscriptions: Vec<Subscription>,
}

impl TransferView {
    pub fn new(
        store: Entity<Store>,
        id: String,
        start: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let local = cx.new(|cx| LocalPane::new(start, window, cx));
        let remote = cx.new(|cx| FilesView::new(store.clone(), id.clone(), window, cx));
        let subscriptions = vec![
            cx.observe(&local, |_, _, cx| cx.notify()),
            cx.observe(&remote, |this, remote, cx| {
                // 바쁜 동안 왼쪽 칸은 놓기를 받지 않는다.
                let accept = remote.read(cx).busy.is_none();
                this.local.update(cx, |l, cx| {
                    if l.accept_drop != accept {
                        l.accept_drop = accept;
                        cx.notify();
                    }
                });
                cx.notify();
            }),
            // 내려받기가 끝나면 그 폴더를 보고 있는 왼쪽 칸을 새로 읽는다.
            cx.subscribe(&remote, |this, _, event: &FilesEvent, cx| {
                let FilesEvent::Downloaded(dir) = event;
                this.local.update(cx, |l, cx| {
                    if l.dir.as_ref() == Some(dir) {
                        l.load(cx);
                    }
                });
            }),
            cx.subscribe_in(&local, window, |this, _, event: &DropRemote, window, cx| {
                this.download(event.0.clone(), window, cx);
            }),
        ];
        Self {
            store,
            local,
            remote,
            _subscriptions: subscriptions,
        }
    }

    pub fn upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.local.read(cx).selected_paths();
        self.remote.update(cx, |r, cx| r.upload(paths, window, cx));
    }

    pub fn download(&mut self, sources: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.local.read(cx).target_dir() else {
            return;
        };
        self.remote
            .update(cx, |r, cx| r.download_many(sources, dir, window, cx));
    }
}

impl Render for TransferView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cancellable = self
            .remote
            .read(cx)
            .busy_transfer
            .is_some_and(|id| crate::transfers::Transfers::get(cx).read(cx).can_cancel(id));
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let local = self.local.read(cx);
        let remote = self.remote.read(cx);
        let busy = remote.busy.clone();
        let can_upload = busy.is_none() && remote.is_loaded() && !local.selected_paths().is_empty();
        let download_sources = remote.selected_sources();
        let can_download =
            busy.is_none() && local.target_dir().is_some() && download_sources.is_some();
        let container = self.store.read(cx).display_name(remote.container_id());

        let caption = |icon: IconName, text: SharedString| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(style::icon(icon).small().text_color(muted))
                .child(div().truncate().child(text))
        };
        let pane = |caption: Div, content: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .flex_1()
                .min_w_0()
                .h_full()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(crate::style::card_bg(cx))
                .child(caption)
                .child(div().flex().flex_col().flex_1().min_h_0().child(content))
        };

        // 가운데 단추는 목록 첫 줄 높이에 둔다. 창 세로 가운데에 두면 키 큰 창에서 고른 항목과
        // 멀리 떨어진다. 위 여백은 양쪽 칸의 제목과 경로 막대 높이만큼.
        // 방향 화살표만 둔다(→ 오른쪽 컨테이너로, ← 왼쪽 Windows로). 이름은 툴팁과
        // 접근성 이름으로 알린다.
        let upload_label = tr("올리기", "Upload");
        let download_label = tr("내려받기", "Download");
        let middle = div()
            .flex()
            .flex_col()
            .justify_start()
            .items_center()
            .pt(px(88.))
            .gap_2()
            .w(px(56.))
            .child(
                Button::new(TRANSFER_UPLOAD_ID)
                    .outline()
                    .icon(style::icon(IconName::ArrowRight))
                    .w(px(40.))
                    .accessibility_label(upload_label)
                    .tooltip(tr(
                        "올리기: 고른 Windows 항목을 컨테이너 폴더에 올립니다",
                        "Upload: copy the selected Windows items to the container folder",
                    ))
                    .disabled(!can_upload)
                    .on_click(cx.listener(|this, _, window, cx| this.upload(window, cx))),
            )
            .child(
                Button::new(TRANSFER_DOWNLOAD_ID)
                    .outline()
                    .icon(style::icon(IconName::ArrowLeft))
                    .w(px(40.))
                    .accessibility_label(download_label)
                    .tooltip(tr(
                        "내려받기: 고른 컨테이너 항목을 Windows 폴더에 내려받습니다",
                        "Download: copy the selected container items to the Windows folder",
                    ))
                    .disabled(!can_download)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(sources) = this.remote.read(cx).selected_sources() {
                            this.download(sources, window, cx);
                        }
                    })),
            );

        let busy_now = busy.is_some();
        let status: SharedString = busy.unwrap_or_else(|| {
            tr(
                "두 번 누르거나 Enter로 열기 · Backspace로 위 폴더 · Ctrl·Shift로 여러 개 고르기 · 끌어다 놓거나 가운데 버튼으로 주고받기",
                "Double-click or Enter to open · Backspace for the folder above · Ctrl/Shift to select several · Drag across or use the middle buttons",
            )
            .into()
        });

        div()
            .id(TRANSFER_ID)
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .p_3()
            .bg(theme.sidebar)
            .text_color(theme.foreground)
            .text_sm()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(pane(
                        caption(IconName::Monitor, tr("Windows", "Windows").into()),
                        self.local.clone().into_any_element(),
                    ))
                    .child(middle)
                    .child(pane(
                        caption(
                            IconName::Container,
                            tr!("컨테이너: {container}", "Container: {container}").into(),
                        ),
                        self.remote.clone().into_any_element(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(status),
                    )
                    .when(busy_now, |bar| {
                        bar.child(
                            Button::new(TRANSFER_CANCEL_ID)
                                .xsmall()
                                .outline()
                                .label(tr("취소", "Cancel"))
                                .disabled(!cancellable)
                                .tooltip(tr(
                                    "지금 옮기는 것을 멈추고 남은 것은 보내지 않습니다. 끝난 것은 그대로 둡니다",
                                    "Stops the current copy and skips the rest. Finished items are kept",
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.remote.update(cx, |remote, cx| remote.cancel_transfer(cx))
                                })),
                        )
                    }),
            )
            .test_support()
    }
}
