//! MCP(JSON-RPC 2.0, stdio) 처리와 도구 정의. 앱과의 연결은 [`AppLink`]로 감싸 테스트에서 바꾼다.

use std::time::Duration;

use serde_json::{json, Value};

/// 지원하는 MCP 규약 판. 상대가 다른 판을 말하면 상대 것을 그대로 돌려준다(도구만 쓴다).
const PROTOCOL_VERSION: &str = "2025-06-18";
/// 앱 명령 하나를 기다리는 시간.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

const INSTRUCTIONS: &str = "\
Haven Desktop (Windows GUI for wslc and WSL-distro Docker) driven without Computer Use.
Workflow: `launch` the app, then look with `screenshot` (pixels) and `snapshot` (element ids, \
labels, roles, states, bounds, and painted text), act with `click`/`type_text`/`press_key`/`scroll`, \
and look again. Every action waits for the UI to settle and returns a short summary; take a new \
screenshot to verify. Elements are addressed by their GPUI element id (last path segment from \
`snapshot`), optionally inside `scope` (an ancestor id such as `dialog`), or by window \
coordinates `x`,`y` from the latest screenshot (logical pixels). While a dialog is open, \
elements behind it are left out of `snapshot` and refused by `click`; finish the dialog or press \
`escape` first.
The default backend is `fake`: sample containers, images and volumes in memory, safe to change. \
Backend `real` drives the user's real wslc and Docker engines and is refused unless the MCP \
server was started with HAVEN_MCP_ALLOW_REAL=1. With `real`, treat every object that existed \
before the session as read-only (never stop, remove, prune, compose-down, retag or push it), \
create only objects named `haven-uitest-*`, never save session resource settings, never end the \
wslc session, never log in to a registry with real credentials, and remove what you created. \
In lists and dialogs that also show existing objects (bulk selection, network connections), \
address only `haven-uitest-*` items by id. A cold wslc session can take 10+ s to list: `wait` \
after `launch`.
Language and theme are fixed at launch; relaunch with `launch` to switch language.
Guides: resource `haven://ids` lists element ids by screen (read it before guessing an id) and \
`haven://checklist` is the screen checklist. Prompts `screen-review`, `real-smoke` and \
`check-change` are ready-made procedures.";

/// `launch`의 선택.
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchOptions {
    pub backend: String,
    pub lang: String,
    pub theme: String,
    pub width: u32,
    pub height: u32,
    pub visible: bool,
    pub fresh_home: bool,
    /// `real`에서 함께 다룰 배포판 Docker Engine.
    pub docker_distros: Vec<String>,
}

/// 띄운 앱과의 연결.
pub trait AppLink {
    /// 명령 하나를 보내고 답(`{"ok":..}`)을 받는다.
    fn request(&mut self, cmd: &str, args: &Value, timeout: Duration) -> Result<Value, String>;
    fn status(&mut self) -> String;
    fn quit(&mut self);
}

pub type Launcher = Box<dyn Fn(&LaunchOptions) -> Result<Box<dyn AppLink>, String>>;

pub struct Server {
    launcher: Launcher,
    app: Option<Box<dyn AppLink>>,
    allow_real: bool,
}

/// 앱으로 넘기는 도구(이름이 곧 앱 명령).
/// Theme names the app accepts (`set_theme`; `launch` takes all but `system`). `light` and `dark`
/// are the default themes; the rest match `AppTheme::id` in haven-desktop's settings.rs.
const THEMES: &[&str] = &[
    "system",
    "light",
    "dark",
    "github-light",
    "solarized-light",
    "catppuccin-latte",
    "ayu-light",
    "github-dark",
    "solarized-dark",
    "catppuccin-mocha",
    "one-dark-pro",
    "dracula",
    "nord",
    "tokyo-night",
    "night-owl",
    "gruvbox-dark",
];

const FORWARDED: &[&str] = &[
    "screenshot",
    "snapshot",
    "click",
    "hover",
    "drag",
    "type_text",
    "press_key",
    "scroll",
    "navigate",
    "resize",
    "set_theme",
    "windows",
    "file_dialog",
    "wait",
];

impl Server {
    pub fn new(launcher: Launcher) -> Self {
        Self {
            launcher,
            app: None,
            allow_real: std::env::var("HAVEN_MCP_ALLOW_REAL").is_ok_and(|v| v == "1"),
        }
    }

    #[cfg(test)]
    pub fn with_real(mut self, allow: bool) -> Self {
        self.allow_real = allow;
        self
    }

    pub fn shutdown(&mut self) {
        if let Some(mut app) = self.app.take() {
            app.quit();
        }
    }

    /// 들어온 줄 하나를 처리한다. 알림(id 없음)에는 답하지 않는다.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                return Some(error_reply(
                    Value::Null,
                    -32700,
                    &format!("parse error: {e}"),
                ))
            }
        };
        let id = message.get("id").cloned();
        let method = message["method"].as_str().unwrap_or_default();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let id = id?;
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
                "capabilities": { "tools": {}, "prompts": {}, "resources": {} },
                "serverInfo": { "name": "haven-desktop", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "prompts/list" => Ok(json!({ "prompts": crate::guide::prompts() })),
            "prompts/get" => crate::guide::get_prompt(
                params["name"].as_str().unwrap_or_default(),
                params.get("arguments").unwrap_or(&Value::Null),
            )
            .map_err(|message| (-32602, message)),
            "resources/list" => Ok(json!({ "resources": crate::guide::resources() })),
            "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
            "resources/read" => {
                let uri = params["uri"].as_str().unwrap_or_default();
                crate::guide::read_resource(uri)
                    .ok_or_else(|| (-32002, format!("resource not found: {uri}")))
            }
            "tools/call" => Ok(self.call(
                params["name"].as_str().unwrap_or_default(),
                params.get("arguments").cloned().unwrap_or(json!({})),
            )),
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
            Err((code, message)) => error_reply(id, code, &message),
        })
    }

    /// 도구 하나를 부른다. 실패도 MCP 도구 결과(`isError`)로 돌려 모델이 읽게 한다.
    fn call(&mut self, name: &str, args: Value) -> Value {
        match self.call_inner(name, &args) {
            Ok(content) => json!({ "content": content, "isError": false }),
            Err(message) => json!({
                "content": [{ "type": "text", "text": message }],
                "isError": true,
            }),
        }
    }

    fn call_inner(&mut self, name: &str, args: &Value) -> Result<Vec<Value>, String> {
        match name {
            "launch" => {
                let options = launch_options(args)?;
                if options.backend == "real" && !self.allow_real {
                    return Err("backend \"real\" is disabled. Start the MCP server with \
                        HAVEN_MCP_ALLOW_REAL=1 to drive the real wslc/Docker engines."
                        .into());
                }
                if let Some(mut old) = self.app.take() {
                    old.quit();
                }
                let app = (self.launcher)(&options)?;
                self.app = Some(app);
                Ok(vec![text(format!(
                    "launched: backend={} docker={:?} lang={} theme={} size={}x{} visible={}",
                    options.backend,
                    options.docker_distros,
                    options.lang,
                    options.theme,
                    options.width,
                    options.height,
                    options.visible
                ))])
            }
            "quit" => match self.app.take() {
                Some(mut app) => {
                    app.quit();
                    Ok(vec![text("quit")])
                }
                None => Ok(vec![text("not running")]),
            },
            "status" => Ok(vec![text(match self.app.as_mut() {
                Some(app) => app.status(),
                None => "not running. Call `launch` first.".into(),
            })]),
            name if FORWARDED.contains(&name) => {
                let app = self
                    .app
                    .as_mut()
                    .ok_or("the app is not running. Call `launch` first.")?;
                let reply = app.request(name, args, REQUEST_TIMEOUT)?;
                reply_content(&reply)
            }
            _ => Err(format!("unknown tool: {name}")),
        }
    }
}

/// 앱의 답을 MCP 내용으로. `{"ok":true,"text":..,"image":..}` / `{"ok":false,"error":..}`.
fn reply_content(reply: &Value) -> Result<Vec<Value>, String> {
    if reply["ok"] != true {
        return Err(reply["error"]
            .as_str()
            .unwrap_or("the app reported an error")
            .to_string());
    }
    let mut content = Vec::new();
    if let Some(t) = reply["text"].as_str() {
        content.push(text(t));
    }
    if let Some(data) = reply["image"].as_str() {
        content.push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
    }
    if content.is_empty() {
        content.push(text("ok"));
    }
    Ok(content)
}

fn launch_options(args: &Value) -> Result<LaunchOptions, String> {
    let pick = |key: &str, allowed: &[&str], default: &str| -> Result<String, String> {
        let value = args[key].as_str().unwrap_or(default);
        if allowed.contains(&value) {
            Ok(value.to_string())
        } else {
            Err(format!("{key} must be one of {allowed:?}"))
        }
    };
    let size = |key: &str, default: u32| -> Result<u32, String> {
        match args[key].as_u64() {
            None => Ok(default),
            Some(v) if (480..=3840).contains(&v) => Ok(v as u32),
            Some(_) => Err(format!("{key} must be between 480 and 3840")),
        }
    };
    Ok(LaunchOptions {
        backend: pick("backend", &["fake", "real"], "fake")?,
        lang: pick("lang", &["ko", "en"], "ko")?,
        theme: pick("theme", &THEMES[1..], "light")?,
        width: size("width", 1280)?,
        height: size("height", 800)?,
        visible: args["visible"].as_bool().unwrap_or(true),
        fresh_home: args["fresh_settings"].as_bool().unwrap_or(false),
        docker_distros: match &args["docker_distros"] {
            Value::Null => Vec::new(),
            Value::Array(items) => items
                .iter()
                .map(|v| {
                    v.as_str()
                        .filter(|s| !s.is_empty() && !s.contains(','))
                        .map(str::to_string)
                        .ok_or_else(|| "docker_distros must be distro names".to_string())
                })
                .collect::<Result<_, _>>()?,
            _ => return Err("docker_distros must be an array of distro names".into()),
        },
    })
}

fn text(t: impl Into<String>) -> Value {
    json!({ "type": "text", "text": t.into() })
}

fn error_reply(id: Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

/// 요소를 가리키는 공통 인자.
fn target_props() -> Value {
    json!({
        "id": { "type": "string", "description": "Element id (last path segment shown by `snapshot`)." },
        "scope": { "type": "string", "description": "Optional ancestor element id to search within, e.g. `dialog`." },
        "index": { "type": "integer", "description": "Which match to use when the id matches several elements (0-based, top to bottom)." },
        "x": { "type": "number", "description": "Window x in logical pixels (instead of id)." },
        "y": { "type": "number", "description": "Window y in logical pixels (instead of id)." },
        "window": { "type": "integer", "description": "Window index from `windows` (default: the main window)." },
    })
}

fn window_prop() -> Value {
    json!({ "window": { "type": "integer", "description": "Window index from `windows` (default: the main window)." } })
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(a), Some(b)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
    a
}

pub fn tools() -> Vec<Value> {
    vec![
        tool(
            "launch",
            "Start (or restart) Haven Desktop for testing. Settings live in a separate test folder, never the user's.",
            json!({
                "backend": { "type": "string", "enum": ["fake", "real"], "description": "fake (default): in-memory sample data. real: the user's wslc and Docker engines (needs HAVEN_MCP_ALLOW_REAL=1)." },
                "lang": { "type": "string", "enum": ["ko", "en"], "description": "UI language (default ko)." },
                "theme": { "type": "string", "enum": &THEMES[1..], "description": "Theme (default light). light and dark are the default themes; the others are open-source color themes." },
                "width": { "type": "integer", "description": "Window width in logical pixels (default 1280)." },
                "height": { "type": "integer", "description": "Window height (default 800)." },
                "visible": { "type": "boolean", "description": "Show the window on screen (default true). false keeps it off-screen." },
                "fresh_settings": { "type": "boolean", "description": "Start from empty test settings (default false)." },
                "docker_distros": { "type": "array", "items": { "type": "string" }, "description": "With backend real: WSL distros whose Docker Engine to show, e.g. [\"Ubuntu-24.04\"]. The fake backend always has a sample Ubuntu-24.04 engine." },
            }),
            &[],
        ),
        tool("quit", "Close the app.", json!({}), &[]),
        tool("status", "Is the app running? Shows the exit code and last stderr lines if it died.", json!({}), &[]),
        tool(
            "screenshot",
            "PNG of a window as rendered right now.",
            merge(window_prop(), json!({ "scale": { "type": "number", "description": "0.25-1 to shrink the image (default 1)." } })),
            &[],
        ),
        tool(
            "snapshot",
            "Structured view of a window: observable elements (id path, role, label, value, checked/selected/disabled, bounds) and painted text runs with bounds. Use it to find ids to click and to read state. Plain labels may be missing from text; use `screenshot` for those.",
            merge(window_prop(), json!({
                "scope": { "type": "string", "description": "Only elements under this ancestor id." },
                "include_hidden": { "type": "boolean", "description": "Include elements outside the visible area (default false)." },
                "text": { "type": "boolean", "description": "Include painted text runs (default true)." },
            })),
            &[],
        ),
        tool(
            "click",
            "Click an element (by id) or a point (x, y). Waits for the UI to settle.",
            merge(target_props(), json!({ "button": { "type": "string", "enum": ["left", "right", "double"], "description": "Default left." } })),
            &[],
        ),
        tool("hover", "Move the pointer over an element or point (tooltips, hover buttons). Works on disabled elements too, to read why they are disabled.", target_props(), &[]),
        tool(
            "drag",
            "Press the left button on an element or point, move by (dx, dy) in steps, and release. Use it for resize handles and splitters.",
            merge(target_props(), json!({
                "dx": { "type": "number", "description": "Horizontal distance, positive to the right (logical pixels)." },
                "dy": { "type": "number", "description": "Vertical distance, positive down (logical pixels)." },
            })),
            &[],
        ),
        tool(
            "type_text",
            "Type text into the focused input. Give `id` (and optionally `scope`) to click the input first; `clear` selects all and replaces.",
            merge(target_props(), json!({
                "text": { "type": "string" },
                "clear": { "type": "boolean", "description": "Replace the current value (ctrl-a first)." },
            })),
            &["text"],
        ),
        tool(
            "press_key",
            "Press a key or chord, e.g. `enter`, `escape`, `tab`, `down`, `ctrl-a`, `ctrl-f`.",
            merge(window_prop(), json!({ "key": { "type": "string" } })),
            &["key"],
        ),
        tool(
            "scroll",
            "Scroll with the wheel over an element or point. Positive dy scrolls down, positive dx right (logical pixels).",
            merge(target_props(), json!({ "dx": { "type": "number" }, "dy": { "type": "number" } })),
            &[],
        ),
        tool(
            "navigate",
            "Open a page from the left sidebar.",
            json!({ "page": { "type": "string", "enum": ["containers", "images", "volumes", "networks", "ports", "activity", "transfers", "usage", "settings"] } }),
            &["page"],
        ),
        tool(
            "resize",
            "Resize a window (logical pixels), e.g. 998x828 to check narrow layouts. Default: the main window.",
            json!({
                "width": { "type": "integer" },
                "height": { "type": "integer" },
                "window": { "type": "integer", "description": "Window index from `windows` (default: the main window)." }
            }),
            &["width", "height"],
        ),
        tool(
            "set_theme",
            "Switch the theme of every window, like the theme menu at the bottom of the sidebar. light and dark are the default themes; system follows Windows.",
            json!({ "theme": { "type": "string", "enum": THEMES } }),
            &["theme"],
        ),
        tool("windows", "List the app's open windows (index, title, size). Terminal and file-transfer windows open separately.", json!({}), &[]),
        tool(
            "file_dialog",
            "The app never opens real Windows file pickers under test. Queue the answer for the next one BEFORE clicking the button that asks (Compose, build folder, load/import tar, save logs, export): `paths` to pick, or `cancel`. With no arguments, shows what the last picker asked and how it ended. Unanswered pickers count as cancelled. Only pick files inside the test folder or ones you created for the test.",
            json!({
                "paths": { "type": "array", "items": { "type": "string" }, "description": "Paths to answer with (one for a save dialog). With the fake backend, relative paths are inside the sample files folder: `hosts`, `nginx/default.conf`, `site/index.html`, `compose/compose.yaml`." },
                "cancel": { "type": "boolean", "description": "Answer the next picker with Cancel." },
            }),
            &[],
        ),
        tool(
            "wait",
            "Wait for background work (pulls, refreshes) to show up, then let the UI settle.",
            json!({ "ms": { "type": "integer", "description": "Milliseconds (max 30000)." } }),
            &["ms"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// 명령을 기록하고 정해 둔 답을 주는 가짜 앱.
    struct FakeApp {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl AppLink for FakeApp {
        fn request(&mut self, cmd: &str, args: &Value, _: Duration) -> Result<Value, String> {
            self.log.borrow_mut().push(format!("{cmd} {args}"));
            Ok(match cmd {
                "screenshot" => json!({ "id": 1, "ok": true, "image": "iVBO" }),
                "click" if args["id"] == "missing" => {
                    json!({ "id": 1, "ok": false, "error": "no element with id `missing`" })
                }
                _ => json!({ "id": 1, "ok": true, "text": "done" }),
            })
        }
        fn status(&mut self) -> String {
            "running".into()
        }
        fn quit(&mut self) {
            self.log.borrow_mut().push("quit".into());
        }
    }

    type Log = Rc<RefCell<Vec<String>>>;
    type Launches = Rc<RefCell<Vec<LaunchOptions>>>;

    fn server() -> (Server, Log, Launches) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let launches = Rc::new(RefCell::new(Vec::new()));
        let (l, ls) = (log.clone(), launches.clone());
        let server = Server::new(Box::new(move |o: &LaunchOptions| {
            ls.borrow_mut().push(o.clone());
            Ok(Box::new(FakeApp { log: l.clone() }) as Box<dyn AppLink>)
        }))
        .with_real(false);
        (server, log, launches)
    }

    fn call(server: &mut Server, name: &str, args: Value) -> Value {
        let line = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let reply: Value =
            serde_json::from_str(&server.handle_line(&line.to_string()).unwrap()).unwrap();
        assert_eq!(reply["id"], 7);
        reply["result"].clone()
    }

    #[test]
    fn initialize_and_list_tools() {
        let (mut server, _, _) = server();
        let reply = server
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#)
            .unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(reply["result"]["capabilities"]["tools"], json!({}));
        assert!(server
            .handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none());
        let reply: Value = serde_json::from_str(
            &server
                .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
                .unwrap(),
        )
        .unwrap();
        let names: Vec<&str> = reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        for name in FORWARDED.iter().chain(&["launch", "quit", "status"]) {
            assert!(names.contains(name), "{name}");
        }
        let unknown: Value = serde_json::from_str(
            &server
                .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn prompts_and_resources_over_json_rpc() {
        let (mut server, _, _) = server();
        let mut rpc = |method: &str, params: Value| -> Value {
            let line = json!({ "jsonrpc": "2.0", "id": 9, "method": method, "params": params });
            serde_json::from_str(&server.handle_line(&line.to_string()).unwrap()).unwrap()
        };
        let init = rpc("initialize", json!({}));
        assert_eq!(init["result"]["capabilities"]["prompts"], json!({}));
        assert_eq!(init["result"]["capabilities"]["resources"], json!({}));

        let prompts = rpc("prompts/list", json!({}));
        let names: Vec<&str> = prompts["result"]["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["screen-review", "real-smoke", "check-change"]);
        let got = rpc("prompts/get", json!({ "name": "screen-review" }));
        assert_eq!(got["result"]["messages"][0]["role"], "user");
        let missing = rpc("prompts/get", json!({ "name": "check-change" }));
        assert_eq!(missing["error"]["code"], -32602);

        let list = rpc("resources/list", json!({}));
        assert_eq!(list["result"]["resources"].as_array().unwrap().len(), 2);
        let ids = rpc("resources/read", json!({ "uri": "haven://ids" }));
        assert!(ids["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("nav-containers"));
        let none = rpc("resources/read", json!({ "uri": "haven://nope" }));
        assert_eq!(none["error"]["code"], -32002);
    }

    #[test]
    fn tools_need_a_running_app() {
        let (mut server, _, _) = server();
        let result = call(&mut server, "click", json!({ "id": "x" }));
        assert_eq!(result["isError"], true);
        assert!(result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("launch"));
    }

    #[test]
    fn launch_forward_and_quit() {
        let (mut server, log, launches) = server();
        let result = call(&mut server, "launch", json!({ "lang": "en", "width": 998 }));
        assert_eq!(result["isError"], false);
        assert_eq!(launches.borrow()[0].lang, "en");
        assert_eq!(launches.borrow()[0].width, 998);
        assert_eq!(launches.borrow()[0].backend, "fake");

        let shot = call(&mut server, "screenshot", json!({}));
        assert_eq!(shot["content"][0]["type"], "image");
        assert_eq!(shot["content"][0]["mimeType"], "image/png");

        let missing = call(&mut server, "click", json!({ "id": "missing" }));
        assert_eq!(missing["isError"], true);
        assert!(missing["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("missing"));

        // 다시 띄우면 앞의 것을 끈다.
        call(&mut server, "launch", json!({}));
        assert!(log.borrow().contains(&"quit".to_string()));
        assert_eq!(launches.borrow().len(), 2);
    }

    #[test]
    fn real_backend_is_opt_in() {
        let (mut server, _, launches) = server();
        let refused = call(&mut server, "launch", json!({ "backend": "real" }));
        assert_eq!(refused["isError"], true);
        assert!(launches.borrow().is_empty());
        let mut server = server.with_real(true);
        let ok = call(&mut server, "launch", json!({ "backend": "real" }));
        assert_eq!(ok["isError"], false);
    }

    #[test]
    fn bad_launch_options_are_reported() {
        let (mut server, _, launches) = server();
        let bad = call(&mut server, "launch", json!({ "lang": "fr" }));
        assert_eq!(bad["isError"], true);
        let small = call(&mut server, "launch", json!({ "width": 100 }));
        assert_eq!(small["isError"], true);
        assert!(launches.borrow().is_empty());
    }

    #[test]
    fn malformed_json_is_a_parse_error() {
        let (mut server, _, _) = server();
        let reply: Value = serde_json::from_str(&server.handle_line("{nope").unwrap()).unwrap();
        assert_eq!(reply["error"]["code"], -32700);
    }
}
