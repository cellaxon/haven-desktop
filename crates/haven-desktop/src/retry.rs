//! 실패한 전송 다시 하기: 기록에서 무엇을 어디서 다시 할지 정한다.
//!
//! 원본·대상이 그사이 바뀌었을 수 있어 곧바로 다시 보내지 않는다.
//! - 컨테이너 파일: 그 컨테이너의 파일 전송 창을 양쪽 폴더로 열고 실패한 항목만 골라 둔다. 보내기·받기는
//!   사용자가 누른다(겹치는 이름은 평소처럼 묻는다).
//! - 이미지 tar 저장·불러오기·가져오기: 확인을 받고 같은 작업을 다시 한다.
//! - 파일 시스템 내보내기는 컨테이너를 멈춰야 하는 등 조건이 많아 하지 않는다(컨테이너 열기로).

use std::path::{Path, PathBuf};

use gpui_kit::{App, Context, Entity, Window};
use wslc_core::i18n::tr;
use wslc_core::transfers::{Direction, Outcome, Status, Transfer, TransferItem, TransferKind};
use wslc_core::{files, tr};

use crate::image_store::ImageStore;
use crate::store::Store;
use crate::ui::{self, Confirm};

/// 다시 할 일.
#[derive(Debug, Clone, PartialEq)]
pub enum Retry {
    /// 파일 전송 창을 열어 고른다. `names`는 보낼 쪽(올리기면 Windows, 받기면 컨테이너) 폴더의 이름들.
    Files {
        container_id: String,
        container: String,
        upload: bool,
        local_dir: PathBuf,
        remote_dir: String,
        names: Vec<String>,
        /// 고르지 못한 실패 수: 다른 폴더의 것과 기록 한도를 넘어 이름이 남지 않은 것.
        left_out: usize,
    },
    ImageSave {
        reference: String,
        path: String,
    },
    /// `engine`: 처음 한 Docker 엔진의 배포판(wslc면 `None`). 다시 하기도 그 엔진에서 한다.
    ImageLoad {
        path: String,
        engine: Option<String>,
    },
    Import {
        path: String,
        name: String,
        engine: Option<String>,
    },
}

fn failed(item: &TransferItem) -> bool {
    matches!(
        item.status,
        Status::Failed(_) | Status::Interrupted | Status::Cancelled
    )
}

/// 기록 한도를 넘어 이름 없이 수로만 남은 실패.
fn overflow_failed(transfer: &Transfer) -> usize {
    transfer.more.failed + transfer.more.interrupted
}

/// 폴더를 정할 항목: 첫 실패 항목. 실패가 모두 한도 밖이면 첫 항목(같은 폴더에서 고른 것이다).
fn anchor(transfer: &Transfer) -> Option<&TransferItem> {
    transfer.items.iter().find(|i| failed(i)).or_else(|| {
        (overflow_failed(transfer) > 0)
            .then(|| transfer.items.first())
            .flatten()
    })
}

/// 다시 할 수 있는 전송인가(실패·일부 실패·중단). 진행 중이거나 다 된 것은 아니다.
/// 목록의 행마다 부르므로 할당하지 않는다. `plan`이 `Some`을 낼 때와 같아야 한다.
pub fn can_retry(transfer: &Transfer) -> bool {
    if !matches!(
        transfer.outcome(),
        Outcome::Failed | Outcome::Partial | Outcome::Interrupted
    ) {
        return false;
    }
    let Some(first) = anchor(transfer) else {
        return false;
    };
    match transfer.kind {
        TransferKind::Files => {
            transfer.container_id.is_some()
                && match transfer.direction {
                    Direction::Up => Path::new(&first.from).parent().is_some(),
                    Direction::Down => Path::new(&first.to).parent().is_some(),
                    Direction::Other => false,
                }
        }
        TransferKind::ImageSave => !first.to.is_empty(),
        TransferKind::ImageLoad | TransferKind::Import => !first.from.is_empty(),
        _ => false,
    }
}

/// 기록에서 다시 할 일을 정한다. 다시 할 항목이 없거나 할 수 없는 종류면 `None`.
pub fn plan(transfer: &Transfer) -> Option<Retry> {
    if !can_retry(transfer) {
        return None;
    }
    // 다 되었거나 건너뛴 것은 다시 하지 않는다.
    let failed: Vec<_> = transfer.items.iter().filter(|i| failed(i)).collect();
    let first = anchor(transfer)?;
    match transfer.kind {
        TransferKind::Files => {
            let container_id = transfer.container_id.clone()?;
            let upload = matches!(transfer.direction, Direction::Up);
            // 한 번의 전송은 보통 한 폴더에서 고른 것이다(탐색기 검색 결과를 끌어 놓으면 섞일 수
            // 있다). 첫 항목의 폴더 것만 고르고 나머지는 수로 알린다.
            let (local_dir, remote_dir, names): (PathBuf, String, Vec<String>) = if upload {
                let dir = Path::new(&first.from).parent()?.to_path_buf();
                let names = failed
                    .iter()
                    .filter_map(|i| {
                        let p = Path::new(&i.from);
                        (p.parent() == Some(dir.as_path()))
                            .then(|| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                            .flatten()
                    })
                    .collect();
                (dir, files::parent(&first.to), names)
            } else {
                let remote = files::parent(&first.from);
                let names = failed
                    .iter()
                    .filter(|i| files::parent(&i.from) == remote)
                    .map(|i| base_name(&i.from))
                    .collect();
                let local = Path::new(&first.to).parent()?.to_path_buf();
                (local, remote, names)
            };
            let left_out = failed.len() - names.len() + overflow_failed(transfer);
            Some(Retry::Files {
                container_id,
                container: transfer.target.clone(),
                upload,
                local_dir,
                remote_dir,
                names,
                left_out,
            })
        }
        TransferKind::ImageSave => Some(Retry::ImageSave {
            reference: transfer.target.clone(),
            path: first.to.clone(),
        }),
        TransferKind::ImageLoad => Some(Retry::ImageLoad {
            path: first.from.clone(),
            engine: transfer.engine.clone(),
        }),
        TransferKind::Import => Some(Retry::Import {
            path: first.from.clone(),
            name: transfer.target.clone(),
            engine: transfer.engine.clone(),
        }),
        _ => None,
    }
}

/// 다시 하기를 실행한다. 파일은 전송 창에 골라 두기만 하고, 이미지 작업은 확인을 받는다.
/// 막히는 까닭(컨테이너·이미지·파일이 없음, 같은 작업이 진행 중)은 알림으로 알린다.
pub fn run<T: 'static>(
    plan: Retry,
    store: Entity<Store>,
    images: Entity<ImageStore>,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    match plan {
        Retry::Files {
            container_id,
            container,
            upload,
            local_dir,
            remote_dir,
            names,
            left_out,
        } => {
            // 같은 이름으로 다시 만든 컨테이너에는 보내지 않는다(번호로만 찾는다).
            if store.read(cx).container(&container_id).is_none() {
                ui::notify_warning(
                    window,
                    cx,
                    tr("컨테이너가 없습니다", "The container is gone"),
                    tr!(
                        "{container}은(는) 이미 지워졌거나 다시 만들어졌습니다.",
                        "{container} has been removed or recreated."
                    ),
                );
                return;
            }
            crate::file_transfer::open_prepared(
                store,
                crate::file_transfer::Prepared {
                    id: container_id,
                    local_dir,
                    remote_dir,
                    upload,
                    names,
                    left_out,
                },
                window,
                cx,
            );
        }
        Retry::ImageSave { reference, path } => {
            let image_id = images
                .read(cx)
                .items
                .iter()
                .find(|i| i.reference() == reference)
                .map(|i| i.id.clone());
            let Some(image_id) = image_id else {
                ui::notify_warning(
                    window,
                    cx,
                    tr("이미지가 없습니다", "The image is gone"),
                    tr!(
                        "{reference} 이미지가 없어 다시 저장할 수 없습니다.",
                        "Image {reference} no longer exists."
                    ),
                );
                return;
            };
            if images.read(cx).busy.contains(&image_id) {
                notify_busy(window, cx);
                return;
            }
            ui::confirm(
                window,
                cx,
                Confirm::danger(
                    tr("이미지 다시 저장", "Save the image again"),
                    tr!(
                        "{reference} 이미지를 {path}에 다시 저장합니다. 파일이 있으면 덮어씁니다.",
                        "Saves image {reference} to {path} again. An existing file is overwritten."
                    ),
                    tr("저장", "Save"),
                ),
                move |_, _, cx| {
                    let (image_id, reference, path) =
                        (image_id.clone(), reference.clone(), path.clone());
                    images.update(cx, |s, cx| s.save(image_id, reference, path, cx));
                },
            );
        }
        plan @ (Retry::ImageLoad { .. } | Retry::Import { .. }) => {
            if matches!(plan, Retry::Import { .. }) && images.read(cx).importing {
                notify_busy(window, cx);
                return;
            }
            let (path, engine) = match &plan {
                Retry::ImageLoad { path, engine } | Retry::Import { path, engine, .. } => {
                    (path.clone(), engine.clone())
                }
                _ => return,
            };
            // 처음 엔진을 그사이 설정에서 껐으면 다른 엔진에 대신 하지 않는다.
            if let Some(distro) =
                engine.filter(|d| crate::engines::effective(Some(d), cx).is_none())
            {
                ui::notify_warning(
                    window,
                    cx,
                    tr("엔진이 꺼져 있습니다", "The engine is turned off"),
                    tr!(
                        "Docker · {distro}을(를) 설정에서 켠 뒤 다시 하세요.",
                        "Turn on Docker · {distro} in Settings and try again."
                    ),
                );
                return;
            }
            // 끊긴 네트워크 드라이브에서 화면이 멈추지 않게 파일은 뒤에서 확인한다.
            cx.spawn_in(window, async move |this, cx| {
                let check = path.clone();
                let exists = cx
                    .background_executor()
                    .spawn(async move { Path::new(&check).is_file() })
                    .await;
                this.update_in(cx, |_, window, cx| {
                    if exists {
                        confirm_tar(plan, images, window, cx);
                    } else {
                        ui::notify_warning(
                            window,
                            cx,
                            tr("파일이 없습니다", "The file is gone"),
                            tr!(
                                "이 경로가 없어 다시 할 수 없습니다: {path}",
                                "{path} no longer exists."
                            ),
                        );
                    }
                })
                .ok();
            })
            .detach();
        }
    }
}

fn notify_busy(window: &mut Window, cx: &mut App) {
    ui::notify_warning(
        window,
        cx,
        tr("다른 작업이 진행 중입니다", "Another job is running"),
        tr(
            "그 작업이 끝난 뒤 다시 하세요.",
            "Try again after it finishes.",
        ),
    );
}

/// tar 불러오기·가져오기를 확인받고 다시 한다.
fn confirm_tar(plan: Retry, images: Entity<ImageStore>, window: &mut Window, cx: &mut App) {
    // Docker 엔진에서 한 것이면 제목에 그 엔진을 보인다.
    let engine = match &plan {
        Retry::ImageLoad { engine, .. } | Retry::Import { engine, .. } => engine.clone(),
        _ => None,
    };
    let titled = |title: &str| match &engine {
        Some(d) => format!("{title} · Docker · {d}"),
        None => title.to_string(),
    };
    let (title, message, label) = match &plan {
        Retry::ImageLoad { path, .. } => (
            titled(tr("이미지 다시 불러오기", "Load images again")),
            tr!(
                "{path}에서 이미지를 다시 불러옵니다.",
                "Loads images from {path} again."
            ),
            tr("불러오기", "Load"),
        ),
        Retry::Import { path, name, .. } => {
            let shown = if name.is_empty() {
                tr("이름 없는 이미지", "an untagged image").to_string()
            } else {
                name.clone()
            };
            (
                titled(tr("이미지 다시 가져오기", "Import the image again")),
                tr!(
                    "{path}에서 {shown}을(를) 다시 가져옵니다.",
                    "Imports {shown} from {path} again."
                ),
                tr("가져오기", "Import"),
            )
        }
        _ => return,
    };
    ui::confirm(
        window,
        cx,
        Confirm::plain(title, message, label),
        move |_, _, cx| match plan.clone() {
            Retry::ImageLoad { path, engine } => {
                images.update(cx, |s, cx| s.load_in(path, engine, cx))
            }
            Retry::Import { path, name, engine } => {
                images.update(cx, |s, cx| s.import_in(path, name, engine, cx))
            }
            _ => {}
        },
    );
}

fn base_name(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wslc_core::transfers::{Replace, TransferItem};

    fn transfer(
        kind: TransferKind,
        direction: Direction,
        items: Vec<(&str, &str, Status)>,
    ) -> Transfer {
        let items = items
            .into_iter()
            .map(|(from, to, status)| {
                let mut item = TransferItem::new(from, to, Some(Replace::New));
                item.status = status;
                item
            })
            .collect();
        let mut t = Transfer::new(1, 0, direction, kind, "web", items);
        t.container_id = Some("abc".into());
        t.finish(1);
        t
    }

    #[test]
    fn uploads_retry_only_the_failed_names_from_their_folder() {
        let t = transfer(
            TransferKind::Files,
            Direction::Up,
            vec![
                (r"C:\work\a.txt", "/app/a.txt", Status::Done),
                (r"C:\work\b.txt", "/app/b.txt", Status::Failed("x".into())),
                (r"C:\work\c", "/app/c", Status::Interrupted),
            ],
        );
        assert!(can_retry(&t));
        assert_eq!(
            plan(&t),
            Some(Retry::Files {
                container_id: "abc".into(),
                container: "web".into(),
                upload: true,
                local_dir: PathBuf::from(r"C:\work"),
                remote_dir: "/app".into(),
                names: vec!["b.txt".into(), "c".into()],
                left_out: 0,
            })
        );
    }

    #[test]
    fn failures_in_other_folders_and_past_the_log_limit_are_counted() {
        let mut t = transfer(
            TransferKind::Files,
            Direction::Up,
            vec![
                (r"C:\work\a.txt", "/app/a.txt", Status::Failed("x".into())),
                (r"D:\other\b.txt", "/app/b.txt", Status::Failed("x".into())),
            ],
        );
        t.more.failed = 3;
        let Some(Retry::Files {
            names, left_out, ..
        }) = plan(&t)
        else {
            panic!("파일 전송");
        };
        assert_eq!(names, ["a.txt"]);
        assert_eq!(left_out, 4);

        // 실패가 모두 한도 밖이면 첫 항목의 폴더를 열고 아무것도 고르지 않는다.
        let mut t = transfer(
            TransferKind::Files,
            Direction::Down,
            vec![("/a.log", r"C:\a.log", Status::Done)],
        );
        t.more.interrupted = 2;
        t.finish(2);
        assert!(can_retry(&t), "{:?}", t.outcome());
        let Some(Retry::Files {
            local_dir,
            remote_dir,
            names,
            left_out,
            ..
        }) = plan(&t)
        else {
            panic!("파일 전송");
        };
        assert_eq!(local_dir, PathBuf::from(r"C:\"));
        assert_eq!(remote_dir, "/");
        assert!(names.is_empty());
        assert_eq!(left_out, 2);
    }

    #[test]
    fn downloads_open_the_container_folder_and_the_windows_folder() {
        let t = transfer(
            TransferKind::Files,
            Direction::Down,
            vec![(
                "/var/log/a.log",
                r"C:\logs\a.log",
                Status::Failed("x".into()),
            )],
        );
        let Some(Retry::Files {
            upload,
            local_dir,
            remote_dir,
            names,
            ..
        }) = plan(&t)
        else {
            panic!("파일 전송");
        };
        assert!(!upload);
        assert_eq!(local_dir, PathBuf::from(r"C:\logs"));
        assert_eq!(remote_dir, "/var/log");
        assert_eq!(names, ["a.log"]);
    }

    #[test]
    fn finished_running_and_export_transfers_are_not_retried() {
        let done = transfer(
            TransferKind::Files,
            Direction::Up,
            vec![(r"C:\a", "/a", Status::Done)],
        );
        assert!(!can_retry(&done));
        let running = Transfer::new(
            2,
            0,
            Direction::Up,
            TransferKind::Files,
            "web",
            vec![TransferItem::new(r"C:\a", "/a", Some(Replace::New))],
        );
        assert!(!can_retry(&running));
        let export = transfer(
            TransferKind::Export,
            Direction::Down,
            vec![("web", r"C:\web.tar", Status::Failed("x".into()))],
        );
        assert!(!can_retry(&export));
    }

    #[test]
    fn image_jobs_repeat_with_the_same_file() {
        let save = transfer(
            TransferKind::ImageSave,
            Direction::Down,
            vec![("pg:16", r"D:\pg.tar", Status::Failed("disk full".into()))],
        );
        assert_eq!(
            plan(&save),
            Some(Retry::ImageSave {
                reference: "web".into(),
                path: r"D:\pg.tar".into()
            })
        );
        let import = transfer(
            TransferKind::Import,
            Direction::Up,
            vec![(r"D:\rootfs.tar", "", Status::Failed("x".into()))],
        );
        assert_eq!(
            plan(&import),
            Some(Retry::Import {
                path: r"D:\rootfs.tar".into(),
                name: "web".into(),
                engine: None,
            })
        );
        // Docker 엔진에서 한 것은 그 엔진으로 다시 한다.
        let mut docker = import.clone();
        docker.engine = Some("Ubuntu-24.04".into());
        assert_eq!(
            plan(&docker),
            Some(Retry::Import {
                path: r"D:\rootfs.tar".into(),
                name: "web".into(),
                engine: Some("Ubuntu-24.04".into()),
            })
        );
    }
}
