//! 있는 컨테이너의 설정으로 실행 양식을 채운다("같은 설정으로 다시 만들기").
//!
//! wslc의 `inspect`는 Docker보다 간단한 꼴이다(2026-11-20, 3.0.5): Config(Cmd, Entrypoint, Env,
//! Healthcheck, Image, Labels, User, WorkingDir), HostConfig(Memory, NanoCpus, NetworkMode,
//! RestartPolicy, CapAdd, CapDrop), Mounts, Ports, NetworkSettings.Networks. 입력·터미널(-it),
//! /dev/shm 크기, 호스트 이름, 끝나면 삭제(--rm)는 나오지 않아 옮기지 못한다.
//!
//! 이미지가 정한 값(환경 변수, 명령, 진입점, 작업 폴더, 사용자, 라벨, 상태 검사)은 이미지
//! `inspect`와 견주어 같으면 뺀다. 그래야 다시 만든 컨테이너가 새 이미지의 값을 따른다.

use serde_json::Value;

use crate::i18n::tr;
use crate::run_spec::{AdvancedForm, RestartPolicy, RunForm};

/// 채운 양식과, 옮기지 못한 것 안내.
#[derive(Debug, Clone)]
pub struct Recreated {
    pub form: RunForm,
    pub notes: Vec<String>,
}

fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn text(v: Option<&Value>) -> &str {
    v.and_then(Value::as_str).unwrap_or_default()
}

/// 명령 낱말을 실행 양식의 한 줄로(공백·따옴표가 있으면 따옴표로 감싼다).
fn join_command(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            if w.is_empty()
                || w.chars()
                    .any(|c| c.is_whitespace() || c == '"' || c == '\'')
            {
                if w.contains('"') {
                    format!("'{w}'")
                } else {
                    format!("\"{w}\"")
                }
            } else {
                w.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 나노초 → `30s`, `1m30s`.
fn duration(nanos: i64) -> Option<String> {
    if nanos <= 0 {
        return None;
    }
    let ms = nanos / 1_000_000;
    if ms % 1000 != 0 {
        return Some(format!("{ms}ms"));
    }
    let secs = ms / 1000;
    Some(match (secs / 60, secs % 60) {
        (0, s) => format!("{s}s"),
        (m, 0) => format!("{m}m"),
        (m, s) => format!("{m}m{s}s"),
    })
}

/// 메모리 바이트 → `2g`, `512m`.
fn memory(bytes: i64) -> Option<String> {
    const MIB: i64 = 1024 * 1024;
    match bytes {
        b if b <= 0 => None,
        b if b % (1024 * MIB) == 0 => Some(format!("{}g", b / (1024 * MIB))),
        b if b % MIB == 0 => Some(format!("{}m", b / MIB)),
        b => Some(format!("{}k", b / 1024)),
    }
}

/// 컨테이너(`inspect`의 한 개체)와 그 이미지(`image inspect`의 한 개체, 모르면 `None`)로 양식을 채운다.
pub fn from_inspect(container: &Value, image: Option<&Value>) -> Recreated {
    let config = &container["Config"];
    let host = &container["HostConfig"];
    let image_config = image.map(|i| &i["Config"]);
    let image_strings = |key: &str| {
        image_config
            .map(|c| strings(c.get(key)))
            .unwrap_or_default()
    };
    let mut notes = Vec::new();

    // 포트: {"80/tcp": [{"HostIp": "127.0.0.1", "HostPort": "8080"}]}
    let mut ports = Vec::new();
    if let Some(map) = container["Ports"].as_object() {
        for (key, bindings) in map {
            let (port, proto) = key.split_once('/').unwrap_or((key, "tcp"));
            for b in bindings.as_array().into_iter().flatten() {
                let host_port = text(b.get("HostPort"));
                if host_port.is_empty() {
                    continue;
                }
                let ip = text(b.get("HostIp"));
                if ip.contains(':') && ip != "::" {
                    notes.push(crate::tr!(
                        "IPv6 주소({ip})에 묶인 포트 {host_port}는 옮기지 않습니다.",
                        "Port {host_port} bound to the IPv6 address {ip} isn't carried over."
                    ));
                    continue;
                }
                let mut line = String::new();
                if !ip.is_empty() && ip != "0.0.0.0" && ip != "::" {
                    line.push_str(ip);
                    line.push(':');
                }
                line.push_str(&format!("{host_port}:{port}"));
                if proto != "tcp" {
                    line.push_str(&format!("/{proto}"));
                }
                if !ports.contains(&line) {
                    ports.push(line);
                }
            }
        }
    }

    // 볼륨: 바인드(Windows 폴더)와 이름 있는 볼륨. 이미지 VOLUME의 익명 볼륨(64자 ID)은 다시
    // 만들 때 새로 생기므로 뺀다.
    let mut volumes = Vec::new();
    for m in container["Mounts"].as_array().into_iter().flatten() {
        let dest = text(m.get("Destination"));
        let source = match text(m.get("Type")) {
            "bind" => text(m.get("Source")),
            "volume" => {
                let name = text(m.get("Name"));
                if name.len() == 64 && name.chars().all(|c| c.is_ascii_hexdigit()) {
                    notes.push(crate::tr!(
                        "{dest}의 익명 볼륨은 옮기지 않습니다. 새 컨테이너에는 빈 볼륨이 생기고, 지금 데이터는 이름 없는 볼륨으로 남습니다.",
                        "The anonymous volume at {dest} isn't carried over. The new container gets an empty one; the current data stays in an unnamed volume."
                    ));
                    continue;
                }
                name
            }
            _ => continue,
        };
        if source.is_empty() || dest.is_empty() {
            continue;
        }
        let ro = m.get("ReadWrite").and_then(Value::as_bool) == Some(false);
        volumes.push(format!("{source}:{dest}{}", if ro { ":ro" } else { "" }));
    }

    // 환경 변수: 이미지에 같은 값이 있으면 뺀다.
    let image_env = image_strings("Env");
    let mut env = Vec::new();
    for e in strings(config.get("Env")) {
        if image_env.contains(&e) {
            continue;
        }
        if e.contains('\n') || e.trim() != e {
            let key = e.split_once('=').map_or(e.as_str(), |(k, _)| k);
            notes.push(crate::tr!(
                "환경 변수 {key}는 값에 줄바꿈이나 앞뒤 공백이 있어 옮기지 않습니다. env 파일로 넣으세요.",
                "The environment variable {key} has a line break or surrounding spaces, so it isn't carried over. Use an env file."
            ));
            continue;
        }
        env.push(e);
    }

    // 진입점·명령: 이미지와 같으면 비운다. wslc의 진입점은 실행 파일 하나라 나머지는 명령 앞에.
    let entrypoint = strings(config.get("Entrypoint"));
    let cmd = strings(config.get("Cmd"));
    let same_entry = entrypoint == image_strings("Entrypoint");
    if !same_entry && entrypoint.iter().all(String::is_empty) {
        notes.push(tr(
            "이 컨테이너는 이미지의 진입점을 비웠지만 양식으로는 비울 수 없어, 이미지의 진입점이 쓰입니다.",
            "This container cleared the image's entrypoint, which the form can't do, so the image's entrypoint is used.",
        ).to_string());
    }
    let (entry_field, mut command) = if same_entry || entrypoint.is_empty() {
        (String::new(), Vec::new())
    } else {
        (entrypoint[0].clone(), entrypoint[1..].to_vec())
    };
    if !same_entry || cmd != image_strings("Cmd") {
        command.extend(cmd);
    }
    if command.iter().any(|w| w.contains('"') && w.contains('\'')) {
        notes.push(tr(
            "명령에 따옴표 두 가지가 함께 든 낱말이 있어 그대로 옮기지 못할 수 있습니다. 명령 칸을 확인하세요.",
            "The command has a word with both kinds of quotes, which may not carry over exactly. Check the command field.",
        ).to_string());
    }

    let differs = |key: &str| {
        let v = text(config.get(key));
        let i = image_config.map(|c| text(c.get(key))).unwrap_or_default();
        (!v.is_empty() && v != i).then(|| v.to_string())
    };

    // 라벨: 이미지 라벨과 Compose 라벨(다시 만든 컨테이너는 Compose 묶음이 아니다)은 뺀다.
    let image_labels = image_config.and_then(|c| c["Labels"].as_object());
    let labels: Vec<String> = config["Labels"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| {
            !k.starts_with("com.docker.compose.")
                && image_labels.and_then(|l| l.get(*k)) != Some(*v)
        })
        .map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or_default()))
        .collect();

    // 상태 검사: 이미지와 다를 때만.
    let (mut health_cmd, mut health_interval) = (String::new(), String::new());
    let mut health_extra = Vec::new();
    let hc = &config["Healthcheck"];
    let image_hc = image_config.map(|c| &c["Healthcheck"]);
    if hc.is_object() && Some(hc) != image_hc {
        let test = strings(hc.get("Test"));
        match test.split_first() {
            Some((kind, rest)) if kind == "CMD-SHELL" => health_cmd = rest.join(" "),
            Some((kind, rest)) if kind == "CMD" => health_cmd = join_command(rest),
            Some((kind, _)) if kind == "NONE" => health_extra.push("--no-healthcheck".to_string()),
            _ => {}
        }
        health_interval = hc["Interval"]
            .as_i64()
            .and_then(duration)
            .unwrap_or_default();
        if let Some(t) = hc["Timeout"].as_i64().and_then(duration) {
            health_extra.push(format!("--health-timeout {t}"));
        }
        if let Some(n) = hc["Retries"].as_i64().filter(|n| *n > 0) {
            health_extra.push(format!("--health-retries {n}"));
        }
        if let Some(t) = hc["StartPeriod"].as_i64().and_then(duration) {
            health_extra.push(format!("--health-start-period {t}"));
        }
    }

    // 네트워크: 기본(bridge)이 아니면.
    let network_mode = text(host.get("NetworkMode"));
    let network = match network_mode {
        "" | "default" | "bridge" => String::new(),
        n => n.to_string(),
    };
    let name = text(container.get("Name"))
        .trim_start_matches('/')
        .to_string();
    let id = container["Id"].as_str().unwrap_or_default();
    let aliases: Vec<String> = if network.is_empty() {
        Vec::new()
    } else {
        strings(container["NetworkSettings"]["Networks"][&network].get("Aliases"))
            .into_iter()
            .filter(|a| *a != name && !id.starts_with(a.as_str()))
            .collect()
    };
    if aliases.len() > 1 {
        notes.push(crate::tr!(
            "별칭이 여럿이라 첫 것({})만 옮깁니다: {}",
            "There are several aliases, so only the first ({}) is carried over: {}",
            aliases[0],
            aliases.join(", ")
        ));
    }
    let network_alias = aliases.first().cloned().unwrap_or_default();

    // 위 칸에 없는 것은 추가 옵션으로.
    let mut extra = Vec::new();
    for cap in strings(host.get("CapAdd")) {
        extra.push(format!("--cap-add {cap}"));
    }
    for cap in strings(host.get("CapDrop")) {
        extra.push(format!("--cap-drop {cap}"));
    }
    extra.extend(health_extra);

    let restart = RestartPolicy::from_inspect(&host["RestartPolicy"]);
    notes.push(tr(
        "wslc가 알려 주지 않아 옮기지 못한 설정: 입력·터미널(-it), 호스트 이름, /dev/shm 크기, 끝나면 삭제. 필요하면 아래에서 다시 지정하세요. /dev/shm 크기는 고급 옵션의 '추가 옵션'에 --shm-size로 넣습니다.",
        "wslc doesn't report -it, hostname, /dev/shm size or auto-remove, so they aren't copied. Set them below if you need them. For /dev/shm, add --shm-size under Advanced options › Extra options.",
    ).to_string());

    Recreated {
        form: RunForm {
            image: text(config.get("Image")).to_string(),
            name,
            ports: ports.join("\n"),
            volumes: volumes.join("\n"),
            env: env.join("\n"),
            restart,
            remove_on_exit: false,
            command: join_command(&command),
            advanced: AdvancedForm {
                network,
                network_alias,
                memory: host["Memory"].as_i64().and_then(memory).unwrap_or_default(),
                cpus: host["NanoCpus"]
                    .as_i64()
                    .filter(|n| *n > 0)
                    .map(|n| {
                        let t = format!("{:.2}", n as f64 / 1e9);
                        t.trim_end_matches('0').trim_end_matches('.').to_string()
                    })
                    .unwrap_or_default(),
                workdir: differs("WorkingDir").unwrap_or_default(),
                user: differs("User").unwrap_or_default(),
                entrypoint: entry_field,
                labels: labels.join("\n"),
                health_cmd,
                health_interval,
                extra: extra.join(" "),
                ..Default::default()
            },
        },
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-20 wslc 3.0.5에서 본 꼴(값은 줄임).
    fn sample() -> (Value, Value) {
        let container = serde_json::json!({
            "Id": "666666666666",
            "Name": "/web",
            "Config": {
                "Cmd": ["sleep", "600"], "Entrypoint": null,
                "Env": ["FOO=bar", "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"],
                "Healthcheck": {"Interval": 30000000000u64, "Test": ["CMD-SHELL", "wget -q -O- localhost"]},
                "Image": "alpine:3.20",
                "Labels": {"team": "web", "com.docker.compose.project": "shop"},
                "User": "1000", "WorkingDir": "/tmp"
            },
            "HostConfig": {
                "CapAdd": ["NET_ADMIN"], "CapDrop": [], "Memory": 268435456, "NanoCpus": 1500000000,
                "NetworkMode": "shop_default", "RestartPolicy": {"Name": "always"}
            },
            "Mounts": [
                {"Destination": "/data", "Name": "pgdata", "ReadWrite": true, "Source": "pgdata", "Type": "volume"},
                {"Destination": "/w", "Name": "", "ReadWrite": false, "Source": "C:\\work\\site", "Type": "bind"},
                {"Destination": "/var/lib/x", "Name": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "Type": "volume"}
            ],
            "Ports": {"80/tcp": [{"HostIp": "127.0.0.1", "HostPort": "18090"}], "53/udp": [{"HostIp": "", "HostPort": "5353"}], "443/tcp": null},
            "NetworkSettings": {"Networks": {"shop_default": {"Aliases": ["web", "666666666666", "api"]}}}
        });
        let image = serde_json::json!({
            "Config": {
                "Cmd": ["/bin/sh"], "Entrypoint": null,
                "Env": ["PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"],
                "Labels": null, "User": "", "WorkingDir": "/"
            }
        });
        (container, image)
    }

    #[test]
    fn fills_the_form_without_image_defaults() {
        let (c, i) = sample();
        let r = from_inspect(&c, Some(&i));
        let f = &r.form;
        assert_eq!(f.image, "alpine:3.20");
        assert_eq!(f.name, "web");
        let mut ports: Vec<&str> = f.ports.lines().collect();
        ports.sort();
        assert_eq!(ports, ["127.0.0.1:18090:80", "5353:53/udp"]);
        assert_eq!(f.volumes, "pgdata:/data\nC:\\work\\site:/w:ro");
        assert_eq!(f.env, "FOO=bar", "이미지의 PATH는 뺀다");
        assert_eq!(f.command, "sleep 600");
        assert_eq!(f.restart, RestartPolicy::Always);
        let a = &f.advanced;
        assert_eq!(a.network, "shop_default");
        // 이름(web)과 ID는 자동으로 붙으므로 사용자가 준 별칭(api)을 고른다.
        assert_eq!(a.network_alias, "api");
        assert_eq!(a.memory, "256m");
        assert_eq!(a.cpus, "1.5");
        assert_eq!(a.workdir, "/tmp");
        assert_eq!(a.user, "1000");
        assert_eq!(a.labels, "team=web", "Compose 라벨은 뺀다");
        assert_eq!(a.health_cmd, "wget -q -O- localhost");
        assert_eq!(a.health_interval, "30s");
        assert_eq!(a.extra, "--cap-add NET_ADMIN");
        assert!(r.notes.iter().any(|n| n.contains("/var/lib/x")));
        // 채운 양식은 검증을 통과한다.
        f.validate().unwrap();
    }

    #[test]
    fn every_restart_policy_is_carried_over() {
        let (mut c, i) = sample();
        c["HostConfig"]["RestartPolicy"] =
            serde_json::json!({"Name": "on-failure", "MaximumRetryCount": 5});
        assert_eq!(
            from_inspect(&c, Some(&i)).form.restart,
            RestartPolicy::OnFailure(5)
        );
        c["HostConfig"]["RestartPolicy"] = serde_json::json!({"Name": "unless-stopped"});
        assert_eq!(
            from_inspect(&c, Some(&i)).form.restart,
            RestartPolicy::UnlessStopped
        );
    }

    #[test]
    fn same_as_image_leaves_fields_empty() {
        let (mut c, i) = sample();
        c["Config"]["Cmd"] = serde_json::json!(["/bin/sh"]);
        c["Config"]["WorkingDir"] = serde_json::json!("/");
        c["HostConfig"]["NetworkMode"] = serde_json::json!("bridge");
        let r = from_inspect(&c, Some(&i));
        assert_eq!(r.form.command, "");
        assert_eq!(r.form.advanced.workdir, "");
        assert_eq!(r.form.advanced.network, "");
        assert_eq!(r.form.advanced.network_alias, "");
    }

    #[test]
    fn awkward_values_are_left_out_with_a_note() {
        let (mut c, i) = sample();
        c["Config"]["Env"] = serde_json::json!(["KEY=line1\nline2", "OK=1"]);
        c["Ports"] = serde_json::json!({
            "80/tcp": [{"HostIp": "0.0.0.0", "HostPort": "8080"}, {"HostIp": "::", "HostPort": "8080"},
                       {"HostIp": "::1", "HostPort": "9090"}]
        });
        c["Config"]["Healthcheck"] = serde_json::json!({"Test": ["NONE"]});
        let r = from_inspect(&c, Some(&i));
        assert_eq!(r.form.env, "OK=1");
        assert_eq!(r.form.ports, "8080:80", "0.0.0.0과 ::는 한 줄로");
        assert!(r.notes.iter().any(|n| n.contains("KEY")));
        assert!(r.notes.iter().any(|n| n.contains("::1")));
        assert!(r.form.advanced.extra.contains("--no-healthcheck"));
        r.form.validate().unwrap();
    }

    #[test]
    fn helpers() {
        assert_eq!(duration(90_000_000_000).as_deref(), Some("1m30s"));
        assert_eq!(duration(500_000_000).as_deref(), Some("500ms"));
        assert_eq!(memory(2 << 30).as_deref(), Some("2g"));
        assert_eq!(
            join_command(&["sh".into(), "-c".into(), "echo hi".into()]),
            "sh -c \"echo hi\""
        );
    }
}
