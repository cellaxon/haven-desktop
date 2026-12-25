# 자동 점검(MCP)

개발자용입니다. Claude Desktop이나 Claude Code 같은 AI 에이전트가 화면 조작(Computer Use) 없이 Haven Desktop을 띄우고, 화면을 확인하고, 버튼을 눌러 점검할 수 있게 해 주는 MCP 서버(`haven-mcp`)가 저장소에 들어 있습니다. Store로 받은 앱에는 들어 있지 않습니다.

## 설치

저장소에서 실행합니다.

```powershell
./scripts/mcp-setup.ps1
```

- 점검용 앱과 MCP 서버를 `target\automation`에 따로 빌드합니다.
- Claude Code용 `.mcp.json`(저장소 맨 위, 커밋하지 않음)과 Claude Desktop 설정에 `haven-desktop` 서버를 등록합니다. Claude Desktop은 다시 켜야 반영됩니다.
- 실제 엔진까지 허락하려면 `-AllowReal`을 붙입니다. 없으면 샘플 데이터로만 띄웁니다.

## 도구

| 도구 | 하는 일 |
|---|---|
| `launch`, `quit`, `status` | 앱 띄우기(백엔드 `fake`/`real`, 언어, 테마, 창 크기), 끄기, 상태 |
| `screenshot`, `snapshot` | 창 그림(논리 픽셀), 요소 목록(ID·역할·레이블·값·상태·위치) |
| `click`, `hover`, `type_text`, `press_key`, `scroll` | 요소 ID나 좌표로 조작 |
| `navigate`, `resize`, `set_theme`, `windows`, `wait` | 화면 이동, 창 크기, 테마, 다른 창, 기다리기 |

ID를 찾지 못하거나 여럿이면 누르지 않고 후보를 알려 줍니다. 대화 상자가 열려 있으면 그 뒤의 요소는 누르지 않습니다.

## 준비된 절차(프롬프트)와 자료(리소스)

| 이름 | 내용 |
|---|---|
| `screen-review` | 샘플 데이터로 모든 화면을 한국어·밝게, 영어·어둡게, 좁은 창에서 훑고 보고서를 씁니다 |
| `real-smoke` | 실제 엔진에 `haven-uitest-*` 객체를 만들어 동작을 확인하고 지웁니다 |
| `check-change` | 바뀐 곳 하나를 두 언어·두 테마·좁은 창에서 확인합니다 |
| `haven://ids` | 화면별 요소 ID |
| `haven://checklist` | 화면마다 볼 것과 보고 형식 |

- **Claude Desktop**: 입력창의 **+** 메뉴에서 haven-desktop의 프롬프트를 고릅니다.
- **Claude Code**: `/mcp__haven-desktop__screen-review` 같은 슬래시 명령으로 씁니다.

## 백엔드와 안전

- **fake**(기본): 메모리 안의 샘플 데이터입니다. 무엇을 눌러도 실제 엔진은 바뀌지 않습니다.
- **real**: 실제 wslc와 Docker를 씁니다. 서버를 `HAVEN_MCP_ALLOW_REAL=1`로 띄웠을 때만 허락합니다. 에이전트에게는 점검 전부터 있던 객체는 읽기만 하고, 새로 만드는 것은 `haven-uitest-*`로 이름 지어 끝나면 지우고, 정리(prune), 세션 종료, 세션 자원 저장, 실제 계정 로그인은 하지 말라고 안내합니다. 안내일 뿐 앱이 막지는 않으므로, 믿을 수 있는 에이전트에만 허락하세요.
- 점검용 앱은 설정·로그를 따로 두고, 트레이·자동 시작·Windows 알림을 쓰지 않습니다. 평소 쓰는 앱과 동시에 실행해도 서로 방해하지 않습니다.

자세한 내용은 저장소의 `docs/automation.md`에 있습니다.
