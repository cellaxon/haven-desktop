# Automated checks (MCP)

For developers. The repository includes an MCP server (`haven-mcp`) that lets AI agents such as Claude Desktop or Claude Code launch Haven Desktop, look at its screens and press its buttons without desktop control (Computer Use). It isn't part of the app you get from the Store.

## Setup

Run this in the repository:

```powershell
./scripts/mcp-setup.ps1
```

- Builds the test app and the MCP server separately under `target\automation`.
- Registers the `haven-desktop` server in `.mcp.json` for Claude Code (repository root, not committed) and in the Claude Desktop settings. Restart Claude Desktop to pick it up.
- Add `-AllowReal` to allow the real engines. Without it only sample data is used.

## Tools

| Tool | What it does |
|---|---|
| `launch`, `quit`, `status` | Start the app (backend `fake`/`real`, language, theme, window size), stop it, show its state |
| `screenshot`, `snapshot` | Window image (logical pixels), element list (id, role, label, value, state, bounds) |
| `click`, `hover`, `type_text`, `press_key`, `scroll` | Act on an element id or coordinates |
| `navigate`, `resize`, `set_theme`, `windows`, `wait` | Switch screens, resize, switch theme, other windows, wait |

An id that matches nothing, or several things, is reported with candidates instead of clicked. While a dialog is open, elements behind it aren't clicked.

## Ready-made procedures (prompts) and references (resources)

| Name | Contents |
|---|---|
| `screen-review` | Walk every screen with sample data in Korean/light, English/dark and a narrow window, and write a report |
| `real-smoke` | Create `haven-uitest-*` objects on the real engines, exercise them and remove them |
| `check-change` | Check one change in both languages, both themes and a narrow window |
| `haven://ids` | Element ids by screen |
| `haven://checklist` | What to look for on each screen and how to report |

- **Claude Desktop**: pick a haven-desktop prompt from the **+** menu of the message box.
- **Claude Code**: use slash commands such as `/mcp__haven-desktop__screen-review`.

## Backends and safety

- **fake** (default): sample data in memory. Nothing you press changes a real engine.
- **real**: the real wslc and Docker. Allowed only when the server runs with `HAVEN_MCP_ALLOW_REAL=1`. The agent is told to leave existing objects alone, to name anything new `haven-uitest-*` and remove it afterwards, and not to prune, end sessions, save session resources or log in with real accounts. These are instructions only: the app doesn't block those actions, so allow this only for an agent you trust.
- The test app keeps its own settings and logs and uses no tray, autostart or Windows notifications, so it runs next to your own copy without getting in its way.

More details are in `docs/automation.md` in the repository.
