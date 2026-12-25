//! 헤드리스 UI 테스트.
//!
//! 실제 컴포넌트를 헤드리스 창에 그리고 클릭·키 입력을 보낸다. wslc는 부르지 않고
//! 가짜 백엔드를 쓴다. OS의 IME, 실제 픽셀, 실제 wslc 동작은 이 테스트로 확인되지 않는다.

mod activity;
mod bulk;
mod cleanup;
mod compose;
mod container_actions;
mod container_list;
mod container_tools;
mod dialogs;
mod endpoints;
mod engines;
mod export_import;
mod fake;
mod files;
mod health;
mod help;
mod image_transfer;
mod image_updates;
mod images_page;
mod live_updates;
mod logs_and_usage;
mod mcp_ids;
mod perf;
mod review_stage1;
mod review_stage2;
mod review_stage3;
mod review_stage4;
mod screenshots;
mod shell;
mod system_page;
mod terminal;
mod terminal_live;
mod toasts;
mod transfer;
mod transfers_page;
mod usage_page;
mod volumes_networks;

use gpui_kit::{App, Result, Task, TestAppContext};

/// 창 여는 작업을 끝까지 돌려 그 결과를 돌려준다(창은 비동기로 열린다).
fn opened<T: 'static>(
    cx: &mut TestAppContext,
    open: impl FnOnce(&mut App) -> Task<Result<T>>,
) -> T {
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = result.clone();
    cx.update(|cx| {
        let task = open(cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    cx.run_until_parked();
    let opened = result.borrow_mut().take();
    opened
        .expect("창 여는 작업이 끝나야 함")
        .expect("테스트 창 열기")
}
