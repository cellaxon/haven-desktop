//! 7단계: 시스템 화면(정보, 세션 종료, 앱 설정).

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};

use super::fake::*;
use crate::settings::{AppSettings, ThemeChoice};
use crate::shell::{AppConfig, Shell, ShellState};
use crate::system_view::{
    session_row_id, session_terminate_id, settings_node_id, SettingsNode, KEYS_INPUT_ID,
    POLL_INPUT_ID, SETTINGS_APPLY_ID, SETTINGS_ERROR_ID, SHELL_INPUT_ID, SYSTEM_ERROR_ID,
    SYSTEM_INFO_ID,
};
use crate::workspace::{Page, Workspace};

fn open_system(
    backend: &Arc<FakeBackend>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(None, cx);
    });
    let backend = backend.clone();
    let (window, shell) = crate::tests::opened(cx, |cx| {
        gpui_kit::open_window(test_window_options(), cx, |window, cx| {
            cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
        })
    });
    cx.run_until_parked();
    let workspace = shell.read_with(cx, |shell, _| match &shell.state {
        ShellState::Ready(workspace) => workspace.clone(),
        _ => panic!("준비 상태여야 함"),
    });
    click(window, Page::System.nav_id(), cx);
    (window, workspace)
}

fn click(window: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx)
    })
    .unwrap();
    cx.run_until_parked();
}

fn has(
    window: AnyWindowHandle,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut TestAppContext,
) -> bool {
    let id = id.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

/// 왼쪽 트리에서 항목을 고른다.
fn show(window: AnyWindowHandle, node: SettingsNode, cx: &mut TestAppContext) {
    click(window, settings_node_id(node), cx);
}

/// 터미널 묶음은 길어서 적용 버튼이 화면 아래에 있다. 내린 뒤 누른다.
fn apply_terminal(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            crate::terminal::look::PREVIEW_ID,
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-1200.))),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    click(window, SETTINGS_APPLY_ID, cx);
}

/// 입력란의 내용을 지우고 새로 쓴다.
fn replace(window: AnyWindowHandle, id: &'static str, text: &str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
        window.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn in_dialog(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn settings_tree_focus_state_is_observable(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    assert_focus_observable(window, cx);
}

#[gpui_kit::test]
fn shows_versions_and_sessions(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    assert!(has(window, SYSTEM_INFO_ID, cx));
    assert!(has(window, session_row_id("wslc-cli-me"), cx));
    assert!(has(window, session_row_id("build-box"), cx));
}

#[gpui_kit::test]
fn info_errors_are_shown_on_the_page(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_system(&backend, cx);
    *backend.info_error.lock().unwrap() = Some("세션 관리자에 연결할 수 없습니다".into());
    workspace.update(cx, |w, cx| w.system.update(cx, |s, cx| s.refresh(cx)));
    cx.run_until_parked();
    assert!(has(window, SYSTEM_ERROR_ID, cx));
}

#[gpui_kit::test]
fn terminating_a_session_asks_first(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    let before = backend.resource_calls();
    click(window, session_terminate_id("build-box"), cx);
    assert_eq!(
        backend.resource_calls(),
        before,
        "확인 전에는 아무것도 하지 않음"
    );
    in_dialog(window, "ok", cx);
    assert!(backend
        .resource_calls()
        .contains(&"--session build-box system session terminate".to_string()));
    // 다시 읽어 목록에서 사라진다. 컨테이너 목록도 다시 읽는다.
    assert!(!has(window, session_row_id("build-box"), cx));
    assert!(backend.list_calls() >= 2);
}

#[gpui_kit::test]
fn settings_apply_to_the_running_app_and_are_saved(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_system(&backend, cx);
    show(window, SettingsNode::Containers, cx);
    replace(window, POLL_INPUT_ID, "30", cx);
    replace(window, KEYS_INPUT_ID, "app, team", cx);
    click(window, SETTINGS_APPLY_ID, cx);
    show(window, SettingsNode::Terminal, cx);
    replace(window, SHELL_INPUT_ID, "/bin/bash", cx);
    apply_terminal(window, cx);
    assert!(!has(window, SETTINGS_ERROR_ID, cx));

    let (poll, shell) = workspace.read_with(cx, |w, cx| {
        let store = w.containers.read(cx).store.read(cx);
        (store.poll_interval(), store.terminal_shell.clone())
    });
    assert_eq!(poll, Duration::from_secs(30));
    assert_eq!(shell, "/bin/bash");
    let keys = workspace.read_with(cx, |w, cx| {
        w.containers
            .read(cx)
            .table
            .read(cx)
            .delegate()
            .group_keys
            .clone()
    });
    assert_eq!(keys, ["app", "team"]);
    let saved = cx.read(|cx| AppSettings::get(cx).clone());
    assert_eq!(saved.poll_interval_secs, 30);
    assert_eq!(saved.terminal_shell, "/bin/bash");
    assert_eq!(saved.group_label_keys, ["app", "team"]);
}

#[gpui_kit::test]
fn invalid_settings_are_not_applied(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_system(&backend, cx);
    show(window, SettingsNode::Terminal, cx);
    replace(window, SHELL_INPUT_ID, "bash -c x", cx);
    apply_terminal(window, cx);
    assert!(workspace.read_with(cx, |w, cx| w.system.read(cx).settings_error.is_some()));
    let shell = workspace.read_with(cx, |w, cx| {
        w.containers.read(cx).store.read(cx).terminal_shell.clone()
    });
    assert_eq!(shell, crate::store::DEFAULT_SHELL);
    assert_eq!(
        cx.read(|cx| AppSettings::get(cx).terminal_shell.clone()),
        crate::store::DEFAULT_SHELL
    );
}

#[gpui_kit::test]
fn theme_menu_choice_is_saved_and_repaints_with_its_palette(cx: &mut TestAppContext) {
    use crate::settings::AppTheme;
    use crate::theme_menu::{choose, current_label, SETTINGS_THEME_ID, SIDEBAR_THEME_ID};
    use gpui_kit::component::ActiveTheme as _;
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    show(window, SettingsNode::General, cx);
    // 사이드바 맨 아래와 설정 → 일반에 같은 테마 단추가 있다. 누르면 메뉴가 열린다.
    assert!(has(window, SIDEBAR_THEME_ID, cx));
    assert!(has(window, SETTINGS_THEME_ID, cx));
    click(window, SIDEBAR_THEME_ID, cx);

    let pick = |choice: ThemeChoice, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| choose(choice, window, cx))
            .unwrap();
        cx.run_until_parked();
    };
    pick(ThemeChoice::Fixed(AppTheme::CatppuccinMocha), cx);
    assert_eq!(
        cx.read(|cx| AppSettings::get(cx).theme),
        ThemeChoice::Fixed(AppTheme::CatppuccinMocha)
    );
    // Catppuccin Mocha의 바탕(base). 테마마다 밝기가 정해져 있어 다크로 바뀐다.
    assert!(cx.read(|cx| cx.theme().is_dark()));
    assert_eq!(
        cx.read(|cx| cx.theme().background),
        gpui_kit::rgb(0x1E1E2E).into()
    );
    assert_eq!(cx.read(current_label), "Catppuccin Mocha");

    pick(ThemeChoice::Fixed(AppTheme::SolarizedLight), cx);
    assert!(!cx.read(|cx| cx.theme().is_dark()));
    assert_eq!(
        cx.read(|cx| cx.theme().background),
        gpui_kit::rgb(0xFDF6E3).into()
    );

    // 시스템 설정을 따르면 지금 밝기의 기본 테마를 쓰고, 단추에 그 이름을 괄호로 보인다.
    pick(ThemeChoice::System, cx);
    assert_eq!(
        cx.read(|cx| AppSettings::get(cx).theme),
        ThemeChoice::System
    );
    let applied = cx.read(crate::style::applied_theme);
    assert_eq!(
        applied,
        AppTheme::default_for(cx.read(|cx| cx.theme().is_dark()))
    );
    assert!(cx.read(current_label).contains(applied.label()));
}

#[gpui_kit::test]
fn language_choice_is_saved_and_asks_for_restart(cx: &mut TestAppContext) {
    use crate::settings::LanguageChoice;
    use crate::system_view::{language_id, LANGUAGE_NOTE_ID};
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    show(window, SettingsNode::General, cx);
    // 테스트 화면은 한국어로 돈다.
    click(window, language_id(LanguageChoice::En), cx);
    assert_eq!(
        cx.read(|cx| AppSettings::get(cx).language),
        LanguageChoice::En
    );
    // 실행 중인 화면은 그대로이므로 다시 시작하라고 알린다.
    assert!(has(window, LANGUAGE_NOTE_ID, cx));
    // 지금 언어를 고르면 바뀌는 것이 없으므로 알리지 않는다. 환경 변수는 설정보다 앞서므로,
    // 영어 스크린샷을 찍으려고 변수를 둔 채 돌리면 이 부분은 확인할 수 없다.
    if std::env::var_os(wslc_core::i18n::ENV_VAR).is_some()
        || std::env::var_os(wslc_core::i18n::LEGACY_ENV_VAR).is_some()
    {
        return;
    }
    click(window, language_id(LanguageChoice::Ko), cx);
    assert!(!has(window, LANGUAGE_NOTE_ID, cx));
}

// ── 7단계 리뷰 ──

#[gpui_kit::test]
fn sessions_named_after_korean_user_names_can_be_terminated(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    backend.info.lock().unwrap().server.sessions[0].name = "wslc-cli-홍길동".into();
    let (window, _workspace) = open_system(&backend, cx);
    click(window, session_terminate_id("wslc-cli-홍길동"), cx);
    in_dialog(window, "ok", cx);
    assert!(backend
        .resource_calls()
        .contains(&"--session wslc-cli-홍길동 system session terminate".to_string()));
    assert!(!has(window, session_row_id("wslc-cli-홍길동"), cx));
}

#[gpui_kit::test]
fn app_version_is_shown_for_bug_reports(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    show(window, SettingsNode::Diagnostics, cx);
    assert!(has(window, crate::system_view::APP_VERSION_ID, cx));
    assert_eq!(crate::system_view::APP_VERSION, env!("CARGO_PKG_VERSION"));
}

// ── 트레이·자동 시작 ──

#[gpui_kit::test]
fn close_to_tray_is_on_by_default_and_can_be_turned_off(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    show(window, SettingsNode::Background, cx);
    assert!(cx.update(|cx| AppSettings::get(cx).close_to_tray));
    click(window, crate::system_view::CLOSE_TO_TRAY_ID, cx);
    assert!(!cx.update(|cx| AppSettings::get(cx).close_to_tray));
}

#[gpui_kit::test]
fn autostart_switch_registers_and_unregisters(cx: &mut TestAppContext) {
    use crate::autostart::State;
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_system(&backend, cx);
    show(window, SettingsNode::Background, cx);
    let system = workspace.read_with(cx, |w, _| w.system.clone());
    // 시험용 키를 쓴다(실제 Run 키가 아님).
    system.read_with(cx, |s, _| assert_eq!(s.autostart_state, State::Off));
    click(window, crate::system_view::AUTOSTART_ID, cx);
    system.read_with(cx, |s, _| assert_eq!(s.autostart_state, State::On));
    click(window, crate::system_view::AUTOSTART_ID, cx);
    system.read_with(cx, |s, _| {
        assert_eq!(s.autostart_state, State::Off);
        s.autostart.cleanup();
    });
}

#[gpui_kit::test]
fn the_diagnostics_section_offers_a_masked_copy(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    show(window, SettingsNode::Diagnostics, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        // 아래쪽이라 화면 밖일 수 있다. 그려졌는지만 본다(누르면 실제 로그 폴더에 파일을 쓴다).
        assert!(!window.find_all(crate::system_view::SHARE_LOG_ID).is_empty());
    })
    .unwrap();
}

// ── 설정 트리와 터미널 설정 ──

#[gpui_kit::test]
fn the_tree_shows_one_group_at_a_time_and_follows_the_keyboard(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_system(&backend, cx);
    let system = workspace.read_with(cx, |w, _| w.system.clone());
    assert!(has(window, SYSTEM_INFO_ID, cx));
    assert!(!has(window, POLL_INPUT_ID, cx), "다른 묶음은 그리지 않는다");
    show(window, SettingsNode::Containers, cx);
    assert!(has(window, POLL_INPUT_ID, cx));
    assert!(!has(window, SYSTEM_INFO_ID, cx));
    // 위·아래 화살표로 옮긴다(트리를 누르면 트리에 포커스가 간다).
    cx.update_window(window, |_, window, cx| window.press("down", cx))
        .unwrap();
    cx.run_until_parked();
    system.read_with(cx, |s, _| assert_eq!(s.node, SettingsNode::Terminal));
    // 왼쪽 화살표로 설정 묶음을 접으면 안 항목이 숨고 첫 항목으로 간다.
    cx.update_window(window, |_, window, cx| window.press("left", cx))
        .unwrap();
    cx.run_until_parked();
    system.read_with(cx, |s, _| {
        assert!(!s.group_open);
        assert_eq!(s.node, SettingsNode::System);
    });
    assert!(!has(window, settings_node_id(SettingsNode::Terminal), cx));
    click(window, crate::system_view::SETTINGS_GROUP_ID, cx);
    assert!(has(window, settings_node_id(SettingsNode::Terminal), cx));
}

#[gpui_kit::test]
fn terminal_font_size_and_cursor_are_saved(cx: &mut TestAppContext) {
    use crate::settings::CursorChoice;
    use crate::system_view::{
        cursor_id, terminal_font_id, FONT_SIZE_INPUT_ID, LINE_HEIGHT_INPUT_ID, SCROLLBACK_INPUT_ID,
    };
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open_system(&backend, cx);
    show(window, SettingsNode::Terminal, cx);
    // 내장 글꼴은 늘 목록 맨 앞에 있다.
    assert!(has(
        window,
        terminal_font_id(crate::terminal::look::BUNDLED_FONT),
        cx
    ));
    assert!(has(window, crate::terminal::look::PREVIEW_ID, cx));
    workspace.update(cx, |w, cx| {
        w.system
            .update(cx, |s, cx| s.set_terminal_font("Consolas".into(), cx))
    });
    click(window, cursor_id(CursorChoice::Bar), cx);
    replace(window, FONT_SIZE_INPUT_ID, "18", cx);
    replace(window, LINE_HEIGHT_INPUT_ID, "1.5", cx);
    replace(window, SCROLLBACK_INPUT_ID, "20000", cx);
    apply_terminal(window, cx);
    let error = workspace.read_with(cx, |w, cx| w.system.read(cx).settings_error.clone());
    assert_eq!(error, None);
    let saved = cx.read(|cx| AppSettings::get(cx).clone());
    assert_eq!(saved.terminal_font, "Consolas");
    assert_eq!(saved.terminal_cursor, CursorChoice::Bar);
    assert_eq!(saved.terminal_font_size, 18.);
    assert_eq!(saved.terminal_line_height, 1.5);
    assert_eq!(saved.terminal_scrollback, 20000);
    let look = cx.read(crate::terminal::look::Look::current);
    assert_eq!(look.family.as_ref(), "Consolas");
    assert_eq!(look.size, 18.);

    // 범위 밖은 저장하지 않고 까닭을 보인다.
    replace(window, FONT_SIZE_INPUT_ID, "64", cx);
    apply_terminal(window, cx);
    assert!(workspace.read_with(cx, |w, cx| w.system.read(cx).settings_error.is_some()));
    assert_eq!(cx.read(|cx| AppSettings::get(cx).terminal_font_size), 18.);
}

#[gpui_kit::test]
fn each_page_applies_only_its_own_fields(cx: &mut TestAppContext) {
    use crate::system_view::FONT_SIZE_INPUT_ID;
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open_system(&backend, cx);
    // 컨테이너 쪽에 잘못된 값을 두고 저장하지 않은 채 터미널로 간다.
    show(window, SettingsNode::Containers, cx);
    replace(window, POLL_INPUT_ID, "1", cx);
    click(window, SETTINGS_APPLY_ID, cx);
    assert!(has(window, SETTINGS_ERROR_ID, cx));
    show(window, SettingsNode::Terminal, cx);
    assert!(
        !has(window, SETTINGS_ERROR_ID, cx),
        "앞 묶음의 오류는 지운다"
    );
    replace(window, FONT_SIZE_INPUT_ID, "16", cx);
    apply_terminal(window, cx);
    assert!(
        !has(window, SETTINGS_ERROR_ID, cx),
        "보이지 않는 칸 때문에 막히지 않는다"
    );
    let saved = cx.read(|cx| AppSettings::get(cx).clone());
    assert_eq!(saved.terminal_font_size, 16.);
    assert_eq!(
        saved.poll_interval_secs, 5,
        "다른 묶음의 고치다 둔 값은 저장하지 않는다"
    );
}
