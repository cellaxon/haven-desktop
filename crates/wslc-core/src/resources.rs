//! 볼륨과 네트워크: 목록 모델, 만들기 양식 검증.

use serde::Deserialize;

use crate::i18n::tr;
use crate::run_spec::FormError;
use crate::Container;

/// `wslc volume list --format json`의 한 줄.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Volume {
    pub name: String,
    /// `guest`(기본) 또는 `vhd`.
    pub driver: String,
    pub labels: String,
    pub mountpoint: String,
    pub scope: String,
}

impl Volume {
    /// 이름 없이 만든 익명 볼륨인가(`com.docker.volume.anonymous` 라벨).
    pub fn anonymous(&self) -> bool {
        crate::parse_labels(&self.labels).contains_key("com.docker.volume.anonymous")
    }
}

/// `wslc network list --format json`의 한 줄. 참·거짓도 문자열로 온다.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Network {
    #[serde(rename = "ID")]
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
    pub internal: String,
    #[serde(rename = "IPv6")]
    pub ipv6: String,
    pub labels: String,
    pub created_at: String,
}

/// 지울 수 없는 기본 네트워크.
pub const BUILTIN_NETWORKS: [&str; 3] = ["bridge", "host", "none"];

impl Network {
    pub fn builtin(&self) -> bool {
        // Docker 엔진의 기본 네트워크는 엔진 접두어가 붙어 있다.
        BUILTIN_NETWORKS.contains(&crate::engine::display(&self.name))
    }

    pub fn is_internal(&self) -> bool {
        self.internal.eq_ignore_ascii_case("true")
    }

    pub fn ipv6_enabled(&self) -> bool {
        self.ipv6.eq_ignore_ascii_case("true")
    }
}

impl Container {
    /// 이 컨테이너가 쓰는 볼륨 이름. `list --no-trunc`의 `Mounts`에서 바인드 경로(`/…`)를 뺀 것.
    pub fn volume_names(&self) -> Vec<String> {
        self.mounts
            .split(',')
            .map(str::trim)
            .filter(|m| !m.is_empty() && !m.starts_with('/'))
            .map(str::to_string)
            .collect()
    }

    /// 이 컨테이너가 붙은 네트워크 이름.
    pub fn network_names(&self) -> Vec<String> {
        self.networks
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .collect()
    }
}

fn err(field: &'static str, message: impl Into<String>) -> FormError {
    FormError {
        field,
        message: message.into(),
    }
}

fn check_name(field: &'static str, name: &str) -> Result<(), FormError> {
    crate::check_object_id(name).map(drop).map_err(|_| {
        err(
            field,
            tr(
                "영문자·숫자로 시작하고 영문자·숫자·_ . -만 쓸 수 있습니다.",
                "Must start with a letter or digit and use only letters, digits, _ . -",
            ),
        )
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VolumeDriver {
    #[default]
    Guest,
    Vhd,
}

impl VolumeDriver {
    pub const ALL: [VolumeDriver; 2] = [VolumeDriver::Guest, VolumeDriver::Vhd];

    pub fn as_arg(self) -> &'static str {
        match self {
            VolumeDriver::Guest => "guest",
            VolumeDriver::Vhd => "vhd",
        }
    }
}

/// 볼륨 만들기 양식.
#[derive(Debug, Clone, Default)]
pub struct VolumeForm {
    /// 비우면 wslc가 이름을 정한다.
    pub name: String,
    pub driver: VolumeDriver,
    /// `vhd`의 크기(예: `10GB`). wslc는 `vhd`에 `-o SizeBytes=<바이트>`를 꼭 요구하고
    /// 단위 붙은 값은 받지 않는다(실측). `guest`에서는 쓰지 않는다.
    pub size: String,
}

impl VolumeForm {
    /// `volume create` 인자.
    pub fn to_args(&self) -> Result<Vec<String>, FormError> {
        let mut args = vec![
            "volume".to_string(),
            "create".to_string(),
            "--driver".to_string(),
            self.driver.as_arg().to_string(),
        ];
        let name = self.name.trim();
        if !name.is_empty() {
            check_name(tr("이름", "Name"), name)?;
        }
        if self.driver == VolumeDriver::Vhd {
            let field = tr("크기", "Size");
            let size = self.size.trim();
            if size.is_empty() {
                return Err(FormError {
                    field,
                    message: tr(
                        "vhd 볼륨은 크기가 필요합니다 (예: 10GB)",
                        "A vhd volume needs a size (e.g. 10GB)",
                    )
                    .into(),
                });
            }
            let bytes = crate::wslc_settings::parse_size(size)
                .map_err(|message| FormError { field, message })?;
            args.push("--opt".to_string());
            args.push(format!("SizeBytes={bytes}"));
        }
        if !name.is_empty() {
            args.push(name.to_string());
        }
        Ok(args)
    }
}

/// 네트워크 만들기 양식.
#[derive(Debug, Clone, Default)]
pub struct NetworkForm {
    pub name: String,
    /// CIDR. 예: `172.30.0.0/16`. 비우면 자동.
    pub subnet: String,
    /// 비우면 자동. 서브넷이 있어야 쓸 수 있다.
    pub gateway: String,
    pub internal: bool,
    pub ipv6: bool,
}

fn valid_ip(text: &str) -> bool {
    text.parse::<std::net::IpAddr>().is_ok()
}

fn valid_cidr(text: &str) -> bool {
    let Some((ip, bits)) = text.split_once('/') else {
        return false;
    };
    let Ok(ip) = ip.parse::<std::net::IpAddr>() else {
        return false;
    };
    let max = if ip.is_ipv4() { 32 } else { 128 };
    bits.parse::<u8>().is_ok_and(|b| b <= max)
}

impl NetworkForm {
    /// `network create` 인자.
    pub fn to_args(&self) -> Result<Vec<String>, FormError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(err(
                tr("이름", "Name"),
                tr("이름을 입력하세요.", "Enter a name."),
            ));
        }
        check_name(tr("이름", "Name"), name)?;
        if crate::BUILTIN_NETWORKS.contains(&name) {
            return Err(err(
                tr("이름", "Name"),
                tr(
                    "기본 네트워크 이름은 쓸 수 없습니다.",
                    "Can't use a built-in network name.",
                ),
            ));
        }
        let mut args = vec!["network".to_string(), "create".to_string()];
        let subnet = self.subnet.trim();
        let gateway = self.gateway.trim();
        if !subnet.is_empty() {
            if !valid_cidr(subnet) {
                return Err(err(
                    tr("서브넷", "Subnet"),
                    crate::tr!(
                        "'{subnet}'은(는) CIDR 형식이 아닙니다. 예: 172.30.0.0/16",
                        "'{subnet}' isn't in CIDR form. Example: 172.30.0.0/16"
                    ),
                ));
            }
            args.extend(["--subnet".to_string(), subnet.to_string()]);
        }
        if !gateway.is_empty() {
            if subnet.is_empty() {
                return Err(err(
                    tr("게이트웨이", "Gateway"),
                    tr(
                        "게이트웨이를 쓰려면 서브넷도 정하세요.",
                        "Set a subnet to use a gateway.",
                    ),
                ));
            }
            if !valid_ip(gateway) {
                return Err(err(
                    tr("게이트웨이", "Gateway"),
                    crate::tr!(
                        "'{gateway}'은(는) IP 주소가 아닙니다.",
                        "'{gateway}' isn't an IP address."
                    ),
                ));
            }
            args.extend(["--gateway".to_string(), gateway.to_string()]);
        }
        if self.internal {
            args.push("--internal".to_string());
        }
        if self.ipv6 {
            args.push("--ipv6".to_string());
        }
        args.push(name.to_string());
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_json_lines;

    #[test]
    fn parses_real_volume_and_network_lines() {
        // 실제 출력(이름과 라벨은 바꿈).
        let volumes = r#"{"Availability":"N/A","Driver":"guest","Group":"N/A","Labels":"com.example.project=shop","Links":"N/A","Mountpoint":"/var/lib/docker/volumes/shop-data/_data","Name":"shop-data","Scope":"local","Size":"N/A","Status":"N/A"}
{"Driver":"guest","Labels":"com.docker.volume.anonymous=","Name":"999999999999","Scope":"local"}"#;
        let list: Vec<Volume> = parse_json_lines(volumes).unwrap();
        assert_eq!(list[0].name, "shop-data");
        assert!(!list[0].anonymous());
        assert!(list[1].anonymous());

        let networks = r#"{"CreatedAt":"2026-11-16 06:11:28.6285459 +0000 UTC","Driver":"bridge","ID":"bbbbbbbbbbbb","IPv4":"true","IPv6":"false","Internal":"false","Labels":"","Name":"bridge","Scope":"local"}
{"Driver":"bridge","ID":"cccccccccccc","IPv6":"true","Internal":"true","Name":"shop-net","Scope":"local"}"#;
        let list: Vec<Network> = parse_json_lines(networks).unwrap();
        assert!(list[0].builtin());
        assert!(!list[0].is_internal());
        assert!(!list[1].builtin());
        assert!(list[1].is_internal() && list[1].ipv6_enabled());
    }

    #[test]
    fn container_usage_comes_from_mounts_and_networks() {
        // 실제 list --no-trunc 형태: 바인드는 /mnt/{guid}, 볼륨은 이름.
        let c = Container {
            mounts: "/mnt/{11111111-2222-3333-4444-555555555555},shop-data, logs".into(),
            networks: "shop-net,bridge".into(),
            ..Default::default()
        };
        assert_eq!(c.volume_names(), ["shop-data", "logs"]);
        assert_eq!(c.network_names(), ["shop-net", "bridge"]);
        assert!(Container::default().volume_names().is_empty());
    }

    #[test]
    fn volume_form_builds_args() {
        let form = VolumeForm {
            name: "".into(),
            driver: VolumeDriver::Guest,
            size: String::new(),
        };
        assert_eq!(
            form.to_args().unwrap(),
            ["volume", "create", "--driver", "guest"]
        );
        let form = VolumeForm {
            name: " data ".into(),
            driver: VolumeDriver::Vhd,
            size: "1GB".into(),
        };
        assert_eq!(
            form.to_args().unwrap(),
            [
                "volume",
                "create",
                "--driver",
                "vhd",
                "--opt",
                "SizeBytes=1073741824",
                "data"
            ]
        );
        // vhd는 크기 없이 만들 수 없다(wslc: "필수 옵션 누락: 'SizeBytes'").
        let no_size = VolumeForm {
            driver: VolumeDriver::Vhd,
            ..Default::default()
        };
        assert_eq!(no_size.to_args().unwrap_err().field, "크기");
        let bad_size = VolumeForm {
            driver: VolumeDriver::Vhd,
            size: "10XB".into(),
            ..Default::default()
        };
        assert_eq!(bad_size.to_args().unwrap_err().field, "크기");
        // guest는 크기를 무시한다.
        let guest = VolumeForm {
            size: "1GB".into(),
            ..Default::default()
        };
        assert_eq!(
            guest.to_args().unwrap(),
            ["volume", "create", "--driver", "guest"]
        );
        let bad = VolumeForm {
            name: "--force".into(),
            ..Default::default()
        };
        assert_eq!(bad.to_args().unwrap_err().field, "이름");
    }

    #[test]
    fn network_form_builds_args_and_rejects_bad_input() {
        let form = NetworkForm {
            name: "shop-net".into(),
            subnet: "172.30.0.0/16".into(),
            gateway: "172.30.0.1".into(),
            internal: true,
            ipv6: false,
        };
        assert_eq!(
            form.to_args().unwrap(),
            [
                "network",
                "create",
                "--subnet",
                "172.30.0.0/16",
                "--gateway",
                "172.30.0.1",
                "--internal",
                "shop-net",
            ]
        );
        let field = |f: NetworkForm| f.to_args().unwrap_err().field;
        assert_eq!(field(NetworkForm::default()), "이름");
        assert_eq!(
            field(NetworkForm {
                name: "bridge".into(),
                ..Default::default()
            }),
            "이름"
        );
        assert_eq!(
            field(NetworkForm {
                name: "n".into(),
                subnet: "172.30.0.0".into(),
                ..Default::default()
            }),
            "서브넷"
        );
        assert_eq!(
            field(NetworkForm {
                name: "n".into(),
                subnet: "10.0.0.0/33".into(),
                ..Default::default()
            }),
            "서브넷"
        );
        assert_eq!(
            field(NetworkForm {
                name: "n".into(),
                gateway: "10.0.0.1".into(),
                ..Default::default()
            }),
            "게이트웨이"
        );
        assert_eq!(
            field(NetworkForm {
                name: "n".into(),
                subnet: "10.0.0.0/24".into(),
                gateway: "10.0.0".into(),
                ..Default::default()
            }),
            "게이트웨이"
        );
    }
}
