//! wslc에 없는 명령을 세션 안의 Docker로 한다(`wslc system session run docker …`).
//!
//! wslc 3.0.5의 세션 VM에서는 dockerd가 돌고, wslc의 컨테이너는 그 Docker의 컨테이너다
//! (2026-11-20 확인). 그래서 일시 중지, 프로세스 목록, 바뀐 파일, 이미지로 만들기, 이미지 기록,
//! 자원 제한 바꾸기를 Docker 명령으로 할 수 있고, wslc도 결과를 그대로 본다.
//!
//! 문서에 없는 내부 구조라 다음 wslc에서 바뀔 수 있다. 그래서
//! - 허용한 명령만 실행한다([`allowed`]). 이름 바꾸기(`rename`)처럼 wslc가 따라가지 못하는 것은
//!   넣지 않는다(wslc 목록에 옛 이름이 남는다).
//! - Docker가 없으면 [`explain`]이 그렇다고 알린다.

use crate::i18n::tr;
use crate::run_spec::FormError;
use crate::{check_object_id, Error, Result};

/// 허용한 Docker 명령인가. 아래 `*_args`가 만드는 꼴과 정확히 같아야 한다(중간에 다른 옵션이
/// 끼지 못하게). 대상 컨테이너는 [`check_object_id`], 이미지는 옵션처럼 보이지 않는 한 낱말.
///
/// `wslc system session run`은 인자를 셸 없이 그대로 넘긴다(`;`, `$()`도 글자로, 2026-11-20 확인).
pub fn allowed(args: &[String]) -> bool {
    let id = |s: &String| check_object_id(s).is_ok();
    let image =
        |s: &String| !s.is_empty() && !s.starts_with('-') && !s.chars().any(char::is_whitespace);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["pause" | "unpause" | "top" | "diff", _] => id(&args[1]),
        ["commit", _, _] => id(&args[1]) && image(&args[2]),
        ["commit", "--message", _, _, _] => id(&args[3]) && image(&args[4]),
        ["history", "--no-trunc", "--format", format, _] => {
            *format == HISTORY_FORMAT && image(&args[4])
        }
        ["update", rest @ ..] => {
            let Some((target, flags)) = rest.split_last() else {
                return false;
            };
            let ok_flags = match flags {
                ["--memory", m, "--memory-swap", "-1"] => image(&m.to_string()),
                ["--cpus", c] => image(&c.to_string()),
                ["--memory", m, "--memory-swap", "-1", "--cpus", c] => {
                    image(&m.to_string()) && image(&c.to_string())
                }
                _ => false,
            };
            ok_flags && check_object_id(target).is_ok()
        }
        _ => false,
    }
}

const HISTORY_FORMAT: &str = "{{.CreatedSince}}\t{{.Size}}\t{{.CreatedBy}}";

pub fn pause_args(id: &str) -> Vec<String> {
    vec!["pause".into(), id.into()]
}

pub fn unpause_args(id: &str) -> Vec<String> {
    vec!["unpause".into(), id.into()]
}

pub fn top_args(id: &str) -> Vec<String> {
    vec!["top".into(), id.into()]
}

pub fn diff_args(id: &str) -> Vec<String> {
    vec!["diff".into(), id.into()]
}

/// 이미지 기록: 만든 때, 크기, 명령(탭으로 나눔).
pub fn history_args(image: &str) -> Vec<String> {
    vec![
        "history".into(),
        "--no-trunc".into(),
        "--format".into(),
        HISTORY_FORMAT.into(),
        image.into(),
    ]
}

/// 컨테이너를 이미지로 만든다. 만드는 동안 컨테이너를 잠깐 멈춘다(Docker 기본).
pub fn commit_args(id: &str, reference: &str, message: &str) -> Vec<String> {
    let mut args = vec!["commit".to_string()];
    let message = message.trim();
    if !message.is_empty() {
        args.extend(["--message".to_string(), message.to_string()]);
    }
    args.extend([id.to_string(), reference.to_string()]);
    args
}

/// 실행 중에 메모리·CPU 제한을 바꾼다. 비우면 그대로. 세션 커널이 스왑 제한을 지원하지 않아
/// `--memory-swap -1`(스왑 제한 없음)을 함께 준다(아니면 기존 스왑 제한보다 크게 못 바꾼다).
pub fn update_args(id: &str, memory: Option<&str>, cpus: Option<&str>) -> Vec<String> {
    let mut args = vec!["update".to_string()];
    if let Some(m) = memory {
        args.extend([
            "--memory".to_string(),
            m.to_string(),
            "--memory-swap".to_string(),
            "-1".to_string(),
        ]);
    }
    if let Some(c) = cpus {
        args.extend(["--cpus".to_string(), c.to_string()]);
    }
    args.push(id.to_string());
    args
}

/// 메모리·CPU 칸을 검사한다(실행 양식과 같은 규칙).
pub fn check_limits(
    memory: &str,
    cpus: &str,
) -> std::result::Result<(Option<String>, Option<String>), FormError> {
    let form = crate::AdvancedForm {
        memory: memory.into(),
        cpus: cpus.into(),
        ..Default::default()
    };
    let a = form.validate()?;
    if a.memory.is_none() && a.cpus.is_none() {
        return Err(FormError {
            field: tr("제한", "Limits"),
            message: tr(
                "메모리나 CPU 중 하나는 적어 주세요.",
                "Enter a memory or CPU limit.",
            )
            .into(),
        });
    }
    Ok((a.memory, a.cpus))
}

/// 바뀐 파일 하나(`docker diff`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Changed,
    Deleted,
}

impl ChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            ChangeKind::Added => tr("추가", "Added"),
            ChangeKind::Changed => tr("변경", "Changed"),
            ChangeKind::Deleted => tr("삭제", "Deleted"),
        }
    }
}

/// `docker top` 출력(공백으로 맞춘 열)을 머리글과 행으로 나눈다. 마지막 열(`CMD`)은 공백이
/// 든 명령이므로 앞 열들을 떼고 남은 것을 통째로 둔다. 머리글이 없으면 `None`.
pub fn parse_top(text: &str) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Vec<String> = lines
        .next()?
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if header.is_empty() {
        return None;
    }
    let rows = lines
        .map(|line| {
            let mut row = Vec::with_capacity(header.len());
            let mut rest = line.trim();
            while row.len() + 1 < header.len() && !rest.is_empty() {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                row.push(rest[..end].to_string());
                rest = rest[end..].trim_start();
            }
            if !rest.is_empty() {
                row.push(rest.to_string());
            }
            row
        })
        .collect();
    Some((header, rows))
}

/// `A /tmp/x` 줄들을 읽는다. 모르는 줄은 건너뛴다.
pub fn parse_diff(text: &str) -> Vec<Change> {
    text.lines()
        .filter_map(|line| {
            let (kind, path) = line.trim().split_once(' ')?;
            let kind = match kind {
                "A" => ChangeKind::Added,
                "C" => ChangeKind::Changed,
                "D" => ChangeKind::Deleted,
                _ => return None,
            };
            Some(Change {
                kind,
                path: path.trim().to_string(),
            })
        })
        .collect()
}

/// 이미지 기록 한 줄.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub created: String,
    pub size: String,
    pub command: String,
}

pub fn parse_history(text: &str) -> Vec<HistoryRow> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            Some(HistoryRow {
                created: parts.next()?.trim().to_string(),
                size: parts.next()?.trim().to_string(),
                command: parts.next().unwrap_or_default().trim().to_string(),
            })
        })
        .filter(|r| !r.created.is_empty())
        .collect()
}

/// 세션에 Docker가 없을 때(명령을 못 찾음)의 오류를 알기 쉽게 바꾼다.
pub fn explain(error: Error) -> Error {
    let text = error.to_string();
    if text.contains("Errno = 2") || text.contains("not found") && text.contains("docker") {
        return Error::Cli {
            code: None,
            message: tr(
                "이 wslc 세션에는 Docker가 없어 이 기능을 쓸 수 없습니다(wslc 3.0.5의 세션에는 있습니다).",
                "This wslc session has no Docker, so this feature isn't available (wslc 3.0.5 sessions have it).",
            )
            .into(),
        };
    }
    error
}

/// `wslc system session run docker …` 인자.
pub fn wslc_args(args: &[String]) -> Result<Vec<String>> {
    if !allowed(args) {
        return Err(Error::Cli {
            code: None,
            message: crate::tr!(
                "세션 Docker로 쓸 수 없는 명령입니다: {}",
                "Not allowed through the session's Docker: {}",
                args.first().map(String::as_str).unwrap_or_default()
            ),
        });
    }
    let mut out: Vec<String> = ["system", "session", "run", "docker"]
        .into_iter()
        .map(String::from)
        .collect();
    out.extend(args.iter().cloned());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_keeps_the_whole_command_in_the_last_column() {
        let text = "UID                 PID                 PPID                C                   STIME               TTY                 TIME                CMD
root                550                 525                 0                   04:57               ?                   00:00:00            nginx: master process nginx -g daemon off;
101                 599                 550                 0                   04:57               ?                   00:00:00            nginx: worker process
";
        let (header, rows) = parse_top(text).unwrap();
        assert_eq!(header.len(), 8);
        assert_eq!(header[7], "CMD");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1], "550");
        assert_eq!(rows[0][7], "nginx: master process nginx -g daemon off;");
        assert_eq!(rows[1][7], "nginx: worker process");
        assert!(parse_top("").is_none());
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn only_listed_commands_run() {
        assert!(allowed(&pause_args("web")));
        assert!(allowed(&top_args("web")));
        assert!(allowed(&commit_args("web", "me/web:1", "snapshot")));
        assert!(allowed(&update_args("web", Some("1g"), None)));
        assert!(allowed(&history_args("nginx:1.27")));
        assert!(!allowed(&s(&["rename", "web", "x"])));
        assert!(!allowed(&s(&["rm", "-f", "web"])));
        assert!(!allowed(&s(&["pause", "-x"])));
        assert!(!allowed(&s(&["commit", "web", "--help"])));
        assert!(!allowed(&s(&[
            "commit", "--change", "CMD x", "web", "me/web:1"
        ])));
        assert!(!allowed(&s(&["commit", "-x", "me/web:1"])));
        assert!(!allowed(&s(&["update", "--restart", "always", "web"])));
        assert!(!allowed(&s(&["history", "--format", "x", "nginx"])));
        assert!(!allowed(&s(&["version"])));
        assert!(!allowed(&[]));
        assert_eq!(
            wslc_args(&pause_args("web")).unwrap(),
            ["system", "session", "run", "docker", "pause", "web"]
        );
        assert!(wslc_args(&s(&["rename", "a", "b"])).is_err());
    }

    #[test]
    fn builds_update_and_commit_args() {
        assert_eq!(
            update_args("web", Some("1g"), Some("2")),
            s(&[
                "update",
                "--memory",
                "1g",
                "--memory-swap",
                "-1",
                "--cpus",
                "2",
                "web"
            ])
        );
        assert_eq!(
            commit_args("web", "me/web:1", " "),
            s(&["commit", "web", "me/web:1"])
        );
        assert!(check_limits("", "").is_err());
        assert!(check_limits("lots", "").is_err());
        assert_eq!(
            check_limits("512M", "").unwrap(),
            (Some("512m".into()), None)
        );
    }

    #[test]
    fn parses_diff_and_history() {
        let diff = parse_diff("C /tmp\nA /tmp/x\nD /etc/old\n?? junk\n");
        assert_eq!(diff.len(), 3);
        assert_eq!(diff[1].kind, ChangeKind::Added);
        assert_eq!(diff[1].path, "/tmp/x");
        let history = parse_history(
            "2 weeks ago\t0B\tCMD [\"/bin/sh\"]\n2 weeks ago\t7.81MB\tADD alpine.tar.gz / # buildkit\n",
        );
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].size, "7.81MB");
        assert!(history[1].command.starts_with("ADD"));
    }

    #[test]
    fn missing_docker_is_explained() {
        let err = explain(Error::Cli {
            code: Some(1),
            message: "docker 명령 실행에 실패했습니다. Errno = 2".into(),
        });
        assert!(err.to_string().contains("Docker"));
    }
}
