//! 함께 보이는 엔진들(wslc와 배포판 Docker Engine). 화면 어디서나 엔진의 백엔드를 얻을 수 있게
//! 전역으로 둔다. 테스트처럼 전역이 없으면 wslc 하나만 있는 것으로 본다.

use std::sync::Arc;

use gpui_kit::{App, Global};
use wslc_core::docker::DockerCli;
use wslc_core::engine::Multi;
use wslc_core::Backend;

pub struct Engines {
    multi: Arc<Multi>,
}

impl Global for Engines {}

/// 앱 시작 때 한 번: 설정에 있는 배포판들의 Docker를 켠다.
pub fn init(multi: Arc<Multi>, distros: &[String], cx: &mut App) {
    multi.set_dockers(build(distros));
    cx.set_global(Engines { multi });
}

/// 이미 엔진을 채운 [`Multi`]를 그대로 전역으로 둔다(테스트·스크린샷·자동 점검의 본보기 자료).
#[cfg(any(test, feature = "automation"))]
pub fn install(multi: Arc<Multi>, cx: &mut App) {
    cx.set_global(Engines { multi });
}

fn build(distros: &[String]) -> Vec<(String, Arc<dyn Backend>)> {
    distros
        .iter()
        .filter_map(|d| match DockerCli::new(d) {
            Ok(cli) => Some((d.clone(), Arc::new(cli) as Arc<dyn Backend>)),
            Err(err) => {
                wslc_core::diag::warn(&format!("Docker 배포판 건너뜀: {err}"));
                None
            }
        })
        .collect()
}

/// 켜 둔 Docker 배포판들(설정 순서).
pub fn docker_distros(cx: &App) -> Vec<String> {
    cx.try_global::<Engines>()
        .map(|e| e.multi.docker_distros())
        .unwrap_or_default()
}

/// 함께 볼 배포판을 바꾼다(설정에도 쓴다). 목록과 실시간 연결은 부르는 쪽이 다시 시작한다.
pub fn set_docker_distros(distros: Vec<String>, cx: &mut App) {
    if let Some(engines) = cx.try_global::<Engines>() {
        engines.multi.set_dockers(build(&distros));
    }
    if cx.has_global::<crate::settings::AppSettings>() {
        crate::settings::AppSettings::update(cx, |s| s.docker_distros = distros);
    }
}

/// 엔진의 백엔드. `distro`가 `None`이면 wslc. 전역이 없으면(테스트) `fallback`.
pub fn backend_for(
    distro: Option<&str>,
    fallback: Arc<dyn Backend>,
    cx: &App,
) -> wslc_core::Result<Arc<dyn Backend>> {
    match cx.try_global::<Engines>() {
        Some(engines) => engines.multi.backend_for(distro),
        None => Ok(fallback),
    }
}

/// 화면에 보일 이름(엔진 접두어를 뗀 것).
pub fn name(key: &str) -> &str {
    wslc_core::engine::display(key)
}

/// 화면에 보일 짧은 ID(엔진 접두어와 `sha256:`을 뗀 앞 12자). 접두어째 자르면 Docker 것이
/// 모두 `docker@Ubunt`로 보인다.
pub fn short_id(key: &str) -> String {
    let id = name(key);
    id.strip_prefix("sha256:")
        .unwrap_or(id)
        .chars()
        .take(12)
        .collect()
}

/// 제목·알림에 쓸 이름. Docker 엔진의 것이면 배포판을 붙인다. 예: `web · Ubuntu-24.04`.
pub fn titled(key: &str) -> String {
    match wslc_core::engine::split(key) {
        Some((distro, rest)) => format!("{rest} · {distro}"),
        None => key.to_string(),
    }
}

/// 객체 옆에 보일 엔진 이름. Docker 엔진의 것이면 배포판, wslc 것이면 Docker를 하나라도 켰을 때만
/// `wslc`(켜지 않았으면 모두 wslc 것이므로 표시가 필요 없다). 한쪽에만 표시가 있으면 표시 없는
/// 줄이 어느 엔진 것인지 짐작해야 한다.
fn engine_label(key: &str, cx: &App) -> Option<String> {
    match wslc_core::engine::distro_of(key) {
        Some(distro) => Some(distro.to_string()),
        None => (!docker_distros(cx).is_empty()).then(|| "wslc".to_string()),
    }
}

/// 객체 옆에 붙이는 작은 엔진 표시(배포판 또는 wslc). 표시가 필요 없으면 `None`.
pub fn badge(key: &str, cx: &App) -> Option<gpui_kit::AnyElement> {
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{div, px, IntoElement as _, ParentElement as _, Styled as _};
    let distro = engine_label(key, cx)?;
    let theme = cx.theme();
    Some(
        div()
            .flex_shrink_0()
            .px_1p5()
            .rounded(px(4.))
            .bg(theme.muted.opacity(0.6))
            .border_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(distro)
            .into_any_element(),
    )
}

/// 표의 이름 칸: 이름과 엔진 표시. 칸이 좁으면 엔진 표시가 먼저 줄고, 그래도
/// 모자라면 이름을 줄인다. 이름이 같은 앞부분으로 줄어 행을 가를 수 없게 되지 않도록.
/// 마우스를 올리면 전체 이름과 엔진을 보인다.
pub fn name_cell(key: &str, cx: &App) -> gpui_kit::AnyElement {
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{
        div, px, InteractiveElement as _, IntoElement as _, ParentElement as _,
        StatefulInteractiveElement as _, Styled as _,
    };
    let full = match wslc_core::engine::split(key) {
        Some((distro, rest)) => format!("{rest} · Docker ({distro})"),
        None => key.to_string(),
    };
    let mut cell = div()
        .id(gpui_kit::SharedString::from(format!("name-cell-{key}")))
        .flex()
        .items_center()
        .gap_1p5()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(window, cx)
        })
        .child(div().min_w_0().truncate().child(name(key).to_string()));
    if let Some(distro) = engine_label(key, cx) {
        let theme = cx.theme();
        let mut badge = div()
            .min_w(px(36.))
            .max_w(px(110.))
            .truncate()
            .px_1p5()
            .rounded(px(4.))
            .bg(theme.muted.opacity(0.6))
            .border_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(distro);
        // 이름보다 먼저 줄어들게.
        badge.style().flex_shrink = Some(6.);
        cell = cell.child(badge);
    }
    cell.into_any_element()
}

/// 엔진 고르기 단추의 요소 ID.
pub fn choice_id(prefix: &str, distro: Option<&str>) -> gpui_kit::ElementId {
    gpui_kit::SharedString::from(format!("{prefix}-engine-{}", distro.unwrap_or("wslc"))).into()
}

/// 새로 만들 곳 고르기를 누르면 할 일.
pub type OnPick = std::rc::Rc<dyn Fn(Option<String>, &mut gpui_kit::Window, &mut App)>;

/// 새로 만들 곳(엔진) 고르기: "wslc | Docker · 배포판 …". Docker를 하나도 켜지 않았으면 `None`
/// (보이지 않는다). `current`가 켜 둔 엔진이 아니면 아무것도 고르지 않은 것으로 보인다.
pub fn picker(
    prefix: &'static str,
    current: Option<&str>,
    on_pick: OnPick,
    cx: &App,
) -> Option<gpui_kit::AnyElement> {
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{div, IntoElement as _, ParentElement as _, Styled as _};
    let distros = docker_distros(cx);
    if distros.is_empty() {
        return None;
    }
    let choices = std::iter::once((None, "wslc".to_string())).chain(
        distros
            .into_iter()
            .map(|d| (Some(d.clone()), format!("Docker · {d}"))),
    );
    let buttons = choices.map(|(distro, label)| {
        let pick = on_pick.clone();
        let chosen = distro.clone();
        crate::style::segment(
            choice_id(prefix, distro.as_deref()),
            label,
            current == distro.as_deref(),
            cx,
        )
        .on_click(move |_, window, cx| pick(chosen.clone(), window, cx))
    });
    Some(
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(wslc_core::i18n::tr("만들 곳", "Create in")),
            )
            .child(crate::style::segmented(buttons, cx))
            .into_any_element(),
    )
}

/// 지금 켜 둔 엔진이면 그대로, 꺼진(설정에서 뺀) 배포판이면 wslc(`None`)로 본다.
pub fn effective(target: Option<&str>, cx: &App) -> Option<String> {
    target
        .filter(|d| docker_distros(cx).iter().any(|x| x == d))
        .map(str::to_string)
}

/// 받기 등에 넘길 참조: 고른 엔진이 Docker면 접두어를 붙인다.
pub fn qualify_for(target: Option<&str>, reference: &str) -> String {
    match target {
        Some(distro) => wslc_core::engine::qualify(distro, reference),
        None => reference.to_string(),
    }
}

/// 정리(prune) 확인 문구 뒤에 붙이는 말: Docker를 켰으면 wslc만 정리한다고 알린다.
pub fn wslc_only(text: impl Into<String>, cx: &App) -> String {
    let mut text = text.into();
    if !docker_distros(cx).is_empty() {
        text.push(' ');
        text.push_str(wslc_core::i18n::tr(
            "wslc 것만 정리하고 Docker Engine 것은 그대로 둡니다.",
            "Only wslc's are removed; Docker Engine's are left alone.",
        ));
    }
    text
}

#[cfg(test)]
mod short_id_tests {
    use super::{short_id, titled};

    #[test]
    fn short_ids_drop_the_engine_prefix() {
        assert_eq!(
            short_id("docker@Ubuntu-24.04::888888888888999999999999"),
            "888888888888"
        );
        assert_eq!(short_id("a1b2c3d4e5f6a7b8"), "a1b2c3d4e5f6");
        assert_eq!(
            short_id("docker@Ubuntu-24.04::sha256:aaaaaaaaaaaabb"),
            "aaaaaaaaaaaa"
        );
        assert_eq!(
            titled("docker@Ubuntu-24.04::nginx:1.27-alpine"),
            "nginx:1.27-alpine · Ubuntu-24.04"
        );
    }
}
