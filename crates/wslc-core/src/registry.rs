//! 이미지 새 버전 확인: 레지스트리(Docker Registry HTTP API v2)에 태그의 지금 digest를 묻고,
//! 이 컴퓨터의 이미지가 받아 올 때 기록한 digest(`RepoDigests`)와 견준다.
//!
//! wslc에는 원격 조회 명령이 없어 HTTP로 직접 묻는다. 사용자가 누를 때만 돈다. 익명 토큰으로
//! 되는 공개 이미지만 확인한다(Docker Hub, ghcr.io 등). 로그인이 필요한 레지스트리는 "확인할 수
//! 없음"으로 알린다(wslc가 가진 자격 증명은 읽지 않는다).
//!
//! 매니페스트는 HEAD로만 묻는다. Docker Hub는 HEAD를 받기 횟수 제한에 세지 않는다.

use std::collections::HashMap;

/// HTTP 응답에서 쓰는 것만.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    /// 이름은 소문자.
    pub headers: HashMap<String, String>,
    pub body: String,
}

/// HTTP 요청을 보내는 쪽. 실제는 WinHTTP([`crate::http`]), 테스트는 가짜.
pub trait Http: Send + Sync {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<HttpResponse, String>;
}

/// 이미지 참조를 레지스트리 주소·저장소·태그로 나눈 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRef {
    /// API 호스트(Docker Hub는 registry-1.docker.io). 소문자.
    pub registry: String,
    /// 저장소(Docker Hub 공식 이미지는 library/ 를 붙인다).
    pub repository: String,
    pub tag: String,
}

const DOCKER_HUB: &str = "registry-1.docker.io";

/// `nginx:1.27`, `ghcr.io/owner/app:v1`, `localhost:5000/x` 등을 나눈다. digest로 고정한 참조
/// (`@sha256:…`), `<none>`, 참조 문법에 맞지 않는 이름은 확인할 것이 없으므로 None.
pub fn parse_ref(reference: &str) -> Option<ImageRef> {
    let reference = reference.trim();
    if reference.is_empty() || reference.contains('@') || reference.contains("<none>") {
        return None;
    }
    // 태그는 마지막 '/' 뒤의 ':' 뒤(호스트의 포트와 헷갈리지 않게).
    let slash = reference.rfind('/').map_or(0, |i| i + 1);
    let (name, tag) = match reference[slash..].rfind(':') {
        Some(i) => (&reference[..slash + i], &reference[slash + i + 1..]),
        None => (reference, "latest"),
    };
    // 첫 칸에 '.'이나 ':'가 있거나, localhost거나, 대문자가 있으면 레지스트리 주소다(Docker 규칙).
    let (registry, path) = match name.split_once('/') {
        Some((first, rest))
            if first.contains('.')
                || first.contains(':')
                || first == "localhost"
                || first.chars().any(|c| c.is_ascii_uppercase()) =>
        {
            (first.to_ascii_lowercase(), rest.to_string())
        }
        _ => (String::new(), name.to_string()),
    };
    // 주소에 넣기 전에 문법을 본다(저장소: 소문자·숫자·._-/, 태그: 128자까지).
    // 칸마다 영숫자로 시작하고 끝난다(`..` 같은 칸으로 주소가 바뀌지 않게).
    let path_ok = !path.is_empty()
        && path.split('/').all(|seg| {
            let alnum = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
            seg.starts_with(alnum)
                && seg.ends_with(alnum)
                && seg.chars().all(|c| alnum(c) || "._-".contains(c))
        });
    let tag_ok = !tag.is_empty()
        && tag.len() <= 128
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let host_ok = registry
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c));
    if !(path_ok && tag_ok && host_ok) {
        return None;
    }
    let hub = registry.is_empty() || registry == "docker.io" || registry == "index.docker.io";
    Some(if hub {
        let repository = if path.contains('/') {
            path
        } else {
            format!("library/{path}")
        };
        ImageRef {
            registry: DOCKER_HUB.into(),
            repository,
            tag: tag.into(),
        }
    } else {
        ImageRef {
            registry,
            repository: path,
            tag: tag.into(),
        }
    })
}

/// `inspect` 결과(JSON, 배열 또는 객체)의 `RepoDigests`.
pub fn repo_digests(inspect_json: &str) -> Vec<String> {
    let value: serde_json::Value = serde_json::from_str(inspect_json).unwrap_or_default();
    let item = match &value {
        serde_json::Value::Array(items) => items.first().cloned().unwrap_or_default(),
        other => other.clone(),
    };
    item.get("RepoDigests")
        .and_then(|d| d.as_array())
        .map(|d| {
            d.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// 확인 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    /// 레지스트리의 태그와 같다.
    UpToDate,
    /// 레지스트리의 태그가 다른 내용을 가리킨다. 여러 플랫폼 이미지면 이 PC용 내용은 같을 수도 있다.
    NewVersion {
        remote: String,
    },
    /// 이 이름으로 받아 온 기록(digest)이 없다: 이 컴퓨터에서 빌드·불러왔거나 이름만 붙인 이미지.
    NotFromRegistry,
    /// digest로 고정했거나 이름이 없는(또는 이름 문법에 맞지 않는) 이미지.
    NotCheckable,
    /// 로그인이 필요한 레지스트리.
    NeedsLogin,
    /// 레지스트리에 그 태그가 없다.
    TagGone,
    Failed(String),
}

const MANIFEST_ACCEPT: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.docker.distribution.manifest.v2+json, application/vnd.oci.image.manifest.v1+json";

/// 저장소별 익명 토큰. 여러 이미지를 차례로 확인할 때 다시 받지 않는다.
pub type TokenCache = HashMap<(String, String), String>;

/// 이미지 하나를 확인한다(블로킹). `repo_digests`는 `inspect`의 `RepoDigests`.
pub fn check(http: &dyn Http, reference: &str, repo_digests: &[String]) -> UpdateCheck {
    check_cached(http, reference, repo_digests, &mut TokenCache::new())
}

/// [`check`]와 같고, 받은 토큰을 `tokens`에 두고 다시 쓴다.
pub fn check_cached(
    http: &dyn Http,
    reference: &str,
    repo_digests: &[String],
    tokens: &mut TokenCache,
) -> UpdateCheck {
    let Some(image) = parse_ref(reference) else {
        return UpdateCheck::NotCheckable;
    };
    // RepoDigests의 이름(`alpine`, `docker.io/library/alpine` 등)도 같은 규칙으로 풀어 견준다.
    let local: Vec<&str> = repo_digests
        .iter()
        .filter_map(|d| d.split_once('@'))
        .filter(|(name, _)| {
            parse_ref(&format!("{name}:latest"))
                .is_some_and(|r| r.registry == image.registry && r.repository == image.repository)
        })
        .map(|(_, digest)| digest)
        .collect();
    if local.is_empty() {
        return UpdateCheck::NotFromRegistry;
    }
    match remote_digest(http, &image, tokens) {
        Ok(Some(remote)) if local.contains(&remote.as_str()) => UpdateCheck::UpToDate,
        Ok(Some(remote)) => UpdateCheck::NewVersion { remote },
        Ok(None) => UpdateCheck::TagGone,
        Err(RemoteError::NeedsLogin) => UpdateCheck::NeedsLogin,
        Err(RemoteError::Other(message)) => UpdateCheck::Failed(message),
    }
}

enum RemoteError {
    NeedsLogin,
    Other(String),
}

/// 태그가 가리키는 digest. 태그가 없으면 None.
fn remote_digest(
    http: &dyn Http,
    image: &ImageRef,
    tokens: &mut TokenCache,
) -> Result<Option<String>, RemoteError> {
    let url = format!(
        "https://{}/v2/{}/manifests/{}",
        image.registry, image.repository, image.tag
    );
    let head = |token: Option<&str>| {
        let auth = token.map(|t| format!("Bearer {t}"));
        let mut headers = vec![("Accept", MANIFEST_ACCEPT)];
        if let Some(auth) = auth.as_deref() {
            headers.push(("Authorization", auth));
        }
        http.request("HEAD", &url, &headers)
            .map_err(RemoteError::Other)
    };
    let key = (image.registry.clone(), image.repository.clone());
    let mut response = head(tokens.get(&key).map(String::as_str))?;
    if response.status == 401 {
        // 익명 토큰을 받아 다시 묻는다(WWW-Authenticate: Bearer realm=…,service=…,scope=…).
        // 같은 머리글이 여럿이면 줄바꿈으로 이어 온다. Bearer 것을 고른다.
        let challenge = response
            .headers
            .get("www-authenticate")
            .and_then(|all| {
                all.lines()
                    .find(|l| l.trim().to_ascii_lowercase().starts_with("bearer"))
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let token = anonymous_token(http, &challenge, image)?;
        tokens.insert(key, token.clone());
        response = head(Some(&token))?;
    }
    match response.status {
        200 => response
            .headers
            .get("docker-content-digest")
            .map(|d| Some(d.trim().to_string()))
            .ok_or_else(|| {
                RemoteError::Other(crate::tr!(
                    "레지스트리가 digest를 알려 주지 않았습니다.",
                    "The registry didn't return a digest."
                ))
            }),
        404 => Ok(None),
        401 | 403 => Err(RemoteError::NeedsLogin),
        // 다른 곳으로 보내면 따라가지 않는다(토큰이 다른 호스트로 가지 않게).
        300..=399 => Err(RemoteError::Other(crate::tr!(
            "레지스트리가 다른 주소로 보내 확인하지 않았습니다.",
            "The registry redirected elsewhere, so it wasn't checked."
        ))),
        429 => Err(RemoteError::Other(crate::tr!(
            "레지스트리 요청 횟수 제한에 걸렸습니다. 잠시 뒤에 다시 해 보세요.",
            "The registry's rate limit was reached. Try again later."
        ))),
        status => Err(RemoteError::Other(crate::tr!(
            "레지스트리가 {status}로 답했습니다.",
            "The registry answered with {status}."
        ))),
    }
}

/// 호스트의 마지막 두 칸(`auth.docker.io` → `docker.io`).
fn base_domain(host: &str) -> String {
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let parts: Vec<&str> = host.rsplitn(3, '.').collect();
    match parts.as_slice() {
        [tld, name, ..] => format!("{name}.{tld}"),
        _ => host,
    }
}

/// `Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="…"`에서
/// 익명 토큰을 받는다. 토큰 주소는 https이고 레지스트리와 같은 도메인일 때만 묻는다(레지스트리가
/// 앱을 아무 주소로나 보내지 못하게).
fn anonymous_token(
    http: &dyn Http,
    challenge: &str,
    image: &ImageRef,
) -> Result<String, RemoteError> {
    let params = parse_challenge(challenge);
    let realm = params.get("realm").cloned().unwrap_or_default();
    let Some(rest) = realm.strip_prefix("https://") else {
        return Err(RemoteError::NeedsLogin);
    };
    let realm_host = rest.split(['/', '?']).next().unwrap_or_default();
    if realm_host.is_empty() || base_domain(realm_host) != base_domain(&image.registry) {
        return Err(RemoteError::NeedsLogin);
    }
    let scope = params
        .get("scope")
        .cloned()
        .unwrap_or_else(|| format!("repository:{}:pull", image.repository));
    let mut url = realm.clone();
    url.push(if realm.contains('?') { '&' } else { '?' });
    if let Some(service) = params.get("service").filter(|s| !s.is_empty()) {
        url.push_str(&format!("service={}&", url_encode(service)));
    }
    url.push_str(&format!("scope={}", url_encode(&scope)));
    let response = http.request("GET", &url, &[]).map_err(RemoteError::Other)?;
    if response.status == 401 || response.status == 403 {
        return Err(RemoteError::NeedsLogin);
    }
    if response.status != 200 {
        return Err(RemoteError::Other(crate::tr!(
            "토큰을 받지 못했습니다({}).",
            "Couldn't get a token ({}).",
            response.status
        )));
    }
    let value: serde_json::Value =
        serde_json::from_str(&response.body).map_err(|e| RemoteError::Other(e.to_string()))?;
    value
        .get("token")
        .or_else(|| value.get("access_token"))
        .and_then(|t| t.as_str())
        .map(str::to_string)
        .ok_or(RemoteError::NeedsLogin)
}

fn parse_challenge(challenge: &str) -> HashMap<String, String> {
    let challenge = challenge.trim();
    let rest = if challenge.len() >= 6 && challenge[..6].eq_ignore_ascii_case("bearer") {
        &challenge[6..]
    } else {
        ""
    };
    let mut out = HashMap::new();
    let mut chars = rest.trim().chars().peekable();
    loop {
        let key: String = chars.by_ref().take_while(|c| *c != '=').collect();
        let key = key.trim().trim_start_matches(',').trim().to_lowercase();
        if key.is_empty() {
            break;
        }
        let mut value = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            while let Some(c) = chars.next() {
                match c {
                    // 따옴표 안의 \" 는 글자 그대로.
                    '\\' => {
                        if let Some(next) = chars.next() {
                            value.push(next);
                        }
                    }
                    '"' => break,
                    _ => value.push(c),
                }
            }
            // 따옴표 뒤의 쉼표까지 넘긴다.
            while matches!(chars.peek(), Some(c) if *c != ',') {
                chars.next();
            }
            chars.next();
        } else {
            value = chars.by_ref().take_while(|c| *c != ',').collect();
        }
        out.insert(key, value.trim().to_string());
    }
    out
}
fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn references_are_split_like_docker() {
        let r = parse_ref("nginx:1.27").unwrap();
        assert_eq!(
            (r.registry.as_str(), r.repository.as_str(), r.tag.as_str()),
            (DOCKER_HUB, "library/nginx", "1.27")
        );
        let r = parse_ref("bitnami/redis").unwrap();
        assert_eq!(
            (r.repository.as_str(), r.tag.as_str()),
            ("bitnami/redis", "latest")
        );
        let r = parse_ref("ghcr.io/owner/app:v1").unwrap();
        assert_eq!(
            (r.registry.as_str(), r.repository.as_str()),
            ("ghcr.io", "owner/app")
        );
        let r = parse_ref("localhost:5000/x").unwrap();
        assert_eq!(
            (r.registry.as_str(), r.tag.as_str()),
            ("localhost:5000", "latest")
        );
        // docker.io/library/x 와 x 는 같은 저장소다.
        assert_eq!(
            parse_ref("docker.io/library/alpine:3.20"),
            parse_ref("alpine:3.20")
        );
        assert_eq!(parse_ref("index.docker.io/nginx"), parse_ref("nginx"));
        // 대문자가 있는 첫 칸은 호스트(소문자로).
        assert_eq!(parse_ref("MyHost/app:1").unwrap().registry, "myhost");
        assert!(parse_ref("alpine@sha256:abc").is_none());
        assert!(parse_ref("<none>:<none>").is_none());
        // 문법에 맞지 않는 이름은 주소에 넣지 않는다.
        assert!(parse_ref("Upper/Case/App").is_none());
        assert!(parse_ref("app:bad tag").is_none());
        assert!(parse_ref("app/../../x").is_none());
        assert!(parse_ref("app//x").is_none());
    }
    #[test]
    fn challenges_are_parsed() {
        let p = parse_challenge(
            r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="repository:library/alpine:pull""#,
        );
        assert_eq!(p["realm"], "https://auth.docker.io/token");
        assert_eq!(p["service"], "registry.docker.io");
        assert_eq!(p["scope"], "repository:library/alpine:pull");
    }

    /// 정해 둔 응답을 차례로 돌려주고 받은 요청을 기록한다.
    struct Fake {
        responses: Mutex<Vec<HttpResponse>>,
        requests: Mutex<Vec<String>>,
    }

    impl Http for Fake {
        fn request(
            &self,
            method: &str,
            url: &str,
            headers: &[(&str, &str)],
        ) -> Result<HttpResponse, String> {
            let auth = headers.iter().any(|(k, _)| *k == "Authorization");
            self.requests.lock().unwrap().push(format!(
                "{method} {url}{}",
                if auth { " +auth" } else { "" }
            ));
            Ok(self.responses.lock().unwrap().remove(0))
        }
    }

    fn response(status: u16, headers: &[(&str, &str)], body: &str) -> HttpResponse {
        HttpResponse {
            status,
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: body.into(),
        }
    }

    const LOCAL: &str = "alpine@sha256:d9e8";

    #[test]
    fn anonymous_token_then_digest_comparison() {
        // 실제 Docker Hub 흐름: 401 → 익명 토큰 → HEAD 200.
        let fake = Fake {
            responses: Mutex::new(vec![
                response(
                    401,
                    &[(
                        "www-authenticate",
                        r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="repository:library/alpine:pull""#,
                    )],
                    "",
                ),
                response(200, &[], r#"{"token":"t0k"}"#),
                response(200, &[("docker-content-digest", "sha256:d9e8")], ""),
            ]),
            requests: Mutex::new(Vec::new()),
        };
        assert_eq!(
            check(&fake, "alpine:3.20", &[LOCAL.into()]),
            UpdateCheck::UpToDate
        );
        let requests = fake.requests.lock().unwrap().clone();
        assert_eq!(
            requests,
            [
                "HEAD https://registry-1.docker.io/v2/library/alpine/manifests/3.20",
                "GET https://auth.docker.io/token?service=registry.docker.io&scope=repository%3Alibrary%2Falpine%3Apull",
                "HEAD https://registry-1.docker.io/v2/library/alpine/manifests/3.20 +auth",
            ]
        );
    }

    #[test]
    fn other_outcomes() {
        let run = |responses: Vec<HttpResponse>, digests: &[&str]| {
            let fake = Fake {
                responses: Mutex::new(responses),
                requests: Mutex::new(Vec::new()),
            };
            let digests: Vec<String> = digests.iter().map(|d| d.to_string()).collect();
            check(&fake, "alpine:3.20", &digests)
        };
        assert_eq!(
            run(
                vec![response(
                    200,
                    &[("docker-content-digest", "sha256:new")],
                    ""
                )],
                &[LOCAL]
            ),
            UpdateCheck::NewVersion {
                remote: "sha256:new".into()
            }
        );
        assert_eq!(
            run(vec![response(404, &[], "")], &[LOCAL]),
            UpdateCheck::TagGone
        );
        assert_eq!(run(vec![], &[]), UpdateCheck::NotFromRegistry);
        // 토큰 주소가 https가 아니거나 토큰을 주지 않으면 로그인이 필요하다고 본다.
        assert_eq!(
            run(
                vec![response(
                    401,
                    &[("www-authenticate", r#"Bearer realm="http://x/token""#)],
                    ""
                )],
                &[LOCAL]
            ),
            UpdateCheck::NeedsLogin
        );
        assert!(matches!(
            run(vec![response(429, &[], "")], &[LOCAL]),
            UpdateCheck::Failed(_)
        ));
    }
    #[test]
    fn docker_io_names_in_repo_digests_match() {
        let fake = Fake {
            responses: Mutex::new(vec![response(
                200,
                &[("docker-content-digest", "sha256:d9e8")],
                "",
            )]),
            requests: Mutex::new(Vec::new()),
        };
        assert_eq!(
            check(
                &fake,
                "docker.io/library/alpine:3.20",
                &["alpine@sha256:d9e8".into()]
            ),
            UpdateCheck::UpToDate
        );
    }

    #[test]
    fn token_urls_respect_query_strings_and_missing_service_and_domains() {
        let challenge = |realm: &str| {
            response(
                401,
                &[(
                    "www-authenticate",
                    &format!("Basic realm=\"x\"\nBearer realm=\"{realm}\""),
                )],
                "",
            )
        };
        // 토큰 주소에 이미 ?가 있고 service가 없다. 같은 머리글이 둘(Basic, Bearer)이면 Bearer.
        let fake = Fake {
            responses: Mutex::new(vec![
                challenge("https://auth.docker.io/token?x=1"),
                response(200, &[], r#"{"access_token":"t"}"#),
                response(200, &[("docker-content-digest", "sha256:d9e8")], ""),
            ]),
            requests: Mutex::new(Vec::new()),
        };
        assert_eq!(
            check(&fake, "alpine:3.20", &[LOCAL.into()]),
            UpdateCheck::UpToDate
        );
        assert_eq!(
            fake.requests.lock().unwrap()[1],
            "GET https://auth.docker.io/token?x=1&scope=repository%3Alibrary%2Falpine%3Apull"
        );
        // 다른 도메인의 토큰 주소로는 묻지 않는다.
        let fake = Fake {
            responses: Mutex::new(vec![challenge("https://intranet.example.com/token")]),
            requests: Mutex::new(Vec::new()),
        };
        assert_eq!(
            check(&fake, "alpine:3.20", &[LOCAL.into()]),
            UpdateCheck::NeedsLogin
        );
        assert_eq!(fake.requests.lock().unwrap().len(), 1);
        // 리디렉션은 따라가지 않는다. digest 없는 200은 실패.
        let fake = Fake {
            responses: Mutex::new(vec![response(307, &[], "")]),
            requests: Mutex::new(Vec::new()),
        };
        assert!(matches!(
            check(&fake, "alpine:3.20", &[LOCAL.into()]),
            UpdateCheck::Failed(_)
        ));
        let fake = Fake {
            responses: Mutex::new(vec![response(200, &[], "")]),
            requests: Mutex::new(Vec::new()),
        };
        assert!(matches!(
            check(&fake, "alpine:3.20", &[LOCAL.into()]),
            UpdateCheck::Failed(_)
        ));
    }

    #[test]
    fn tokens_are_reused_for_the_same_repository() {
        let fake = Fake {
            responses: Mutex::new(vec![
                response(
                    401,
                    &[(
                        "www-authenticate",
                        r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io""#,
                    )],
                    "",
                ),
                response(200, &[], r#"{"token":"t"}"#),
                response(200, &[("docker-content-digest", "sha256:d9e8")], ""),
                response(200, &[("docker-content-digest", "sha256:d9e8")], ""),
            ]),
            requests: Mutex::new(Vec::new()),
        };
        let mut tokens = TokenCache::new();
        for _ in 0..2 {
            assert_eq!(
                check_cached(&fake, "alpine:3.20", &[LOCAL.into()], &mut tokens),
                UpdateCheck::UpToDate
            );
        }
        assert_eq!(
            fake.requests.lock().unwrap().len(),
            4,
            "두 번째는 토큰을 다시 받지 않는다"
        );
    }
}

#[cfg(test)]
mod live_tests {
    /// 실제 Docker Hub에 묻는다(네트워크 필요, 받기는 하지 않음). 수동으로만 돌린다.
    #[test]
    #[ignore = "실제 레지스트리에 묻는다"]
    fn docker_hub_answers_through_winhttp() {
        let result = super::check(
            &crate::http::WinHttp,
            "alpine:3.20",
            &[
                "alpine@sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc"
                    .into(),
            ],
        );
        println!("{result:?}");
        assert!(matches!(
            result,
            super::UpdateCheck::UpToDate | super::UpdateCheck::NewVersion { .. }
        ));
    }
}
