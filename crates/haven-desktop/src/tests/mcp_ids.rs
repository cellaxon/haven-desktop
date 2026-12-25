//! 자동 점검(MCP)이 내주는 요소 ID 목록(crates/haven-mcp/resources/ids.md)이 코드와 맞는지.
//! ID를 바꾸거나 지우면 목록도 고치라고 여기서 실패한다.

use std::path::Path;

/// GPUI Kit이 붙이는 ID(대화 상자·메뉴·표)는 우리 코드에 없다.
const KIT: &[&str] = &[
    "dialog",
    "ok",
    "cancel",
    "close",
    "popup-menu",
    "0",
    "1",
    "row-",
    "table-cell-",
];

fn sources(dir: &Path, out: &mut String) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "tests") {
                sources(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
}

/// 목록의 `…`로 감싼 ID와 패턴(`toggle-<ID>`).
fn listed(catalog: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for (i, part) in catalog.split('`').enumerate() {
        if i % 2 == 1
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-<>:|.…@".contains(c))
            && part.contains(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && !part.contains('@')
        {
            ids.push(part.to_string());
        }
    }
    ids
}

#[::core::prelude::v1::test]
fn every_listed_id_still_exists_in_the_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalog = std::fs::read_to_string(root.join("../haven-mcp/resources/ids.md")).unwrap();
    let mut code = String::new();
    sources(&root.join("src"), &mut code);

    let mut missing = Vec::new();
    for id in listed(&catalog) {
        // 패턴은 `<` 앞까지만 본다(`toggle-<ID>` → `toggle-`).
        let stem = id.split(['<', '…']).next().unwrap_or(&id).to_string();
        if stem.is_empty()
            || KIT
                .iter()
                .any(|k| stem == *k || (k.ends_with('-') && stem.starts_with(k)))
        {
            continue;
        }
        let trimmed = stem.trim_end_matches(['-', ':']);
        let found = if stem != id {
            code.contains(&format!("\"{stem}")) || code.contains(&format!("\"{trimmed}\""))
        } else {
            code.contains(&format!("\"{id}\""))
        };
        // 조각을 이어 만드는 ID(`images-engine-wslc`, `local-path-seg-<n>`, `color-theme-github`):
        // 앞부분이 문자열로 있고, 나머지 조각마다 코드에 있으면 있다고 본다.
        let parts: Vec<&str> = trimmed.split('-').collect();
        let found = found
            || (1..parts.len()).any(|k| {
                let head = parts[..k].join("-");
                (code.contains(&format!("\"{head}\"")) || code.contains(&format!("\"{head}-")))
                    && parts[k..].iter().all(|p| code.contains(p))
            });
        if !found {
            missing.push(id);
        }
    }
    assert!(
        missing.is_empty(),
        "ids.md에 있지만 코드에 없는 ID: {missing:?}"
    );
}

/// MCP 서버의 `set_theme`·`launch`가 받는 테마 이름이 앱의 테마와 같다(기본 테마는 light·dark).
#[::core::prelude::v1::test]
fn mcp_theme_names_match_the_app_themes() {
    use crate::settings::AppTheme;
    let server = include_str!("../../../haven-mcp/src/server.rs");
    let list = server
        .split("const THEMES: &[&str] = &[")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("server.rs의 THEMES");
    let names: Vec<&str> = list
        .split('"')
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .map(|(_, name)| name)
        .collect();
    let mut expected = vec!["system", "light", "dark"];
    expected.extend(
        AppTheme::ALL
            .into_iter()
            .filter(|t| !matches!(t, AppTheme::HavenLight | AppTheme::HavenDark))
            .map(|t| t.id()),
    );
    assert_eq!(names, expected);
}
