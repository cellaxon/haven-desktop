//! 여러 엔진(wslc와 배포판 Docker Engine)을 한 [`Backend`]로 묶는다.
//!
//! 화면은 객체를 ID·이름 문자열로 다룬다. Docker 엔진의 객체는 그 문자열 앞에 엔진을 붙여
//! (`docker@Ubuntu-24.04::web`) wslc 객체와 섞이지 않게 한다. wslc 객체는 접두어가 없어
//! 지금까지의 설정·기록과 그대로 맞는다.
//!
//! [`Multi`]는 목록을 엔진별로 모아 키에 접두어를 붙이고, 조작은 접두어로 엔진을 골라
//! 접두어를 뗀 값으로 부른다. 새로 만드는 일은 접두어가 붙은 참조(이미지 등)로 엔진을 고르거나,
//! [`Multi::backend_for`]로 엔진의 백엔드를 직접 받아 쓴다.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use crate::i18n::tr;
use crate::{
    disk, files, Backend, BuildForm, Container, ContainerDetail, ContainerStats, Error, Event,
    Image, Info, LogLine, LoginForm, MergeSource, Network, NetworkForm, Result, RunSpec, Stream,
    TerminalCommand, Volume, VolumeForm, BUILTIN_NETWORKS,
};

const PREFIX: &str = "docker@";
const SEP: &str = "::";
/// Compose 프로젝트 라벨. 두 엔진에 같은 프로젝트 이름이 있어도 묶음이 섞이지 않게 값에도 붙인다.
const PROJECT_LABEL: &str = "com.docker.compose.project";

/// `docker@<배포판>::<키>`.
pub fn qualify(distro: &str, key: &str) -> String {
    if key.is_empty() {
        return String::new();
    }
    format!("{PREFIX}{distro}{SEP}{key}")
}

/// 접두어가 붙은 키면 (배포판, 원래 키).
pub fn split(key: &str) -> Option<(&str, &str)> {
    let rest = key.strip_prefix(PREFIX)?;
    rest.split_once(SEP)
}

/// 화면에 보일 이름(접두어를 뗀 것).
pub fn display(key: &str) -> &str {
    split(key).map_or(key, |(_, rest)| rest)
}

/// 키가 속한 Docker 배포판. wslc 객체면 `None`.
pub fn distro_of(key: &str) -> Option<&str> {
    split(key).map(|(distro, _)| distro)
}

/// 엔진 표시 이름: wslc 또는 `Docker · 배포판`.
pub fn engine_label(key: &str) -> String {
    match distro_of(key) {
        Some(distro) => format!("Docker · {distro}"),
        None => "wslc".into(),
    }
}

/// 같은 엔진인가(둘 다 wslc이거나 같은 배포판).
pub fn same_engine(a: &str, b: &str) -> bool {
    distro_of(a) == distro_of(b)
}

/// `a,b`처럼 쉼표로 이은 이름들에 접두어를 붙인다.
fn qualify_list(distro: &str, list: &str) -> String {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|name| qualify(distro, name))
        .collect::<Vec<_>>()
        .join(",")
}

/// 마운트 목록: 경로(`/…`)는 그대로, 볼륨 이름에만 접두어.
fn qualify_mounts(distro: &str, list: &str) -> String {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|m| {
            if m.starts_with('/') {
                m.to_string()
            } else {
                qualify(distro, m)
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// 라벨 문자열(`k=v,k2=v2`)에서 Compose 프로젝트 값에 접두어를 붙인다.
fn qualify_project_label(distro: &str, labels: &str) -> String {
    let key = format!("{PROJECT_LABEL}=");
    let mut out = String::with_capacity(labels.len() + 32);
    let mut rest = labels;
    while let Some(pos) = rest.find(&key) {
        let at_start = pos == 0 || rest[..pos].ends_with(',');
        let value_at = pos + key.len();
        out.push_str(&rest[..value_at]);
        rest = &rest[value_at..];
        if at_start {
            let end = rest.find(',').unwrap_or(rest.len());
            out.push_str(&qualify(distro, &rest[..end]));
            rest = &rest[end..];
        }
    }
    out.push_str(rest);
    out
}

fn qualify_network_mode(distro: &str, mode: &str) -> String {
    if mode.is_empty()
        || mode == "default"
        || BUILTIN_NETWORKS.contains(&mode)
        || mode.starts_with("container:")
    {
        mode.to_string()
    } else {
        qualify(distro, mode)
    }
}

fn qualify_container(distro: &str, mut c: Container) -> Container {
    c.id = qualify(distro, &c.id);
    c.names = qualify_list(distro, &c.names);
    c.image = qualify(distro, &c.image);
    c.networks = qualify_list(distro, &c.networks);
    c.mounts = qualify_mounts(distro, &c.mounts);
    c.labels = qualify_project_label(distro, &c.labels);
    c
}

fn qualify_detail(distro: &str, mut d: ContainerDetail) -> ContainerDetail {
    d.id = qualify(distro, &d.id);
    d.name = qualify(distro, d.name.trim_start_matches('/'));
    d.image = qualify(distro, &d.image);
    d.config.image = qualify(distro, &d.config.image);
    if let Some(labels) = d.config.labels.as_mut() {
        if let Some(project) = labels.get_mut(PROJECT_LABEL) {
            *project = qualify(distro, project);
        }
    }
    for mount in &mut d.mounts {
        if mount.kind == "volume" {
            mount.name = qualify(distro, &mount.name);
        }
    }
    d.network_settings.networks = std::mem::take(&mut d.network_settings.networks)
        .into_iter()
        .map(|(name, endpoint)| (qualify(distro, &name), endpoint))
        .collect::<BTreeMap<_, _>>();
    d.host_config.network_mode = qualify_network_mode(distro, &d.host_config.network_mode);
    d
}

fn qualify_image(distro: &str, mut i: Image) -> Image {
    i.id = qualify(distro, &i.id);
    if !i.repository.is_empty() && i.repository != "<none>" {
        i.repository = qualify(distro, &i.repository);
    }
    i
}

fn qualify_event(distro: &str, mut e: Event) -> Event {
    // 네트워크·볼륨 이벤트의 ID는 이름이거나 ID다. 어느 쪽이든 같은 엔진 안에서만 뜻이 있다.
    // 목록처럼 기본 네트워크(bridge 등)에도 붙인다.
    e.actor.id = qualify(distro, &e.actor.id);
    for key in ["name", "image", "container"] {
        if let Some(value) = e.actor.attributes.get_mut(key) {
            *value = qualify(distro, value);
        }
    }
    e
}

/// 접두어가 붙은 인자를 찾아 엔진을 정하고, 같은 엔진의 접두어를 모두 뗀다.
/// 서로 다른 엔진의 키가 섞여 있으면 오류.
fn route_args(args: &[String]) -> Result<(Option<String>, Vec<String>)> {
    let mut engine: Option<&str> = None;
    for arg in args {
        if let Some(distro) = distro_of(arg) {
            match engine {
                Some(e) if e != distro => return Err(mixed()),
                _ => engine = Some(distro),
            }
        }
    }
    let stripped = args.iter().map(|a| display(a).to_string()).collect();
    Ok((engine.map(str::to_string), stripped))
}

fn mixed() -> Error {
    Error::Cli {
        code: None,
        message: tr(
            "서로 다른 엔진(wslc와 Docker)의 객체는 함께 다룰 수 없습니다.",
            "Objects from different engines (wslc and Docker) can't be used together.",
        )
        .into(),
    }
}

/// wslc와 켜 둔 배포판 Docker Engine들을 함께 다루는 백엔드.
pub struct Multi {
    wslc: Arc<dyn Backend>,
    dockers: RwLock<Vec<(String, Arc<dyn Backend>)>>,
}

impl Multi {
    pub fn new(wslc: Arc<dyn Backend>) -> Self {
        Self {
            wslc,
            dockers: RwLock::new(Vec::new()),
        }
    }

    /// 함께 다룰 Docker 엔진들(배포판 이름, 백엔드). 이전 목록을 바꾼다.
    pub fn set_dockers(&self, dockers: Vec<(String, Arc<dyn Backend>)>) {
        *self.dockers.write().unwrap_or_else(|e| e.into_inner()) = dockers;
    }

    /// 켜 둔 Docker 배포판 이름들.
    pub fn docker_distros(&self) -> Vec<String> {
        self.dockers
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(d, _)| d.clone())
            .collect()
    }

    fn dockers(&self) -> Vec<(String, Arc<dyn Backend>)> {
        self.dockers
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 엔진의 백엔드. `None`이면 wslc. 켜 두지 않은 배포판이면 오류.
    pub fn backend_for(&self, distro: Option<&str>) -> Result<Arc<dyn Backend>> {
        let Some(distro) = distro else {
            return Ok(self.wslc.clone());
        };
        self.dockers()
            .into_iter()
            .find(|(d, _)| d == distro)
            .map(|(_, b)| b)
            .ok_or_else(|| Error::Cli {
                code: None,
                message: crate::tr!(
                    "'{distro}' 배포판의 Docker를 켜 두지 않았습니다. 설정 → 엔진에서 켜세요.",
                    "Docker in the '{distro}' distribution isn't turned on. Turn it on in Settings → Engines."
                ),
            })
    }

    /// 키(ID·이름·참조)가 속한 엔진의 백엔드와 접두어를 뗀 키.
    fn route<'a>(&self, key: &'a str) -> Result<(Arc<dyn Backend>, &'a str)> {
        match split(key) {
            Some((distro, rest)) => Ok((self.backend_for(Some(distro))?, rest)),
            None => Ok((self.wslc.clone(), key)),
        }
    }

    fn route_many(&self, args: &[String]) -> Result<(Arc<dyn Backend>, Vec<String>)> {
        let (engine, args) = route_args(args)?;
        Ok((self.backend_for(engine.as_deref())?, args))
    }

    /// 두 인자(원본과 대상, 네트워크와 컨테이너)를 같은 엔진으로 보낸다.
    fn route_pair(&self, first: &str, second: &str) -> Result<(Arc<dyn Backend>, String, String)> {
        let (backend, args) = self.route_many(&[first.to_string(), second.to_string()])?;
        match <[String; 2]>::try_from(args) {
            Ok([first, second]) => Ok((backend, first, second)),
            // route_args는 인자 수를 바꾸지 않는다. 바뀌었다면 엉뚱한 대상을 쓰지 않고 멈춘다.
            Err(_) => Err(Error::Cli {
                code: None,
                message: tr(
                    "엔진을 고르는 중 인자를 잃었습니다.",
                    "An argument was lost while choosing the engine.",
                )
                .into(),
            }),
        }
    }

    /// 모든 엔진의 목록을 합친다. wslc 실패는 그대로 알리고, Docker 엔진의 실패는 진단 로그에만
    /// 남긴다(배포판이 꺼졌어도 wslc 목록은 보여야 한다).
    /// 엔진마다 따로(동시에) 읽는다. 명령마다 프로세스를 띄우므로 차례로 읽으면 엔진 수만큼 느려진다.
    fn gather<T: Send>(
        &self,
        wslc: impl FnOnce(&dyn Backend) -> Result<Vec<T>> + Send,
        docker: impl Fn(&str, &dyn Backend) -> Result<Vec<T>> + Sync,
    ) -> Result<Vec<T>> {
        let dockers = self.dockers();
        if dockers.is_empty() {
            return wslc(self.wslc.as_ref());
        }
        let wslc_backend = self.wslc.clone();
        let docker = &docker;
        let (first, rest) = std::thread::scope(|scope| {
            let handles: Vec<_> = dockers
                .iter()
                .map(|(distro, backend)| {
                    scope.spawn(move || (distro.clone(), docker(distro, backend.as_ref())))
                })
                .collect();
            let first = wslc(wslc_backend.as_ref());
            let rest: Vec<_> = handles.into_iter().filter_map(|h| h.join().ok()).collect();
            (first, rest)
        });
        let mut all = first?;
        for (distro, result) in rest {
            match result {
                Ok(mut items) => all.append(&mut items),
                Err(err) => crate::diag::warn(&format!("Docker({distro}) 목록 실패: {err}")),
            }
        }
        Ok(all)
    }
}

impl Backend for Multi {
    fn version(&self) -> Result<String> {
        self.wslc.version()
    }

    fn info(&self) -> Result<Info> {
        self.wslc.info()
    }

    fn list_containers(&self) -> Result<Vec<Container>> {
        self.gather(
            |b| b.list_containers(),
            |d, b| {
                Ok(b.list_containers()?
                    .into_iter()
                    .map(|c| qualify_container(d, c))
                    .collect())
            },
        )
    }

    fn start(&self, id: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.start(id)
    }

    fn stop(&self, id: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.stop(id)
    }

    fn restart(&self, id: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.restart(id)
    }

    fn kill(&self, id: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.kill(id)
    }

    fn remove(&self, id: &str, volumes: bool, force: bool) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.remove(id, volumes, force)
    }

    fn prune_containers(&self) -> Result<String> {
        // 정리는 wslc에서만 한다. 사용자의 Docker를 몰래 지우지 않는다.
        self.wslc.prune_containers()
    }

    fn inspect_container(&self, id: &str) -> Result<ContainerDetail> {
        match split(id) {
            Some((distro, rest)) => Ok(qualify_detail(
                distro,
                self.backend_for(Some(distro))?.inspect_container(rest)?,
            )),
            None => self.wslc.inspect_container(id),
        }
    }

    fn events(&self) -> Result<Stream<Event>> {
        let mut sources = vec![MergeSource {
            stream: self.wslc.events()?,
            map: None,
            optional: false,
        }];
        for (distro, backend) in self.dockers() {
            match backend.events() {
                // Docker 쪽이 끊겨도(데몬이 꺼짐 등) wslc의 실시간 연결은 이어 간다.
                Ok(stream) => sources.push(MergeSource {
                    stream,
                    map: Some(Box::new(move |e| Some(qualify_event(&distro, e)))),
                    optional: true,
                }),
                Err(err) => crate::diag::warn(&format!("Docker({distro}) 이벤트 실패: {err}")),
            }
        }
        if sources.len() == 1 {
            return Ok(sources
                .pop()
                .map(|s| s.stream)
                .unwrap_or_else(|| Stream::channel().1));
        }
        Ok(Stream::merge(sources))
    }

    fn open_terminal(&self, id: &str, shell: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.open_terminal(id, shell)
    }

    fn terminal_command(&self, id: &str, shell: &str) -> Result<TerminalCommand> {
        let (b, id) = self.route(id)?;
        b.terminal_command(id, shell)
    }

    fn attach_command(&self, id: &str) -> Result<TerminalCommand> {
        let (b, id) = self.route(id)?;
        b.attach_command(id)
    }

    fn logs(&self, id: &str, tail: usize, follow: bool) -> Result<Stream<LogLine>> {
        let (b, id) = self.route(id)?;
        b.logs(id, tail, follow)
    }

    fn stats(&self) -> Result<Vec<ContainerStats>> {
        self.gather(
            |b| b.stats(),
            |d, b| {
                Ok(b.stats()?
                    .into_iter()
                    .map(|mut s| {
                        s.id = qualify(d, &s.id);
                        s.name = qualify(d, &s.name);
                        s
                    })
                    .collect())
            },
        )
    }

    fn list_images(&self) -> Result<Vec<Image>> {
        self.gather(
            |b| b.list_images(),
            |d, b| {
                Ok(b.list_images()?
                    .into_iter()
                    .map(|i| qualify_image(d, i))
                    .collect())
            },
        )
    }

    fn pull(&self, reference: &str) -> Result<Stream<String>> {
        let (b, reference) = self.route(reference)?;
        b.pull(reference)
    }

    fn remove_image(&self, id: &str, force: bool) -> Result<String> {
        let (b, id) = self.route(id)?;
        b.remove_image(id, force)
    }

    fn prune_images(&self, all: bool) -> Result<String> {
        self.wslc.prune_images(all)
    }

    fn tag_image(&self, source: &str, target: &str) -> Result<()> {
        let (b, first, second) = self.route_pair(source, target)?;
        b.tag_image(&first, &second)
    }

    fn inspect_image(&self, reference: &str) -> Result<String> {
        let (b, reference) = self.route(reference)?;
        b.inspect_image(reference)
    }

    fn run_container(&self, spec: &RunSpec) -> Result<String> {
        match split(&spec.image) {
            Some((distro, image)) => {
                let mut spec = spec.clone();
                spec.image = image.to_string();
                // 같은 엔진의 볼륨·네트워크를 고른 값에도 접두어가 붙어 있다.
                for volume in &mut spec.volumes {
                    volume.source = display(&volume.source).to_string();
                }
                if let Some(network) = spec.advanced.network.as_mut() {
                    *network = display(network).to_string();
                }
                let id = self.backend_for(Some(distro))?.run_container(&spec)?;
                Ok(qualify(distro, &id))
            }
            None => self.wslc.run_container(spec),
        }
    }

    fn build(&self, form: &BuildForm) -> Result<Stream<String>> {
        self.wslc.build(form)
    }

    fn push(&self, reference: &str) -> Result<Stream<String>> {
        let (b, reference) = self.route(reference)?;
        b.push(reference)
    }

    fn save_image(&self, reference: &str, path: &str) -> Result<()> {
        let (b, reference) = self.route(reference)?;
        b.save_image(reference, path)
    }

    fn load_image(&self, path: &str) -> Result<String> {
        self.wslc.load_image(path)
    }

    fn registry_login(&self, form: &LoginForm) -> Result<String> {
        self.wslc.registry_login(form)
    }

    fn registry_logout(&self, server: &str) -> Result<String> {
        self.wslc.registry_logout(server)
    }

    fn list_volumes(&self) -> Result<Vec<Volume>> {
        self.gather(
            |b| b.list_volumes(),
            |d, b| {
                Ok(b.list_volumes()?
                    .into_iter()
                    .map(|mut v| {
                        v.name = qualify(d, &v.name);
                        v.labels = qualify_project_label(d, &v.labels);
                        v
                    })
                    .collect())
            },
        )
    }

    fn create_volume(&self, form: &VolumeForm) -> Result<String> {
        self.wslc.create_volume(form)
    }

    fn remove_volume(&self, name: &str) -> Result<()> {
        let (b, name) = self.route(name)?;
        b.remove_volume(name)
    }

    fn prune_volumes(&self, all: bool) -> Result<String> {
        self.wslc.prune_volumes(all)
    }

    fn inspect_volume(&self, name: &str) -> Result<String> {
        let (b, name) = self.route(name)?;
        b.inspect_volume(name)
    }

    fn list_networks(&self) -> Result<Vec<Network>> {
        self.gather(
            |b| b.list_networks(),
            |d, b| {
                Ok(b.list_networks()?
                    .into_iter()
                    .map(|mut n| {
                        n.id = qualify(d, &n.id);
                        n.name = qualify(d, &n.name);
                        // Compose 내리기가 프로젝트 라벨로 네트워크를 고르므로 값에도 붙인다.
                        n.labels = qualify_project_label(d, &n.labels);
                        n
                    })
                    .collect())
            },
        )
    }

    fn create_network(&self, form: &NetworkForm) -> Result<()> {
        self.wslc.create_network(form)
    }

    fn remove_network(&self, name: &str) -> Result<()> {
        let (b, name) = self.route(name)?;
        b.remove_network(name)
    }

    fn prune_networks(&self) -> Result<String> {
        self.wslc.prune_networks()
    }

    fn inspect_network(&self, name: &str) -> Result<String> {
        let (b, name) = self.route(name)?;
        b.inspect_network(name)
    }

    fn connect_network(&self, network: &str, container: &str) -> Result<()> {
        let (b, first, second) = self.route_pair(network, container)?;
        b.connect_network(&first, &second)
    }

    fn disconnect_network(&self, network: &str, container: &str) -> Result<()> {
        let (b, first, second) = self.route_pair(network, container)?;
        b.disconnect_network(&first, &second)
    }

    fn terminate_session(&self, name: &str) -> Result<()> {
        self.wslc.terminate_session(name)
    }

    fn guest_disk(&self) -> Result<disk::GuestDisk> {
        self.wslc.guest_disk()
    }

    fn list_dir(&self, id: &str, path: &str) -> Result<Vec<files::FileEntry>> {
        let (b, id) = self.route(id)?;
        b.list_dir(id, path)
    }

    fn read_file_head(&self, id: &str, path: &str, limit: usize) -> Result<Vec<u8>> {
        let (b, id) = self.route(id)?;
        b.read_file_head(id, path, limit)
    }

    fn copy_from_container(&self, id: &str, path: &str, host_dir: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.copy_from_container(id, path, host_dir)
    }

    fn copy_to_container(&self, host_path: &str, id: &str, dir: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.copy_to_container(host_path, id, dir)
    }

    fn export_container(&self, id: &str, path: &str) -> Result<()> {
        let (b, id) = self.route(id)?;
        b.export_container(id, path)
    }

    fn import_image(&self, path: &str, reference: Option<&str>) -> Result<String> {
        match reference.and_then(split) {
            Some((distro, reference)) => self
                .backend_for(Some(distro))?
                .import_image(path, Some(reference)),
            None => self.wslc.import_image(path, reference),
        }
    }

    fn compose_step(&self, args: &[String]) -> Result<String> {
        let (b, args) = self.route_many(args)?;
        b.compose_step(&args)
    }

    fn session_docker(&self, args: &[String]) -> Result<String> {
        let (b, args) = self.route_many(args)?;
        b.session_docker(&args)
    }

    fn native_compose(&self, args: &[String]) -> Result<String> {
        let (b, args) = self.route_many(args)?;
        b.native_compose(&args)
    }

    fn native_compose_stream(&self, args: &[String]) -> Result<Stream<String>> {
        let (b, args) = self.route_many(args)?;
        b.native_compose_stream(&args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        let key = qualify("Ubuntu-24.04", "web");
        assert_eq!(key, "docker@Ubuntu-24.04::web");
        assert_eq!(split(&key), Some(("Ubuntu-24.04", "web")));
        assert_eq!(display(&key), "web");
        assert_eq!(display("web"), "web");
        assert_eq!(distro_of("nginx@sha256:abc"), None);
        assert_eq!(engine_label(&key), "Docker · Ubuntu-24.04");
        assert_eq!(engine_label("web"), "wslc");
        assert!(same_engine("a", "b"));
        assert!(!same_engine("a", &key));
        assert_eq!(qualify("D", ""), "");
    }

    #[test]
    fn container_fields_are_qualified() {
        let c = qualify_container(
            "D",
            Container {
                id: "abc".into(),
                names: "web".into(),
                image: "nginx:1".into(),
                networks: "bridge,app_default".into(),
                mounts: "/mnt/c/site,pgdata".into(),
                labels: "a=b,com.docker.compose.project=shop,com.docker.compose.service=web".into(),
                ..Default::default()
            },
        );
        assert_eq!(c.id, "docker@D::abc");
        assert_eq!(c.names, "docker@D::web");
        assert_eq!(c.image, "docker@D::nginx:1");
        assert_eq!(c.networks, "docker@D::bridge,docker@D::app_default");
        assert_eq!(c.mounts, "/mnt/c/site,docker@D::pgdata");
        assert_eq!(
            c.labels,
            "a=b,com.docker.compose.project=docker@D::shop,com.docker.compose.service=web"
        );
        // 다른 라벨 값 안에 같은 글자가 있어도 건드리지 않는다.
        assert_eq!(
            qualify_project_label("D", "x=com.docker.compose.project=y"),
            "x=com.docker.compose.project=y"
        );
    }

    #[test]
    fn args_route_to_one_engine() {
        let q = |k: &str| qualify("D", k);
        let (engine, args) = route_args(&["remove".into(), "--force".into(), q("web")]).unwrap();
        assert_eq!(engine.as_deref(), Some("D"));
        assert_eq!(args, ["remove", "--force", "web"]);
        let (engine, _) = route_args(&["start".into(), "web".into()]).unwrap();
        assert_eq!(engine, None);
        assert!(route_args(&[q("a"), qualify("E", "b")]).is_err());
    }

    #[test]
    fn merged_streams_map_each_source_and_end_with_the_first_ending() {
        use crate::StreamItem;
        let (tx_a, a) = Stream::<String>::channel();
        let (tx_b, b) = Stream::<String>::channel();
        let (tx_c, c) = Stream::<String>::channel();
        let merged = Stream::merge(vec![
            MergeSource {
                stream: a,
                map: None,
                optional: false,
            },
            MergeSource {
                stream: b,
                map: Some(Box::new(|s: String| {
                    (s != "skip").then(|| format!("b:{s}"))
                })),
                optional: false,
            },
            MergeSource {
                stream: c,
                map: None,
                optional: true,
            },
        ]);
        // 덜 중요한 스트림(Docker)이 끝나도 합친 스트림은 끝나지 않는다.
        tx_c.send_blocking(StreamItem::Ended(Err(Error::Timeout { seconds: 1 })))
            .unwrap();
        drop(tx_c);
        tx_b.send_blocking(StreamItem::Item("skip".into())).unwrap();
        tx_b.send_blocking(StreamItem::Item("x".into())).unwrap();
        tx_a.send_blocking(StreamItem::Item("y".into())).unwrap();
        let mut got = Vec::new();
        for _ in 0..2 {
            match merged.next_blocking() {
                Some(StreamItem::Item(v)) => got.push(v),
                other => panic!("{:?}", other.is_some()),
            }
        }
        got.sort();
        assert_eq!(got, ["b:x", "y"]);
        let next = std::thread::spawn(move || {
            let item = futures_lite_block_on(merged.next());
            matches!(item, Some(StreamItem::Ended(Ok(()))))
        });
        tx_a.send_blocking(StreamItem::Ended(Ok(()))).unwrap();
        assert!(next.join().unwrap());
    }

    /// 작은 실행기: 깨울 때까지 스레드를 재운다.
    fn futures_lite_block_on<F: std::future::Future>(fut: F) -> F::Output {
        use std::task::{Context, Poll, Wake, Waker};
        struct Unpark(std::thread::Thread);
        impl Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        let mut cx = Context::from_waker(&waker);
        let mut fut = std::pin::pin!(fut);
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => std::thread::park(),
            }
        }
    }

    #[test]
    fn event_names_are_qualified() {
        let mut e = Event {
            kind: "network".into(),
            action: "connect".into(),
            ..Default::default()
        };
        e.actor.id = "bridge".into();
        e.actor.attributes.insert("name".into(), "bridge".into());
        e.actor.attributes.insert("container".into(), "abc".into());
        let e = qualify_event("D", e);
        assert_eq!(e.actor.id, "docker@D::bridge");
        assert_eq!(e.actor.attributes["name"], "docker@D::bridge");
        assert_eq!(e.actor.attributes["container"], "docker@D::abc");
    }
}
