//! 본보기 자료: 메모리 안의 가짜 백엔드와 표본 컨테이너·이미지·볼륨, 가짜 Docker 엔진.
//!
//! 테스트, 스크린샷, 자동 점검 모드(`--automation`의 `fake` 백엔드)가 같은 자료를 쓴다.
//! wslc·wsl.exe·네트워크를 부르지 않는다.

// 테스트가 쓰는 조작·기록 함수는 자동 점검 빌드에서는 쓰이지 않는다.
#![cfg_attr(not(test), allow(dead_code))]

use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(test)]
use wslc_core::Actor;
use wslc_core::{
    Backend, BuildForm, Container, ContainerDetail, ContainerStats, Error, Event, Image, Info,
    LogLine, LoginForm, Network, NetworkForm, Result, RunSpec, Stream, StreamItem, Volume,
    VolumeForm,
};

use wslc_core::disk::GuestDisk;
use wslc_core::{ClientInfo, ServerInfo, SessionInfo};

pub const PG: &str = "b2c3d4e5f6a7";
pub const APP: &str = "a1b2c3d4e5f6";
pub const BATCH: &str = "77aa00bb11cc";
pub const POLL: Duration = Duration::from_secs(5);

pub enum VersionReply {
    Ok(String),
    NotInstalled,
}

pub struct FakeBackend {
    pub containers: Mutex<Vec<Container>>,
    /// list/start/stop 호출 기록. 예: `start b2c3d4e5f6a7`.
    calls: Mutex<Vec<String>>,
    /// 설정하면 start가 이 문구로 실패한다.
    pub start_error: Mutex<Option<String>>,
    /// 설정하면 list가 이 문구로 실패한다.
    pub list_error: Mutex<Option<String>>,
    pub version: Mutex<VersionReply>,
    /// 설정하면 info가 이 문구로 실패한다.
    pub info_error: Mutex<Option<String>>,
    /// 참이면 events 구독이 실패한다.
    pub events_fail: Mutex<bool>,
    events_calls: Mutex<usize>,
    events_tx: Mutex<Option<async_channel::Sender<StreamItem<Event>>>>,
    /// logs 호출 기록: (ID, tail, follow).
    pub logs_calls: Mutex<Vec<(String, usize, bool)>>,
    logs_tx: Mutex<Option<async_channel::Sender<StreamItem<LogLine>>>>,
    /// stats가 돌려줄 값.
    pub stats: Mutex<Vec<ContainerStats>>,
    pub stats_calls: Mutex<usize>,
    pub images: Mutex<Vec<Image>>,
    /// 이미지 동작 기록. 예: `rmi postgres:16 force=false`, `pull nginx`.
    pub image_calls: Mutex<Vec<String>>,
    pull_tx: Mutex<Option<async_channel::Sender<StreamItem<String>>>>,
    /// 엔진의 `docker compose`로 부른 명령(인자를 공백으로 이은 것).
    pub native_compose_calls: Mutex<Vec<String>>,
    /// 이 컨테이너 경로를 내려받는 도중에 취소한 것처럼 한다.
    pub cancel_copy_of: Mutex<Option<String>>,
    /// 미리 보기로 읽을 컨테이너 파일 내용(경로 → 바이트). 없는 경로는 "No such file".
    pub file_contents: Mutex<std::collections::HashMap<String, Vec<u8>>>,
    native_compose_tx: Mutex<Option<async_channel::Sender<StreamItem<String>>>>,
    /// 켜면 run_container가 실패한다.
    pub fail_runs: Mutex<bool>,
    /// 세션 Docker로 부른 명령(인자를 공백으로 이은 것).
    pub session_docker_calls: Mutex<Vec<String>>,
    /// 세션 Docker 명령(첫 낱말)마다 돌려줄 출력.
    pub session_docker_output: Mutex<std::collections::HashMap<String, String>>,
    /// run_container로 받은 명세.
    pub runs: Mutex<Vec<RunSpec>>,
    pub volumes: Mutex<Vec<Volume>>,
    pub networks: Mutex<Vec<Network>>,
    /// 볼륨·네트워크 동작 기록. 예: `volume rm data`, `network connect shop-net a1b2…`.
    pub resource_calls: Mutex<Vec<String>>,
    /// 설정하면 volume remove가 이 문구로 실패한다(쓰는 컨테이너가 있는 경우 등).
    pub volume_remove_error: Mutex<Option<String>>,
    /// 있으면 컨테이너 내보내기가 이 문구로 실패한다.
    pub export_error: Mutex<Option<String>>,
    /// 이 Windows 경로를 올리면 실패한다.
    pub upload_error: Mutex<Option<(String, String)>>,
    /// 이미지 불러오기(`load`) 오류.
    pub load_error: Mutex<Option<String>>,
    /// registry_login이 표준 입력으로 받은 암호.
    pub login_password: Mutex<Option<String>>,
    /// info가 돌려줄 값.
    pub info: Mutex<Info>,
    /// guest_disk가 돌려줄 값. `None`이면 실패한다.
    pub guest_disk: Mutex<Option<GuestDisk>>,
    pub guest_disk_calls: Mutex<usize>,
    /// 파일 탐색 기록. 예: `ls box /etc`, `cp-from box /etc/hosts C:\x`.
    pub file_calls: Mutex<Vec<String>>,
    /// Compose 단계 기록(인자를 공백으로 이은 것).
    pub compose_calls: Mutex<Vec<String>>,
    /// 설정하면 이 글자가 든 단계가 실패한다.
    pub compose_fail: Mutex<Option<String>>,
    /// 이미지 inspect에 넣을 RepoDigests(참조 → digest들).
    pub repo_digests: Mutex<std::collections::HashMap<String, Vec<String>>>,
    /// Compose `run`으로 만든 컨테이너에 붙일 상태 검사 결과(이름 → healthy 등).
    pub health_on_run: Mutex<std::collections::HashMap<String, String>>,
    /// Compose `run`으로 만든 컨테이너를 곧바로 끝난 상태로 둔다(이름 → 상태 문구).
    pub exit_on_run: Mutex<std::collections::HashMap<String, String>>,
}

impl FakeBackend {
    pub fn empty() -> Arc<Self> {
        Arc::new(Self {
            containers: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            start_error: Mutex::new(None),
            list_error: Mutex::new(None),
            version: Mutex::new(VersionReply::Ok("wslc 3.0.5.0".into())),
            info_error: Mutex::new(None),
            events_fail: Mutex::new(false),
            events_calls: Mutex::new(0),
            events_tx: Mutex::new(None),
            logs_calls: Mutex::new(Vec::new()),
            logs_tx: Mutex::new(None),
            stats: Mutex::new(Vec::new()),
            stats_calls: Mutex::new(0),
            images: Mutex::new(vec![
                image("c3d4e5f6a7b8", "postgres", "16-alpine", "1"),
                image("d4e5f6a7b8c9", "<none>", "<none>", "0"),
            ]),
            image_calls: Mutex::new(Vec::new()),
            pull_tx: Mutex::new(None),
            native_compose_calls: Mutex::new(Vec::new()),
            cancel_copy_of: Mutex::new(None),
            file_contents: Mutex::new(
                [(
                    "/etc/hosts".to_string(),
                    b"127.0.0.1	localhost
::1	localhost
"
                    .to_vec(),
                )]
                .into_iter()
                .collect(),
            ),
            native_compose_tx: Mutex::new(None),
            fail_runs: Mutex::new(false),
            session_docker_calls: Mutex::new(Vec::new()),
            session_docker_output: Mutex::new(std::collections::HashMap::new()),
            runs: Mutex::new(Vec::new()),
            volumes: Mutex::new(vec![
                Volume {
                    name: "shop-data".into(),
                    driver: "guest".into(),
                    ..Default::default()
                },
                Volume {
                    name: "999999999999".into(),
                    driver: "guest".into(),
                    labels: "com.docker.volume.anonymous=".into(),
                    ..Default::default()
                },
            ]),
            networks: Mutex::new(vec![
                Network {
                    name: "bridge".into(),
                    driver: "bridge".into(),
                    ..Default::default()
                },
                Network {
                    name: "shop-net".into(),
                    driver: "bridge".into(),
                    internal: "false".into(),
                    ..Default::default()
                },
            ]),
            resource_calls: Mutex::new(Vec::new()),
            volume_remove_error: Mutex::new(None),
            export_error: Mutex::new(None),
            upload_error: Mutex::new(None),
            load_error: Mutex::new(None),
            login_password: Mutex::new(None),
            guest_disk: Mutex::new(Some(GuestDisk {
                size: 1 << 40,
                used: 750 << 20,
                available: (1 << 40) - (750 << 20),
            })),
            guest_disk_calls: Mutex::new(0),
            file_calls: Mutex::new(Vec::new()),
            compose_calls: Mutex::new(Vec::new()),
            compose_fail: Mutex::new(None),
            health_on_run: Mutex::new(Default::default()),
            repo_digests: Mutex::new(Default::default()),
            exit_on_run: Mutex::new(Default::default()),
            info: Mutex::new(Info {
                client: ClientInfo {
                    version: "3.0.5.0".into(),
                    kernel_version: "6.18.58.1-1".into(),
                    windows_version: "10.0.19045.7846".into(),
                    settings_file: "C:\\Users\\me\\AppData\\Local\\wslc\\settings.yaml".into(),
                },
                server: ServerInfo {
                    session_manager_version: "3.0.5".into(),
                    sessions: vec![
                        SessionInfo {
                            id: 1,
                            creator_pid: 4242,
                            name: "wslc-cli-me".into(),
                        },
                        SessionInfo {
                            id: 2,
                            creator_pid: 5151,
                            name: "build-box".into(),
                        },
                    ],
                },
            }),
        })
    }

    pub fn resource_calls(&self) -> Vec<String> {
        self.resource_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn record(&self, call: String) {
        self.resource_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(call);
    }

    /// 컨테이너가 쓰는 볼륨·네트워크를 정한다(list --no-trunc의 Mounts·Networks).
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn set_usage(&self, id: &str, mounts: &str, networks: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.id == id {
                c.mounts = mounts.into();
                c.networks = networks.into();
            }
        }
    }

    pub fn image_calls(&self) -> Vec<String> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 진행 중인 `docker compose`에 출력 줄을 넣는다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn push_native_compose(&self, line: &str) {
        self.native_compose_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .expect("docker compose가 도는 중이어야 함")
            .send_blocking(StreamItem::Item(line.to_string()))
            .unwrap();
    }

    /// 진행 중인 `docker compose`를 끝낸다. 실패면 `message`가 오류 문구.
    #[cfg(test)]
    pub fn finish_native_compose(&self, failure: Option<&str>) {
        if let Some(tx) = self
            .native_compose_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let end = failure.map_or(Ok(()), |m| Err(cli(m)));
            tx.send_blocking(StreamItem::Ended(end)).unwrap();
        }
    }

    /// `docker compose` 스트림을 버렸는가(실제라면 프로세스가 끝났다).
    #[cfg(test)]
    pub fn native_compose_dropped(&self) -> bool {
        self.native_compose_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_none_or(|tx| tx.is_closed())
    }

    /// 진행 중인 받기에 줄을 넣는다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn push_pull(&self, line: &str) {
        self.pull_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .expect("받는 중이어야 함")
            .send_blocking(StreamItem::Item(line.to_string()))
            .unwrap();
    }

    /// 받기를 끝낸다. 성공이면 이미지가 목록에 생긴다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn finish_pull(&self, reference: &str, ok: bool) {
        if ok {
            let (repo, tag) = reference.split_once(':').unwrap_or((reference, "latest"));
            self.images
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(image("e5f6a7b8c9d0", repo, tag, "0"));
        }
        if let Some(tx) = self
            .pull_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let end = if ok {
                Ok(())
            } else {
                Err(cli("manifest unknown"))
            };
            tx.send_blocking(StreamItem::Ended(end)).unwrap();
        }
    }

    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn pull_receiver_dropped(&self) -> bool {
        self.pull_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_none_or(|tx| tx.is_closed())
    }

    /// 열려 있는 로그 스트림에 줄을 넣는다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn push_log(&self, text: &str, stderr: bool) {
        let tx = self.logs_tx.lock().unwrap_or_else(|e| e.into_inner());
        tx.as_ref()
            .expect("로그를 따라가는 중이어야 함")
            .send_blocking(StreamItem::Item(LogLine {
                stderr,
                timestamp: Some("2026-11-16T00:00:00Z".into()),
                text: text.into(),
            }))
            .unwrap();
    }

    /// 열려 있는 로그 스트림을 정상으로 끝낸다(컨테이너가 멈춘 경우).
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn end_logs(&self) {
        if let Some(tx) = self
            .logs_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            tx.send_blocking(StreamItem::Ended(Ok(()))).unwrap();
        }
    }

    /// 화면이 로그 스트림을 버렸는가(받는 쪽이 사라짐).
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn logs_receiver_dropped(&self) -> bool {
        self.logs_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_none_or(|tx| tx.is_closed())
    }

    pub fn set_stats(&self, id: &str, cpu: &str, mem_usage: &str) {
        let mut stats = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        stats.retain(|s| s.id != id);
        stats.push(ContainerStats {
            id: id.into(),
            cpu_perc: cpu.into(),
            mem_usage: mem_usage.into(),
            mem_perc: "1.00%".into(),
            pids: serde_json::json!(3),
            ..Default::default()
        });
    }

    pub fn stats_calls(&self) -> usize {
        *self.stats_calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn with_samples() -> Arc<Self> {
        let container = |id: &str, names: &str, image: &str| Container {
            id: id.into(),
            names: names.into(),
            image: image.into(),
            state: "exited".into(),
            status: "Exited (255) 2 weeks ago".into(),
            ..Default::default()
        };
        let this = Self::empty();
        *this.containers.lock().unwrap_or_else(|e| e.into_inner()) = vec![
            container(APP, "shop-api", "sha256:111111111111"),
            container(PG, "shop-db", "postgres:16-alpine"),
            container(BATCH, "예제-작업", "example/job:1.0"),
        ];
        this
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn list_calls(&self) -> usize {
        self.calls().iter().filter(|c| *c == "list").count()
    }

    pub fn events_calls(&self) -> usize {
        *self.events_calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 컨테이너에 라벨 문자열을 붙인다. 예: `com.docker.compose.project=shop`.
    pub fn set_labels(&self, id: &str, labels: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.id == id {
                c.labels = labels.into();
            }
        }
    }

    /// 목록의 `Ports` 글을 바꾼다. 예: `127.0.0.1:8080->80/tcp`.
    pub fn set_ports(&self, id: &str, ports: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.id == id {
                c.ports = ports.into();
            }
        }
    }

    pub fn set_state(&self, id: &str, state: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.id == id {
                c.state = state.into();
            }
        }
    }

    pub fn set_status(&self, id: &str, status: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.id == id {
                c.status = status.into();
            }
        }
    }

    pub fn set_state_by_name(&self, name: &str, state: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.names == name {
                c.state = state.into();
            }
        }
    }

    /// 이름으로 상태 검사 결과를 바꾼다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn set_health_by_name(&self, name: &str, health: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.names == name {
                c.health_status = health.into();
            }
        }
    }

    /// 상태 검사 결과를 바꾼다(`healthy`, `unhealthy`, `starting`, 빈 값).
    pub fn set_health(&self, id: &str, health: &str) {
        for c in self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if c.id == id {
                c.health_status = health.into();
            }
        }
    }

    /// 구독 중인 스트림에 이벤트를 넣는다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn push_event(&self, kind: &str, action: &str, id: &str) {
        let tx = self.events_tx.lock().unwrap_or_else(|e| e.into_inner());
        let tx = tx.as_ref().expect("events를 구독 중이어야 함");
        tx.send_blocking(StreamItem::Item(Event {
            kind: kind.into(),
            action: action.into(),
            actor: Actor {
                id: id.into(),
                ..Default::default()
            },
            time: 0,
        }))
        .unwrap();
    }

    /// 속성(이름, 종료 코드 등)이 있는 이벤트를 보낸다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn push_event_with(&self, kind: &str, action: &str, attrs: &[(&str, &str)]) {
        let tx = self
            .events_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .expect("구독 중이어야 함");
        tx.send_blocking(StreamItem::Item(Event {
            kind: kind.into(),
            action: action.into(),
            actor: Actor {
                id: "0123456789ab".into(),
                attributes: attrs
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
            time: 1_794_931_961,
        }))
        .unwrap();
    }

    /// 구독 중인 스트림을 오류로 끝낸다.
    /// 시험에서만 쓴다(실패하면 시험이 멈추도록 `expect`를 쓴다).
    #[cfg(test)]
    pub fn end_events(&self, message: &str) {
        if let Some(tx) = self
            .events_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            tx.send_blocking(StreamItem::Ended(Err(cli(message))))
                .unwrap();
        }
    }
}

fn image(id: &str, repository: &str, tag: &str, containers: &str) -> Image {
    Image {
        id: id.into(),
        repository: repository.into(),
        tag: tag.into(),
        size: "10MB".into(),
        created_since: "2 weeks ago".into(),
        containers: containers.into(),
        ..Default::default()
    }
}

/// `--label a --label b`처럼 깃발 뒤에 오는 값들.
fn flag_values<'a>(args: &'a [String], flag: &'a str) -> impl Iterator<Item = &'a String> + 'a {
    args.windows(2).filter_map(move |w| match w {
        [f, value] if f == flag => Some(value),
        _ => None,
    })
}

fn cli(message: &str) -> Error {
    Error::Cli {
        code: Some(1),
        message: message.into(),
    }
}

impl Backend for FakeBackend {
    fn guest_disk(&self) -> Result<GuestDisk> {
        *self
            .guest_disk_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner()) += 1;
        (*self.guest_disk.lock().unwrap_or_else(|e| e.into_inner()))
            .ok_or_else(|| cli("df: 세션을 시작하지 못함"))
    }

    fn version(&self) -> Result<String> {
        match &*self.version.lock().unwrap_or_else(|e| e.into_inner()) {
            VersionReply::Ok(text) => Ok(text.clone()),
            VersionReply::NotInstalled => Err(Error::NotInstalled),
        }
    }

    fn info(&self) -> Result<Info> {
        match self
            .info_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            Some(message) => Err(cli(&message)),
            None => Ok(self.info.lock().unwrap_or_else(|e| e.into_inner()).clone()),
        }
    }

    fn list_containers(&self) -> Result<Vec<Container>> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push("list".into());
        if let Some(message) = self
            .list_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(cli(&message));
        }
        Ok(self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn start(&self, id: &str) -> Result<()> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("start {id}"));
        if let Some(message) = self
            .start_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(cli(&message));
        }
        self.set_state(id, "running");
        Ok(())
    }

    fn stop(&self, id: &str) -> Result<()> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("stop {id}"));
        self.set_state(id, "exited");
        Ok(())
    }

    fn restart(&self, id: &str) -> Result<()> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("restart {id}"));
        self.set_state(id, "running");
        Ok(())
    }

    fn kill(&self, id: &str) -> Result<()> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("kill {id}"));
        self.set_state(id, "exited");
        Ok(())
    }

    fn remove(&self, id: &str, volumes: bool, force: bool) -> Result<()> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("remove {id} volumes={volumes} force={force}"));
        self.containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|c| c.id != id);
        Ok(())
    }

    fn prune_containers(&self) -> Result<String> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push("prune".into());
        let mut containers = self.containers.lock().unwrap_or_else(|e| e.into_inner());
        let removed: Vec<String> = containers
            .iter()
            .filter(|c| !c.is_running())
            .map(|c| c.id.clone())
            .collect();
        containers.retain(|c| c.is_running());
        Ok(format!("Deleted Containers:\n{}", removed.join("\n")))
    }

    fn inspect_container(&self, id: &str) -> Result<ContainerDetail> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("inspect {id}"));
        let container = self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .ok_or_else(|| cli("개체를 찾을 수 없음"))?;
        let mut value = serde_json::json!({
            "Id": container.id,
            "Name": format!("/{}", container.names),
            "Config": {
                "Image": container.image,
                "Cmd": ["run", "--port", "80"],
                "Env": ["PATH=/usr/bin", "JWT_SECRET=s3cret"],
                "Labels": { "com.example.team": "web" }
            },
            "State": { "Status": container.state, "Running": container.is_running(), "ExitCode": 0 },
            "Ports": inspect_ports(&container.ports),
        });
        // 상태 검사가 있으면 실제 wslc처럼 검사 설정과 최근 기록을 넣는다.
        if !container.health_status.is_empty() {
            let failing = if container.health_status == "unhealthy" {
                3
            } else {
                0
            };
            value["Config"]["Healthcheck"] = serde_json::json!({
                "Test": ["CMD-SHELL", "curl -f http://localhost/health"],
                "Interval": 30_000_000_000i64, "Retries": 3, "StartPeriod": null, "Timeout": null
            });
            value["State"]["Health"] = serde_json::json!({
                "Status": container.health_status,
                "FailingStreak": failing,
                "Log": [
                    {"Start": "2026-11-17T00:30:22.94Z", "End": "2026-11-17T00:30:22.98Z", "ExitCode": 0, "Output": ""},
                    {"Start": "2026-11-17T00:30:52.94Z", "End": "2026-11-17T00:30:52.98Z", "ExitCode": failing.min(1),
                     "Output": "curl: (7) Failed to connect\n"}
                ]
            });
        }
        ContainerDetail::from_value(value).map_err(|e| cli(&format!("가짜 inspect: {e}")))
    }

    fn events(&self) -> Result<Stream<Event>> {
        *self.events_calls.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        if *self.events_fail.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(cli("이벤트 구독 실패"));
        }
        let (tx, stream) = Stream::channel();
        *self.events_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        Ok(stream)
    }

    fn open_terminal(&self, id: &str, shell: &str) -> Result<()> {
        wslc_core::check_shell(shell)?;
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("terminal {id} {shell}"));
        Ok(())
    }

    fn list_dir(&self, id: &str, path: &str) -> Result<Vec<wslc_core::files::FileEntry>> {
        use wslc_core::files::{check_container_path, parse_listing};
        check_container_path(path)?;
        self.file_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("ls {id} {path}"));
        let running = self
            .containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|c| c.id == id && c.is_running());
        if !running {
            return Err(cli("container is not running"));
        }
        // 실제 스크립트 출력 꼴로 만든 본보기 폴더들.
        let out = match path {
            "/" => {
                "directory|4096|1794877079|drwxr-xr-x|etc\n\
                 directory|4096|1794877079|drwxr-xr-x|tmp\n\
                 directory|0|1794877079|dr-xr-xr-x|proc\n\
                 symbolic link|7|1794877079|lrwxrwxrwx|bin\n\
                 @L\td\t/usr/bin\tbin\n"
            }
            "/etc" => {
                "regular file|7|1792619520|-rw-r--r--|alpine-release\n\
                 regular file|180|1792619520|-rw-r--r--|hosts\n\
                 directory|4096|1792619520|drwxr-xr-x|ssl\n"
            }
            "/tmp" => "",
            _ => {
                return Err(cli(&format!(
                    "sh: cd: line 0: can't cd to {path}: No such file or directory"
                )))
            }
        };
        Ok(parse_listing(out))
    }

    fn read_file_head(&self, id: &str, path: &str, limit: usize) -> Result<Vec<u8>> {
        wslc_core::files::check_container_path(path)?;
        self.file_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("head {id} {path} {}", limit + 1));
        let contents = self.file_contents.lock().unwrap_or_else(|e| e.into_inner());
        match contents.get(path) {
            Some(bytes) => Ok(bytes.iter().take(limit + 1).copied().collect()),
            None => Err(cli(&format!("head: {path}: No such file or directory"))),
        }
    }

    fn copy_from_container(&self, id: &str, path: &str, host_dir: &str) -> Result<()> {
        if wslc_core::cancel::requested() {
            return Err(wslc_core::Error::Cancelled);
        }
        // 이 경로를 받는 도중에 사용자가 취소한 것처럼: 반쯤 쓴 파일을 남기고 끝낸다.
        if self
            .cancel_copy_of
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == Some(path)
        {
            if let Some(token) = wslc_core::cancel::current() {
                token.cancel();
            }
            let name = path.rsplit('/').next().unwrap_or(path);
            std::fs::write(std::path::Path::new(host_dir).join(name), "partial").ok();
            return Err(wslc_core::Error::Cancelled);
        }
        self.file_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("cp-from {id} {path} {host_dir}"));
        Ok(())
    }

    fn export_container(&self, id: &str, path: &str) -> Result<()> {
        self.file_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("export {id} {path}"));
        match self
            .export_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            Some(message) => Err(cli(&message)),
            None => Ok(()),
        }
    }

    fn import_image(&self, path: &str, reference: Option<&str>) -> Result<String> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("import {path} {}", reference.unwrap_or("-")));
        Ok("abcdef123456".into())
    }

    fn copy_to_container(&self, host_path: &str, id: &str, dir: &str) -> Result<()> {
        self.file_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("cp-to {host_path} {id} {dir}"));
        match self
            .upload_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            Some((path, message)) if path == host_path => Err(cli(&message)),
            _ => Ok(()),
        }
    }
    fn native_compose(&self, args: &[String]) -> Result<String> {
        self.native_compose_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(args.join(" "));
        Ok(String::new())
    }

    fn native_compose_stream(&self, args: &[String]) -> Result<Stream<String>> {
        self.native_compose_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(args.join(" "));
        let (tx, stream) = Stream::channel();
        *self
            .native_compose_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(tx);
        Ok(stream)
    }

    fn compose_step(&self, args: &[String]) -> Result<String> {
        if !wslc_core::compose::allowed_step(args) {
            return Err(cli("not allowed"));
        }
        let line = args.join(" ");
        self.compose_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(line.clone());
        if let Some(fail) = self
            .compose_fail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if line.contains(fail.as_str()) {
                return Err(cli(&format!("{fail} 실패")));
            }
        }
        // 실제처럼 목록에도 반영한다(이름과 Compose 라벨).
        let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or_default();
        let labels = flag_values(args, "--label").cloned().collect::<Vec<_>>();
        if args.len() > 2 && arg(0) == "network" && arg(1) == "create" {
            self.networks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Network {
                    name: args.last().cloned().unwrap_or_default(),
                    labels: labels.join(","),
                    ..Default::default()
                });
        }
        if args.len() > 2 && arg(0) == "network" && arg(1) == "remove" {
            self.networks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|n| n.name != arg(2));
        }
        match arg(0) {
            "remove" => self
                .containers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|c| c.names != arg(1)),
            "stop" => self.set_state_by_name(arg(1), "exited"),
            "restart" => self.set_state_by_name(arg(1), "running"),
            "run" => {
                if let Some(name) = flag_values(args, "--name").next().cloned() {
                    let health = self
                        .health_on_run
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&name)
                        .cloned()
                        .unwrap_or_default();
                    let exited = self
                        .exit_on_run
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&name)
                        .cloned();
                    self.containers
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(Container {
                            health_status: health,
                            id: format!("{:0>12}", name.len()),
                            names: name,
                            image: args.last().cloned().unwrap_or_default(),
                            state: if exited.is_some() {
                                "exited"
                            } else {
                                "running"
                            }
                            .into(),
                            status: exited.unwrap_or_else(|| "Up 1 second".into()),
                            labels: labels.join(","),
                            networks: flag_values(args, "--network")
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(","),
                            ..Default::default()
                        });
                }
            }
            _ => {}
        }
        Ok(String::new())
    }
    fn attach_command(&self, id: &str) -> Result<wslc_core::TerminalCommand> {
        Ok(wslc_core::TerminalCommand {
            program: "wslc".into(),
            args: vec!["attach".into(), id.into()],
        })
    }

    fn session_docker(&self, args: &[String]) -> Result<String> {
        if !wslc_core::session_docker::allowed(args) {
            return Err(cli("not allowed"));
        }
        self.session_docker_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(args.join(" "));
        Ok(self
            .session_docker_output
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(args.first().map(String::as_str).unwrap_or_default())
            .cloned()
            .unwrap_or_default())
    }

    fn terminal_command(&self, id: &str, shell: &str) -> Result<wslc_core::TerminalCommand> {
        wslc_core::check_shell(shell)?;
        Ok(wslc_core::TerminalCommand {
            program: "wslc".into(),
            args: vec![
                "exec".into(),
                "--interactive".into(),
                "--tty".into(),
                id.into(),
                shell.into(),
            ],
        })
    }

    fn logs(&self, id: &str, tail: usize, follow: bool) -> Result<Stream<LogLine>> {
        self.logs_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((id.to_string(), tail, follow));
        let (tx, stream) = Stream::channel();
        *self.logs_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        Ok(stream)
    }

    fn stats(&self) -> Result<Vec<ContainerStats>> {
        *self.stats_calls.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(self.stats.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    fn list_images(&self) -> Result<Vec<Image>> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push("images".into());
        Ok(self
            .images
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn pull(&self, reference: &str) -> Result<Stream<String>> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("pull {reference}"));
        let (tx, stream) = Stream::channel();
        *self.pull_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        Ok(stream)
    }

    fn remove_image(&self, id: &str, force: bool) -> Result<String> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("rmi {id} force={force}"));
        self.images
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|i| i.reference() != id && i.id != id);
        Ok(format!("삭제함: {id}"))
    }

    fn prune_images(&self, all: bool) -> Result<String> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("image prune all={all}"));
        self.images
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|i| !i.dangling() && (!all || i.container_count() > 0));
        Ok(String::new())
    }

    fn tag_image(&self, source: &str, target: &str) -> Result<()> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("tag {source} {target}"));
        Ok(())
    }

    fn inspect_image(&self, reference: &str) -> Result<String> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("image inspect {reference}"));
        let digests = self
            .repo_digests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(reference)
            .cloned()
            .unwrap_or_default();
        Ok(serde_json::json!([{ "RepoTags": [reference], "RepoDigests": digests }]).to_string())
    }

    fn run_container(&self, spec: &RunSpec) -> Result<String> {
        self.runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(spec.clone());
        if *self.fail_runs.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(cli("port is already allocated"));
        }
        self.containers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Container {
                id: "f00dfeedbeef".into(),
                names: spec.name.clone().unwrap_or_else(|| "new-container".into()),
                image: spec.image.clone(),
                state: "running".into(),
                ..Default::default()
            });
        Ok("f00dfeedbeef0000".into())
    }

    fn build(&self, form: &BuildForm) -> Result<Stream<String>> {
        let args = form.to_args().map_err(|e| cli(&e.to_string()))?;
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(args.join(" "));
        let (tx, stream) = Stream::channel();
        *self.pull_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        Ok(stream)
    }

    fn push(&self, reference: &str) -> Result<Stream<String>> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("push {reference}"));
        let (tx, stream) = Stream::channel();
        *self.pull_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        Ok(stream)
    }

    fn save_image(&self, reference: &str, path: &str) -> Result<()> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("save {reference} {path}"));
        Ok(())
    }

    fn load_image(&self, path: &str) -> Result<String> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("load {path}"));
        if let Some(message) = self
            .load_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(cli(&message));
        }
        self.images
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(image("f6a7b8c9d0e1", "loaded", "1.0", "0"));
        Ok("Loaded image: loaded:1.0".into())
    }

    fn registry_login(&self, form: &LoginForm) -> Result<String> {
        let args = form.to_args().map_err(|e| cli(&e.to_string()))?;
        // 암호는 기록하지 않는다(표준 입력으로만 넘어감).
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(args.join(" "));
        *self
            .login_password
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(form.password.clone());
        Ok("Login Succeeded".into())
    }

    fn registry_logout(&self, server: &str) -> Result<String> {
        self.image_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("logout {server}").trim_end().to_string());
        Ok(String::new())
    }

    fn terminate_session(&self, name: &str) -> Result<()> {
        let args = wslc_core::terminate_session_args(name)?;
        self.record(args.join(" "));
        self.info
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .server
            .sessions
            .retain(|s| s.name != name);
        Ok(())
    }

    fn list_volumes(&self) -> Result<Vec<Volume>> {
        self.record("volume ls".into());
        Ok(self
            .volumes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn create_volume(&self, form: &VolumeForm) -> Result<String> {
        let args = form.to_args().map_err(|e| cli(&e.to_string()))?;
        self.record(args.join(" "));
        let name = if form.name.trim().is_empty() {
            "auto0000".to_string()
        } else {
            form.name.trim().to_string()
        };
        self.volumes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Volume {
                name: name.clone(),
                driver: form.driver.as_arg().into(),
                ..Default::default()
            });
        Ok(name)
    }

    fn remove_volume(&self, name: &str) -> Result<()> {
        self.record(format!("volume rm {name}"));
        if let Some(message) = self
            .volume_remove_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(cli(&message));
        }
        self.volumes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|v| v.name != name);
        Ok(())
    }

    fn prune_volumes(&self, all: bool) -> Result<String> {
        self.record(format!("volume prune all={all}"));
        Ok(String::new())
    }

    fn inspect_volume(&self, name: &str) -> Result<String> {
        self.record(format!("volume inspect {name}"));
        Ok(format!("[{{\"Name\": \"{name}\"}}]"))
    }

    fn list_networks(&self) -> Result<Vec<Network>> {
        self.record("network ls".into());
        Ok(self
            .networks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn create_network(&self, form: &NetworkForm) -> Result<()> {
        let args = form.to_args().map_err(|e| cli(&e.to_string()))?;
        self.record(args.join(" "));
        self.networks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Network {
                name: form.name.trim().into(),
                driver: "bridge".into(),
                ..Default::default()
            });
        Ok(())
    }

    fn remove_network(&self, name: &str) -> Result<()> {
        self.record(format!("network rm {name}"));
        self.networks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|n| n.name != name);
        Ok(())
    }

    fn prune_networks(&self) -> Result<String> {
        self.record("network prune".into());
        Ok(String::new())
    }

    fn inspect_network(&self, name: &str) -> Result<String> {
        self.record(format!("network inspect {name}"));
        Ok(format!("[{{\"Name\": \"{name}\"}}]"))
    }

    fn connect_network(&self, network: &str, container: &str) -> Result<()> {
        self.record(format!("network connect {network} {container}"));
        Ok(())
    }

    fn disconnect_network(&self, network: &str, container: &str) -> Result<()> {
        self.record(format!("network disconnect {network} {container}"));
        Ok(())
    }
}

/// wslc 쪽 본보기: shop 프로젝트(웹·DB), 상태 검사, 포트, 세션 Docker 출력.
pub fn wslc() -> Arc<FakeBackend> {
    let backend = FakeBackend::with_samples();
    backend.set_state(APP, "running");
    backend.set_state(PG, "running");
    backend.set_status(APP, "Up 2 weeks");
    backend.set_status(PG, "Up 2 weeks");
    backend.set_labels(APP, "com.docker.compose.project=shop");
    backend.set_labels(PG, "com.docker.compose.project=shop");
    // 상태 검사: 하나는 비정상(상세 화면에 기록이 보인다), 하나는 정상.
    backend.set_health(APP, "unhealthy");
    backend.set_health(PG, "healthy");
    // 포트 화면: 웹 서버 둘(http, https)과 데이터베이스 하나.
    backend.set_ports(APP, "127.0.0.1:8080->80/tcp, 127.0.0.1:8443->443/tcp");
    backend.set_ports(PG, "127.0.0.1:5432->5432/tcp");
    // 새 버전 확인: postgres는 받아 온 기록이 있고 레지스트리에 새 것이 있다.
    backend
        .repo_digests
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            "postgres:16-alpine".into(),
            vec!["postgres@sha256:old".into()],
        );
    // 세션 Docker 본보기 출력(프로세스, 바뀐 파일, 이미지 기록).
    {
        let mut out = backend
            .session_docker_output
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        out.insert(
            "top".into(),
            "UID      PID     PPID    C   STIME   TTY   TIME       CMD
root     1123    1102    0   09:12   ?     00:00:02   nginx: master process nginx -g daemon off; error_log /var/log/nginx/error.log warn; pid /var/run/nginx.pid; worker_rlimit_nofile 10240;
101      1187    1123    0   09:12   ?     00:00:00   nginx: worker process
101      1188    1123    0   09:12   ?     00:00:00   nginx: worker process
".into(),
        );
        out.insert(
            "diff".into(),
            "C /etc
C /etc/nginx
C /etc/nginx/conf.d
A /etc/nginx/conf.d/app.conf
C /var/cache/nginx
A /var/cache/nginx/client_temp
D /usr/share/nginx/html/index.html
"
            .into(),
        );
        out.insert(
            "history".into(),
            "2 weeks ago	0B	CMD [\"postgres\"]
2 weeks ago	0B	EXPOSE map[5432/tcp:{}]
2 weeks ago	0B	STOPSIGNAL SIGINT
2 weeks ago	12.3kB	COPY docker-entrypoint.sh /usr/local/bin/ # buildkit
2 weeks ago	221MB	RUN /bin/sh -c set -eux; apk add --no-cache --virtual .build-deps ... # buildkit
3 weeks ago	7.8MB	ADD alpine-minirootfs-3.21.0-x86_64.tar.gz / # buildkit
"
            .into(),
        );
    }
    backend
}

/// 배포판 Docker Engine 본보기: Compose 프로젝트 하나(웹·DB)와 멈춘 작업 하나.
pub const DOCKER_DISTRO: &str = "Ubuntu-24.04";
pub const BLOG_WEB: &str = "d0c4e7a1b2f3";
pub const BLOG_DB: &str = "d0c4e7a1b2f4";
pub const MIGRATE: &str = "d0c4e7a1b2f5";
pub const UITEST_WEB: &str = "d0c4e7a1b2f6";

pub fn docker() -> Arc<FakeBackend> {
    let docker = FakeBackend::with_samples();
    let container =
        |id: &str, names: &str, image: &str, state: &str, status: &str| wslc_core::Container {
            id: id.into(),
            names: names.into(),
            image: image.into(),
            state: state.into(),
            status: status.into(),
            ..Default::default()
        };
    *docker.containers.lock().unwrap_or_else(|e| e.into_inner()) = vec![
        container(
            BLOG_WEB,
            "blog-web-1",
            "nginx:1.27",
            "running",
            "Up 3 hours",
        ),
        container(
            BLOG_DB,
            "blog-db-1",
            "postgres:17-alpine",
            "running",
            "Up 3 hours",
        ),
        container(
            MIGRATE,
            "blog-migrate-1",
            "example/blog-migrate:1.4",
            "exited",
            "Exited (0) 3 hours ago",
        ),
    ];
    docker
        .containers
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend([
            container(
                UITEST_WEB,
                "haven-uitest-web",
                "nginx:1.27-alpine",
                "running",
                "Up 2 minutes",
            ),
            container(
                "d0c4e7a1b2f7",
                "haven-uitest-sleep",
                "alpine:3.20",
                "running",
                "Up 2 minutes",
            ),
        ]);
    docker.set_ports(UITEST_WEB, "0.0.0.0:18081->80/tcp, [::]:18081->80/tcp");
    for id in [BLOG_WEB, BLOG_DB, MIGRATE] {
        docker.set_labels(id, "com.docker.compose.project=blog");
    }
    docker.set_health(BLOG_DB, "healthy");
    docker.set_ports(BLOG_WEB, "0.0.0.0:8081->80/tcp");
    docker
}

/// 설정 → Docker 엔진의 본보기 배포판(실제 wsl.exe를 부르지 않는다).
pub fn distros() -> crate::engine_settings::DistroProbe {
    use wslc_core::docker::DockerStatus;
    crate::engine_settings::DistroProbe {
        list: || {
            let all = vec![
                "Ubuntu".to_string(),
                DOCKER_DISTRO.to_string(),
                "Debian".to_string(),
            ];
            Ok((all, vec!["Ubuntu".to_string(), DOCKER_DISTRO.to_string()]))
        },
        probe: |name| match name {
            DOCKER_DISTRO => DockerStatus::Ready {
                version: "29.9.3".into(),
            },
            _ => DockerStatus::NotInstalled,
        },
    }
}

/// 새 버전 확인 본보기 레지스트리: postgres 태그가 새 digest를 가리킨다.
pub struct Registry;
impl wslc_core::registry::Http for Registry {
    fn request(
        &self,
        _: &str,
        url: &str,
        _: &[(&str, &str)],
    ) -> std::result::Result<wslc_core::registry::HttpResponse, String> {
        Ok(wslc_core::registry::HttpResponse {
            status: if url.contains("postgres") { 200 } else { 404 },
            headers: [(
                "docker-content-digest".to_string(),
                "sha256:new".to_string(),
            )]
            .into(),
            body: String::new(),
        })
    }
}

/// wslc 본보기와 배포판 Docker 본보기를 함께 다루는 엔진(자동 점검 모드의 `fake` 백엔드).
#[cfg_attr(not(feature = "automation"), allow(dead_code))]
pub fn engines() -> Arc<wslc_core::engine::Multi> {
    // 점검 때 CPU·메모리 칸과 상세의 사용량 탭이 비지 않도록 실행 중인 것에 사용량을 둔다.
    // (도움말 그림은 이 함수를 쓰지 않으므로 그대로다.)
    let wslc = wslc();
    wslc.set_stats(APP, "12.40%", "180MiB / 2GiB");
    wslc.set_stats(PG, "1.20%", "96MiB / 2GiB");
    let docker = docker();
    docker.set_stats(BLOG_WEB, "0.30%", "12MiB / 7.6GiB");
    docker.set_stats(BLOG_DB, "2.10%", "64MiB / 7.6GiB");
    docker.set_stats(UITEST_WEB, "0.00%", "8MiB / 7.6GiB");
    docker.set_stats("d0c4e7a1b2f7", "0.00%", "1MiB / 7.6GiB");
    let multi = Arc::new(wslc_core::engine::Multi::new(wslc));
    multi.set_dockers(vec![(DOCKER_DISTRO.into(), docker as Arc<dyn Backend>)]);
    multi
}

/// 목록의 `Ports` 글(`127.0.0.1:8080->80/tcp, …`)을 inspect의 `Ports` 꼴로. 비어 있으면
/// 예전처럼 포트 하나를 둔다(그 값에 기대는 테스트가 있다).
fn inspect_ports(list: &str) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for entry in list.split(", ").filter(|e| !e.is_empty()) {
        let Some((host, container)) = entry.split_once("->") else {
            continue;
        };
        let Some((ip, port)) = host.rsplit_once(':') else {
            continue;
        };
        let slot = map
            .entry(container.to_string())
            .or_insert_with(|| serde_json::json!([]));
        if let Some(list) = slot.as_array_mut() {
            list.push(serde_json::json!({ "HostIp": ip, "HostPort": port }));
        }
    }
    if map.is_empty() {
        return serde_json::json!({ "80/tcp": [{ "HostIp": "127.0.0.1", "HostPort": "8080" }] });
    }
    serde_json::Value::Object(map)
}
