//! 테스트 공통 준비 코드. 가짜 백엔드와 본보기 자료는 [`crate::demo`]에 있다.

use std::sync::Arc;

use gpui_kit::{
    px, size, test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Bounds, Entity, Point,
    TestAppContext, WindowBounds, WindowOptions,
};

pub use crate::demo::*;

use crate::container_list::{ContainerList, ListOptions};
use crate::store::Store;

/// 관찰된 모든 요소의 초점 상태를 읽는다. 초점을 받는 요소가 `.test_support()` 없이
/// `track_focus`를 쓰면 GPUI Kit이 여기서 패닉한다. 자동 점검(MCP)의 `snapshot`도 같은 값을 읽는다.
pub fn assert_focus_observable(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        for e in gpui_kit::base::test_support::snapshots(window) {
            let _ = e.focused();
        }
    })
    .unwrap();
}

pub fn test_window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: Point::default(),
            size: size(px(1100.), px(680.)),
        })),
        ..Default::default()
    }
}

/// 컨테이너 목록 화면을 헤드리스 창에 띄우고 첫 목록 조회가 끝날 때까지 기다린다.
pub fn mount_list(
    backend: Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<ContainerList>, Entity<Store>) {
    mount_list_with(backend, ListOptions::default(), cx)
}

pub fn mount_list_with(
    backend: Arc<FakeBackend>,
    options: ListOptions,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<ContainerList>, Entity<Store>) {
    cx.update(gpui_kit::init);
    let (window, view) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            let store = cx.new(|cx| Store::new(backend, POLL, cx));
            cx.new(|cx| ContainerList::new(store, "wslc test", options, window, cx))
        })
    });
    cx.run_until_parked();
    let store = view.read_with(cx, |view, _| view.store.clone());
    (window, view, store)
}

pub fn state_of(store: &Entity<Store>, id: &str, cx: &mut TestAppContext) -> String {
    store.read_with(cx, |store, _| {
        store
            .containers
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.state.clone())
            .expect("컨테이너가 목록에 있어야 함")
    })
}
