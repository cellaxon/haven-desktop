//! 아주 작은 HTTPS 클라이언트: Windows의 WinHTTP를 쓴다. 이미지 새 버전 확인(레지스트리 조회)에만
//! 쓴다. 따로 crate를 넣지 않고, Windows의 프록시 설정과 인증서 저장소를 그대로 따른다.

use std::collections::HashMap;

use crate::registry::{Http, HttpResponse};

/// 받는 본문의 한도(토큰 JSON 정도만 읽는다).
const MAX_BODY: usize = 1024 * 1024;
/// 이름 찾기·연결 한도와 주고받기 한도(밀리초). 응답 없는 레지스트리 하나가 목록 전체를 오래
/// 붙잡지 않게 짧게 둔다.
const CONNECT_TIMEOUT_MS: i32 = 5_000;
const TIMEOUT_MS: i32 = 10_000;

/// WinHTTP로 보내는 [`Http`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WinHttp;

/// `https://host[:port]/path?query`를 나눈다. https만 받는다.
fn split_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url.strip_prefix("https://").ok_or_else(|| {
        crate::tr!(
            "https 주소만 씁니다: {url}",
            "Only https addresses are used: {url}"
        )
    })?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .map_err(|_| crate::tr!("포트가 잘못되었습니다: {url}", "Invalid port: {url}"))?,
        ),
        None => (authority, 443),
    };
    if host.is_empty() {
        return Err(crate::tr!("호스트가 없습니다: {url}", "No host: {url}"));
    }
    Ok((host.to_string(), port, path.to_string()))
}

/// 원시 머리글(`HTTP/1.1 200 OK\r\nName: value\r\n…`)을 이름(소문자)→값으로. 같은 이름이
/// 여럿이면(WWW-Authenticate 등) 줄바꿈으로 잇는다.
fn parse_headers(raw: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for (k, v) in raw.lines().skip(1).filter_map(|line| line.split_once(':')) {
        let entry = out.entry(k.trim().to_lowercase()).or_default();
        if !entry.is_empty() {
            entry.push('\n');
        }
        entry.push_str(v.trim());
    }
    out
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// 닫기를 잊지 않게 감싼 핸들.
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    /// 흔한 오류는 쉬운 말로, 나머지는 Windows 문구로.
    fn last_error(what: &str) -> String {
        let err = std::io::Error::last_os_error();
        match err.raw_os_error().map(|c| c as u32) {
            Some(ERROR_WINHTTP_TIMEOUT) => crate::tr!(
                "레지스트리가 제때 답하지 않았습니다.",
                "The registry didn't answer in time."
            ),
            Some(ERROR_WINHTTP_NAME_NOT_RESOLVED) => crate::tr!(
                "레지스트리 주소를 찾지 못했습니다(인터넷 연결이나 이름을 확인하세요).",
                "Couldn't find the registry (check the network or the name)."
            ),
            Some(ERROR_WINHTTP_CANNOT_CONNECT) => crate::tr!(
                "레지스트리에 연결하지 못했습니다.",
                "Couldn't connect to the registry."
            ),
            Some(ERROR_WINHTTP_SECURE_FAILURE) => crate::tr!(
                "레지스트리의 인증서를 믿을 수 없습니다.",
                "The registry's certificate isn't trusted."
            ),
            _ => format!("{what}: {err}"),
        }
    }

    pub fn request(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<HttpResponse, String> {
        let (host, port, path) = split_url(url)?;
        let agent = wide(concat!("HavenDesktop/", env!("CARGO_PKG_VERSION")));
        unsafe {
            let session = Handle(WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            ));
            if session.0.is_null() {
                return Err(last_error("WinHttpOpen"));
            }
            WinHttpSetTimeouts(
                session.0,
                CONNECT_TIMEOUT_MS,
                CONNECT_TIMEOUT_MS,
                TIMEOUT_MS,
                TIMEOUT_MS,
            );
            let host_w = wide(&host);
            let connect = Handle(WinHttpConnect(session.0, host_w.as_ptr(), port, 0));
            if connect.0.is_null() {
                return Err(last_error("WinHttpConnect"));
            }
            let verb = wide(method);
            let path_w = wide(&path);
            let request = Handle(WinHttpOpenRequest(
                connect.0,
                verb.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ));
            if request.0.is_null() {
                return Err(last_error("WinHttpOpenRequest"));
            }
            // 다른 주소로 보내도 따라가지 않는다. 따라가면 붙인 토큰(Authorization)이 다른
            // 호스트로 갈 수 있다. 3xx는 부르는 쪽이 실패로 다룬다.
            let disable: u32 = WINHTTP_DISABLE_REDIRECTS;
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                &disable as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let header_text: String = headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}\r\n"))
                .collect();
            let header_w = wide(&header_text);
            let (header_ptr, header_len) = if header_text.is_empty() {
                (std::ptr::null(), 0)
            } else {
                (header_w.as_ptr(), u32::MAX)
            };
            if WinHttpSendRequest(request.0, header_ptr, header_len, std::ptr::null(), 0, 0, 0) == 0
            {
                return Err(last_error("WinHttpSendRequest"));
            }
            if WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0 {
                return Err(last_error("WinHttpReceiveResponse"));
            }
            let mut status: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                &mut status as *mut u32 as *mut c_void,
                &mut size,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(last_error("WinHttpQueryHeaders"));
            }
            // 머리글 전체: 먼저 크기를 묻고 받는다.
            let mut len: u32 = 0;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut len,
                std::ptr::null_mut(),
            );
            let mut buf = vec![0u16; (len as usize / 2) + 1];
            let mut headers_map = HashMap::new();
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                buf.as_mut_ptr() as *mut c_void,
                &mut len,
                std::ptr::null_mut(),
            ) != 0
            {
                // API가 알려 준 길이(바이트)만큼. 버퍼보다 길다고 하면 버퍼까지만 읽는다.
                let raw = String::from_utf16_lossy(buf.get(..len as usize / 2).unwrap_or(&buf));
                headers_map = parse_headers(&raw);
            }
            let mut body = Vec::new();
            if method != "HEAD" {
                loop {
                    let mut available: u32 = 0;
                    if WinHttpQueryDataAvailable(request.0, &mut available) == 0 || available == 0 {
                        break;
                    }
                    if body.len() + available as usize > MAX_BODY {
                        return Err(crate::tr!(
                            "응답이 너무 큽니다.",
                            "The response is too large."
                        ));
                    }
                    let mut chunk = vec![0u8; available as usize];
                    let mut read: u32 = 0;
                    if WinHttpReadData(
                        request.0,
                        chunk.as_mut_ptr() as *mut c_void,
                        available,
                        &mut read,
                    ) == 0
                        || read == 0
                    {
                        break;
                    }
                    body.extend_from_slice(chunk.get(..read as usize).unwrap_or(&chunk));
                }
            }
            Ok(HttpResponse {
                status: status as u16,
                headers: headers_map,
                body: String::from_utf8_lossy(&body).into_owned(),
            })
        }
    }
}

impl Http for WinHttp {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<HttpResponse, String> {
        #[cfg(windows)]
        {
            imp::request(method, url, headers)
        }
        #[cfg(not(windows))]
        {
            let _ = (method, url, headers);
            Err("Windows에서만 됩니다.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_headers_are_split() {
        assert_eq!(
            split_url("https://auth.docker.io/token?service=x").unwrap(),
            ("auth.docker.io".into(), 443, "/token?service=x".into())
        );
        assert_eq!(
            split_url("https://localhost:5000/v2/").unwrap(),
            ("localhost".into(), 5000, "/v2/".into())
        );
        assert!(split_url("http://plain/x").is_err());
        let h = parse_headers(
            "HTTP/1.1 200 OK\r\nDocker-Content-Digest: sha256:abc\r\nContent-Type: x\r\n\r\n",
        );
        assert_eq!(h["docker-content-digest"], "sha256:abc");
    }
}
