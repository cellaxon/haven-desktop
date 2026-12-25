//! 디자인 검토용 화면 캡처. 평소 테스트에서는 돌지 않는다.
//!
//! 쓰는 법: `cargo test -p haven-desktop screenshots -- --ignored --nocapture`
//! 결과: `target/screenshots/<언어>-<테마>-<화면>.png`(SCREENSHOT_DIR로 바꿀 수 있음).
//! 영어 화면은 `HAVEN_DESKTOP_LANG=en`을 주고 돌린다.
//!
//! 헤드리스 테스트 창은 픽셀을 그리지 않으므로 실제 Windows 플랫폼(DirectX)으로 창을 띄워
//! `render_to_image`로 읽는다. 창은 화면 밖에 띄우고, 가짜 백엔드를 쓰므로 wslc를 부르지 않는다.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::settings::{apply_theme, AppSettings, AppTheme, ThemeChoice};
use gpui_kit::*;

use super::fake::*;
use crate::shell::{AppConfig, Shell, ShellState};
use crate::workspace::Page;

/// 터미널 화면 본보기: 색 있는 ls, 한글, 굵게·밑줄·반전, 256색.
const SAMPLE_TERMINAL: &str = concat!(
    "\x1b[1;32mroot@web\x1b[0m:\x1b[1;34m/app\x1b[0m# ls -l\r\n",
    "drwxr-xr-x 2 root root 4096 Nov 17 09:12 \x1b[1;34mconfig\x1b[0m\r\n",
    "-rwxr-xr-x 1 root root 8192 Nov 17 09:12 \x1b[1;32mserver\x1b[0m\r\n",
    "-rw-r--r-- 1 root root  512 Nov 17 09:12 README.md\r\n",
    "\x1b[1;32mroot@web\x1b[0m:\x1b[1;34m/app\x1b[0m# echo 한글 출력 확인 ✓\r\n",
    "한글 출력 확인 ✓\r\n",
    "\x1b[1m굵게\x1b[0m \x1b[4m밑줄\x1b[0m \x1b[7m 반전 \x1b[0m \x1b[31m빨강\x1b[0m \x1b[33m노랑\x1b[0m \x1b[36m청록\x1b[0m\r\n",
    "\x1b[38;5;208m256색 주황\x1b[0m \x1b[48;5;24m 배경 \x1b[0m \x1b[38;2;255;105;180m24비트 분홍\x1b[0m\r\n",
    "\x1b[1;32mroot@web\x1b[0m:\x1b[1;34m/app\x1b[0m# ",
);

fn out_dir() -> PathBuf {
    std::env::var_os("SCREENSHOT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots")
        })
}

/// 장면에 보이는 로컬 폴더. 임시 폴더는 사용자 이름이 경로에 들어가 스크린샷에 찍히므로
/// 작업 공간의 target 아래를 쓴다.
fn fixture_dir() -> PathBuf {
    // `..`가 경로에 그대로 찍히지 않게 위 폴더를 직접 고른다.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/haven-desktop의 두 단계 위");
    workspace.join("target").join("screenshot-fixtures")
}

/// 사용량 화면 본보기: 차지하는 크기 1.7GiB, 드라이브 931GiB 중 127GiB 남음.
fn sample_disk() -> wslc_core::disk::SessionDisk {
    use wslc_core::disk::{DriveSpace, HostFile, SessionDisk};
    SessionDisk {
        session: "wslc-cli-me".into(),
        vhdx: r"C:\Users\me\AppData\Local\wslc\sessions\wslc-cli-me\storage.vhdx".into(),
        file: Some(HostFile {
            length: 1_837_105_152,
            allocated: 1_837_105_152,
        }),
        drive: Some(DriveSpace {
            free: 127 << 30,
            total: 931 << 30,
        }),
    }
}

fn options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(-12000.), px(-12000.)),
            size: size(px(1100.), px(680.)),
        })),
        focus: false,
        show: true,
        ..Default::default()
    }
}

// `gpui_kit::*`에도 `test`가 있어 표준 테스트 속성을 이름으로 가리킨다.
#[::core::prelude::v1::test]
#[ignore = "실제 창을 띄워 PNG를 만든다. 디자인 검토 때만 돌린다"]
fn screenshots() {
    // 다른 테스트는 한국어로 돈다. 이 테스트만 따로 돌리므로 환경 변수가 있으면 그 언어로 바꾼다.
    if std::env::var_os(wslc_core::i18n::ENV_VAR).is_some()
        || std::env::var_os(wslc_core::i18n::LEGACY_ENV_VAR).is_some()
    {
        wslc_core::i18n::init(None);
    }
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    println!("저장 위치: {}", dir.display());

    application()
        .with_assets(crate::style::AppAssets)
        .run(move |cx| {
            init(cx);
            let ready = crate::demo::wslc();
            let docker = ready.clone();
            let missing = FakeBackend::with_samples();
            *missing.version.lock().unwrap() = VersionReply::NotInstalled;

            // 주 창은 wslc와 배포판 Docker Engine을 함께 보인다.
            let multi = Arc::new(wslc_core::engine::Multi::new(ready));
            multi.set_dockers(vec![(
                DOCKER_DISTRO.into(),
                crate::demo::docker() as Arc<dyn wslc_core::Backend>,
            )]);
            crate::engines::install(multi.clone(), cx);
            cx.set_global(crate::demo::distros());
            let main = open(multi, cx);
            let guide = open(missing, cx);
            // 앱 안 터미널. 테스트 빌드는 프로세스를 띄우지 않으므로 출력을 직접 넣는다.
            let terminal = crate::terminal::open(
                "shop-api",
                wslc_core::TerminalCommand {
                    program: "wslc".into(),
                    args: vec![],
                },
                cx,
            );

            cx.spawn(async move |cx| {
                let (main, shell) = main.await.expect("주 창");
                let (guide, _) = guide.await.expect("설치 안내 창");
                let (term_window, term) = terminal.await.expect("터미널 창");
                term.update(cx, |t, cx| t.feed(SAMPLE_TERMINAL.as_bytes(), cx));
                let executor = cx.background_executor().clone();
                let wait = |ms| executor.timer(Duration::from_millis(ms));
                wait(800).await;
                for (choice, theme) in [
                    (ThemeChoice::Fixed(AppTheme::HavenLight), "light"),
                    (ThemeChoice::Fixed(AppTheme::HavenDark), "dark"),
                ] {
                    cx.update(|cx| {
                        // 사이드바의 테마 단추가 고른 테마 이름을 보이게 설정에도 넣는다.
                        if cx.has_global::<AppSettings>() {
                            AppSettings::update(cx, |s| s.theme = choice);
                        }
                        apply_theme(choice, None, cx)
                    });
                    let workspace = cx
                        .update(|cx| match &shell.read(cx).state {
                            ShellState::Ready(w) => Some(w.clone()),
                            _ => None,
                        })
                        .expect("준비 상태여야 함");
                    // 활동 화면의 본보기 기록.
                    cx.update(|cx| {
                        use wslc_core::activity::{Activity, ActivityKind::*};
                        let store = workspace.read(cx).containers.read(cx).store.clone();
                        let base = 1_794_931_000;
                        let entry = |t: i64, kind, subject: &str, image: &str, code| Activity {
                            image: image.into(),
                            code,
                            ..Activity::new(base + t, kind, subject.into())
                        };
                        let samples = [
                            entry(0, ImagePulled, "nginx:1.27", "", None),
                            entry(40, Created, "shop-api", "nginx:1.27", None),
                            entry(42, Started, "shop-api", "nginx:1.27", None),
                            entry(300, Unhealthy, "shop-api", "nginx:1.27", None),
                            entry(900, Exited, "예제-작업", "example/job:1.0", Some(1)),
                            Activity::gap(base + 1100, base + 1500),
                            entry(1550, Healthy, "shop-api", "nginx:1.27", None),
                            entry(1600, VolumeCreated, "shop_data", "", None),
                            entry(1700, Exited, "shop-db", "postgres:16-alpine", Some(0)),
                        ];
                        store.update(cx, |s, cx| {
                            // 테마마다 돌므로 한 번만 넣는다.
                            if !s.activity.is_empty() {
                                return;
                            }
                            for a in samples {
                                s.record_activity(a, cx);
                            }
                        });
                    });
                    for page in Page::ALL {
                        cx.update_window(main, |_, window, cx| {
                            workspace.update(cx, |w, cx| w.show(page, window, cx))
                        })
                        .ok();
                        wait(400).await;
                        if page == Page::Usage {
                            // 테스트에는 실제 세션 디스크가 없으므로 본보기 값을 넣는다.
                            cx.update(|cx| {
                                let usage = workspace.read(cx).usage.clone();
                                usage.update(cx, |u, cx| {
                                    u.disk = Some(sample_disk());
                                    u.measure(cx);
                                })
                            });
                            wait(300).await;
                        }
                        save(cx, main, &dir, &format!("{theme}-{}", page.nav_id()));
                        if page == Page::Images {
                            cx.update(|cx| {
                                cx.set_global(crate::image_updates::RegistryHttp(Arc::new(
                                    crate::demo::Registry,
                                )))
                            });
                            cx.update_window(main, |_, window, cx| {
                                let images = workspace.read(cx).images.clone();
                                images.update(cx, |v, cx| v.open_updates(window, cx));
                            })
                            .ok();
                            wait(400).await;
                            save(cx, main, &dir, &format!("{theme}-image-updates"));
                            cx.update_window(main, |_, window, cx| {
                                use gpui_kit::component::WindowExt as _;
                                window.close_dialog(cx);
                            })
                            .ok();
                            wait(400).await;
                            // 실행 양식: 기본, 그리고 고급 옵션을 펼친 모습(본보기 값).
                            for (scene, advanced) in [
                                ("run-form", wslc_core::AdvancedForm::default()),
                                (
                                    "run-form-advanced",
                                    wslc_core::AdvancedForm {
                                        network: "shop_default".into(),
                                        memory: "1g".into(),
                                        cpus: "2".into(),
                                        workdir: "/app".into(),
                                        health_cmd: "pg_isready -U postgres".into(),
                                        health_interval: "30s".into(),
                                        interactive: true,
                                        ..Default::default()
                                    },
                                ),
                            ] {
                                cx.update_window(main, |_, window, cx| {
                                    let images = workspace.read(cx).image_store.clone();
                                    let initial = wslc_core::RunForm {
                                        image: "postgres:16-alpine".into(),
                                        name: "db".into(),
                                        ports: "5432:5432".into(),
                                        env: "POSTGRES_PASSWORD=example".into(),
                                        volumes: "pgdata:/var/lib/postgresql/data".into(),
                                        advanced,
                                        ..Default::default()
                                    };
                                    let form = cx.new(|cx| {
                                        let mut form = crate::run_form::RunFormView::with_form(initial, window, cx);
                                        if scene == "run-form-advanced" {
                                            form.set_tab(crate::run_form::RunTab::Resources, cx);
                                        }
                                        form
                                    });
                                    let _ = images;
                                    crate::run_form::show_dialog_with(
                                        form,
                                        wslc_core::i18n::tr("컨테이너 실행", "Run container"),
                                        wslc_core::i18n::tr("실행", "Run"),
                                        std::rc::Rc::new(|_, _, _, _, _| {}),
                                        window,
                                        cx,
                                    );
                                })
                                .ok();
                                wait(500).await;
                                save(cx, main, &dir, &format!("{theme}-{scene}"));
                                cx.update_window(main, |_, window, cx| {
                                    use gpui_kit::component::WindowExt as _;
                                    window.close_dialog(cx);
                                })
                                .ok();
                                wait(400).await;
                            }
                            cx.update_window(main, |_, window, cx| {
                                use gpui_kit::component::WindowExt as _;
                                window.close_dialog(cx);
                            })
                            .ok();
                            wait(400).await;
                        }
                        if page == Page::Usage {
                            cx.update_window(main, |_, window, cx| {
                                let w = workspace.read(cx);
                                let store = w.containers.read(cx).store.clone();
                                let (images, volumes) = (w.image_store.clone(), w.volume_store.clone());
                                crate::cleanup::open(store, images, volumes, window, cx);
                            })
                            .ok();
                            wait(300).await;
                            save(cx, main, &dir, &format!("{theme}-cleanup"));
                            cx.update_window(main, |_, window, cx| {
                                use gpui_kit::component::WindowExt as _;
                                window.close_dialog(cx);
                            })
                            .ok();
                            wait(400).await;
                        }
                        if page == Page::System {
                            // 설정 트리의 터미널과 일반 항목.
                            use crate::system_view::SettingsNode;
                            for node in [
                                SettingsNode::Terminal,
                                SettingsNode::General,
                                SettingsNode::Engines,
                            ] {
                                cx.update(|cx| {
                                    let system = workspace.read(cx).system.clone();
                                    system.update(cx, |s, cx| s.select_node(node, cx));
                                });
                                wait(300).await;
                                let name = crate::system_view::settings_node_id(node);
                                save(cx, main, &dir, &format!("{theme}-{name}"));
                            }
                            cx.update(|cx| {
                                let system = workspace.read(cx).system.clone();
                                system.update(cx, |s, cx| s.select_node(SettingsNode::System, cx));
                            });
                        }
                        if page == Page::Volumes {
                            // 여러 개를 고른 모습(일괄 막대).
                            cx.update(|cx| {
                                let volumes = workspace.read(cx).volumes.clone();
                                volumes.update(cx, |v, cx| v.check_all(cx));
                            });
                            wait(200).await;
                            save(cx, main, &dir, &format!("{theme}-volumes-selected"));
                            // 위험 확인 대화 상자(고른 볼륨 삭제)와 입력 대화 상자(볼륨 만들기).
                            cx.update_window(main, |_, window, cx| {
                                let volumes = workspace.read(cx).volumes.clone();
                                volumes.update(cx, |v, cx| v.confirm_remove_checked(window, cx));
                            })
                            .ok();
                            wait(300).await;
                            save(cx, main, &dir, &format!("{theme}-confirm-danger"));
                            cx.update_window(main, |_, window, cx| {
                                use gpui_kit::component::WindowExt as _;
                                window.close_dialog(cx);
                                let volumes = workspace.read(cx).volumes.clone();
                                volumes.update(cx, |v, cx| v.open_create(window, cx));
                            })
                            .ok();
                            wait(300).await;
                            save(cx, main, &dir, &format!("{theme}-form-dialog"));
                            cx.update_window(main, |_, window, cx| {
                                use gpui_kit::component::WindowExt as _;
                                window.close_dialog(cx);
                            })
                            .ok();
                            wait(400).await;
                            cx.update(|cx| {
                                let volumes = workspace.read(cx).volumes.clone();
                                volumes.update(cx, |v, cx| v.clear_checked(cx));
                            });
                        }
                    }
                    cx.update_window(main, |_, window, _| window.resize(size(px(998.), px(828.))))
                        .ok();
                    wait(400).await;
                    for page in [Page::Images, Page::Volumes, Page::Networks, Page::Usage] {
                        cx.update_window(main, |_, window, cx| {
                            workspace.update(cx, |w, cx| w.show(page, window, cx))
                        })
                        .ok();
                        wait(400).await;
                        save(cx, main, &dir, &format!("{theme}-998-{}", page.nav_id()));
                    }
                    cx.update_window(main, |_, window, _| window.resize(size(px(1100.), px(680.))))
                        .ok();
                    wait(400).await;
                    // 컨테이너 상세(오른쪽 패널).
                    cx.update_window(main, |_, window, cx| {
                        workspace.update(cx, |w, cx| w.show(Page::Containers, window, cx))
                    })
                    .ok();
                    wait(200).await;
                    cx.update_window(main, |_, window, cx| {
                        let list = workspace.read(cx).containers.clone();
                        list.update(cx, |l, cx| l.open_detail(APP.into(), window, cx));
                    })
                    .ok();
                    wait(500).await;
                    save(cx, main, &dir, &format!("{theme}-container-detail"));
                    // 묶기를 끄고 Docker 컨테이너의 상세를 연 채 알림을 띄운다(이름 칸과 알림 위치).
                    cx.update_window(main, |_, window, cx| {
                        let list = workspace.read(cx).containers.clone();
                        list.update(cx, |l, cx| {
                            l.set_grouping(false, cx);
                            l.open_detail(
                                wslc_core::engine::qualify(DOCKER_DISTRO, UITEST_WEB),
                                window,
                                cx,
                            );
                        });
                        crate::ui::notify_success(
                            window,
                            cx,
                            "nginx:1.27-alpine · Ubuntu-24.04로 컨테이너를 시작했습니다(d0c4e7a1b2f6).",
                        );
                    })
                    .ok();
                    wait(500).await;
                    save(cx, main, &dir, &format!("{theme}-docker-detail-toast"));
                    cx.update_window(main, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.clear_notifications(cx);
                        let list = workspace.read(cx).containers.clone();
                        list.update(cx, |l, cx| {
                            l.set_grouping(true, cx);
                            l.open_detail(APP.into(), window, cx);
                        });
                    })
                    .ok();
                    wait(300).await;
                    // 세션 Docker로 본 프로세스와 바뀐 파일, 이미지 기록.
                    let _ = &docker;
                    for (scene, which) in [("processes", 0), ("changed-files", 1), ("image-history", 2), ("recreate", 3)] {
                        cx.update_window(main, |_, window, cx| {
                            let w = workspace.read(cx);
                            let store = w.containers.read(cx).store.clone();
                            match which {
                                3 => crate::container_tools::open_recreate(&store, APP, window, cx),
                                0 => crate::container_tools::show_processes(&store, APP, window, cx),
                                1 => crate::container_tools::show_changes(&store, APP, window, cx),
                                _ => {
                                    let backend = store.read(cx).backend();
                                    crate::container_tools::show_history(backend, "postgres:16-alpine", window, cx)
                                }
                            }
                        })
                        .ok();
                        wait(500).await;
                        save(cx, main, &dir, &format!("{theme}-{scene}"));
                        cx.update_window(main, |_, window, cx| {
                            use gpui_kit::component::WindowExt as _;
                            window.close_dialog(cx);
                        })
                        .ok();
                        wait(400).await;
                    }
                    // 전송 창: 왼쪽은 본보기 Windows 폴더, 오른쪽은 /etc. 양쪽에 고른 항목.
                    let local_dir = fixture_dir().join("backup");
                    std::fs::create_dir_all(local_dir.join("configs")).ok();
                    std::fs::write(local_dir.join("nginx.conf"), "server {}\n").ok();
                    std::fs::write(local_dir.join("seed.sql"), "select 1;\n".repeat(400)).ok();
                    let transfer = cx
                        .update(|cx| {
                            let store = workspace.read(cx).containers.read(cx).store.clone();
                            open_window(options(), cx, move |window, cx| {
                                cx.new(|cx| {
                                    crate::file_transfer::TransferView::new(
                                        store,
                                        APP.into(),
                                        Some(local_dir),
                                        window,
                                        cx,
                                    )
                                })
                            })
                        })
                        .await
                        .expect("전송 창");
                    wait(300).await;
                    cx.update(|cx| {
                        let (_, view) = &transfer;
                        let (local, remote) = {
                            let v = view.read(cx);
                            (v.local.clone(), v.remote.clone())
                        };
                        remote.update(cx, |r, cx| r.navigate("/etc".into(), cx));
                        local.update(cx, |l, cx| {
                            l.selection.click(2, &["configs", "nginx.conf", "seed.sql"], Default::default());
                            cx.notify();
                        });
                    });
                    wait(400).await;
                    cx.update(|cx| {
                        transfer.1.read(cx).remote.clone().update(cx, |r, cx| {
                            r.selection.click(1, &["ssl", "alpine-release", "hosts"], Default::default());
                            cx.notify();
                        })
                    });
                    wait(200).await;
                    save(cx, transfer.0, &dir, &format!("{theme}-file-transfer"));
                    // 키보드 초점: 왼쪽 목록에 초점을 주고 Shift+위로 범위를 넓힌 모습, 이어서 오른쪽.
                    cx.update_window(transfer.0, |_, window, cx| {
                        let local = transfer.1.read(cx).local.clone();
                        local.update(cx, |l, cx| {
                            let key = gpui_kit::Keystroke::parse("shift-up").unwrap();
                            l.selection.key(&key, &["configs", "nginx.conf", "seed.sql"]);
                            window.focus(&l.focus, cx);
                            cx.notify();
                        });
                    })
                    .ok();
                    wait(200).await;
                    save(cx, transfer.0, &dir, &format!("{theme}-file-transfer-focus-local"));
                    cx.update_window(transfer.0, |_, window, cx| {
                        let remote = transfer.1.read(cx).remote.clone();
                        remote.update(cx, |r, cx| {
                            window.focus(&r.focus, cx);
                            cx.notify();
                        });
                    })
                    .ok();
                    wait(200).await;
                    save(cx, transfer.0, &dir, &format!("{theme}-file-transfer-focus-remote"));
                    // 같은 이름이 겹칠 때의 표: 덮어씀 두 개, 종류가 달라 건너뜀 하나, 겹치지 않음 하나.
                    let clash_dir = fixture_dir().join("clash");
                    std::fs::create_dir_all(&clash_dir).ok();
                    for (name, body) in [("hosts", "127.0.0.1 localhost\n::1 localhost\n"), ("alpine-release", "3.21.0\n"), ("ssl", "not a folder"), ("motd", "hi")] {
                        std::fs::write(clash_dir.join(name), body).ok();
                    }
                    cx.update_window(transfer.0, |_, window, cx| {
                        let remote = transfer.1.read(cx).remote.clone();
                        let paths = ["hosts", "alpine-release", "ssl", "motd"].map(|n| clash_dir.join(n)).to_vec();
                        remote.update(cx, |r, cx| r.upload(paths, window, cx));
                    })
                    .ok();
                    wait(400).await;
                    save(cx, transfer.0, &dir, &format!("{theme}-file-clash"));                    cx.update_window(transfer.0, |_, window, _| window.remove_window())
                        .ok();
                    cx.update_window(main, |_, window, cx| {
                        let list = workspace.read(cx).containers.clone();
                        let detail = list.read(cx).detail.clone().unwrap();
                        detail.update(cx, |d, cx| {
                            d.show_tab(crate::container_detail::DetailTab::Info, window, cx)
                        });
                    })
                    .ok();
                    // Compose 미리 보기: 본보기 파일(경고 하나 포함).
                    let compose_dir = fixture_dir().join("shop");
                    std::fs::create_dir_all(&compose_dir).ok();
                    let compose_file = compose_dir.join("compose.yaml");
                    std::fs::write(
                        &compose_file,
                        "services:\n  web:\n    image: nginx:1.27\n    ports: [\"8080:80\"]\n    depends_on:\n      db:\n        condition: service_healthy\n    privileged: true\n  api:\n    build: ./api\n    depends_on: [db]\n  db:\n    image: postgres:16-alpine\n    volumes: [data:/var/lib/postgresql/data]\n    healthcheck:\n      test: [\"CMD\", \"pg_isready\"]\n  adminer:\n    image: adminer:4\n    profiles: [tools]\n  pgbench:\n    image: postgres:16-alpine\n    profiles: [bench]\nvolumes:\n  data:\n",
                    )
                    .ok();
                    cx.update_window(main, |_, window, cx| {
                        let store = workspace.read(cx).containers.read(cx).store.clone();
                        crate::compose_view::open_file(store, compose_file.clone(), window, cx);
                    })
                    .ok();
                    // 열리는 움직임이 끝난 뒤에 찍는다.
                    wait(900).await;
                    save(cx, main, &dir, &format!("{theme}-compose"));
                    cx.update_window(main, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_dialog(cx);
                    })
                    .ok();
                    wait(200).await;
                    // 배포판의 `docker compose`로 올릴 때: 파일 전체를 적용한다는 안내와 권한을 넓히는 설정.
                    let docker_file = compose_dir.join("compose.docker.yaml");
                    std::fs::write(
                        &docker_file,
                        "include: monitoring.yaml\nservices:\n  web:\n    image: nginx:1.27\n    ports: [\"8080:80\"]\n    privileged: true\n    read_only: true\n    volumes: [./site:/usr/share/nginx/html, /var/run/docker.sock:/var/run/docker.sock]\n  db:\n    image: postgres:16-alpine\n    cap_add: [SYS_ADMIN]\n    volumes: [data:/var/lib/postgresql/data]\nvolumes:\n  data:\n",
                    )
                    .ok();
                    cx.update_window(main, |_, window, cx| {
                        let store = workspace.read(cx).containers.read(cx).store.clone();
                        crate::compose_view::open_file(store, docker_file.clone(), window, cx);
                    })
                    .ok();
                    wait(900).await;
                    cx.update_window(main, |_, window, cx| {
                        use gpui_kit::test::TestWindowExt as _;
                        let docker = crate::engines::choice_id("compose", Some(DOCKER_DISTRO));
                        window.within("dialog").click(docker, cx);
                    })
                    .ok();
                    wait(300).await;
                    save(cx, main, &dir, &format!("{theme}-compose-docker"));
                    cx.update_window(main, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_dialog(cx);
                    })
                    .ok();
                    wait(200).await;
                    // 파일 전송 화면: 본보기 항목 세 개(완료·진행 중·실패). 실패한 것을 골라 상세를 보인다.
                    cx.update_window(main, |_, window, cx| {
                        use wslc_core::transfers::{Direction, Replace, TransferItem, TransferKind};
                        let list = crate::transfers::Transfers::get(cx);
                        list.update(cx, |t, cx| {
                            if t.entries().is_empty() {
                                let a = t.begin(
                                    TransferKind::Files,
                                    Direction::Down,
                                    "shop-api".into(),
                                    None,
                                    vec![TransferItem::new(
                                        "/etc/hosts",
                                        r"C:\backup\hosts",
                                        Some(Replace::New),
                                    )],
                                    cx,
                                );
                                t.finish_one(a, Ok(Some(220)), None, cx);
                                t.begin(
                                    TransferKind::ImageSave,
                                    Direction::Down,
                                    "postgres:16-alpine".into(),
                                    None,
                                    vec![TransferItem::new(
                                        "postgres:16-alpine",
                                        r"C:\backup\pg.tar",
                                        Some(Replace::New),
                                    )],
                                    cx,
                                );
                                let c = t.begin(
                                    TransferKind::Files,
                                    Direction::Up,
                                    "shop-db".into(),
                                    // 컨테이너 ID가 있어야 "다시 하기"가 보인다.
                                    Some("c0ffee000002".into()),
                                    vec![TransferItem::new(
                                        r"C:\backup\init.sql",
                                        "/docker-entrypoint-initdb.d/init.sql",
                                        Some(Replace::Overwrote),
                                    )],
                                    cx,
                                );
                                t.finish_one(
                                    c,
                                    Err("Could not find the file /docker-entrypoint-initdb.d".into()),
                                    None,
                                    cx,
                                );
                            }
                        });
                        let _ = window;
                        let last = list.read(cx).entries().back().map(|t| t.id);
                        if let Some(id) = last {
                            crate::transfers::show_transfer(id, cx);
                        }
                    })
                    .ok();
                    wait(400).await;
                    save(cx, main, &dir, &format!("{theme}-transfers"));
                    wait(200).await;
                    save(cx, guide, &dir, &format!("{theme}-setup-guide"));
                    save(cx, term_window, &dir, &format!("{theme}-terminal"));
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

fn open(
    backend: Arc<dyn wslc_core::Backend>,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<Shell>)>> {
    open_window(options(), cx, |window, cx| {
        cx.new(|cx| Shell::new(backend, AppConfig::default(), window, cx))
    })
}

fn save(cx: &mut AsyncApp, window: AnyWindowHandle, dir: &std::path::Path, name: &str) {
    let result = cx.update_window(window, |_, window, cx| {
        window.refresh();
        let _ = window.draw(cx);
        window.render_to_image()
    });
    match result {
        Ok(Ok(image)) => {
            let lang = wslc_core::i18n::current().code();
            let path = dir.join(format!("{lang}-{name}.png"));
            image.save(&path).unwrap();
            println!("저장: {}", path.display());
        }
        Ok(Err(e)) | Err(e) => println!("{name} 실패: {e:#}"),
    }
}
