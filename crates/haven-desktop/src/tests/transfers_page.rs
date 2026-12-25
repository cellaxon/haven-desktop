//! 파일 전송 화면: 거르개, 찾기, 상세, 오른쪽 클릭, 키보드, 알림에서 열기, 사이드바 진행 수, 지우기.

use std::sync::Arc;

use gpui_kit::{
    test::TestWindowExt as _, AnyWindowHandle, AppContext as _, Entity, TestAppContext,
};
use wslc_core::transfers::{Direction, Replace, Status, TransferItem, TransferKind};

use super::fake::*;
use crate::settings::AppSettings;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::transfers::Transfers;
use crate::transfers_view::{
    transfer_filter_id, transfer_item_reveal_id, transfer_row_id, Filter, TRANSFERS_CLEAR_ID,
    TRANSFERS_EMPTY_ID, TRANSFERS_SEARCH_ID, TRANSFER_DETAIL_ID,
};
use crate::workspace::{Page, Workspace};

fn open(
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

/// 본보기 전송 세 개: 올림 완료, 내림 실패, 내림 진행 중. 번호를 돌려준다.
fn seed(cx: &mut TestAppContext) -> (u64, u64, u64) {
    let list = cx.update(Transfers::get);
    let ids = list.update(cx, |t, cx| {
        let up = t.begin(
            TransferKind::Files,
            Direction::Up,
            "web".into(),
            Some(APP.into()),
            vec![TransferItem::new(
                r"C:\work\app.conf",
                "/etc/app.conf",
                Some(Replace::New),
            )],
            cx,
        );
        t.finish_one(up, Ok(Some(3)), None, cx);
        let failed = t.begin(
            TransferKind::ImageSave,
            Direction::Down,
            "postgres:16-alpine".into(),
            None,
            vec![TransferItem::new(
                "postgres:16-alpine",
                r"D:\backup\pg.tar",
                Some(Replace::Overwrote),
            )],
            cx,
        );
        t.finish_one(failed, Err("disk full".into()), None, cx);
        let running = t.begin(
            TransferKind::Files,
            Direction::Down,
            "db".into(),
            None,
            vec![
                TransferItem::new("/var/log/a.log", r"C:\logs\a.log", Some(Replace::New)),
                TransferItem::new("/var/log/b.log", r"C:\logs\b.log", Some(Replace::Skipped)),
            ],
            cx,
        );
        (up, failed, running)
    });
    cx.run_until_parked();
    ids
}

fn visible_ids(workspace: &Entity<Workspace>, cx: &mut TestAppContext) -> Vec<u64> {
    workspace.read_with(cx, |w, cx| w.transfers.read(cx).visible_ids(cx))
}

#[gpui_kit::test]
fn transfers_page_focus_state_is_observable(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open(&backend, cx);
    click(window, Page::Transfers.nav_id(), cx);
    seed(cx);
    assert_focus_observable(window, cx);
}

#[gpui_kit::test]
fn filters_and_search_narrow_the_list(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    click(window, Page::Transfers.nav_id(), cx);
    assert!(has(window, TRANSFERS_EMPTY_ID, cx), "기록이 없으면 빈 화면");
    let (up, failed, running) = seed(cx);
    assert_eq!(
        visible_ids(&workspace, cx),
        [running, failed, up],
        "최근 것부터"
    );
    click(window, transfer_filter_id(Filter::Up), cx);
    assert_eq!(visible_ids(&workspace, cx), [up]);
    click(window, transfer_filter_id(Filter::Down), cx);
    assert_eq!(visible_ids(&workspace, cx), [running, failed]);
    click(window, transfer_filter_id(Filter::Failed), cx);
    assert_eq!(visible_ids(&workspace, cx), [failed]);
    click(window, transfer_filter_id(Filter::All), cx);
    // 경로로 찾는다(대소문자 무시).
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(TRANSFERS_SEARCH_ID, cx);
        window.input(r"D:\BACKUP", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(visible_ids(&workspace, cx), [failed]);
}

#[gpui_kit::test]
fn a_selected_row_shows_details_and_the_keyboard_moves(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (_up, failed, running) = seed(cx);
    click(window, Page::Transfers.nav_id(), cx);
    assert!(
        !has(window, TRANSFER_DETAIL_ID, cx),
        "고르기 전에는 상세가 없다"
    );
    click(window, transfer_row_id(running), cx);
    assert!(has(window, TRANSFER_DETAIL_ID, cx));
    // 상세에 항목마다 탐색기에서 보기 단추(건너뛴 것 포함 두 항목).
    assert!(has(window, transfer_item_reveal_id(running, 0), cx));
    assert!(has(window, transfer_item_reveal_id(running, 1), cx));
    let selected =
        |cx: &mut TestAppContext| workspace.read_with(cx, |w, cx| w.transfers.read(cx).selected);
    assert_eq!(selected(cx), Some(running));
    cx.update_window(window, |_, window, cx| window.press("down", cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(selected(cx), Some(failed));
    cx.update_window(window, |_, window, cx| window.press("up", cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(selected(cx), Some(running));
}

#[gpui_kit::test]
fn a_notification_opens_the_page_on_that_transfer(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (_, failed, _) = seed(cx);
    // 다른 거르개로 가려져 있어도 푼다.
    click(window, Page::Transfers.nav_id(), cx);
    click(window, transfer_filter_id(Filter::Up), cx);
    click(window, Page::Containers.nav_id(), cx);
    cx.update_window(window, |_, window, cx| {
        crate::ui::notify_transfer_error(
            window,
            cx,
            "저장하지 못함",
            &crate::store::AppError {
                kind: wslc_core::ErrorKind::Cli,
                message: "disk full".into(),
            },
            failed,
        );
    })
    .unwrap();
    cx.run_until_parked();
    // 알림이 들어오는 움직임이 끝난 뒤 누른다.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(
        has(window, crate::ui::SHOW_TRANSFER_BUTTON_ID, cx),
        "알림에 단추가 있다"
    );
    click(window, crate::ui::SHOW_TRANSFER_BUTTON_ID, cx);
    workspace.read_with(cx, |w, cx| {
        assert_eq!(w.page, Page::Transfers);
        let view = w.transfers.read(cx);
        assert_eq!(view.selected, Some(failed));
        assert_eq!(view.filter, Filter::All);
    });
    assert!(has(window, TRANSFER_DETAIL_ID, cx));
}

/// Delete는 고른 전송의 기록만 지우고(파일은 그대로) 다음 줄을 고른다. 진행 중인 것은 남는다.
#[gpui_kit::test]
fn delete_removes_one_record_and_moves_on(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (up, failed, running) = seed(cx);
    click(window, Page::Transfers.nav_id(), cx);
    click(window, transfer_row_id(failed), cx);
    let selected =
        |cx: &mut TestAppContext| workspace.read_with(cx, |w, cx| w.transfers.read(cx).selected);
    let press = |key: &'static str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| window.press(key, cx))
            .unwrap();
        cx.run_until_parked();
    };
    press("delete", cx);
    assert_eq!(visible_ids(&workspace, cx), [running, up]);
    assert_eq!(selected(cx), Some(up), "다음 줄");
    press("delete", cx);
    assert_eq!(visible_ids(&workspace, cx), [running]);
    assert_eq!(selected(cx), Some(running), "마지막 줄이면 앞 줄");
    press("delete", cx);
    assert_eq!(
        visible_ids(&workspace, cx),
        [running],
        "진행 중인 것은 지우지 않는다"
    );
    let list = cx.update(Transfers::get);
    list.read_with(cx, |t, _| assert_eq!(t.running(), 1));
}

/// 진행 중인 줄의 메뉴에는 지우기가 없고, Ctrl+Delete는 지우지 않으며, 고르지 않은 줄을 메뉴로
/// 지워도 고른 것은 그대로다.
#[gpui_kit::test]
fn removing_leaves_running_rows_and_the_selection_alone(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (up, failed, running) = seed(cx);
    click(window, Page::Transfers.nav_id(), cx);
    let keys = |keys: &[&'static str], cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            for key in keys {
                window.press(key, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    let right_click = |id: u64, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(transfer_row_id(id), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    // 진행 중인 줄: 맨 끝 항목은 "탐색기에서 보기"(지우기가 아니다).
    right_click(running, cx);
    keys(&["up", "enter"], cx);
    assert_eq!(visible_ids(&workspace, cx), [running, failed, up]);
    click(window, transfer_row_id(failed), cx);
    keys(&["ctrl-delete", "shift-delete"], cx);
    assert_eq!(visible_ids(&workspace, cx), [running, failed, up]);
    // 고르지 않은 줄을 메뉴로 지운다.
    right_click(up, cx);
    keys(&["up", "enter"], cx);
    assert_eq!(visible_ids(&workspace, cx), [running, failed]);
    let selected = workspace.read_with(cx, |w, cx| w.transfers.read(cx).selected);
    assert_eq!(selected, Some(failed));
}

/// 오른쪽 클릭 메뉴의 "기록에서 지우기"(맨 끝).
#[gpui_kit::test]
fn right_click_removes_a_record(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (up, failed, running) = seed(cx);
    click(window, Page::Transfers.nav_id(), cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(transfer_row_id(up), cx);
    })
    .unwrap();
    cx.run_until_parked();
    // 탐색기에서 보기, 보낸 경로 복사, 받은 경로 복사, 컨테이너 열기, (구분선), 기록에서 지우기.
    cx.update_window(window, |_, window, cx| {
        for key in ["up", "enter"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(visible_ids(&workspace, cx), [running, failed]);
}

#[gpui_kit::test]
fn right_click_copies_paths(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open(&backend, cx);
    let (up, _, _) = seed(cx);
    click(window, Page::Transfers.nav_id(), cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(transfer_row_id(up), cx);
    })
    .unwrap();
    cx.run_until_parked();
    // 탐색기에서 보기, 보낸 경로 복사, 받은 경로 복사, 컨테이너 열기.
    cx.update_window(window, |_, window, cx| {
        for key in ["down", "down", "enter"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some(r"C:\work\app.conf"));
}

#[gpui_kit::test]
fn opening_the_container_uses_its_id(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    // 이름이 바뀌었어도 id로 연다.
    cx.update_window(window, |_, window, cx| {
        workspace.update(cx, |w, cx| {
            w.open_container(Some(APP), "renamed-meanwhile", window, cx)
        })
    })
    .unwrap();
    cx.run_until_parked();
    let opened = workspace.read_with(cx, |w, cx| {
        w.containers
            .read(cx)
            .detail
            .as_ref()
            .map(|d| d.read(cx).id.clone())
    });
    assert_eq!(opened.as_deref(), Some(APP));
}

#[gpui_kit::test]
fn the_sidebar_counts_running_transfers_and_clear_keeps_them(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open(&backend, cx);
    let (_, _, running) = seed(cx);
    assert_eq!(cx.update(|cx| crate::transfers::running_count(cx)), 1);
    click(window, Page::Transfers.nav_id(), cx);
    click(window, TRANSFERS_CLEAR_ID, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let list = cx.update(Transfers::get);
    list.read_with(cx, |t, _| {
        assert_eq!(t.entries().len(), 1, "진행 중인 것만 남는다");
        assert_eq!(t.entries()[0].id, running);
    });
    // 끝나면 사이드바 수가 사라진다.
    list.update(cx, |t, cx| {
        t.set_item(running, 0, Status::Done, None, cx);
        t.finish(running, cx);
    });
    assert_eq!(cx.update(|cx| crate::transfers::running_count(cx)), 0);
}

#[gpui_kit::test]
fn the_keyboard_works_right_after_opening_the_page(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (_, _, running) = seed(cx);
    click(window, Page::Transfers.nav_id(), cx);
    cx.update_window(window, |_, window, cx| window.press("down", cx))
        .unwrap();
    cx.run_until_parked();
    let selected = workspace.read_with(cx, |w, cx| w.transfers.read(cx).selected);
    assert_eq!(selected, Some(running), "목록에 초점이 있어 바로 고른다");
    // 찾기 칸에 초점이 있으면 위·아래·Enter는 목록이 받지 않는다.
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(TRANSFERS_SEARCH_ID, cx);
        window.press("down", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let selected = workspace.read_with(cx, |w, cx| w.transfers.read(cx).selected);
    assert_eq!(selected, Some(running));
}

#[gpui_kit::test]
fn a_cleared_transfer_is_not_selected(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (up, _, _) = seed(cx);
    click(window, Page::Transfers.nav_id(), cx);
    click(window, transfer_row_id(up), cx);
    click(window, transfer_filter_id(Filter::Up), cx);
    // 기록을 지우면 고르기가 풀린다.
    let list = cx.update(Transfers::get);
    list.update(cx, |t, cx| t.clear_finished(cx));
    cx.run_until_parked();
    assert!(!has(window, TRANSFER_DETAIL_ID, cx));
    let selected = workspace.read_with(cx, |w, cx| w.transfers.read(cx).selected);
    assert_eq!(selected, None);
    // 이미 없는 전송을 보여 달라고 하면 거르개는 그대로 두고 알린다.
    cx.update(|cx| crate::transfers::show_transfer(up, cx));
    cx.run_until_parked();
    workspace.read_with(cx, |w, cx| {
        assert_eq!(w.transfers.read(cx).filter, Filter::Up);
    });
    assert!(has(window, "notification", cx));
}

#[gpui_kit::test]
fn the_folder_button_on_a_saved_notice_stays_on_the_page(cx: &mut TestAppContext) {
    let backend = FakeBackend::with_samples();
    let (window, workspace) = open(&backend, cx);
    let (up, _, _) = seed(cx);
    cx.update_window(window, |_, window, cx| {
        crate::ui::notify_saved(
            window,
            cx,
            "저장함",
            // 없는 상대 경로: 테스트 플랫폼은 탐색기를 열지 못하므로 열 것이 없게 한다.
            std::path::PathBuf::from(r"haven-test-nowhere\app.conf"),
            Some(up),
        );
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    click(window, crate::ui::REVEAL_BUTTON_ID, cx);
    workspace.read_with(cx, |w, _| {
        assert_eq!(w.page, Page::Containers, "폴더 열기는 화면을 바꾸지 않는다")
    });
}

/// 기록 한도(전송 500개 × 항목 1000개)에서 화면 그리기와 진행 갱신, 저장·읽기 시간을 잰다.
/// 손으로만 돌린다: `cargo test -p haven-desktop large_log -- --ignored --nocapture`
#[gpui_kit::test]
#[ignore = "큰 기록에서 시간을 잰다"]
fn large_log_timings(cx: &mut TestAppContext) {
    use std::time::Instant;
    use wslc_core::transfers::{MAX_ITEMS, MAX_TRANSFERS};
    let backend = FakeBackend::with_samples();
    let (window, _workspace) = open(&backend, cx);
    let list = cx.update(Transfers::get);
    let started = Instant::now();
    let last = list.update(cx, |t, cx| {
        let mut last = 0;
        for n in 0..MAX_TRANSFERS {
            let items = (0..MAX_ITEMS)
                .map(|i| {
                    TransferItem::new(
                        format!("/var/log/app/{n}/file-{i}.log"),
                        format!(r"C:\Users\me\Downloads\logs\{n}\file-{i}.log"),
                        Some(Replace::New),
                    )
                })
                .collect();
            last = t.begin(
                TransferKind::Files,
                Direction::Down,
                format!("c{n}"),
                None,
                items,
                cx,
            );
            for i in 0..MAX_ITEMS {
                t.set_item(last, i, Status::Done, Some(1024), cx);
            }
            t.finish(last, cx);
        }
        last
    });
    println!("채우기: {:?}", started.elapsed());
    let frame = |cx: &mut TestAppContext| {
        let started = Instant::now();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        started.elapsed()
    };
    click(window, Page::Transfers.nav_id(), cx);
    println!("화면 처음 그리기(줄 만들기 포함): {:?}", frame(cx));
    println!("다시 그리기(바뀐 것 없음): {:?}", frame(cx));
    click(window, transfer_row_id(last), cx);
    println!("고른 뒤 그리기(상세 200 항목): {:?}", frame(cx));
    list.update(cx, |t, cx| {
        t.set_item(last, 0, Status::Done, Some(2048), cx)
    });
    println!("항목 하나 바뀐 뒤 그리기: {:?}", frame(cx));
    let entries: std::collections::VecDeque<wslc_core::transfers::Transfer> = list
        .read_with(cx, |t, _| {
            t.entries().iter().map(|t| (**t).clone()).collect()
        });
    let dir = std::env::temp_dir().join(format!("haven-large-log-{}", std::process::id()));
    let path = dir.join("transfers.jsonl");
    let started = Instant::now();
    wslc_core::transfers::save(&path, &entries, 1, &Default::default()).unwrap();
    let size = std::fs::metadata(&path).unwrap().len();
    println!("저장: {:?}, {} MB", started.elapsed(), size >> 20);
    let started = Instant::now();
    let log = wslc_core::transfers::load(&path, None).unwrap();
    println!(
        "읽기: {:?}, 전송 {}개",
        started.elapsed(),
        log.entries.len()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
