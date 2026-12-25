//! wslc·Docker CLI가 영어로 주는 상대 시각 문구(`Up 3 hours`, `Exited (0) 2 days ago`,
//! `2 weeks ago`)를 화면 언어로. 모르는 꼴은 그대로 둔다(틀리게 옮기느니 원문이 낫다).

use crate::i18n::{current, Lang};

/// 컨테이너 목록의 `Status`(최근 상태)를 지금 언어로.
pub fn status(text: &str) -> String {
    status_in(current(), text)
}

/// 이미지의 `CreatedSince` 같은 `… ago`를 지금 언어로.
pub fn since(text: &str) -> String {
    since_in(current(), text)
}

pub fn status_in(lang: Lang, text: &str) -> String {
    if lang == Lang::En {
        return text.to_string();
    }
    ko_status(text.trim()).unwrap_or_else(|| text.to_string())
}

pub fn since_in(lang: Lang, text: &str) -> String {
    if lang == Lang::En {
        return text.to_string();
    }
    ko_ago(text.trim()).unwrap_or_else(|| text.to_string())
}

fn ko_status(text: &str) -> Option<String> {
    match text {
        "Created" => return Some("만들어짐".into()),
        "Removal In Progress" => return Some("삭제 중".into()),
        "Dead" => return Some("멈춤(dead)".into()),
        _ => {}
    }
    if let Some(rest) = text.strip_prefix("Up ") {
        // `Up 3 hours (Paused)`, `Up 2 minutes (healthy)`.
        let (dur, note) = match rest.rsplit_once(" (") {
            Some((dur, note)) => (dur, note.strip_suffix(')')?),
            None => (rest, ""),
        };
        let dur = ko_duration(dur)?;
        let note = match note {
            "" => "",
            "Paused" => " · 일시 중지됨",
            "healthy" => " · 정상",
            "unhealthy" => " · 비정상",
            "health: starting" => " · 검사 시작 중",
            _ => return None,
        };
        if dur == "1초 미만" {
            return Some(format!("방금 시작{note}"));
        }
        // 옆의 상태 칸이 '실행 중'이라 되풀이하지 않고 언제 시작했는지만(종료 문구와 짝).
        return Some(format!("{dur} 전 시작{note}"));
    }
    for (prefix, verb) in [("Exited (", "종료"), ("Restarting (", "재시작 중")] {
        if let Some(rest) = text.strip_prefix(prefix) {
            // `Exited (0) 3 hours ago`
            let (code, ago) = rest.split_once(") ")?;
            code.parse::<i64>().ok()?;
            let ago = ko_ago(ago)?;
            return Some(format!("{ago} {verb} (코드 {code})"));
        }
    }
    None
}

/// `3 hours ago` → `3시간 전`.
fn ko_ago(text: &str) -> Option<String> {
    let dur = text.strip_suffix(" ago")?;
    Some(format!("{} 전", ko_duration(dur)?))
}

/// Docker의 go-units HumanDuration 꼴: `Less than a second`, `About a minute`, `About an hour`,
/// `5 seconds`, `3 hours`, `2 weeks`, `4 months`, `1 year`.
fn ko_duration(text: &str) -> Option<String> {
    let fixed = match text.to_ascii_lowercase().as_str() {
        "less than a second" => Some("1초 미만"),
        "about a minute" | "a minute" => Some("약 1분"),
        "about an hour" | "an hour" => Some("약 1시간"),
        _ => None,
    };
    if let Some(fixed) = fixed {
        return Some(fixed.into());
    }
    let (n, unit) = text.split_once(' ')?;
    let n: u64 = n.parse().ok()?;
    let unit = match unit.trim_end_matches('s') {
        "second" => "초",
        "minute" => "분",
        "hour" => "시간",
        "day" => "일",
        "week" => "주",
        "month" => "개월",
        "year" => "년",
        _ => return None,
    };
    Some(format!("{n}{unit}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ko(text: &str) -> String {
        status_in(Lang::Ko, text)
    }

    #[test]
    fn container_statuses_read_in_korean() {
        assert_eq!(ko("Up 3 hours"), "3시간 전 시작");
        assert_eq!(ko("Up About a minute"), "약 1분 전 시작");
        assert_eq!(ko("Up Less than a second"), "방금 시작");
        assert_eq!(ko("Up 2 minutes (Paused)"), "2분 전 시작 · 일시 중지됨");
        assert_eq!(ko("Up 5 days (healthy)"), "5일 전 시작 · 정상");
        assert_eq!(ko("Exited (0) 3 hours ago"), "3시간 전 종료 (코드 0)");
        assert_eq!(ko("Exited (255) 2 weeks ago"), "2주 전 종료 (코드 255)");
        assert_eq!(
            ko("Exited (137) About an hour ago"),
            "약 1시간 전 종료 (코드 137)"
        );
        assert_eq!(
            ko("Restarting (1) 5 seconds ago"),
            "5초 전 재시작 중 (코드 1)"
        );
        assert_eq!(ko("Created"), "만들어짐");
    }

    #[test]
    fn unknown_shapes_and_english_stay_as_they_are() {
        assert_eq!(ko("Up forever"), "Up forever");
        assert_eq!(ko("Up 3 hours (weird)"), "Up 3 hours (weird)");
        assert_eq!(ko("Exited (x) 3 hours ago"), "Exited (x) 3 hours ago");
        assert_eq!(status_in(Lang::En, "Up 3 hours"), "Up 3 hours");
        assert_eq!(since_in(Lang::Ko, "2 weeks ago"), "2주 전");
        assert_eq!(since_in(Lang::Ko, "1 month ago"), "1개월 전");
        assert_eq!(since_in(Lang::Ko, "yesterday"), "yesterday");
        assert_eq!(since_in(Lang::En, "2 weeks ago"), "2 weeks ago");
    }
}
