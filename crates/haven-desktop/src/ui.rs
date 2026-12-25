//! 여러 화면이 함께 쓰는 확인 대화 상자와 알림.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::{
    button::ButtonVariant,
    checkbox::Checkbox,
    dialog::{DialogClose, DialogFooter},
    notification::Notification,
    ActiveTheme as _, WindowExt as _,
};
use gpui_kit::{
    div, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
};

use crate::store::AppError;
use wslc_core::i18n::tr;

/// 대화 상자 아래 버튼 한 칸(`DialogClose`·`DialogAction`을 감싼다).
///
/// gpui-component는 두 칸을 꽉 채워(`size_full`) 버튼이 하나면 전체 폭, 둘이면 반씩이 된다.
/// 앱의 대화 상자는 모두 확인 대화 상자처럼 버튼을 내용 너비로 오른쪽에 모은다
/// (보조 버튼 다음 주 버튼). 넓은 대화 상자에서 막대 같은 버튼이 내용보다 무거워 보이지 않게.
/// 대화 상자의 입력 칸: 위에 작은 레이블, 아래에 입력. 실행·빌드·만들기 대화 상자가 같이 쓴다.
pub fn form_field(
    label: &'static str,
    input: impl IntoElement,
    muted: gpui_kit::Hsla,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .min_w_0()
        .child(div().text_xs().text_color(muted).child(label))
        .child(input)
}

/// 대화 상자 제목. 닫기 단추(오른쪽 위)가 제목 위에 겹쳐 놓이므로 긴 제목이 닿지 않게 그만큼 비운다.
pub fn dialog_title(title: impl IntoElement) -> gpui_kit::Div {
    div().pr_6().child(title)
}

pub fn footer_slot(button: impl IntoElement) -> gpui_kit::Div {
    div().flex_none().child(button)
}

/// 확인 대화 상자 안의 선택 항목 요소 ID.
pub const CONFIRM_OPTION_ID: &str = "confirm-option";

/// 파괴적 동작 전에 묻는 내용.
#[derive(Debug, Clone)]
pub struct Confirm {
    pub title: SharedString,
    /// 무엇이 어떻게 되는지. 예: "컨테이너 3개가 삭제됩니다. 되돌릴 수 없습니다."
    pub description: SharedString,
    /// 확인 버튼 문구. 예: "삭제"
    pub confirm_label: SharedString,
    /// 확인 버튼을 위험 색으로 칠한다.
    pub danger: bool,
    /// 함께 고를 수 있는 선택 항목(기본은 꺼짐). 예: "익명 볼륨도 함께 삭제"
    pub option: Option<SharedString>,
}

impl Confirm {
    pub fn danger(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        confirm_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
            confirm_label: confirm_label.into(),
            danger: true,
            option: None,
        }
    }

    /// 위험하지 않은 확인(기본 색 버튼).
    pub fn plain(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        confirm_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            danger: false,
            ..Self::danger(title, description, confirm_label)
        }
    }

    pub fn with_option(mut self, label: impl Into<SharedString>) -> Self {
        self.option = Some(label.into());
        self
    }
}

/// 확인 대화 상자를 띄우고, 확인을 누르면 `on_confirm(선택 항목 체크 여부, …)`를 부른다.
/// 취소하면 아무것도 하지 않는다.
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    request: Confirm,
    on_confirm: impl Fn(bool, &mut Window, &mut App) + 'static,
) {
    let on_confirm = Rc::new(on_confirm);
    // 대화 상자는 그릴 때마다 다시 만들어지므로 체크 상태를 밖에 둔다.
    let option_checked = Rc::new(Cell::new(false));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let on_confirm = on_confirm.clone();
        let checked = option_checked.clone();
        let description = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(request.description.clone())
            .children(request.option.clone().map(|label| {
                let toggle = option_checked.clone();
                Checkbox::new(CONFIRM_OPTION_ID)
                    .label(label)
                    .checked(option_checked.get())
                    .on_click(move |value, window, _| {
                        toggle.set(*value);
                        window.refresh();
                    })
            }))
            .into_any_element();
        dialog
            .title(dialog_title(request.title.clone()))
            .description(description)
            .confirm()
            .ok_text(request.confirm_label.clone())
            .ok_variant(if request.danger {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .cancel_text(tr("취소", "Cancel"))
            .on_ok(move |_, window, cx| {
                on_confirm(checked.get(), window, cx);
                true
            })
    });
}

/// 원본 JSON 같은 긴 글을 보여 주는 대화 상자.
pub fn show_text(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
) {
    let (title, text) = (title.into(), text.into());
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(dialog_title(title.clone()))
            .width(gpui_kit::px(640.))
            .child(
                div()
                    .id(TEXT_DIALOG_ID)
                    .max_h(gpui_kit::px(480.))
                    .overflow_y_scroll()
                    .font_family(crate::style::mono_font())
                    .text_xs()
                    .child(text.clone())
                    .test_support(),
            )
            .footer(close_footer())
    });
}

pub const TEXT_DIALOG_ID: &str = "text-dialog";

pub const LINES_DIALOG_ID: &str = "lines-dialog";

/// 긴 글(파일 미리 보기)을 줄 단위로 보여 주는 대화 상자. 보이는 줄만 그리므로 줄이 많아도 느려지지
/// 않는다. 줄은 바꾸지 않고 넘치면 가로로 스크롤한다(가장 긴 줄에 폭을 맞춘다).
pub fn show_lines(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    summary: Option<SharedString>,
    text: &str,
) {
    let lines: std::rc::Rc<Vec<SharedString>> = std::rc::Rc::new(
        text.lines()
            .map(|line| crate::container_logs::display_text(&line.replace('\t', "    ")))
            .collect(),
    );
    let widest = lines
        .iter()
        .enumerate()
        .max_by_key(|(_, line)| line.len())
        .map(|(ix, _)| ix);
    let title = title.into();
    window.open_dialog(cx, move |dialog, _, cx| {
        let muted = cx.theme().muted_foreground;
        let rows = lines.clone();
        dialog
            .title(dialog_title(title.clone()))
            .width(gpui_kit::px(820.))
            .children(
                summary
                    .clone()
                    .map(|s| div().mb_1().text_sm().text_color(muted).child(s)),
            )
            .child(
                div()
                    .id(LINES_DIALOG_ID)
                    .h(gpui_kit::px(480.))
                    .flex()
                    .flex_col()
                    .font_family(crate::style::mono_font())
                    .text_xs()
                    .child(
                        gpui_kit::uniform_list(
                            "lines-dialog-list",
                            rows.len(),
                            move |range, _, _| {
                                range
                                    .filter_map(|ix| rows.get(ix).cloned())
                                    .map(|line| {
                                        div().whitespace_nowrap().child(line).into_any_element()
                                    })
                                    .collect()
                            },
                        )
                        .with_width_from_item(widest)
                        .with_horizontal_sizing_behavior(
                            gpui_kit::ListHorizontalSizingBehavior::Unconstrained,
                        )
                        .flex_1(),
                    )
                    .test_support(),
            )
            .footer(close_footer())
    });
}

/// 표처럼 칸을 맞춘 글(프로세스 목록, 이미지 기록)을 보여 주는 대화 상자. 줄을 바꾸면 칸이
/// 흐트러지므로 줄마다 그대로 두고 넘치면 가로로 스크롤한다.
pub fn show_table(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    summary: Option<SharedString>,
    text: impl Into<SharedString>,
) {
    let (title, text) = (title.into(), text.into());
    window.open_dialog(cx, move |dialog, _, cx| {
        let lines: Vec<SharedString> = text.lines().map(|l| l.to_string().into()).collect();
        let muted = cx.theme().muted_foreground;
        dialog
            .title(dialog_title(title.clone()))
            .width(gpui_kit::px(760.))
            // 요약은 표가 아니므로 보통 글꼴로 표 위에 둔다.
            .children(
                summary
                    .clone()
                    .map(|s| div().mb_1().text_sm().text_color(muted).child(s)),
            )
            .child(
                div()
                    .id(TEXT_DIALOG_ID)
                    .max_h(gpui_kit::px(480.))
                    .overflow_scroll()
                    .font_family(crate::style::mono_font())
                    .text_xs()
                    .children(
                        lines
                            .into_iter()
                            .map(|line| div().whitespace_nowrap().child(line)),
                    )
                    .test_support(),
            )
            .footer(close_footer())
    });
}

/// [`show_grid`]의 칸 하나.
pub struct GridCell {
    pub text: SharedString,
    /// 글자색. 없으면 기본색.
    pub color: Option<gpui_kit::Hsla>,
    /// 오른쪽 맞춤(크기 같은 수).
    pub right: bool,
}

impl GridCell {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            color: None,
            right: false,
        }
    }

    pub fn color(mut self, color: gpui_kit::Hsla) -> Self {
        self.color = Some(color);
        self
    }

    pub fn right(mut self) -> Self {
        self.right = true;
        self
    }
}

/// 화면에 차지하는 칸 수(한글 등 넓은 글자는 둘).
pub fn text_columns(text: &str) -> usize {
    text.chars()
        .map(|c| if (c as u32) >= 0x1100 { 2 } else { 1 })
        .sum()
}

/// 칸이 나뉜 목록(바뀐 파일, 이미지 기록)을 보여 주는 대화 상자. [`show_table`]처럼 공백으로
/// 칸을 맞추면 고정폭 글꼴에서도 한글 폭이 정확히 두 칸이 아니어서 어긋나고 칸마다 색을 줄 수
/// 없으므로, 칸마다 너비를 정한 상자로 그린다. 마지막 칸은 줄을 바꾸지 않고 가로로 스크롤한다.
pub fn show_grid(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    summary: Option<SharedString>,
    header: Option<Vec<SharedString>>,
    rows: Vec<Vec<GridCell>>,
) {
    let title = title.into();
    let count = header
        .as_ref()
        .map(Vec::len)
        .into_iter()
        .chain(rows.iter().map(Vec::len))
        .max()
        .unwrap_or(0);
    // 마지막 칸을 뺀 칸의 너비: 가장 긴 글자 수 × 고정폭 한 칸(12px 글꼴에서 약 7px) + 간격.
    let widths: Vec<f32> = (0..count.saturating_sub(1))
        .map(|i| {
            let longest = header
                .iter()
                .filter_map(|h| h.get(i))
                .map(|s| text_columns(s))
                .chain(
                    rows.iter()
                        .filter_map(|r| r.get(i))
                        .map(|c| text_columns(&c.text)),
                )
                .max()
                .unwrap_or(0);
            longest as f32 * 7.2 + 16.
        })
        .collect();
    let rows = Rc::new(rows);
    window.open_dialog(cx, move |dialog, _, cx| {
        let muted = cx.theme().muted_foreground;
        // 마지막 칸(명령·경로)은 남은 너비를 쓰고 넘치면 줄을 바꾼다. 한 줄로 두면 창 밖으로 잘린다.
        let cell = |i: usize, content: gpui_kit::Div| match widths.get(i) {
            Some(w) => content
                .w(gpui_kit::px(*w))
                .flex_shrink_0()
                .whitespace_nowrap(),
            None => content.flex_1().min_w_0().whitespace_normal(),
        };
        let head = header.clone().map(|h| {
            div().flex().text_xs().text_color(muted).pb_1().children(
                h.into_iter()
                    .enumerate()
                    .map(|(i, s)| cell(i, div().child(s))),
            )
        });
        let body = rows.iter().map(|r| {
            div()
                .flex()
                .font_family(crate::style::mono_font())
                .text_xs()
                .children(r.iter().enumerate().map(|(i, c)| {
                    let mut content = div().child(c.text.clone());
                    if let Some(color) = c.color {
                        content = content.text_color(color);
                    }
                    if c.right {
                        content = content.flex().justify_end().pr_4();
                    }
                    cell(i, content)
                }))
        });
        dialog
            .title(dialog_title(title.clone()))
            .width(gpui_kit::px(760.))
            .children(
                summary
                    .clone()
                    .map(|s| div().mb_1().text_sm().text_color(muted).child(s)),
            )
            .child(
                div()
                    .id(TEXT_DIALOG_ID)
                    .max_h(gpui_kit::px(480.))
                    .overflow_scroll()
                    .children(head)
                    .children(body)
                    .test_support(),
            )
            .footer(close_footer())
    });
}

/// 읽기만 하는 대화 상자의 아래쪽 "닫기" 단추.
fn close_footer() -> DialogFooter {
    DialogFooter::new().child(footer_slot(
        DialogClose::new().trigger(|b| b.label(tr("닫기", "Close"))),
    ))
}

/// 실패 알림. 사용자가 닫을 때까지 남긴다.
pub fn notify_error(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    error: &AppError,
) {
    let message: SharedString = match error.hint() {
        Some(hint) => format!("{}\n{hint}", error.message).into(),
        None => error.message.clone(),
    };
    window.push_notification(
        Notification::error(message).title(title).autohide(false),
        cx,
    );
}

/// 상태 검사 경고의 알림 종류. 같은 종류의 알림은 새것이 옛것을 바꿔, 검사가 오락가락해도 쌓이지 않는다.
pub struct UnhealthyNotice;

/// 상태 검사 경고 알림. 사용자가 볼 때까지 남고, 다음 경고가 오면 그것으로 바뀐다.
pub fn notify_unhealthy(window: &mut Window, cx: &mut App, message: impl Into<SharedString>) {
    window.push_notification(
        Notification::warning(message)
            .id::<UnhealthyNotice>()
            .autohide(false),
        cx,
    );
}

/// 성공 알림의 "폴더 열기" 버튼 ID.
pub const REVEAL_BUTTON_ID: &str = "notification-reveal";

/// 파일을 저장했다는 성공 알림. "폴더 열기"를 누르면 탐색기에서 그 항목을 골라 보여 준다.
/// 파일 전송 기록이 있으면 알림을 눌러 파일 전송 화면에서 그 전송을 본다.
/// 버튼이 있으므로 저절로 사라지지 않는다.
pub fn notify_saved(
    window: &mut Window,
    cx: &mut App,
    message: impl Into<SharedString>,
    path: std::path::PathBuf,
    transfer: Option<u64>,
) {
    use gpui_kit::component::button::Button;
    use gpui_kit::component::Sizable as _;
    let mut notification = Notification::success(message).action(move |_, _, cx| {
        let path = path.clone();
        Button::new(REVEAL_BUTTON_ID)
            .small()
            .outline()
            .label(tr("폴더 열기", "Show in folder"))
            .on_click(cx.listener(move |this, _, window, cx| {
                // 알림 전체의 누름(파일 전송에서 보기)으로 번지지 않게.
                cx.stop_propagation();
                crate::transfers::reveal(&path, cx);
                this.dismiss(window, cx);
            }))
    });
    if let Some(id) = transfer {
        notification =
            notification.on_click(move |_, _, cx| crate::transfers::show_transfer(id, cx));
    }
    window.push_notification(notification, cx);
}

/// 파일 전송이 끝났다는 성공 알림(저장한 파일이 없는 것: 이미지 불러오기·가져오기). 누르면
/// 파일 전송 화면에서 그 전송을 본다. 잠시 뒤 사라진다.
pub fn notify_transfer_done(
    window: &mut Window,
    cx: &mut App,
    message: impl Into<SharedString>,
    transfer: u64,
) {
    window.push_notification(
        Notification::success(message)
            .autohide(true)
            .on_click(move |_, _, cx| crate::transfers::show_transfer(transfer, cx)),
        cx,
    );
}

/// 파일 전송에 관한 알림(취소 등). 누르면 파일 전송 화면에서 그 전송을 본다. 잠시 뒤 사라진다.
pub fn notify_transfer_info(
    window: &mut Window,
    cx: &mut App,
    message: impl Into<SharedString>,
    transfer: u64,
) {
    window.push_notification(
        Notification::info(message)
            .autohide(true)
            .on_click(move |_, _, cx| crate::transfers::show_transfer(transfer, cx)),
        cx,
    );
}

/// 알림의 "파일 전송에서 보기" 버튼 ID.
pub const SHOW_TRANSFER_BUTTON_ID: &str = "notification-show-transfer";

/// 파일 전송 실패 알림. "파일 전송에서 보기"로 항목별 결과와 오류 전문을 본다.
pub fn notify_transfer_error(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    error: &AppError,
    transfer: u64,
) {
    use gpui_kit::component::button::Button;
    use gpui_kit::component::Sizable as _;
    // 사용자가 취소한 것은 오류가 아니다.
    if error.kind == wslc_core::ErrorKind::Cancelled {
        notify_transfer_info(
            window,
            cx,
            tr("전송을 취소했습니다.", "Transfer cancelled."),
            transfer,
        );
        return;
    }
    let message: SharedString = match error.hint() {
        Some(hint) => format!(
            "{}
{hint}",
            error.message
        )
        .into(),
        None => error.message.clone(),
    };
    window.push_notification(
        Notification::error(message)
            .title(title)
            .autohide(false)
            .action(move |_, _, cx| {
                Button::new(SHOW_TRANSFER_BUTTON_ID)
                    .small()
                    .outline()
                    .label(tr("파일 전송에서 보기", "Show in file transfers"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        crate::transfers::show_transfer(transfer, cx);
                        this.dismiss(window, cx);
                    }))
            }),
        cx,
    );
}

/// 안내 알림(실패가 아니라 할 수 없는 까닭). 사용자가 닫을 때까지 남긴다.
pub fn notify_warning(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
) {
    window.push_notification(
        Notification::warning(message).title(title).autohide(false),
        cx,
    );
}

/// 성공 알림. 잠시 뒤 사라진다.
pub fn notify_success(window: &mut Window, cx: &mut App, message: impl Into<SharedString>) {
    window.push_notification(Notification::success(message).autohide(true), cx);
}
