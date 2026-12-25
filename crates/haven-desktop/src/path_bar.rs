//! 경로 막대: 탐색기 주소 표시줄처럼 폴더마다 버튼을 두고, 누르면 그 폴더로 바로 간다.
//!
//! 버튼 오른쪽의 빈 곳을 누르면 글 입력 칸으로 바뀌어 경로를 직접 고칠 수 있다. Enter로 옮기고,
//! Esc를 누르거나 다른 곳을 누르면 그대로 버튼으로 돌아간다. 폴더가 많으면 앞쪽은 "…"로 줄인다
//! (누르면 입력 칸).
//!
//! 막대는 어떤 경로인지 모른다. 주인이 `set`으로 (이름, 옮길 곳) 조각들을 넣고, 누르거나 입력하면
//! `Navigate(옮길 곳 글)`을 알린다. 글을 경로로 바꾸는 것도 주인이 한다.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
};
use gpui_kit::*;

use crate::style;

/// 앞쪽을 줄이기 시작하는 조각 수. 첫 조각과 끝의 몇 조각만 남긴다.
const MAX_SEGMENTS: usize = 6;
const TAIL_SEGMENTS: usize = 4;

/// 막대의 한 칸: 보일 이름과, 누르면 옮길 곳(입력 칸에 쓰는 꼴의 글).
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub label: SharedString,
    pub target: String,
}

/// 누르거나 입력해 옮기려는 곳.
pub struct Navigate(pub String);

pub struct PathBar {
    /// 요소 ID 앞머리(같은 창에 막대가 둘이라 나눈다).
    id: SharedString,
    segments: Vec<Segment>,
    /// 입력 칸에 처음 넣을 지금 경로.
    text: String,
    input: Entity<InputState>,
    pub editing: bool,
    enabled: bool,
    _subscription: Subscription,
}

impl EventEmitter<Navigate> for PathBar {}

impl PathBar {
    pub fn new(
        id: impl Into<SharedString>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&input, window, |this, input, event, _, cx| {
            match event {
                InputEvent::PressEnter { .. } => {
                    let text = input.read(cx).value().trim().to_string();
                    this.editing = false;
                    cx.emit(Navigate(text));
                    cx.notify();
                }
                // 다른 곳을 누르면 고치던 것은 버리고 버튼으로 돌아간다.
                InputEvent::Blur if this.editing => {
                    this.editing = false;
                    cx.notify();
                }
                _ => {}
            }
        });
        Self {
            id: id.into(),
            segments: Vec::new(),
            text: String::new(),
            input,
            editing: false,
            enabled: true,
            _subscription: subscription,
        }
    }

    /// 지금 경로를 알린다.
    pub fn set(&mut self, text: String, segments: Vec<Segment>, cx: &mut Context<Self>) {
        if self.text != text || self.segments != segments {
            self.text = text;
            self.segments = segments;
            cx.notify();
        }
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.enabled != enabled {
            self.enabled = enabled;
            if !enabled {
                self.editing = false;
            }
            cx.notify();
        }
    }

    pub fn segment_id(&self, ix: usize) -> ElementId {
        SharedString::from(format!("{}-seg-{ix}", self.id)).into()
    }

    pub fn blank_id(&self) -> ElementId {
        SharedString::from(format!("{}-blank", self.id)).into()
    }

    pub fn input_id(&self) -> ElementId {
        SharedString::from(format!("{}-input", self.id)).into()
    }

    /// 입력 칸으로 바꾸고 지금 경로를 넣어 모두 고른다.
    pub fn start_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        self.editing = true;
        let text = self.text.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.editing = false;
        cx.notify();
    }

    /// 보일 조각들(번호, 조각). 많으면 첫 조각 뒤를 `None`(…)으로 줄인다.
    fn visible(&self) -> Vec<Option<(usize, &Segment)>> {
        let n = self.segments.len();
        if n <= MAX_SEGMENTS {
            return self.segments.iter().enumerate().map(Some).collect();
        }
        let mut out = vec![Some((0, &self.segments[0])), None];
        out.extend(
            self.segments
                .iter()
                .enumerate()
                .skip(n - TAIL_SEGMENTS)
                .map(Some),
        );
        out
    }
}

impl Render for PathBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        if self.editing {
            return div()
                .flex_1()
                .min_w_0()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.cancel(cx);
                    }
                }))
                .child(
                    Input::new(&self.input)
                        .small()
                        .font_family(crate::style::mono_font())
                        .id(self.input_id()),
                )
                .into_any_element();
        }
        let last = self.segments.len().saturating_sub(1);
        // 첫 조각(/ 또는 내 PC)은 늘 보이고, 나머지는 칸이 좁으면 앞쪽부터 가려진다.
        let mut head: Vec<AnyElement> = Vec::new();
        let mut crumbs: Vec<AnyElement> = Vec::new();
        for (i, item) in self.visible().into_iter().enumerate() {
            if i == 1 {
                head = std::mem::take(&mut crumbs);
            }
            if i > 0 {
                crumbs.push(
                    style::icon(IconName::ChevronRight)
                        .xsmall()
                        .text_color(theme.muted_foreground)
                        .flex_shrink_0()
                        .into_any_element(),
                );
            }
            match item {
                Some((ix, segment)) => {
                    let target = segment.target.clone();
                    crumbs.push(
                        Button::new(self.segment_id(ix))
                            .xsmall()
                            .ghost()
                            .label(segment.label.clone())
                            .selected(ix == last)
                            .tooltip(segment.target.clone())
                            .disabled(!self.enabled)
                            .on_click(
                                cx.listener(move |_, _, _, cx| cx.emit(Navigate(target.clone()))),
                            )
                            .into_any_element(),
                    );
                }
                None => crumbs.push(
                    Button::new(SharedString::from(format!("{}-more", self.id)))
                        .xsmall()
                        .ghost()
                        .label("…")
                        .disabled(!self.enabled)
                        .on_click(cx.listener(|this, _, window, cx| this.start_editing(window, cx)))
                        .into_any_element(),
                ),
            }
        }
        div()
            .flex_1()
            .min_w_0()
            .h(px(26.))
            .flex()
            .items_center()
            .gap_0p5()
            .px_0p5()
            .rounded_md()
            .border_1()
            .border_color(theme.input)
            .bg(theme.background)
            .overflow_hidden()
            .child(div().flex_shrink_0().flex().children(head))
            .child(
                // 버튼들. 칸이 좁으면 앞쪽(왼쪽)이 가려지고 지금 폴더 쪽이 보인다.
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_0p5()
                    .min_w_0()
                    .flex_shrink(1.)
                    .overflow_hidden()
                    .children(crumbs),
            )
            .child(
                // 빈 곳: 누르면 경로를 직접 고친다. 버튼이 많아도 늘 남긴다.
                div()
                    .id(self.blank_id())
                    .flex_1()
                    .flex_shrink_0()
                    .min_w(px(40.))
                    .h_full()
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| this.start_editing(window, cx)))
                    .test_support(),
            )
            .into_any_element()
    }
}

/// 컨테이너 안 경로의 조각들: `/etc/ssl` → `/`, `etc`, `ssl`.
pub fn container_segments(path: &str) -> Vec<Segment> {
    let mut out = vec![Segment {
        label: "/".into(),
        target: "/".into(),
    }];
    let mut acc = String::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        acc.push('/');
        acc.push_str(part);
        out.push(Segment {
            label: part.to_string().into(),
            target: acc.clone(),
        });
    }
    out
}

/// Windows 경로의 조각들: 내 PC, 드라이브(`C:`), 폴더들. `this_pc`는 내 PC의 이름.
pub fn local_segments(dir: Option<&std::path::Path>, this_pc: &str) -> Vec<Segment> {
    use std::path::{Component, PathBuf};
    let mut out = vec![Segment {
        label: this_pc.to_string().into(),
        target: String::new(),
    }];
    let Some(dir) = dir else {
        return out;
    };
    let mut acc = PathBuf::new();
    let mut pending_prefix: Option<String> = None;
    for component in dir.components() {
        match component {
            Component::Prefix(prefix) => {
                acc.push(prefix.as_os_str());
                pending_prefix = Some(prefix.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir => {
                acc.push(std::path::MAIN_SEPARATOR_STR);
                let label = pending_prefix
                    .take()
                    .unwrap_or_else(|| std::path::MAIN_SEPARATOR_STR.to_string());
                out.push(Segment {
                    label: label.into(),
                    target: acc.display().to_string(),
                });
            }
            Component::Normal(part) => {
                if let Some(label) = pending_prefix.take() {
                    // 루트 없는 드라이브 경로(`C:foo`)는 드물다. 접두어도 한 조각으로.
                    out.push(Segment {
                        label: label.into(),
                        target: acc.display().to_string(),
                    });
                }
                acc.push(part);
                out.push(Segment {
                    label: part.to_string_lossy().into_owned().into(),
                    target: acc.display().to_string(),
                });
            }
            Component::CurDir | Component::ParentDir => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{container_segments, local_segments, Segment};

    fn labels(segments: &[Segment]) -> Vec<&str> {
        segments.iter().map(|s| s.label.as_ref()).collect()
    }
    fn targets(segments: &[Segment]) -> Vec<&str> {
        segments.iter().map(|s| s.target.as_str()).collect()
    }

    #[test]
    fn container_paths_split_into_folders() {
        let s = container_segments("/etc/ssl");
        assert_eq!(labels(&s), ["/", "etc", "ssl"]);
        assert_eq!(targets(&s), ["/", "/etc", "/etc/ssl"]);
        assert_eq!(targets(&container_segments("/")), ["/"]);
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_start_at_this_pc() {
        use std::path::Path;
        let s = local_segments(Some(Path::new(r"C:\Users\me")), "내 PC");
        assert_eq!(labels(&s), ["내 PC", "C:", "Users", "me"]);
        assert_eq!(targets(&s), ["", r"C:\", r"C:\Users", r"C:\Users\me"]);
        assert_eq!(targets(&local_segments(None, "내 PC")), [""]);

        let unc = local_segments(Some(Path::new(r"\\server\share\docs")), "PC");
        assert_eq!(labels(&unc), ["PC", r"\\server\share", "docs"]);
        assert_eq!(
            targets(&unc),
            ["", r"\\server\share\", r"\\server\share\docs"]
        );
    }
}
