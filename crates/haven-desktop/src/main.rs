// 릴리스 빌드에서는 콘솔 창을 띄우지 않는다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activity_view;
#[cfg(feature = "automation")]
mod automation;
mod autostart;
mod bulk;
mod check_column;
mod clash_dialog;
mod cleanup;
mod compose_view;
mod container_detail;
mod container_files;
mod container_list;
mod container_logs;
mod container_rows;
mod container_table;
mod container_tools;
#[cfg(any(test, feature = "automation"))]
mod demo;
mod dist;
mod endpoints_view;
mod engine_settings;
mod engines;
mod file_prompt;
mod file_transfer;
mod help;
mod image_store;
mod image_table;
mod image_updates;
mod images_view;
mod local_files;
mod networks_view;
mod path_bar;
mod resource_store;
mod resource_table;
mod retry;
mod run_form;
mod selection;
mod settings;
mod shell;
mod single_instance;
mod store;
mod style;
mod system_view;
mod terminal;
#[cfg(test)]
mod tests;
mod theme_menu;
mod toast;
mod transfers;
mod transfers_view;
mod tray;
mod ui;
mod usage_view;
mod volumes_view;
mod window_frame;
mod workspace;

use std::sync::Arc;

use container_list::ListOptions;
use gpui_kit::*;
use settings::{apply_theme, AppSettings, SettingsFile, ThemeChoice};
use shell::{AppConfig, Shell};
use wslc_core::{diag, Wslc};

fn main() {
    // 자동 점검 모드는 사용자 앱과 따로 돈다(설정 폴더, 단일 실행, 트레이, 알림 모두 따로).
    #[cfg(feature = "automation")]
    if automation::requested() {
        automation::run();
        return;
    }
    // 앞선 이름(WSLC Desktop) 때의 설정·로그 폴더를 먼저 옮긴다(로그 폴더도 바뀌므로 로그를 열기 전에).
    let migrated = dist::migrate_legacy_dirs(settings::channel());
    if let Some(path) = settings::log_path() {
        // 로그를 못 열어도 앱은 동작해야 한다.
        let _ = diag::init(&path);
    }
    // 배포 빌드에는 콘솔이 없으므로 패닉을 진단 로그에 남긴다.
    diag::install_panic_hook();
    for note in &migrated {
        diag::info(note);
    }
    diag::info(&format!(
        "haven-desktop {} 시작 (배포 경로: {})",
        env!("CARGO_PKG_VERSION"),
        settings::channel().label()
    ));

    // 이미 떠 있으면 그 창을 앞으로 가져오고 끝낸다. 가드는 앱이 끝날 때까지 들고 있는다.
    let Some(_instance) = single_instance::acquire() else {
        diag::info("이미 실행 중이라 기존 창을 앞으로 가져오고 끝냄");
        return;
    };

    // 앞선 이름으로 켜 둔 로그인 시 자동 시작을 새 이름으로 옮긴다(패키지는 매니페스트가 맡는다).
    // 개발 빌드(cargo run)는 하지 않는다. target\debug의 실행 파일이 로그인 때 뜨게 될 수 있다.
    if !cfg!(debug_assertions) && !matches!(settings::channel(), dist::Channel::Packaged(_)) {
        if let Some(note) = std::env::current_exe()
            .ok()
            .and_then(|exe| autostart::migrate_legacy(&exe))
        {
            diag::info(&note);
        }
    }

    // 자동 시작으로 떴으면 창을 보이지 않고 트레이로만 시작한다.
    let background = std::env::args().any(|a| a == autostart::BACKGROUND_ARG);

    application().with_assets(style::AppAssets).run(move |cx| {
        init(cx);
        AppSettings::init(settings::settings_path().map(SettingsFile::new), cx);
        // 터미널 기본 글꼴(D2Coding)을 넣고, 설정의 글꼴이 지워졌으면 그것으로 되돌린다.
        terminal::look::register_bundled_font(cx);
        terminal::look::fall_back_if_missing(cx);
        // 토스트 알림 앱 ID(zip·소스 사본만 사용자 레지스트리에 등록). 끝낼 때 이 앱의 알림을
        // 알림 센터에서 지운다(끝난 앱의 알림은 눌러도 열 것이 없다).
        toast::init();
        cx.on_app_quit(|_| {
            toast::clear();
            async {}
        })
        .detach();
        // 파일 전송 기록은 경로가 들어 로컬 데이터 폴더에 둔다(로밍하지 않음). 설정 폴더의 옛
        // "내려받은 파일" 목록은 처음 한 번 옮긴다.
        transfers::Transfers::init(
            settings::local_data_dir().map(|d| d.join("transfers.jsonl")),
            settings::settings_path().and_then(|p| p.parent().map(|d| d.join("downloads.json"))),
            cx,
        );
        let settings = AppSettings::get(cx).clone();
        // 화면을 만들기 전에 언어를 정한다. 표와 메뉴가 만들 때 문구를 담아 둔다.
        let lang = wslc_core::i18n::init(settings.language.lang());
        diag::info(&format!("화면 언어: {}", lang.code()));
        apply_theme(settings.theme, None, cx);

        // 마지막 창이 닫히면 앱을 끝낸다.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let displays: Vec<_> = cx.displays().iter().map(|d| d.bounds()).collect();
        let window_bounds = settings
            .window
            .and_then(|saved| saved.restore(&displays))
            .unwrap_or_else(|| {
                WindowBounds::Windowed(Bounds::centered(None, size(px(1100.), px(680.)), cx))
            });

        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            show: !background,
            focus: !background,
            titlebar: Some(TitlebarOptions {
                title: Some(single_instance::WINDOW_TITLE.into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        let wslc = Arc::new(Wslc::new());
        diag::info(&format!("wslc 경로: {}", wslc.runner().program().display()));
        // wslc와 설정에서 켠 배포판의 Docker Engine을 함께 다룬다.
        let multi = Arc::new(wslc_core::engine::Multi::new(wslc));
        engines::init(multi.clone(), &settings.docker_distros, cx);
        let backend: Arc<dyn wslc_core::Backend> = multi;
        let config = AppConfig {
            poll_interval: settings.poll_interval(),
            list: ListOptions {
                group_label_keys: settings.group_label_keys.clone(),
                group_by_label: settings.group_by_label,
            },
            terminal_shell: settings.terminal_shell.clone(),
        };
        let opened = window_frame::open(
            single_instance::WINDOW_TITLE,
            options,
            cx,
            move |window, cx| {
                // 창을 닫을 때 위치와 크기를 저장한다. 트레이가 있고 설정이 켜져 있으면 끝내지 않고
                // 숨긴다(끝내기는 트레이 메뉴에서).
                window.on_window_should_close(cx, |window, cx| {
                    tray::save_window_bounds(window, cx);
                    if tray::is_installed(cx) && AppSettings::get(cx).close_to_tray {
                        tray::hide_main_window();
                        return false;
                    }
                    // 주 창을 닫으면 앱을 끝낸다. 터미널 창만 남아 주 창 없이 떠 있지 않게 한다.
                    cx.defer(|cx| cx.quit());
                    true
                });
                // 사이드바·설정 화면에서 테마를 바꿀 수 있으므로 늘 지켜보고, 지금 설정이 "시스템"일 때만 따른다.
                window
                    .observe_window_appearance(|window, cx| {
                        if AppSettings::get(cx).theme == ThemeChoice::System {
                            apply_theme(ThemeChoice::System, Some(window), cx);
                            window.refresh();
                        }
                    })
                    .detach();
                cx.new(|cx| Shell::new(backend, config, window, cx))
            },
        );
        // 창을 못 열면(그래픽 장치 오류 등) 할 수 있는 것이 없다. 비정상 종료 대신 기록을 남기고 끝낸다.
        cx.spawn(async move |cx| {
            let opened = opened.await;
            cx.update(|cx| match opened {
                Ok((window, shell)) => tray::install(window, shell, cx),
                Err(err) => {
                    diag::warn(&format!("창을 열 수 없어 끝냄: {err}"));
                    cx.quit();
                }
            });
        })
        .detach();
    });
}
