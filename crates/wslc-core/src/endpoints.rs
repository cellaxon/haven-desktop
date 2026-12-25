//! 게시한 포트(엔드포인트): 컨테이너 목록의 `Ports` 글에서 읽는다.
//!
//! wslc 3.0.5의 목록은 `127.0.0.1:18080->80/tcp, 127.0.0.1:18443->443/tcp`처럼 준다(`-p 18080:80`처럼
//! 주소를 주지 않아도 127.0.0.1로 묶는다). 게시하지 않은 포트(`80/tcp`)는 뺀다. 모든 주소에 묶인 같은
//! 포트를 IPv4와 IPv6로 두 번 보여 주는 경우(`0.0.0.0:80->80/tcp, [::]:80->80/tcp`)는 하나로 합친다.
//!
//! 주소 자리는 IP일 때만 받는다. 컨테이너 설정(Compose 파일 등)에서 온 값이라, 이름이나 `user@host`
//! 같은 것을 받으면 "열기"가 엉뚱한 곳을 열 수 있다.

use std::net::IpAddr;

/// 범위(`8000-8010`)를 줄마다 풀 때의 한도. 넘으면 범위를 한 줄로 두고 열지 않는다.
const MAX_RANGE: u16 = 64;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Endpoint {
    /// Windows 쪽 포트(범위면 첫 포트).
    pub host_port: u16,
    /// 범위의 끝. 범위가 아니면 `host_port`와 같다.
    pub host_port_end: u16,
    /// 프로토콜(`tcp`, `udp`, `sctp`).
    pub protocol: String,
    /// 컨테이너 쪽 포트(범위면 첫 포트).
    pub container_port: u16,
    pub container_port_end: u16,
    /// 묶인 주소(IP). 비었으면 주소를 주지 않은 것.
    pub host_ip: String,
}

impl Endpoint {
    pub fn is_tcp(&self) -> bool {
        self.protocol == "tcp"
    }

    pub fn is_range(&self) -> bool {
        self.host_port != self.host_port_end
    }

    /// 모든 주소에 묶였는가(비었거나 `0.0.0.0`·`::`).
    fn is_any_address(&self) -> bool {
        matches!(self.host_ip.as_str(), "" | "0.0.0.0" | "::")
    }

    /// Windows에서 접속할 주소. 모든 주소면 `localhost:18080`, 아니면 묶인 IP 그대로
    /// (`127.0.0.1:18080`, `[::1]:18080`). `localhost`가 IPv6(`::1`)로 먼저 풀리는 도구도 있어서
    /// 127.0.0.1을 `localhost`로 바꾸지 않는다.
    pub fn address(&self) -> String {
        let host = if self.is_any_address() {
            "localhost".to_string()
        } else if self.host_ip.contains(':') {
            format!("[{}]", self.host_ip)
        } else {
            self.host_ip.clone()
        };
        if self.is_range() {
            format!("{host}:{}-{}", self.host_port, self.host_port_end)
        } else {
            format!("{host}:{}", self.host_port)
        }
    }

    /// 브라우저로 열 주소. TCP 한 포트만(UDP와 범위는 열지 않는다). 컨테이너 쪽이 443·8443이면 https.
    pub fn url(&self) -> Option<String> {
        if !self.is_tcp() || self.is_range() {
            return None;
        }
        let scheme = if matches!(self.container_port, 443 | 8443) {
            "https"
        } else {
            "http"
        };
        Some(format!("{scheme}://{}", self.address()))
    }

    /// 컨테이너 쪽: `80/tcp`, 범위면 `8000-8002/tcp`.
    pub fn target(&self) -> String {
        if self.container_port == self.container_port_end {
            format!("{}/{}", self.container_port, self.protocol)
        } else {
            format!(
                "{}-{}/{}",
                self.container_port, self.container_port_end, self.protocol
            )
        }
    }

    /// 같은 것으로 볼 열쇠. 모든 주소(`0.0.0.0`과 `::`)는 하나로 본다.
    fn key(&self) -> (u16, u16, &str, u16, u16, &str) {
        let ip = if self.is_any_address() {
            ""
        } else {
            self.host_ip.as_str()
        };
        (
            self.host_port,
            self.host_port_end,
            self.protocol.as_str(),
            self.container_port,
            self.container_port_end,
            ip,
        )
    }
}

/// 목록의 `Ports` 글을 엔드포인트로. 포트 순.
pub fn parse_ports(text: &str) -> Vec<Endpoint> {
    let mut out: Vec<Endpoint> = Vec::new();
    for item in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((host, target)) = item.split_once("->") else {
            // 게시하지 않은 포트.
            continue;
        };
        let (target_ports, protocol) = match target.trim().split_once('/') {
            Some((p, proto)) => (p, proto.trim().to_ascii_lowercase()),
            None => (target.trim(), "tcp".to_string()),
        };
        if !matches!(protocol.as_str(), "tcp" | "udp" | "sctp") {
            continue;
        }
        // 주소 없이 포트만(`8080->80/tcp`)이면 주소를 주지 않은 것으로 본다.
        let (ip, host_ports) = match host.trim().rsplit_once(':') {
            Some((ip, ports)) => (ip.trim_start_matches('[').trim_end_matches(']'), ports),
            None => ("", host.trim()),
        };
        if !ip.is_empty() && ip.parse::<IpAddr>().is_err() {
            continue;
        }
        let (Some(hosts), Some(targets)) = (port_range(host_ports), port_range(target_ports))
        else {
            continue;
        };
        let base = Endpoint {
            host_port: hosts.0,
            host_port_end: hosts.1,
            protocol,
            container_port: targets.0,
            container_port_end: targets.1,
            host_ip: ip.to_string(),
        };
        let span = hosts.1 - hosts.0;
        let same_span = span == targets.1 - targets.0;
        let candidates: Vec<Endpoint> = if span == 0 {
            // 한 포트(컨테이너 쪽이 범위인 것은 엔진이 만들지 않는다. 그대로 둔다).
            vec![base]
        } else if same_span && span < MAX_RANGE {
            (0..=span)
                .map(|i| Endpoint {
                    host_port: hosts.0 + i,
                    host_port_end: hosts.0 + i,
                    container_port: targets.0 + i,
                    container_port_end: targets.0 + i,
                    ..base.clone()
                })
                .collect()
        } else {
            // 큰 범위나 길이가 다른 범위는 한 줄로 둔다(복사만).
            vec![base]
        };
        for endpoint in candidates {
            if !out.iter().any(|e| e.key() == endpoint.key()) {
                out.push(endpoint);
            }
        }
    }
    out.sort();
    out
}

/// `8080` 또는 `8000-8002` → (처음, 끝).
fn port_range(text: &str) -> Option<(u16, u16)> {
    match text.trim().split_once('-') {
        None => text.trim().parse().ok().map(|p| (p, p)),
        Some((a, b)) => {
            let (a, b): (u16, u16) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            (a <= b).then_some((a, b))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addresses(e: &[Endpoint]) -> Vec<String> {
        e.iter().map(|e| e.address()).collect()
    }

    #[test]
    fn reads_wslc_list_output() {
        // wslc 3.0.5 실제 출력(-p 18080:80 -p 127.0.0.1:18443:443).
        let e = parse_ports("127.0.0.1:18080->80/tcp, 127.0.0.1:18443->443/tcp");
        assert_eq!(addresses(&e), ["127.0.0.1:18080", "127.0.0.1:18443"]);
        assert_eq!(e[0].target(), "80/tcp");
        assert_eq!(e[0].url().as_deref(), Some("http://127.0.0.1:18080"));
        assert_eq!(e[1].url().as_deref(), Some("https://127.0.0.1:18443"));
    }

    #[test]
    fn all_address_twins_merge_but_different_bindings_stay() {
        let e = parse_ports("0.0.0.0:8080->80/tcp, [::]:8080->80/tcp, 5432/tcp, :::9000->9000/tcp");
        assert_eq!(addresses(&e), ["localhost:8080", "localhost:9000"]);
        // 같은 Windows 포트라도 주소나 컨테이너 포트가 다르면 둘 다 남긴다.
        let e = parse_ports("127.0.0.1:8080->80/tcp, 192.168.1.5:8080->81/tcp");
        assert_eq!(addresses(&e), ["127.0.0.1:8080", "192.168.1.5:8080"]);
        let e = parse_ports("0.0.0.0:8080->80/tcp, [::]:8080->81/tcp");
        assert_eq!(e.len(), 2);
    }

    #[test]
    fn other_addresses_and_udp() {
        let e = parse_ports("192.168.1.5:53->53/udp, 10.0.0.2:8080->80/tcp, [::1]:7000->7000/tcp");
        assert_eq!(e[0].address(), "192.168.1.5:53");
        assert_eq!(e[0].url(), None, "UDP는 브라우저로 열지 않는다");
        // 포트 순: 53, 7000, 8080.
        assert_eq!(e[1].url().as_deref(), Some("http://[::1]:7000"));
        assert_eq!(e[2].url().as_deref(), Some("http://10.0.0.2:8080"));
        // 8443을 평문 포트에 이었으면 http.
        let e = parse_ports("127.0.0.1:8443->8080/tcp");
        assert_eq!(e[0].url().as_deref(), Some("http://127.0.0.1:8443"));
    }

    #[test]
    fn hosts_that_are_not_ips_are_refused() {
        for bad in [
            "user@evil.example:80->80/tcp",
            "evil.example/#:80->80/tcp",
            "example.com:80->80/tcp",
            "[fe80::1%eth0]:80->80/tcp",
            "127.0.0.1:80->80/http",
        ] {
            assert!(parse_ports(bad).is_empty(), "{bad}");
        }
        // 주소 없이 포트만.
        let e = parse_ports("8080->80/tcp");
        assert_eq!(e[0].address(), "localhost:8080");
    }

    #[test]
    fn ranges() {
        let e = parse_ports("127.0.0.1:8000-8002->9000-9002/tcp");
        let pairs: Vec<_> = e.iter().map(|e| (e.host_port, e.container_port)).collect();
        assert_eq!(pairs, [(8000, 9000), (8001, 9001), (8002, 9002)]);
        // 큰 범위는 한 줄로 남기고 열지 않는다.
        let big = parse_ports("0.0.0.0:8000-8100->8000-8100/tcp");
        assert_eq!(big.len(), 1);
        assert_eq!(big[0].address(), "localhost:8000-8100");
        assert_eq!(big[0].target(), "8000-8100/tcp");
        assert_eq!(big[0].url(), None);
        assert!(parse_ports("garbage, ->, :x->y").is_empty());
        assert!(parse_ports("").is_empty());
    }
}
