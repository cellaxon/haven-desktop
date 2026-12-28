# 자동 점검(MCP)

Computer Use(화면 조작)를 쓸 수 없는 곳에서도 에이전트가 CELLAXON Haven Desktop을 띄워 화면을 보고 조작할 수 있게 하는 MCP 서버입니다. Claude Desktop과 Claude Code에서 쓸 수 있습니다.

## 구성

```
Claude Desktop / Claude Code
        │  MCP (stdio, JSON-RPC)
        ▼
haven-mcp.exe  ── crates/haven-mcp: MCP 규약, 도구 정의, 앱 띄우기·끄기
        │  자식 프로세스 표준 입출력 (JSON 줄)
        ▼
haven-desktop.exe --automation  ── crates/haven-desktop/src/automation: 명령 실행
```

- **앱 쪽(`automation` 기능)**: 스크린샷, 요소 목록, 클릭, 입력 같은 명령을 GUI 스레드에서 실행합니다.
  - GPUI Kit의 시험 지원 기능을 씁니다. 그래서 단위 테스트가 쓰는 요소 ID(`.test_support()`)를 그대로 가리킬 수 있습니다.
  - 배포 빌드(Store, zip)는 이 기능 없이 빌드하므로 이 코드가 들어가지 않습니다.
- **중계 쪽(`haven-mcp`)**: GPUI를 쓰지 않는 작은 프로그램입니다.
  - 앱이 죽어도 연결이 남아 종료 코드와 표준 오류를 알려 줍니다.
  - 언어·백엔드를 바꿔 다시 띄울 수 있습니다.
  - 앱을 끈 동안에는 앱 실행 파일이 잠기지 않아 다시 빌드할 수 있습니다.
- **네트워크를 열지 않습니다.** 앱과 중계는 자식 프로세스의 표준 입출력으로만 통신합니다.

## 설치

```powershell
./scripts/mcp-setup.ps1
```

- `target\automation`에 따로 빌드합니다. `cargo run`으로 띄운 앱의 실행 파일과 섞이지 않습니다. 처음에는 GPUI 전체를 빌드하므로 오래 걸립니다.
- 이 PC의 절대 경로를 담은 저장소 맨 위 `.mcp.json`을 만듭니다(Claude Code용, 커밋하지 않음).
- `%APPDATA%\Claude\claude_desktop_config.json`에 `haven-desktop` 서버를 넣습니다.
  - 바꾸기 전에 `.bak-<시각>` 사본을 남깁니다.
  - Claude Desktop을 다시 켜면 반영됩니다.
  - Claude Code는 다음 세션을 열 때 `.mcp.json`의 서버를 쓸지 묻습니다.
- 실제 엔진(`backend: real`)까지 허락하려면 `-AllowReal`을 붙입니다. 이 옵션이 없으면 본보기 자료로만 띄웁니다.
- 다시 빌드하기 전에 MCP의 `quit` 도구로 앱을 끕니다. `haven-mcp` 자체를 바꿨다면 Claude Desktop도 끕니다.

## 도구

| 도구 | 하는 일 |
|---|---|
| `launch` | 앱을 띄웁니다. 이미 떠 있으면 끄고 다시 띄웁니다. 정할 수 있는 것: 백엔드(`fake`/`real`), 언어(`ko`/`en`), 테마, 창 크기, 화면 밖에 띄우기, 빈 설정으로 시작 |
| `quit`, `status` | 앱 끄기, 상태 보기(죽었으면 종료 코드와 표준 오류 마지막 줄) |
| `screenshot` | 창 PNG. 기본 크기가 논리 픽셀이라 그림의 좌표가 곧 클릭 좌표입니다 |
| `snapshot` | 관찰된 요소(ID 경로, 역할, 레이블, 값, 상태, 위치)와 그려진 글자 |
| `click`, `hover`, `scroll`, `drag` | 요소 ID(+`scope`, `index`) 또는 `x`,`y` 좌표로 가리킵니다. `click`은 `button: "double"`로 두 번 누르고, `drag`는 `dx`·`dy`만큼 끕니다 |
| `type_text`, `press_key` | 입력란에 글자 넣기(`clear`로 바꾸기), `enter`·`escape`·`ctrl-a` 같은 키 |
| `navigate` | 왼쪽 메뉴의 화면 열기 |
| `resize`, `set_theme` | 좁은 창 점검, 테마 바꾸기(`light`·`dark`는 기본 테마, `system`, 테마 이름) |
| `windows`, `wait` | 터미널·파일 창 목록, 백그라운드 작업 기다리기 |
| `file_dialog` | Windows 파일 선택·저장 창 대신 쓸 답을 미리 넣습니다(`paths` 또는 `cancel`). 인자 없이 부르면 마지막 창이 무엇을 물었고 어떻게 끝났는지 알려 줍니다 |

### 동작 방식과 한계

- **ID를 찾지 못하거나 여럿에 맞을 때**: 클릭하지 않고 후보 목록을 오류로 돌려줍니다. 엉뚱한 곳을 누르지 않습니다.
- **가려진 요소**: 화면 밖에 있거나 비활성인 요소도 누르지 않습니다. `hover`는 비활성 요소에도 올려 둘 수 있어, 왜 쓸 수 없는지 알려 주는 툴팁을 볼 수 있습니다.
- **파일 선택·저장 창**: 점검 중에는 실제 Windows 창을 띄우지 않습니다(점검기가 조작할 수 없어 앱이 멈춘 것처럼 보입니다). 버튼을 누르기 전에 `file_dialog`로 답을 넣고, 넣지 않았으면 취소로 봅니다.
- **본보기 자료(`fake`)가 쓰는 곳**: 사용자의 실제 파일이 화면에 나오거나 바뀌지 않게, 따로 지정하지 않으면 점검용 폴더(`HAVEN_AUTOMATION_HOME`) 안을 씁니다. 그 밖의 경로를 막지는 않습니다.
  - 파일 창과 저장 창은 다운로드 폴더 대신 점검용 폴더의 `files`(본보기 파일)에서 시작합니다.
  - 사용량 화면의 wslc 설정 파일은 점검용 폴더의 `wslc\settings.yaml`, 세션은 `wslc-cli-me`입니다. 실제 `settings.yaml`과 세션 디스크는 읽지도 쓰지도 않습니다.
  - `file_dialog`에 넣은 상대 경로는 `files` 기준이지만, 절대 경로는 그대로 씁니다. 예를 들어 로그 저장에 절대 경로를 답하면 `fake`에서도 그 자리에 실제 파일을 쓰고, 이미 있으면 덮어씁니다.
  - 파일 창의 경로 막대로 다른 폴더에 가면 사용자의 실제 파일 목록이 보입니다.
  - 그래서 점검기는 점검용 폴더 안이나 점검하려고 만든 파일만 고릅니다.
- **대화 상자가 열려 있을 때**: 그 뒤의 요소는 `snapshot`에서 빠지고(`include_hidden`이면 `behind-dialog`로 표시) 누르지 않습니다. 대화 상자를 끝내거나 `escape`로 닫은 뒤 누릅니다. 대화 상자에서 연 메뉴·고르기는 그대로 누를 수 있습니다.
- **`snapshot`에 없는 글자**: 표 칸이나 레이블 같은 평범한 글자는 빠질 수 있습니다. 이런 글자는 `screenshot`으로 읽고 좌표로 누릅니다.
- **언어**: 화면을 만들 때 정해지므로 바꾸려면 `launch`로 다시 띄웁니다.

## 가이드: 프롬프트와 리소스

에이전트에게 긴 지시문을 따로 넘기지 않아도 되도록, 점검 절차와 참고 자료를 MCP 서버가 직접 내줍니다.
내용은 `crates/haven-mcp/resources/`와 `src/guide.rs`에 있고 실행 파일에 들어갑니다.

| 종류 | 이름 | 내용 |
|---|---|---|
| 프롬프트 | `screen-review` | 본보기 자료로 모든 화면·대화 상자를 한국어·밝게, 영어·어둡게, 좁은 창에서 훑고 보고서를 쓴다 |
| 프롬프트 | `real-smoke` | 실제 엔진에 `haven-uitest-*`를 만들어 동작을 확인하고 지운다(인자 `docker_distros`, `HAVEN_MCP_ALLOW_REAL=1` 필요) |
| 프롬프트 | `check-change` | 바뀐 곳 하나를 두 언어·두 테마·좁은 창에서 확인한다(인자 `change`, `page`) |
| 리소스 | `haven://ids` | 화면별 요소 ID와 객체별 ID의 꼴(`toggle-<ID>` 등) |
| 리소스 | `haven://checklist` | 화면마다 볼 것, 언어·테마 조합, 보고 형식 |

- **Claude Desktop**: 입력창의 `+` 메뉴에서 haven-desktop의 프롬프트를 고릅니다. 리소스는 같은 메뉴에서 대화에 붙입니다.
- **Claude Code**: 프롬프트는 `/mcp__haven-desktop__screen-review` 같은 슬래시 명령입니다. 리소스는 `@haven-desktop:haven://ids`처럼 붙입니다.
- **다른 에이전트에 맡길 때**: "haven-desktop MCP의 `screen-review` 프롬프트대로 점검해 줘"라고만 하면 됩니다.
- **ID 목록 관리**: `haven-desktop`의 `tests/mcp_ids.rs`가 `ids.md`의 ID가 코드에 있는지 확인합니다. ID를 바꾸거나 지우면 이 테스트가 실패하므로 목록도 함께 고칩니다.
- 서버 안내문(`initialize`의 instructions)은 연결마다 대화에 들어가므로 짧게 둡니다: 작업 흐름, 안전 규칙, 위 가이드의 이름.

## 백엔드와 안전

- **`fake`(기본)**: 메모리 안의 본보기 컨테이너·이미지·볼륨과 가짜 Docker 엔진(Ubuntu-24.04)을 씁니다. 무엇을 눌러도 실제 엔진은 바뀌지 않습니다.
  - 본보기 자료는 스크린샷 테스트와 같은 것입니다(`src/demo.rs`).
- **`real`**: 사용자의 실제 wslc와, `launch`의 `docker_distros`에 적은 배포판 Docker Engine을 씁니다. MCP 서버가 `HAVEN_MCP_ALLOW_REAL=1`일 때만 허락합니다.
  - 허락한 뒤에는 앱이 모든 동작을 실제로 실행합니다. 아래 규칙은 MCP 서버가 점검기(에이전트)에게 주는 안내문이고, 코드가 막지는 않습니다. 지키지 않으면 기존 컨테이너도 멈추거나 지워질 수 있으니, 믿고 맡길 수 있는 점검기에만 켭니다.
  - 점검 전부터 있던 객체는 읽기만 합니다.
  - 새로 만드는 것은 `haven-uitest-*` 이름만 쓰고, 끝나면 지웁니다.
  - prune, 세션 종료, 세션 자원 설정 저장, 실제 계정으로 하는 레지스트리 로그인은 하지 않습니다.
  - 쉬던 wslc 세션은 깨어나는 데 10초 넘게 걸립니다. 띄운 직후에는 `wait`로 기다린 뒤 봅니다.
  - 여러 개를 고르는 일괄 동작, 정리(prune)·연결 관리처럼 기존 객체가 함께 보이는 화면에서는 ID로 `haven-uitest-*`만 가리킵니다.
- **어느 쪽이든**: 설정·로그·전송 기록은 점검용 폴더(`target\automation\debug\automation-home`)에 둡니다. 사용자 설정을 건드리지 않습니다.
  - Windows 알림(토스트·트레이 풍선)은 보내지 않습니다. 앱 안 알림은 그대로 보입니다.
  - 트레이 아이콘, 한 번에 하나만 뜨게 하는 잠금, 자동 시작도 쓰지 않습니다. 그래서 사용자가 쓰는 앱과 함께 떠도 서로 막지 않습니다.

## 개발

- 중계 테스트: `cargo test -p haven-mcp`
- 앱 쪽 테스트와 검사: `cargo clippy -p haven-desktop --features automation --all-targets`, `cargo test -p haven-desktop --features automation automation`. `scripts/check.ps1`도 이 둘을 돌립니다.
- MCP Inspector 같은 도구로 `target\automation\debug\haven-mcp.exe`를 바로 띄워 볼 수도 있습니다.
