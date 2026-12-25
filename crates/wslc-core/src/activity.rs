//! 활동 기록: wslc 이벤트를 사람이 읽을 기록으로 바꾸고, 최근 것을 파일(JSON 줄)에 남긴다.
//!
//! 이벤트의 속성에는 컨테이너 라벨이 모두 들어 있다. 기록에는 이름, 이미지, 종료 코드만 남기고
//! 라벨·환경 변수 같은 값은 남기지 않는다.
//!
//! wslc 3.0.5의 실제 순서(2026-11-18 확인): `stop`은 kill → kill → die(137) → stop, `kill`은
//! kill → die(137). 그래서 kill 없이 137로 끝났으면 메모리 부족이나 밖에서 죽인 것으로 본다.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::jsonl_log::{self, SaveGate};
use crate::Event;

/// 파일과 화면에 두는 최대 개수(오래된 것부터 버린다).
pub const MAX_ENTRIES: usize = 500;
/// 같은 일이 이 안에 되풀이되면(재시작 반복 등) 한 줄로 합친다(초).
const REPEAT_WINDOW: i64 = 120;
/// kill 뒤 이 안에 끝나면 사용자가 멈춘 것으로 본다(초).
const KILL_WINDOW: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    Created,
    Started,
    /// 프로세스가 끝났다(종료 코드는 `code`).
    Exited,
    Removed,
    Renamed,
    Unhealthy,
    Healthy,
    /// 메모리 부족으로 죽었다.
    OutOfMemory,
    ImagePulled,
    ImageRemoved,
    ImageTagged,
    ImageUntagged,
    ImageLoaded,
    VolumeCreated,
    VolumeRemoved,
    NetworkCreated,
    NetworkRemoved,
    /// 실시간 연결이 끊겼거나 앱이 꺼져 있었다. 그 사이의 일은 빠졌을 수 있다.
    Gap,
    /// 다른 버전이 쓴 모르는 종류.
    #[serde(other)]
    Other,
}

/// 화면의 거르개 묶음.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Container,
    Image,
    Storage,
    Other,
}

impl ActivityKind {
    pub fn category(self) -> Category {
        use ActivityKind::*;
        match self {
            Created | Started | Exited | Removed | Renamed | Unhealthy | Healthy | OutOfMemory => {
                Category::Container
            }
            ImagePulled | ImageRemoved | ImageTagged | ImageUntagged | ImageLoaded => {
                Category::Image
            }
            VolumeCreated | VolumeRemoved | NetworkCreated | NetworkRemoved => Category::Storage,
            Gap | Other => Category::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// Unix 시각(초). 되풀이를 합쳤으면 마지막 것.
    pub time: i64,
    pub kind: ActivityKind,
    /// 컨테이너·이미지·볼륨·네트워크 이름. 이름을 바꿨으면 새 이름.
    #[serde(default)]
    pub subject: String,
    /// 컨테이너의 이미지(이름이 있을 때만. 해시만 있으면 비운다).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// 끝난 컨테이너의 종료 코드.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    /// 사용자가 멈추거나 죽인 것(kill 뒤에 끝남).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    /// 끊김이 시작된 시각(Gap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// 이름을 바꾸기 전 이름(Renamed).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub old_name: String,
    /// 같은 일이 되풀이된 횟수(1이면 한 번).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub count: u32,
}

fn one() -> u32 {
    1
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

impl Activity {
    pub fn new(time: i64, kind: ActivityKind, subject: String) -> Self {
        Self {
            time,
            kind,
            subject,
            image: String::new(),
            code: None,
            stopped: false,
            since: None,
            old_name: String::new(),
            count: 1,
        }
    }

    /// 문제로 볼 기록인가: 비정상 전환, 메모리 부족, 사용자가 멈춘 것이 아닌 0이 아닌 종료.
    pub fn is_problem(&self) -> bool {
        match self.kind {
            ActivityKind::Unhealthy | ActivityKind::OutOfMemory => true,
            ActivityKind::Exited => !self.stopped && !matches!(self.code, Some(0 | 130) | None),
            _ => false,
        }
    }

    /// `since`부터 `time`까지 기록이 빠졌을 수 있다는 줄.
    pub fn gap(since: i64, time: i64) -> Self {
        Self {
            since: Some(since),
            ..Self::new(time, ActivityKind::Gap, String::new())
        }
    }

    /// 되풀이로 합칠 같은 일인가.
    fn same_as(&self, other: &Activity) -> bool {
        self.kind == other.kind
            && self.subject == other.subject
            && self.code == other.code
            && self.stopped == other.stopped
            && self.kind != ActivityKind::Gap
    }
}

/// 이벤트를 기록으로 바꾸는 것. 컨테이너의 kill을 잠시 기억해 두고, 뒤따르는 137·143 종료가
/// 사용자가 멈춘 것인지 가린다.
#[derive(Debug, Default)]
pub struct Tracker {
    killed: HashMap<String, i64>,
}

impl Tracker {
    /// 이벤트 하나를 기록으로 바꾼다. 기록할 만한 것이 아니면(exec, 네트워크 연결 등) None.
    pub fn record(&mut self, event: &Event, now: i64) -> Option<Activity> {
        use ActivityKind::*;
        let attr = |key: &str| event.actor.attributes.get(key).cloned().unwrap_or_default();
        // 시각이 없으면(0 등) 받은 시각으로.
        let time = if event.time > 0 { event.time } else { now };
        // "health_status: unhealthy"처럼 뒤에 값이 붙는 동작이 있다.
        let (action, value) = match event.action.split_once(':') {
            Some((a, v)) => (a.trim(), v.trim()),
            None => (event.action.trim(), ""),
        };
        // stop 이벤트는 die 뒤에 오므로 kill만 기억한다. 다시 시작하면 잊는다.
        if event.kind == "container" && action == "kill" {
            self.killed.retain(|_, t| time - *t <= KILL_WINDOW);
            self.killed.insert(event.actor.id.clone(), time);
            return None;
        }
        if event.kind == "container" && action == "start" {
            self.killed.remove(&event.actor.id);
        }
        let kind = match (event.kind.as_str(), action) {
            ("container", "create") => Created,
            ("container", "start") => Started,
            ("container", "die") => Exited,
            ("container", "destroy") => Removed,
            ("container", "rename") => Renamed,
            ("container", "oom") => OutOfMemory,
            ("container", "health_status") if value == "unhealthy" => Unhealthy,
            ("container", "health_status") if value == "healthy" => Healthy,
            ("image", "pull") => ImagePulled,
            ("image", "delete") => ImageRemoved,
            ("image", "tag") => ImageTagged,
            ("image", "untag") => ImageUntagged,
            ("image", "load" | "import") => ImageLoaded,
            ("volume", "create") => VolumeCreated,
            ("volume", "destroy") => VolumeRemoved,
            ("network", "create") => NetworkCreated,
            ("network", "destroy") => NetworkRemoved,
            _ => return None,
        };
        let name = attr("name");
        let subject = if !name.is_empty() {
            name
        } else {
            short_id(&event.actor.id)
        };
        let mut activity = Activity::new(time, kind, subject);
        if kind.category() == Category::Container {
            let image = attr("image");
            // 이미지 ID로 만든 컨테이너는 해시만 남는다. 사람에게 뜻이 없으므로 비운다.
            if !is_hex_id(&image) {
                activity.image = image;
            }
        }
        if kind == Exited {
            activity.code = attr("exitCode").parse().ok();
            let killed = self
                .killed
                .remove(&event.actor.id)
                .is_some_and(|t| time - t <= KILL_WINDOW);
            activity.stopped = killed && matches!(activity.code, Some(137 | 143));
        }
        if kind == Renamed {
            activity.old_name = attr("oldName").trim_start_matches('/').to_string();
        }
        Some(activity)
    }
}

fn is_hex_id(text: &str) -> bool {
    let t = text.trim_start_matches("sha256:");
    (t.len() == 12 || t.len() == 64) && t.chars().all(|c| c.is_ascii_hexdigit())
}

fn short_id(id: &str) -> String {
    let id = id.trim_start_matches("sha256:");
    if is_hex_id(id) {
        id[..12].to_string()
    } else {
        id.to_string()
    }
}

/// 기록 목록에 하나를 더한다. 최근 두 줄 안에 같은 일이 [`REPEAT_WINDOW`] 안에 있었으면 그 줄의
/// 횟수만 올린다(재시작 반복이 기록을 밀어내지 않게). 끊김이 이어지면 한 줄로 늘린다.
pub fn push(entries: &mut VecDeque<Activity>, activity: Activity) {
    if activity.kind == ActivityKind::Gap {
        if let Some(last) = entries.back_mut().filter(|l| l.kind == ActivityKind::Gap) {
            last.time = activity.time;
            last.count += 1;
            return;
        }
    }
    let n = entries.len();
    for entry in entries.range_mut(n.saturating_sub(2)..) {
        if entry.same_as(&activity) && activity.time - entry.time <= REPEAT_WINDOW {
            entry.time = activity.time;
            entry.count += 1;
            return;
        }
    }
    entries.push_back(activity);
    while entries.len() > MAX_ENTRIES {
        entries.pop_front();
    }
}

/// 파일에서 읽는다(오래된 것부터). 없으면 빈 목록. 깨진 줄은 건너뛴다. 읽지 못하면(잠김 등)
/// 오류를 돌려준다. 그때 빈 목록으로 덮어쓰면 기록이 사라지기 때문이다.
pub fn load(path: &Path) -> io::Result<VecDeque<Activity>> {
    Ok(jsonl_log::load(path, MAX_ENTRIES)?.entries)
}

/// 파일에 쓴다(임시 파일에 쓴 뒤 바꿔 넣는다). `generation`은 부르는 쪽이 저장할 때마다 올리는
/// 번호이고 `gate`는 부르는 쪽이 이 기록에 하나 들고 있는 것이다. 이미 더 새로운 번호로 쓴 뒤라면
/// 이 저장은 건너뛴다(`false`).
pub fn save(
    path: &Path,
    entries: &VecDeque<Activity>,
    generation: u64,
    gate: &SaveGate,
) -> io::Result<bool> {
    jsonl_log::save(path, entries, MAX_ENTRIES, generation, gate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;

    fn event(kind: &str, action: &str, attrs: &[(&str, &str)]) -> Event {
        Event {
            kind: kind.into(),
            action: action.into(),
            actor: crate::model::Actor {
                id: "5555555555555555555555555555555555555555555555555555555555555555".into(),
                attributes: attrs
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect::<BTreeMap<_, _>>(),
            },
            time: 1_794_931_961,
        }
    }

    fn one(e: Event) -> Option<Activity> {
        Tracker::default().record(&e, 0)
    }

    #[test]
    fn real_wslc_events_become_activities() {
        // wslc 3.0.5에서 받은 이벤트 모양(라벨은 속성에 섞여 온다).
        let attrs = [
            ("image", "alpine:3.20"),
            ("name", "probe"),
            ("com.example.secret", "x"),
        ];
        let die = one(event(
            "container",
            "die",
            &[
                ("execDuration", "6"),
                ("exitCode", "3"),
                ("image", "alpine:3.20"),
                ("name", "probe"),
            ],
        ))
        .unwrap();
        assert_eq!(
            (die.kind, die.code, die.subject.as_str()),
            (ActivityKind::Exited, Some(3), "probe")
        );
        assert!(die.is_problem());
        let unhealthy = one(event("container", "health_status: unhealthy", &attrs)).unwrap();
        assert_eq!(unhealthy.kind, ActivityKind::Unhealthy);
        let start = one(event("container", "start", &attrs)).unwrap();
        assert_eq!(start.image, "alpine:3.20");
        // 라벨 값은 기록에 들어가지 않는다.
        assert!(!serde_json::to_string(&start).unwrap().contains("secret"));
        // exec와 네트워크 연결은 기록하지 않는다.
        assert!(one(event("container", "exec_die", &attrs)).is_none());
        assert!(one(event("container", "exec_create: /bin/sh -c false", &attrs)).is_none());
        assert!(one(event("network", "connect", &[("name", "bridge")])).is_none());
        // 이미지 ID로 만든 컨테이너의 해시는 남기지 않는다.
        let hashed = one(event(
            "container",
            "start",
            &[("image", "111111111111"), ("name", "a")],
        ))
        .unwrap();
        assert!(hashed.image.is_empty());
    }

    #[test]
    fn stopping_is_not_a_problem_but_an_unexpected_kill_is() {
        let die137 = event("container", "die", &[("exitCode", "137"), ("name", "a")]);
        // wslc stop: kill → kill → die(137) → stop.
        let mut t = Tracker::default();
        assert!(t
            .record(&event("container", "kill", &[("signal", "15")]), 0)
            .is_none());
        assert!(t
            .record(&event("container", "kill", &[("signal", "9")]), 0)
            .is_none());
        let stopped = t.record(&die137, 0).unwrap();
        assert!(stopped.stopped && !stopped.is_problem());
        // kill 없이 137이면 메모리 부족이나 밖에서 죽인 것.
        let killed = Tracker::default().record(&die137, 0).unwrap();
        assert!(!killed.stopped && killed.is_problem());
        let exited = |code: &str| {
            one(event(
                "container",
                "die",
                &[("exitCode", code), ("name", "a")],
            ))
            .unwrap()
        };
        assert!(!exited("0").is_problem());
        assert!(exited("1").is_problem());
        assert!(one(event("container", "oom", &[("name", "a")]))
            .unwrap()
            .is_problem());
        let mut renamed = one(event(
            "container",
            "rename",
            &[("name", "new"), ("oldName", "/old")],
        ))
        .unwrap();
        assert_eq!(
            (renamed.subject.as_str(), renamed.old_name.as_str()),
            ("new", "old")
        );
        renamed.count = 3;
        assert!(serde_json::to_string(&renamed)
            .unwrap()
            .contains("\"count\":3"));
    }

    #[test]
    fn repeats_and_gaps_are_folded() {
        let mut entries = VecDeque::new();
        let at = |t: i64, kind| Activity::new(t, kind, "web".into());
        // 재시작이 되풀이되면 시작·끝남 두 줄로 남는다.
        for i in 0..10 {
            push(&mut entries, at(i * 10, ActivityKind::Started));
            push(&mut entries, at(i * 10 + 5, ActivityKind::Exited));
        }
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].count, 10);
        // 끊김이 이어지면 한 줄.
        push(&mut entries, Activity::gap(100, 200));
        push(&mut entries, Activity::gap(200, 300));
        assert_eq!(entries.len(), 3);
        assert_eq!((entries[2].since, entries[2].time), (Some(100), 300));
        // 오래 지나 다시 일어나면 새 줄.
        push(&mut entries, at(10_000, ActivityKind::Started));
        assert_eq!(entries.len(), 4);
    }

    #[test]
    fn image_ids_are_shortened_and_names_kept() {
        let removed = one(event("image", "delete", &[])).unwrap();
        assert_eq!(removed.subject, "555555555555");
        let mut pulled = event("image", "pull", &[]);
        pulled.actor.id = "nginx:1.27".into();
        assert_eq!(one(pulled).unwrap().subject, "nginx:1.27");
        assert!(one(event("image", "untag", &[("name", "nginx:old")])).is_some());
    }

    #[test]
    fn file_keeps_the_newest_skips_bad_lines_and_ignores_stale_saves() {
        let dir = std::env::temp_dir().join(format!("wslc-activity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("activity.jsonl");
        let entries: VecDeque<Activity> = (0..MAX_ENTRIES as i64 + 20)
            .map(|t| Activity::new(t, ActivityKind::Started, format!("c{t}")))
            .collect();
        let gate = SaveGate::new();
        assert!(save(&path, &entries, 1_000_000, &gate).unwrap());
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.len(), MAX_ENTRIES);
        assert_eq!(loaded.back().unwrap().time, MAX_ENTRIES as i64 + 19);
        // 늦게 도착한 옛 저장은 건너뛴다.
        assert!(!save(&path, &VecDeque::new(), 999_999, &gate).unwrap());
        assert_eq!(load(&path).unwrap().len(), MAX_ENTRIES);
        // 깨진 줄과 모르는 종류(다른 버전)도 읽는다.
        fs::write(
            &path,
            "{\"time\":1,\"kind\":\"started\",\"subject\":\"a\"}\nnot json\n{\"time\":2,\"kind\":\"teleported\"}\n",
        )
        .unwrap();
        let entries = load(&path).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            (entries[1].kind, entries[0].count),
            (ActivityKind::Other, 1)
        );
        fs::remove_dir_all(&dir).ok();
    }
}
