//! MCP 프롬프트(사람이 골라 쓰는 점검 절차)와 리소스(요소 ID 목록, 화면 점검표).
//!
//! 내용은 `resources/`의 글 파일에 두고 실행 파일에 넣는다. 요소 ID 목록이 코드와 맞는지는
//! `haven-desktop`의 테스트(`tests/mcp_ids.rs`)가 확인한다.

use serde_json::{json, Value};

pub const IDS_URI: &str = "haven://ids";
pub const CHECKLIST_URI: &str = "haven://checklist";

const IDS: &str = include_str!("../resources/ids.md");
const CHECKLIST: &str = include_str!("../resources/checklist.md");

pub fn resources() -> Value {
    json!([
        {
            "uri": IDS_URI,
            "name": "element-ids",
            "title": "Haven Desktop element ids",
            "description": "Ids to click or type into, grouped by screen, with patterns for per-object ids.",
            "mimeType": "text/markdown",
        },
        {
            "uri": CHECKLIST_URI,
            "name": "screen-checklist",
            "title": "Screen checklist",
            "description": "What to look for on each screen, the language/theme matrix, and how to report.",
            "mimeType": "text/markdown",
        },
    ])
}

pub fn read_resource(uri: &str) -> Option<Value> {
    let text = match uri {
        IDS_URI => IDS,
        CHECKLIST_URI => CHECKLIST,
        _ => return None,
    };
    Some(json!({ "contents": [{ "uri": uri, "mimeType": "text/markdown", "text": text }] }))
}

struct Prompt {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    arguments: &'static [(&'static str, &'static str, bool)],
}

const PROMPTS: &[Prompt] = &[
    Prompt {
        name: "screen-review",
        title: "Review every screen",
        description: "Walk every screen and dialog with sample data in Korean/light and English/dark \
            and write a design and defect report. Changes nothing real.",
        arguments: &[],
    },
    Prompt {
        name: "real-smoke",
        title: "Smoke-test the real engines",
        description: "Create haven-uitest-* containers, a volume and a network on the real wslc and \
            Docker engines, exercise them, then remove them. Needs HAVEN_MCP_ALLOW_REAL=1.",
        arguments: &[(
            "docker_distros",
            "WSL distributions with Docker Engine to include, comma separated (e.g. Ubuntu-24.04). Empty for wslc only.",
            false,
        )],
    },
    Prompt {
        name: "check-change",
        title: "Check one change",
        description: "Open the screen a change touched, check it in both languages and themes and at \
            a narrow width, and report only what is wrong.",
        arguments: &[
            ("change", "What changed and where (e.g. 'labels in the network create dialog').", true),
            ("page", "Page to start on: containers, images, volumes, networks, ports, activity, transfers, usage or settings.", false),
        ],
    },
];

pub fn prompts() -> Value {
    Value::Array(
        PROMPTS
            .iter()
            .map(|p| {
                json!({
                    "name": p.name,
                    "title": p.title,
                    "description": p.description,
                    "arguments": p.arguments.iter().map(|(name, description, required)| json!({
                        "name": name, "description": description, "required": required,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

/// `prompts/get`. 필수 인자가 없으면 오류.
pub fn get_prompt(name: &str, args: &Value) -> Result<Value, String> {
    let prompt = PROMPTS
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("unknown prompt `{name}`"))?;
    let arg = |key: &str| {
        args[key]
            .as_str()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    };
    for (key, _, required) in prompt.arguments {
        if *required && arg(key).is_empty() {
            return Err(format!("prompt `{name}` needs the `{key}` argument"));
        }
    }
    let text = match name {
        "screen-review" => SCREEN_REVIEW.to_string(),
        "real-smoke" => {
            let distros: Vec<String> = arg("docker_distros")
                .split(',')
                .map(|d| d.trim().to_string())
                .filter(|d| !d.is_empty())
                .collect();
            // JSON 배열로 적는다(Value의 문자열 변환은 실패하지 않는다).
            REAL_SMOKE.replace("{DISTROS}", &json!(distros).to_string())
        }
        "check-change" => {
            let page = match arg("page") {
                p if p.is_empty() => "the page the change is on".to_string(),
                p => format!("`{p}`"),
            };
            CHECK_CHANGE
                .replace("{CHANGE}", &arg("change"))
                .replace("{PAGE}", &page)
        }
        _ => return Err(format!("unknown prompt `{name}`")),
    };
    Ok(json!({
        "description": prompt.description,
        "messages": [
            { "role": "user", "content": { "type": "text", "text": text } },
            { "role": "user", "content": { "type": "resource", "resource": {
                "uri": IDS_URI, "mimeType": "text/markdown", "text": IDS } } },
        ],
    }))
}

const SCREEN_REVIEW: &str = "\
Review every screen of Haven Desktop as a senior product designer and tester, using the \
haven-desktop MCP tools. Do not change code; report only.

1. Read the checklist resource (haven://checklist) and the element ids (attached).
2. `launch` with backend `fake`, lang `ko`, theme `light`, 1280x800, visible false; `wait` 1500 ms.
3. Go through every screen and dialog in the checklist. Open dialogs, look, then cancel them with \
`press_key escape`. Take screenshots at scale 0.75; zoom in (scale 1) where text is small.
4. Repeat with lang `en` + theme `dark`, then at 998x800 (`resize`). Spot-check one light and one dark \
open-source theme (`set_theme` with a theme name, or the theme menu at the bottom of the sidebar).
5. `quit`. Write the report as the checklist describes: findings grouped by severity, each with \
the MCP calls that reproduce it. Say what you could not check and why.";

const REAL_SMOKE: &str = "\
Smoke-test Haven Desktop against the user's REAL engines with the haven-desktop MCP tools.

Safety, before anything else:
- Everything that existed before you started is read-only: never stop, restart, remove, prune, \
recreate, retag, push or compose-down it. In lists and dialogs that also show existing objects \
(bulk selection, network connections, prune), address only `haven-uitest-*` items by id.
- Create only objects named `haven-uitest-*`. Use images already present (check the Images page); \
do not pull new images unless the user said so.
- Never save session resource settings, end a wslc session, or log in to a registry with real \
credentials. Do not change system settings.

Steps:
1. Note the sidebar counts. `launch` with backend `real`, docker_distros {DISTROS}, lang `ko`, \
visible false, then `wait` 12000 ms (a cold wslc session is slow).
2. For each engine (wslc, then each Docker distribution): run a container `haven-uitest-<engine>` \
from an existing small image with a command that keeps running and prints a line every few \
seconds; check the row, details, logs, usage, processes, changed files; pause/resume, stop, start, \
restart; open the files window and upload then download a small scratch file.
3. Create and remove `haven-uitest-vol` and `haven-uitest-net` in each engine; connect and \
disconnect your container from the network.
4. Remove every `haven-uitest-*` object you made, confirm the sidebar counts match step 1, and `quit`.
5. Report what worked, what failed (with the MCP calls and the CLI's view if useful), and what you \
left out.";

const CHECK_CHANGE: &str = "\
Check one change in Haven Desktop with the haven-desktop MCP tools: {CHANGE}

1. `launch` with backend `fake`, lang `ko`, theme `light`, 1280x800, visible false, and open {PAGE}.
2. Find the changed element with `snapshot` (ids attached) and look at it with `screenshot`; \
exercise it (open, type, cancel).
3. Repeat with lang `en` + theme `dark`, and at 998x800.
4. `quit`. Report only what is wrong or doubtful, each with the MCP calls that show it, or say \
that it looks right.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_fill_their_arguments() {
        let smoke = get_prompt(
            "real-smoke",
            &json!({ "docker_distros": "Ubuntu-24.04, Debian" }),
        )
        .unwrap();
        let text = smoke["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.contains(r#"["Ubuntu-24.04","Debian"]"#), "{text}");
        assert_eq!(smoke["messages"][1]["content"]["resource"]["uri"], IDS_URI);

        let change = get_prompt(
            "check-change",
            &json!({ "change": "labels", "page": "networks" }),
        )
        .unwrap();
        let text = change["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(
            text.contains("labels") && text.contains("`networks`"),
            "{text}"
        );
        assert!(get_prompt("check-change", &json!({})).is_err());
        assert!(get_prompt("nope", &json!({})).is_err());
    }

    #[test]
    fn resources_are_readable() {
        for r in resources().as_array().unwrap() {
            let uri = r["uri"].as_str().unwrap();
            let read = read_resource(uri).unwrap();
            assert!(
                read["contents"][0]["text"].as_str().unwrap().len() > 100,
                "{uri}"
            );
        }
        assert!(read_resource("haven://nope").is_none());
    }
}
