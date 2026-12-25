//! 컨테이너 로그 보기: `wslc logs --follow`를 따라가며 줄을 모으고, 검색·복사한다.
//!
//! 줄은 [`MAX_LOG_LINES`]까지만 보관한다(오래된 것부터 버림). 그리기는 보이는 줄만
//! 그리는 가상 목록이라 줄이 많아도 느려지지 않는다.

use std::collections::VecDeque;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    ActiveTheme as _, Selectable as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::tr;
use wslc_core::{LogLine, StreamItem};

use crate::store::{AppError, Store};

/// 처음 열 때 가져오는 줄 수(기본값).
pub const LOG_TAIL: usize = 500;
/// 처음에 가져올 줄 수로 고를 수 있는 값. 모두 [`MAX_LOG_LINES`] 이하라 가져온 줄을 버리지 않는다.
pub const LOG_TAIL_CHOICES: [usize; 4] = [100, LOG_TAIL, 2_000, 10_000];
/// 보관하는 최대 줄 수.
pub const MAX_LOG_LINES: usize = 20_000;
/// 한 번에 모아 반영하는 최대 줄 수. 줄이 몰려와도 화면이 멈추지 않게 한다.
const BATCH: usize = 2_000;
/// 한 줄에서 화면에 그리는 최대 글자 수. 아주 긴 줄(큰 JSON 등)이 그리기를 멈추지 않게 한다.
/// 복사는 줄 전체를 한다.
pub const MAX_DISPLAY_CHARS: usize = 2_000;

/// 화면에 그릴 글. 너무 길면 앞부분만 남기고 생략한 글자 수를 붙인다.
pub fn display_text(text: &str) -> SharedString {
    match text.char_indices().nth(MAX_DISPLAY_CHARS) {
        None => SharedString::from(text.to_string()),
        Some((cut, _)) => {
            let rest = text[cut..].chars().count();
            let head = &text[..cut];
            tr!(
                "{head} … ({rest}자 생략)",
                "{head} … ({rest} chars omitted)"
            )
            .into()
        }
    }
}

pub const LOG_FILTER_ID: &str = "log-filter";
pub const LOG_FOLLOW_ID: &str = "log-follow";
pub const LOG_PAUSE_ID: &str = "log-pause";
pub const LOG_TAIL_ID: &str = "log-tail";
pub const LOG_TIMESTAMPS_ID: &str = "log-timestamps";
pub const LOG_COPY_ID: &str = "log-copy";
pub const LOG_CLEAR_ID: &str = "log-clear";
pub const LOG_SAVE_ID: &str = "log-save";
pub const LOG_LIST_ID: &str = "log-lines";
pub const LOG_EMPTY_ID: &str = "log-empty";

/// 줄 보관과 검색. 화면과 분리해 단위 테스트한다.
///
/// 줄마다 처음부터 매긴 번호를 쓰고, 검색 결과는 그 번호를 들고 있는다. 오래된 줄을 버려도
/// 번호가 바뀌지 않으므로 검색 결과를 다시 계산하지 않아도 된다.
///
/// 멈춰 둔 동안([`LogBuffer::pause`]) 오는 줄은 화면에 넣지 않고 따로 쌓아 두었다가
/// [`LogBuffer::resume`]에서 한꺼번에 넣는다. 읽는 동안 줄이 밀려 올라가지 않게 하면서도 잃지 않는다.
pub struct LogBuffer {
    lines: VecDeque<LogLine>,
    /// 멈춰 둔 동안 온 줄. `None`이면 멈추지 않았다. 이것도 `cap`까지만 둔다.
    held: Option<VecDeque<LogLine>>,
    /// `lines[0]`의 번호.
    first: usize,
    cap: usize,
    /// 소문자 검색어. 비어 있으면 모든 줄.
    query: String,
    matches: VecDeque<usize>,
}

impl LogBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            held: None,
            first: 0,
            cap,
            query: String::new(),
            matches: VecDeque::new(),
        }
    }

    fn matches(&self, line: &LogLine) -> bool {
        self.query.is_empty() || line.text.to_lowercase().contains(&self.query)
    }

    pub fn push(&mut self, line: LogLine) {
        if let Some(held) = &mut self.held {
            held.push_back(line);
            if held.len() > self.cap {
                held.pop_front();
            }
            return;
        }
        self.append(line);
    }

    fn append(&mut self, line: LogLine) {
        let index = self.first + self.lines.len();
        if self.matches(&line) {
            self.matches.push_back(index);
        }
        self.lines.push_back(line);
        if self.lines.len() > self.cap {
            self.lines.pop_front();
            self.first += 1;
            while self.matches.front().is_some_and(|&ix| ix < self.first) {
                self.matches.pop_front();
            }
        }
    }

    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_lowercase();
        self.matches = (0..self.lines.len())
            .filter(|&i| self.matches(&self.lines[i]))
            .map(|i| self.first + i)
            .collect();
    }

    /// 화면의 줄을 비운다. 멈춰 둔 동안 쌓인 줄도 버린다(멈춤 상태는 그대로).
    pub fn clear(&mut self) {
        self.first += self.lines.len();
        self.lines.clear();
        self.matches.clear();
        if let Some(held) = &mut self.held {
            held.clear();
        }
    }

    /// 새 줄을 화면에 넣지 않고 쌓아 둔다.
    pub fn pause(&mut self) {
        if self.held.is_none() {
            self.held = Some(VecDeque::new());
        }
    }

    /// 쌓아 둔 줄을 넣고, 이후 줄은 다시 바로 넣는다.
    pub fn resume(&mut self) {
        for line in self.held.take().unwrap_or_default() {
            self.append(line);
        }
    }

    pub fn paused(&self) -> bool {
        self.held.is_some()
    }

    /// 멈춰 둔 동안 쌓인 줄 수.
    pub fn held_len(&self) -> usize {
        self.held.as_ref().map_or(0, VecDeque::len)
    }

    /// 보관 중인 줄 수.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// 상한 때문에 버린 줄이 있는가.
    pub fn truncated(&self) -> bool {
        self.first > 0 && !self.lines.is_empty()
    }

    /// 검색을 통과한 줄 수.
    pub fn visible_len(&self) -> usize {
        self.matches.len()
    }

    pub fn visible(&self, ix: usize) -> Option<&LogLine> {
        let index = *self.matches.get(ix)?;
        self.lines.get(index - self.first)
    }

    /// 검색을 통과한 줄 전체를 글로. 복사용.
    pub fn visible_text(&self, timestamps: bool) -> String {
        (0..self.visible_len())
            .filter_map(|ix| self.visible(ix))
            .map(|line| match (&line.timestamp, timestamps) {
                (Some(ts), true) => format!("{ts} {}", line.text),
                _ => line.text.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LogState {
    Connecting,
    Streaming,
    /// 스트림이 끝났다(컨테이너가 멈췄거나 wslc가 끝남).
    Ended,
    Failed(AppError),
}

pub struct LogView {
    store: Entity<Store>,
    pub(crate) id: String,
    pub(crate) buffer: LogBuffer,
    pub(crate) state: LogState,
    pub(crate) follow: bool,
    pub(crate) show_timestamps: bool,
    /// 처음에 가져올 줄 수([`LOG_TAIL_CHOICES`] 중 하나).
    pub(crate) tail: usize,
    filter: Entity<InputState>,
    scroll: UniformListScrollHandle,
    seen_revision: u64,
    _task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl LogView {
    pub fn new(
        store: Entity<Store>,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("로그 검색", "Search logs")));
        let subscriptions = vec![
            cx.subscribe_in(&filter, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = state.read(cx).value().to_string();
                    this.buffer.set_query(&query);
                    cx.notify();
                }
            }),
            // 멈춰 있던 컨테이너가 다시 시작되면(이벤트) 로그를 다시 따라간다.
            cx.observe(&store, |this, store, cx| {
                let store = store.read(cx);
                let revision = store.revision(&this.id);
                let running = store.container(&this.id).is_some_and(|c| c.is_running());
                if revision != this.seen_revision {
                    this.seen_revision = revision;
                    if running && matches!(this.state, LogState::Ended | LogState::Failed(_)) {
                        this.start(cx);
                    }
                }
            }),
        ];
        let seen_revision = store.read(cx).revision(&id);
        let mut this = Self {
            store,
            id,
            buffer: LogBuffer::new(MAX_LOG_LINES),
            state: LogState::Connecting,
            follow: true,
            show_timestamps: false,
            tail: LOG_TAIL,
            filter,
            scroll: UniformListScrollHandle::new(),
            seen_revision,
            _task: None,
            _subscriptions: subscriptions,
        };
        this.start(cx);
        this
    }

    /// 보이는 줄을 저장할 곳을 묻고 저장한다(뒤에서). 끝나면 "폴더 열기"가 있는 알림.
    fn pick_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.buffer.visible_text(self.show_timestamps);
        let name = self.store.read(cx).display_name(&self.id);
        let directory = crate::local_files::default_dir().unwrap_or_else(std::env::temp_dir);
        let suggested = format!("{}-logs.txt", sanitize_file_name(&name));
        let path = crate::file_prompt::new_path(cx, &directory, Some(&suggested));
        cx.spawn_in(window, async move |_, cx| {
            let Some(path) = path.await else {
                return;
            };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&target, text) })
                .await;
            cx.update(|window, cx| match written {
                Ok(()) => crate::ui::notify_saved(
                    window,
                    cx,
                    tr("로그를 저장했습니다.", "Logs saved."),
                    path,
                    None,
                ),
                Err(err) => crate::ui::notify_error(
                    window,
                    cx,
                    tr("로그를 저장하지 못했습니다", "Couldn't save the logs"),
                    &AppError {
                        kind: wslc_core::ErrorKind::Cli,
                        message: err.to_string().into(),
                    },
                ),
            })
            .ok();
        })
        .detach();
    }

    /// 처음에 가져올 줄 수를 바꾸고 그만큼 다시 가져온다.
    pub fn set_tail(&mut self, tail: usize, cx: &mut Context<Self>) {
        if self.tail != tail {
            self.tail = tail;
            self.start(cx);
        }
    }

    /// 새 줄을 화면에 넣는 것을 멈추거나(쌓아 둠) 다시 넣는다. `wslc logs`는 계속 따라간다.
    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if self.buffer.paused() {
            self.buffer.resume();
            self.scroll_to_end_if_following();
        } else {
            self.buffer.pause();
        }
        cx.notify();
    }

    /// 로그를 처음부터(마지막 `tail`줄) 다시 따라간다. 멈춰 둔 상태는 그대로 둔다.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.buffer.clear();
        self.state = LogState::Connecting;
        let tail = self.tail;
        let task = self
            .store
            .update(cx, |store, cx| store.logs(self.id.clone(), tail, cx));
        self._task = Some(cx.spawn(async move |this, cx| {
            let stream = match task.await {
                Ok(stream) => stream,
                Err(err) => {
                    this.update(cx, |this, cx| {
                        this.state = LogState::Failed(err);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            if this
                .update(cx, |this, cx| {
                    this.state = LogState::Streaming;
                    cx.notify();
                })
                .is_err()
            {
                return;
            }
            while let Some(first) = stream.next().await {
                // 이미 와 있는 줄을 모아 한 번에 반영한다.
                let mut items = vec![first];
                while items.len() < BATCH {
                    match stream.try_next() {
                        Some(item) => items.push(item),
                        None => break,
                    }
                }
                let mut ended = None;
                let updated = this.update(cx, |this, cx| {
                    for item in items {
                        match item {
                            StreamItem::Item(line) => this.buffer.push(line),
                            StreamItem::Ended(end) => ended = Some(end),
                        }
                    }
                    if let Some(end) = &ended {
                        this.state = match end {
                            Ok(()) => LogState::Ended,
                            Err(err) => LogState::Failed(AppError {
                                kind: err.kind(),
                                message: err.to_string().into(),
                            }),
                        };
                    }
                    this.scroll_to_end_if_following();
                    cx.notify();
                });
                if updated.is_err() || ended.is_some() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    /// 처음에 가져올 줄 수를 고르는 단추.
    fn tail_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.tail;
        let view = cx.entity().downgrade();
        Button::new(LOG_TAIL_ID)
            .xsmall()
            .outline()
            .label(tail_label(current))
            .dropdown_caret(true)
            .tooltip(tr(
                "처음에 가져올 줄 수. 바꾸면 로그를 다시 가져옵니다",
                "How many recent lines to load first. Changing it reloads the logs",
            ))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for tail in LOG_TAIL_CHOICES {
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tail_label(tail))
                            .checked(tail == current)
                            .on_click(move |_, _, cx| {
                                view.update(cx, |view, cx| view.set_tail(tail, cx)).ok();
                            }),
                    );
                }
                menu
            })
    }

    fn scroll_to_end_if_following(&self) {
        if self.follow && self.buffer.visible_len() > 0 {
            self.scroll
                .scroll_to_item(self.buffer.visible_len() - 1, ScrollStrategy::Bottom);
        }
    }

    fn render_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (muted, warning) = (theme.muted_foreground, theme.warning);
        range
            .filter_map(|ix| {
                let line = self.buffer.visible(ix)?;
                let mut row = div()
                    .id(("log-line", ix))
                    .flex()
                    .gap_2()
                    .px_2()
                    .whitespace_nowrap();
                if self.show_timestamps {
                    if let Some(ts) = &line.timestamp {
                        row = row.child(div().text_color(muted).child(ts.clone()));
                    }
                }
                let text = div().child(display_text(&line.text));
                Some(
                    row.child(if line.stderr {
                        text.text_color(warning)
                    } else {
                        text
                    })
                    .into_any_element(),
                )
            })
            .collect()
    }
}

impl Render for LogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let status: SharedString = match &self.state {
            LogState::Connecting => tr("연결 중…", "Connecting…").into(),
            LogState::Streaming | LogState::Ended if self.buffer.paused() => tr!(
                "{}줄 · 멈춤 (새 줄 {}개 대기)",
                "{} lines · Paused ({} new lines waiting)",
                self.buffer.len(),
                self.buffer.held_len()
            )
            .into(),
            LogState::Streaming => tr!("{}줄", "{} lines", self.buffer.len()).into(),
            LogState::Ended => tr!("{}줄 · 끝남", "{} lines · Ended", self.buffer.len()).into(),
            LogState::Failed(err) => tr!(
                "로그를 읽지 못했습니다: {}",
                "Couldn't read logs: {}",
                err.message
            )
            .into(),
        };
        let toggle_style = |active: bool, b: Button| -> Button {
            if active {
                b.ghost()
                    .bg(theme.sidebar_accent)
                    .text_color(theme.sidebar_accent_foreground)
                    .border_1()
                    .border_color(theme.primary.opacity(0.45))
            } else {
                b.outline()
            }
        };
        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.filter).id(LOG_FILTER_ID).small()),
            )
            .child(self.tail_button(cx))
            .child(
                toggle_style(
                    self.buffer.paused(),
                    Button::new(LOG_PAUSE_ID)
                        .xsmall()
                        .label(tr("멈춤", "Pause"))
                        .selected(self.buffer.paused())
                        .tooltip(tr(
                            "새 줄을 화면에 넣지 않고 모아 둡니다. 다시 누르면 모인 줄을 넣습니다",
                            "Holds new lines back while you read; press again to add them",
                        )),
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_pause(cx))),
            )
            .child(
                toggle_style(
                    self.follow,
                    Button::new(LOG_FOLLOW_ID)
                        .xsmall()
                        .label(tr("따라가기", "Follow"))
                        .selected(self.follow),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.follow = !this.follow;
                    this.scroll_to_end_if_following();
                    cx.notify();
                })),
            )
            .child(
                toggle_style(
                    self.show_timestamps,
                    Button::new(LOG_TIMESTAMPS_ID)
                        .xsmall()
                        .label(tr("시각", "Timestamps"))
                        .selected(self.show_timestamps),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_timestamps = !this.show_timestamps;
                    cx.notify();
                })),
            )
            .child(
                crate::style::tool_button(LOG_COPY_ID, IconName::Copy, tr("복사", "Copy"))
                    .xsmall()
                    .on_click(cx.listener(|this, _, window, cx| {
                        let text = this.buffer.visible_text(this.show_timestamps);
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        crate::ui::notify_success(
                            window,
                            cx,
                            tr("로그를 복사했습니다.", "Copied logs."),
                        );
                    })),
            )
            .child(
                crate::style::tool_button(LOG_SAVE_ID, IconName::Save, tr("저장", "Save"))
                    .xsmall()
                    .tooltip(tr(
                        "보이는 줄(찾기로 거른 것, 최근 2만 줄까지)을 글 파일로 저장합니다",
                        "Saves the lines shown (filtered by the search, up to the last 20,000) to a text file",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_save(window, cx))),
            )
            .child(
                crate::style::tool_button(LOG_CLEAR_ID, IconName::Trash, tr("지우기", "Clear"))
                    .xsmall()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.buffer.clear();
                        cx.notify();
                    })),
            );

        let count = self.buffer.visible_len();
        let list = uniform_list(LOG_LIST_ID, count, cx.processor(Self::render_rows))
            .track_scroll(&self.scroll)
            .flex_1()
            .font_family(crate::style::mono_font())
            .text_xs();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .size_full()
            .child(toolbar)
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(status)
                    .children(self.buffer.truncated().then(|| {
                        tr!(
                            " (최근 {MAX_LOG_LINES}줄만 보관)",
                            " (keeping the last {MAX_LOG_LINES} lines)"
                        )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .rounded_md()
                    .bg(crate::style::card_bg(cx))
                    .border_1()
                    .border_color(theme.border)
                    .map(|area| {
                        // 빈 상자만 두지 않고 왜 비었는지 말한다(연결 중·실패는 위 줄이 알린다).
                        let empty = match self.state {
                            LogState::Streaming | LogState::Ended if count == 0 => {
                                Some(if self.buffer.len() == 0 {
                                    tr("아직 로그가 없습니다.", "No logs yet.")
                                } else {
                                    tr("찾는 글이 든 줄이 없습니다.", "No lines match the search.")
                                })
                            }
                            _ => None,
                        };
                        match empty {
                            Some(text) => area.items_center().justify_center().child(
                                crate::style::empty_state(
                                    LOG_EMPTY_ID,
                                    IconName::FileText,
                                    text,
                                    None,
                                    cx,
                                )
                                .test_support(),
                            ),
                            None => area.child(list),
                        }
                    }),
            )
    }
}

/// "최근 2,000줄"처럼 처음에 가져올 줄 수.
pub fn tail_label(tail: usize) -> String {
    let digits = tail.to_string();
    let mut n = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            n.push(',');
        }
        n.push(c);
    }
    tr!("최근 {n}줄", "Last {n} lines")
}

/// 파일 이름에 쓸 수 없는 글자를 `_`로.
fn sanitize_file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if r#"<>:"/\|?*"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    // `super::*`는 gpui_kit::*를 거쳐 GPUI의 test 매크로까지 가져와 #[test]를 가리므로
    // 필요한 것만 가져온다.
    use super::{display_text, tail_label, LogBuffer, MAX_DISPLAY_CHARS};
    use wslc_core::LogLine;

    #[test]
    fn very_long_lines_are_shortened_for_display_only() {
        let long = "가".repeat(MAX_DISPLAY_CHARS + 10);
        let shown = display_text(&long);
        assert!(shown.starts_with(&"가".repeat(MAX_DISPLAY_CHARS)));
        assert!(shown.ends_with("… (10자 생략)"));
        assert_eq!(display_text("짧은 줄").as_ref(), "짧은 줄");

        let mut buffer = LogBuffer::new(10);
        buffer.push(LogLine {
            stderr: false,
            timestamp: None,
            text: long.clone(),
        });
        assert_eq!(buffer.visible_text(false), long, "복사는 줄 전체");
    }

    fn line(text: &str) -> LogLine {
        LogLine {
            stderr: false,
            timestamp: Some("2026-11-16T00:00:00Z".into()),
            text: text.into(),
        }
    }

    fn visible(buffer: &LogBuffer) -> Vec<String> {
        (0..buffer.visible_len())
            .map(|i| buffer.visible(i).unwrap().text.clone())
            .collect()
    }

    #[test]
    fn paused_lines_are_held_and_added_on_resume() {
        let mut buffer = LogBuffer::new(3);
        buffer.push(line("a"));
        buffer.pause();
        for text in ["b", "c", "d", "e"] {
            buffer.push(line(text));
        }
        assert_eq!(visible(&buffer), ["a"], "멈춘 동안 화면은 그대로");
        assert_eq!(buffer.held_len(), 3, "쌓는 줄도 상한까지만");
        buffer.resume();
        assert!(!buffer.paused());
        assert_eq!(visible(&buffer), ["c", "d", "e"]);
        buffer.push(line("f"));
        assert_eq!(visible(&buffer), ["d", "e", "f"]);

        // 지우기는 쌓인 줄도 버리고, 멈춤은 그대로 둔다.
        buffer.pause();
        buffer.push(line("g"));
        buffer.clear();
        assert!(buffer.paused());
        assert_eq!(buffer.held_len(), 0);
    }

    #[test]
    fn tail_labels_group_digits() {
        assert_eq!(tail_label(100), "최근 100줄");
        assert_eq!(tail_label(10_000), "최근 10,000줄");
    }

    #[test]
    fn keeps_only_the_newest_lines() {
        let mut buffer = LogBuffer::new(3);
        for i in 0..5 {
            buffer.push(line(&format!("line {i}")));
        }
        assert_eq!(buffer.len(), 3);
        assert!(buffer.truncated());
        assert_eq!(visible(&buffer), ["line 2", "line 3", "line 4"]);
    }

    #[test]
    fn search_survives_dropping_old_lines() {
        let mut buffer = LogBuffer::new(4);
        buffer.set_query("ERROR");
        for text in ["ok", "error a", "ok", "Error b", "ok", "ok", "error c"] {
            buffer.push(line(text));
        }
        // 남은 줄: Error b, ok, ok, error c
        assert_eq!(visible(&buffer), ["Error b", "error c"]);
        buffer.set_query("");
        assert_eq!(visible(&buffer), ["Error b", "ok", "ok", "error c"]);
    }

    #[test]
    fn copy_text_follows_search_and_timestamp_choice() {
        let mut buffer = LogBuffer::new(10);
        buffer.push(line("alpha"));
        buffer.push(LogLine {
            stderr: true,
            timestamp: None,
            text: "beta".into(),
        });
        assert_eq!(buffer.visible_text(false), "alpha\nbeta");
        assert_eq!(
            buffer.visible_text(true),
            "2026-11-16T00:00:00Z alpha\nbeta"
        );
        buffer.set_query("bet");
        assert_eq!(buffer.visible_text(true), "beta");
    }

    #[test]
    fn clear_empties_but_keeps_numbering_consistent() {
        let mut buffer = LogBuffer::new(10);
        buffer.push(line("a"));
        buffer.clear();
        assert_eq!(buffer.visible_len(), 0);
        buffer.push(line("b"));
        assert_eq!(visible(&buffer), ["b"]);
    }
}
