//! 컨테이너 "더 보기": 세션 Docker로 하는 일과 연결.

use gpui_kit::{test::TestWindowExt as _, AnyWindowHandle, AppContext as _, TestAppContext};

use super::fake::*;
use crate::container_tools as tools;
use crate::ui::TEXT_DIALOG_ID;

fn has_text_dialog(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(TEXT_DIALOG_ID).is_some()
    })
    .unwrap()
}

#[gpui_kit::test]
fn pause_and_resume_go_through_the_session_docker(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = mount_list(backend.clone(), cx);
    // 하나씩 끝낸다: 한꺼번에 띄우면 두 백그라운드 작업의 순서는 정해져 있지 않다.
    for paused in [false, true] {
        cx.update_window(window, |_, window, cx| {
            tools::toggle_pause(&store, APP, paused, window, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(
        *backend.session_docker_calls.lock().unwrap(),
        [format!("pause {APP}"), format!("unpause {APP}")]
    );
}

#[gpui_kit::test]
fn changed_files_and_processes_open_a_text_dialog(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend
        .session_docker_output
        .lock()
        .unwrap()
        .insert("diff".into(), "C /tmp\nA /tmp/x\n".into());
    let (window, _view, store) = mount_list(backend.clone(), cx);
    cx.update_window(window, |_, window, cx| {
        tools::show_changes(&store, APP, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert!(has_text_dialog(window, cx));
    assert_eq!(
        *backend.session_docker_calls.lock().unwrap(),
        [format!("diff {APP}")]
    );
}

#[gpui_kit::test]
fn attach_opens_a_terminal_with_wslc_attach(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = mount_list(backend.clone(), cx);
    let before = cx.windows().len();
    cx.update_window(window, |_, window, cx| {
        tools::attach(&store, APP, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), before + 1, "터미널 창이 열린다");
}

#[::core::prelude::v1::test]
fn a_command_outside_the_list_never_runs() {
    let backend = FakeBackend::with_samples();
    let args: Vec<String> = ["rename", APP, "other"].map(String::from).to_vec();
    assert!(
        wslc_core::Backend::session_docker(backend.as_ref(), &args).is_err(),
        "이름 바꾸기는 wslc가 따라가지 못해 막는다"
    );
    assert!(backend.session_docker_calls.lock().unwrap().is_empty());
}

#[gpui_kit::test]
fn recreate_fills_the_form_then_replaces_the_container(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    let (window, _view, store) = mount_list(backend.clone(), cx);
    cx.update_window(window, |_, window, cx| {
        tools::open_recreate(&store, APP, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    // 양식이 채워져 열린다(포트·명령·라벨). 바로 실행하면 멈추고 지운 뒤 새로 만든다.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(crate::run_form::RUN_REPLACE_ID).is_some());
        window
            .within("dialog")
            .click(crate::run_form::RUN_SUBMIT_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    let calls = backend.calls();
    let stop = calls
        .iter()
        .position(|c| c == &format!("stop {APP}"))
        .expect("stop");
    let remove = calls
        .iter()
        .position(|c| c.starts_with(&format!("remove {APP}")))
        .expect("remove");
    assert!(stop < remove, "{calls:?}");
    let runs = backend.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].command, ["run", "--port", "80"]);
    assert_eq!(runs[0].ports.len(), 1);
    assert_eq!(runs[0].advanced.labels, ["com.example.team=web"]);
}

#[gpui_kit::test]
fn recreate_reopens_the_form_when_the_new_container_fails(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    *backend.fail_runs.lock().unwrap() = true;
    let (window, _view, store) = mount_list(backend.clone(), cx);
    cx.update_window(window, |_, window, cx| {
        tools::open_recreate(&store, APP, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window
            .within("dialog")
            .click(crate::run_form::RUN_SUBMIT_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    // 지운 뒤 실패: 양식이 같은 값으로 다시 열리고, 지울 컨테이너가 없으니 바꾸기 선택은 없다.
    assert!(backend
        .calls()
        .iter()
        .any(|c| c.starts_with(&format!("remove {APP}"))));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(crate::run_form::RUN_SUBMIT_ID).is_some(),
            "다시 열림"
        );
        assert!(window.try_find(crate::run_form::RUN_REPLACE_ID).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn keeping_the_container_needs_a_different_name(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _view, store) = mount_list(backend.clone(), cx);
    cx.update_window(window, |_, window, cx| {
        tools::open_recreate(&store, APP, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window
            .within("dialog")
            .click(crate::run_form::RUN_REPLACE_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window
            .within("dialog")
            .click(crate::run_form::RUN_SUBMIT_ID, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(crate::run_form::RUN_ERROR_ID).is_some());
    })
    .unwrap();
    assert!(backend.runs.lock().unwrap().is_empty());
    assert!(!backend.calls().iter().any(|c| c.starts_with("remove")));
}
