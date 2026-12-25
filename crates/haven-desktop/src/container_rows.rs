//! 컨테이너 표의 행 만들기: 필터, 라벨 그룹, 정렬. 화면과 분리해 단위 테스트한다.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use wslc_core::i18n::tr;
use wslc_core::{Container, ContainerHealth};

/// 라벨 그룹이 없는 컨테이너를 모으는 그룹 이름(한국어). 화면에는 [`ungrouped`]를 쓴다.
pub const UNGROUPED: &str = "그룹 없음";

// 행 대부분이 Item이라 큰 쪽을 상자에 넣어도 메모리가 줄지 않고 할당만 늘어난다.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Group(GroupRow),
    Item(Container),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupRow {
    pub name: String,
    /// 필터를 통과한 컨테이너 수.
    pub total: usize,
    pub running: usize,
    pub collapsed: bool,
    /// Compose 프로젝트로 띄운 묶음이면 그 정보(내리기·다시 올리기에 쓴다).
    pub compose: Option<ComposeGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeGroup {
    pub project: String,
    /// 띄울 때 쓴 Compose 파일(라벨). 있으면 다시 올릴 수 있다.
    pub config_file: Option<String>,
}

/// 묶음 안 컨테이너가 Compose 프로젝트 `name`의 것이면 그 정보.
///
/// 묶음 이름이 프로젝트 라벨에서 온 경우만 센다. 다른 라벨 키로 묶었는데 이름이 우연히 같으면
/// 내리기가 묶음 밖의 컨테이너를 건드리게 되므로.
fn compose_group(name: &str, items: &[&Container], keys: &[String]) -> Option<ComposeGroup> {
    use wslc_core::compose::{label_value, LABEL_CONFIG_FILES, LABEL_PROJECT};
    let labels = items.iter().map(|c| c.labels_map()).find(|l| {
        let used = keys
            .iter()
            .find(|k| l.get(*k).is_some_and(|v| !v.is_empty()));
        used.map(String::as_str) == Some(LABEL_PROJECT)
            && l.get(LABEL_PROJECT).map(String::as_str) == Some(name)
    })?;
    Some(ComposeGroup {
        project: name.to_string(),
        config_file: labels
            .get(LABEL_CONFIG_FILES)
            .map(|f| label_value(f))
            .filter(|f| !f.is_empty()),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Image,
    /// 실행 중인 것을 먼저.
    State,
    Id,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            descending: false,
        }
    }
}

pub struct RowOptions<'a> {
    /// 소문자로 바꾼 필터 문자열.
    pub filter: &'a str,
    pub grouping: bool,
    pub group_keys: &'a [String],
    pub sort: Sort,
    pub collapsed: &'a HashSet<String>,
}

/// 상태 이름의 (한국어, 영어) 짝.
fn state_labels(state: &str) -> (&'static str, &'static str) {
    match state {
        "running" => ("실행 중", "Running"),
        "paused" => ("일시 정지", "Paused"),
        "restarting" => ("재시작 중", "Restarting"),
        "created" => ("생성됨", "Created"),
        "removing" => ("삭제 중", "Removing"),
        "dead" => ("비정상 종료", "Dead"),
        "exited" | "stopped" => ("중지됨", "Stopped"),
        _ => ("알 수 없음", "Unknown"),
    }
}

/// 화면에 보이는 상태 이름. wslc의 원래 값(`running` 등)은 영어라 한국어로 바꿔 보여 준다.
pub fn state_label(state: &str) -> &'static str {
    let (ko, en) = state_labels(state);
    tr(ko, en)
}

/// 상태 검사 결과 이름의 (한국어, 영어) 짝.
fn health_labels(health: ContainerHealth) -> (&'static str, &'static str) {
    match health {
        ContainerHealth::Starting => ("확인 중", "Starting"),
        ContainerHealth::Healthy => ("정상", "Healthy"),
        ContainerHealth::Unhealthy => ("비정상", "Unhealthy"),
    }
}

/// 화면에 보이는 상태 검사 결과 이름.
pub fn health_label(health: ContainerHealth) -> &'static str {
    let (ko, en) = health_labels(health);
    tr(ko, en)
}

/// 목록에 보이는 상태: 상태 검사가 있으면 결과를 덧붙인다. 예: `실행 중 · 비정상`.
pub fn status_text(c: &Container) -> String {
    let state = if c.is_paused() {
        tr("일시 중지됨", "Paused")
    } else {
        state_label(&c.state)
    };
    match c.health() {
        Some(h) => format!("{state} · {}", health_label(h)),
        None => state.to_string(),
    }
}

/// 라벨 그룹이 없는 컨테이너를 모으는 그룹 이름.
pub fn ungrouped() -> &'static str {
    tr(UNGROUPED, "No group")
}

fn matches(c: &Container, group: Option<&str>, filter: &str) -> bool {
    // 원래 값과 화면에 보이는 이름 둘 다로 찾을 수 있게 한다("running"·"실행").
    // 화면 언어와 상관없이 한국어·영어 상태 이름 모두로 찾는다.
    let (ko, en) = state_labels(&c.state);
    // 상태 검사 결과("비정상"·"unhealthy")로도 찾는다.
    let health = c.health().map(health_labels);
    filter.is_empty()
        || [&c.names, &c.image, &c.id, &c.state]
            .iter()
            .any(|field| field.to_lowercase().contains(filter))
        || ko.contains(filter)
        || en.to_lowercase().contains(filter)
        || health.is_some_and(|(ko, en)| ko.contains(filter) || en.to_lowercase().contains(filter))
        || group.is_some_and(|g| g.to_lowercase().contains(filter))
}

fn compare(a: &Container, b: &Container, sort: Sort) -> Ordering {
    // 엔진 접두어가 아니라 보이는 이름으로 견준다(같은 이름이면 wslc 것이 먼저).
    let name = |c: &Container| wslc_core::engine::display(&c.names).to_lowercase();
    let by_name = || name(a).cmp(&name(b)).then_with(|| a.names.cmp(&b.names));
    let ord = match sort.key {
        SortKey::Name => by_name(),
        SortKey::Image => wslc_core::engine::display(&a.image)
            .cmp(wslc_core::engine::display(&b.image))
            .then_with(by_name),
        SortKey::State => b
            .is_running()
            .cmp(&a.is_running())
            .then_with(|| a.state.cmp(&b.state))
            .then_with(by_name),
        SortKey::Id => a.id.cmp(&b.id),
    };
    if sort.descending {
        ord.reverse()
    } else {
        ord
    }
}

/// 표에 그릴 행을 만든다.
///
/// 묶기가 켜져 있고 그룹 라벨이 있는 컨테이너가 하나라도 있으면 그룹 머리 행을 넣는다.
/// 그룹은 이름순이고 [`UNGROUPED`]는 맨 끝이다. 그룹이 하나도 없으면 머리 행 없이 나열한다.
pub fn build_rows(containers: &[Container], opts: &RowOptions) -> Vec<Row> {
    let mut groups: BTreeMap<Option<String>, Vec<&Container>> = BTreeMap::new();
    for c in containers {
        let group = if opts.grouping {
            c.group(opts.group_keys)
        } else {
            None
        };
        if matches(c, group.as_deref(), opts.filter) {
            groups.entry(group).or_default().push(c);
        }
    }
    for items in groups.values_mut() {
        items.sort_by(|a, b| compare(a, b, opts.sort));
    }

    let has_groups = groups.keys().any(Option::is_some);
    if !has_groups {
        return groups
            .into_values()
            .flatten()
            .cloned()
            .map(Row::Item)
            .collect();
    }

    // BTreeMap에서 None이 먼저 오므로, 그룹 없음을 맨 뒤로 보낸다.
    let ungrouped = groups.remove(&None);
    let ordered = groups
        .into_iter()
        .map(|(name, items)| (name.unwrap_or_default(), items))
        .chain(ungrouped.map(|items| (self::ungrouped().to_string(), items)));

    let mut rows = Vec::new();
    for (name, items) in ordered {
        let collapsed = opts.collapsed.contains(&name);
        let compose = compose_group(&name, &items, opts.group_keys);
        rows.push(Row::Group(GroupRow {
            compose,
            total: items.len(),
            running: items.iter().filter(|c| c.is_running()).count(),
            collapsed,
            name,
        }));
        if !collapsed {
            rows.extend(items.into_iter().cloned().map(Row::Item));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "com.docker.compose.project";

    fn c(id: &str, name: &str, state: &str, project: Option<&str>) -> Container {
        Container {
            id: id.into(),
            names: name.into(),
            image: format!("img-{name}"),
            state: state.into(),
            labels: project
                .map(|p| format!("{KEY}={p},other=x"))
                .unwrap_or_default(),
            ..Default::default()
        }
    }

    fn sample() -> Vec<Container> {
        vec![
            c("3", "web", "exited", Some("shop")),
            c("1", "db", "running", Some("shop")),
            c("2", "solo", "exited", None),
            c("4", "worker", "running", Some("batch")),
        ]
    }

    fn opts<'a>(keys: &'a [String], collapsed: &'a HashSet<String>) -> RowOptions<'a> {
        RowOptions {
            filter: "",
            grouping: true,
            group_keys: keys,
            sort: Sort::default(),
            collapsed,
        }
    }

    fn shape(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Group(g) => format!("[{} {}/{}]", g.name, g.running, g.total),
                Row::Item(c) => c.names.clone(),
            })
            .collect()
    }

    #[test]
    fn groups_by_label_with_ungrouped_last() {
        let keys = vec![KEY.to_string()];
        let collapsed = HashSet::new();
        let rows = build_rows(&sample(), &opts(&keys, &collapsed));
        assert_eq!(
            shape(&rows),
            [
                "[batch 1/1]",
                "worker",
                "[shop 1/2]",
                "db",
                "web",
                "[그룹 없음 0/1]",
                "solo"
            ]
        );
    }

    #[test]
    fn collapsed_group_hides_its_items_but_keeps_counts() {
        let keys = vec![KEY.to_string()];
        let collapsed = HashSet::from(["shop".to_string()]);
        let rows = build_rows(&sample(), &opts(&keys, &collapsed));
        assert_eq!(
            shape(&rows),
            [
                "[batch 1/1]",
                "worker",
                "[shop 1/2]",
                "[그룹 없음 0/1]",
                "solo"
            ]
        );
    }

    #[test]
    fn no_group_headers_without_grouping_or_matching_labels() {
        let keys = vec![KEY.to_string()];
        let collapsed = HashSet::new();
        let mut o = opts(&keys, &collapsed);
        o.grouping = false;
        assert_eq!(
            shape(&build_rows(&sample(), &o)),
            ["db", "solo", "web", "worker"]
        );

        let other = vec!["missing.key".to_string()];
        let o = opts(&other, &collapsed);
        assert_eq!(
            shape(&build_rows(&sample(), &o)),
            ["db", "solo", "web", "worker"]
        );
    }

    #[test]
    fn filter_matches_the_korean_state_label() {
        let items = vec![c("a", "web", "running", None), c("b", "db", "exited", None)];
        let collapsed = HashSet::new();
        let keys = vec![KEY.to_string()];
        let mut o = opts(&keys, &collapsed);
        o.grouping = false;
        o.filter = "실행";
        let names: Vec<_> = build_rows(&items, &o)
            .into_iter()
            .filter_map(|r| match r {
                Row::Item(c) => Some(c.names),
                Row::Group(_) => None,
            })
            .collect();
        assert_eq!(names, ["web"]);
        assert_eq!(state_label("exited"), "중지됨");
        assert_eq!(state_label("something-new"), "알 수 없음");

        // 상태 검사 결과로도 찾는다.
        let mut sick = c("c", "api", "running", None);
        sick.health_status = "unhealthy".into();
        let items = vec![items[0].clone(), sick.clone()];
        for filter in ["비정상", "unhealthy"] {
            o.filter = filter;
            let names: Vec<_> = build_rows(&items, &o)
                .into_iter()
                .filter_map(|r| match r {
                    Row::Item(c) => Some(c.names),
                    Row::Group(_) => None,
                })
                .collect();
            assert_eq!(names, ["api"], "{filter}");
        }
        assert_eq!(status_text(&sick), "실행 중 · 비정상");
        assert_eq!(status_text(&items[0]), "실행 중");
    }

    #[test]
    fn filter_matches_container_fields_and_group_name() {
        let keys = vec![KEY.to_string()];
        let collapsed = HashSet::new();
        let mut o = opts(&keys, &collapsed);
        o.filter = "shop";
        assert_eq!(
            shape(&build_rows(&sample(), &o)),
            ["[shop 1/2]", "db", "web"]
        );
        o.filter = "work";
        assert_eq!(shape(&build_rows(&sample(), &o)), ["[batch 1/1]", "worker"]);
        o.filter = "nothing";
        assert!(build_rows(&sample(), &o).is_empty());
    }

    #[test]
    fn sorts_within_groups() {
        let keys = vec![KEY.to_string()];
        let collapsed = HashSet::new();
        let mut o = opts(&keys, &collapsed);
        o.grouping = false;
        o.sort = Sort {
            key: SortKey::State,
            descending: false,
        };
        assert_eq!(
            shape(&build_rows(&sample(), &o)),
            ["db", "worker", "solo", "web"]
        );
        o.sort = Sort {
            key: SortKey::Name,
            descending: true,
        };
        assert_eq!(
            shape(&build_rows(&sample(), &o)),
            ["worker", "web", "solo", "db"]
        );
        o.sort = Sort {
            key: SortKey::Id,
            descending: false,
        };
        assert_eq!(
            shape(&build_rows(&sample(), &o)),
            ["db", "solo", "web", "worker"]
        );
    }
}
