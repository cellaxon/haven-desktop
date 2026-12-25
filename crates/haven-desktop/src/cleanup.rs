//! 디스크 정리 묶음: 사용량 화면에서 정리할 것을 한 번에 고르고 차례로 지운다.
//!
//! 순서는 컨테이너 → 이미지 → 네트워크 → 볼륨(컨테이너를 먼저 지워야 그것이 쓰던 이미지·
//! 네트워크·볼륨이 "안 쓰는 것"이 된다). 데이터가 든 볼륨과 태그가 있는 이미지는 기본으로 고르지
//! 않는다.

use std::sync::Arc;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    ActiveTheme as _, Disableable as _, WindowExt as _,
};
use gpui_kit::*;
use wslc_core::i18n::tr;
use wslc_core::{tr, Backend, Image, Volume};

use crate::resource_store::ResourceStore;
use crate::store::Store;
use crate::ui;

pub const CLEANUP_VIEW_ID: &str = "cleanup";
pub const CLEANUP_RUN_ID: &str = "cleanup-run";
pub const CLEANUP_CANCEL_ID: &str = "cleanup-cancel";

/// 고를 수 있는 정리 항목.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    StoppedContainers,
    DanglingImages,
    UnusedImages,
    UnusedNetworks,
    AnonymousVolumes,
}

impl Part {
    pub const ALL: [Part; 5] = [
        Part::StoppedContainers,
        Part::DanglingImages,
        Part::UnusedImages,
        Part::UnusedNetworks,
        Part::AnonymousVolumes,
    ];

    /// 처음에 골라 둘지. 데이터나 다시 받아야 하는 것은 고르지 않는다.
    fn default_on(self) -> bool {
        matches!(
            self,
            Part::StoppedContainers | Part::DanglingImages | Part::UnusedNetworks
        )
    }

    fn label(self) -> &'static str {
        match self {
            Part::StoppedContainers => tr("중지된 컨테이너", "Stopped containers"),
            Part::DanglingImages => tr("태그 없는 이미지", "Untagged images"),
            Part::UnusedImages => tr(
                "컨테이너가 쓰지 않는 모든 이미지(태그가 있어도)",
                "All unused images, including tagged ones",
            ),
            Part::UnusedNetworks => tr("쓰지 않는 네트워크", "Unused networks"),
            Part::AnonymousVolumes => tr(
                "쓰지 않는 이름 없는 볼륨(안의 데이터가 지워집니다)",
                "Unused anonymous volumes (deletes their data)",
            ),
        }
    }

    fn run(self, backend: &dyn Backend) -> wslc_core::Result<String> {
        match self {
            Part::StoppedContainers => backend.prune_containers(),
            Part::DanglingImages => backend.prune_images(false),
            Part::UnusedImages => backend.prune_images(true),
            Part::UnusedNetworks => backend.prune_networks(),
            Part::AnonymousVolumes => backend.prune_volumes(false),
        }
    }
}

pub fn cleanup_part_id(part: Part) -> &'static str {
    match part {
        Part::StoppedContainers => "cleanup-containers",
        Part::DanglingImages => "cleanup-dangling-images",
        Part::UnusedImages => "cleanup-unused-images",
        Part::UnusedNetworks => "cleanup-networks",
        Part::AnonymousVolumes => "cleanup-volumes",
    }
}

pub struct CleanupView {
    pub chosen: Vec<Part>,
    pub running: bool,
    /// 데이터를 지우는 것을 고른 뒤 한 번 눌러 확인을 기다리는 중.
    pub confirming: bool,
    store: Entity<Store>,
    images: Entity<ResourceStore<Image>>,
    volumes: Entity<ResourceStore<Volume>>,
}

impl CleanupView {
    pub fn toggle(&mut self, part: Part, on: bool, cx: &mut Context<Self>) {
        self.chosen.retain(|p| *p != part);
        if on {
            self.chosen.push(part);
        }
        // 고른 것이 바뀌면 다시 확인받는다.
        self.confirming = false;
        cx.notify();
    }

    /// 데이터를 지우거나 다시 받아야 하는 것을 골랐는가.
    fn risky(&self) -> bool {
        self.chosen
            .iter()
            .any(|p| matches!(p, Part::UnusedImages | Part::AnonymousVolumes))
    }

    /// 고른 것을 정해진 순서로 지운다. 하나가 실패해도 나머지는 하고, 모아 알린다. 데이터를 지우는
    /// 것을 골랐으면 첫 누름은 확인만 받는다. 결과 알림과 목록 새로 읽기는 대화 상자를 닫아도 한다.
    pub fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running || self.chosen.is_empty() {
            return;
        }
        if self.risky() && !self.confirming {
            self.confirming = true;
            cx.notify();
            return;
        }
        self.running = true;
        cx.notify();
        let mut parts: Vec<Part> = Part::ALL
            .into_iter()
            .filter(|p| self.chosen.contains(p))
            .collect();
        if parts.contains(&Part::UnusedImages) {
            parts.retain(|p| *p != Part::DanglingImages);
        }
        let backend: Arc<dyn Backend> = self.store.read(cx).backend();
        let (store, images, volumes) = (
            self.store.clone(),
            self.images.clone(),
            self.volumes.clone(),
        );
        let view = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                let results: Vec<(Part, Result<String, String>)> = cx
                    .background_executor()
                    .spawn(async move {
                        parts
                            .into_iter()
                            .map(|p| (p, p.run(backend.as_ref()).map_err(|e| e.to_string())))
                            .collect()
                    })
                    .await;
                cx.update(|window, cx| {
                    store.update(cx, |s, cx| s.refresh(cx));
                    images.update(cx, |s, cx| s.refresh(cx));
                    volumes.update(cx, |s, cx| s.refresh(cx));
                    // 이 대화 상자가 아직 열려 있을 때만 닫는다(다른 대화 상자를 닫지 않게).
                    if view.update(cx, |v, _| v.running = false).is_ok() {
                        window.close_dialog(cx);
                    }
                    let failures: Vec<String> = results
                        .iter()
                        .filter_map(|(p, r)| {
                            r.as_ref().err().map(|e| format!("{}: {e}", p.label()))
                        })
                        .collect();
                    if failures.is_empty() {
                        ui::notify_success(
                            window,
                            cx,
                            tr(
                                "정리했습니다. Windows 쪽 디스크 파일은 바로 줄지 않습니다.",
                                "Cleaned up. The disk file on Windows doesn't shrink right away.",
                            ),
                        );
                    } else {
                        ui::notify_warning(
                            window,
                            cx,
                            tr(
                                "일부를 정리하지 못했습니다",
                                "Some items couldn't be cleaned up",
                            ),
                            failures.join("\n"),
                        );
                    }
                })
                .ok();
            })
            .detach();
    }
}

impl Render for CleanupView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let stopped = self
            .store
            .read(cx)
            .containers
            .iter()
            // 정리는 wslc에서만 하므로 wslc 것만 센다.
            .filter(|c| !c.is_running() && wslc_core::engine::distro_of(&c.id).is_none())
            .count();
        // image prune이 지우는 것: 저장소와 태그가 모두 없는 이미지(digest로 받은 것은 남는다).
        let dangling = self
            .images
            .read(cx)
            .items
            .iter()
            .filter(|i| i.repository == "<none>" && i.tag == "<none>")
            .filter(|i| wslc_core::engine::distro_of(&i.id).is_none())
            .count();
        let all_images = self.chosen.contains(&Part::UnusedImages);
        let label = if self.confirming {
            tr(
                "데이터까지 지웁니다. 다시 눌러 정리",
                "This deletes data. Press again to clean up",
            )
        } else {
            tr("정리", "Clean up")
        };
        div()
            .id(CLEANUP_VIEW_ID)
            .flex()
            .flex_col()
            .gap_2p5()
            .child(div().text_sm().text_color(muted).child(crate::engines::wslc_only(
                tr(
                    "고른 것을 순서대로 지웁니다: 컨테이너, 이미지, 네트워크, 볼륨. 실행 중인 컨테이너가 쓰는 것은 남깁니다.",
                    "Removes the chosen items in this order: containers, images, networks, volumes. Anything a running container uses is kept.",
                ),
                cx,
            )))
            .children(Part::ALL.map(|part| {
                let count = match part {
                    Part::StoppedContainers => Some(stopped),
                    Part::DanglingImages => Some(dangling),
                    _ => None,
                };
                let label = match count {
                    Some(n) => tr!("{} ({n}개)", "{} ({n})", part.label()),
                    None => part.label().to_string(),
                };
                // 모든 이미지를 고르면 태그 없는 이미지는 그 안에 든다.
                let covered = part == Part::DanglingImages && all_images;
                let checked = self.chosen.contains(&part) || covered;
                let caution = match part {
                    Part::AnonymousVolumes if checked => Some(tr("데이터 삭제", "Deletes data")),
                    Part::UnusedImages if checked => Some(tr("태그 포함", "Includes tagged")),
                    _ => None,
                };
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        Checkbox::new(cleanup_part_id(part))
                            .checked(checked)
                            .disabled(self.running || covered)
                            .label(label)
                            .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                this.toggle(part, *value, cx)
                            })),
                    )
                    .children(caution.map(|badge| {
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(theme.danger.opacity(0.12))
                            .text_xs()
                            .text_color(theme.danger)
                            .child(badge)
                    }))
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Button::new(CLEANUP_CANCEL_ID)
                            .outline()
                            .label(tr("취소", "Cancel"))
                            .disabled(self.running)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new(CLEANUP_RUN_ID)
                            .danger()
                            .label(label)
                            .loading(self.running)
                            .disabled(self.running || self.chosen.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| this.run(window, cx))),
                    ),
            )
            .test_support()
    }
}
/// 정리 대화 상자를 연다.
pub fn open(
    store: Entity<Store>,
    images: Entity<ResourceStore<Image>>,
    volumes: Entity<ResourceStore<Volume>>,
    window: &mut Window,
    cx: &mut App,
) {
    // 이미지·볼륨 목록이 아직 없으면 읽기 시작한다(개수 표시용).
    images.update(cx, |s, cx| s.activate(cx));
    volumes.update(cx, |s, cx| s.activate(cx));
    let view = cx.new(|_| CleanupView {
        chosen: Part::ALL.into_iter().filter(|p| p.default_on()).collect(),
        running: false,
        confirming: false,
        store,
        images,
        volumes,
    });
    #[cfg(test)]
    cx.set_global(LastOpened(view.downgrade()));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(crate::ui::dialog_title(tr(
                "정리할 것 고르기",
                "Choose what to clean up",
            )))
            .w(px(560.))
            .child(view.clone())
    });
}

#[cfg(test)]
struct LastOpened(WeakEntity<CleanupView>);
#[cfg(test)]
impl Global for LastOpened {}

/// 테스트: 마지막으로 연 정리 창.
#[cfg(test)]
pub fn last_opened(cx: &App) -> Option<Entity<CleanupView>> {
    cx.try_global::<LastOpened>()?.0.upgrade()
}
