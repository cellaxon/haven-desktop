# Docker·Podman 사용자를 위한 CELLAXON Haven Desktop 안내

Haven Desktop은 Microsoft `wslc`의 창입니다. `wslc` 세션은 Docker와 같은 엔진으로 돌기 때문에,
Docker나 Podman을 써 봤다면 대부분은 아는 대로 됩니다. 이 문서는 이름이 다른 것, 다르게 동작하는
것, 아직 없는 것(그리고 대신할 방법)을 정리합니다.

wslc 3.0.5로 확인했습니다.

WSL 배포판 안에서 이미 Docker Engine을 쓰고 있다면 설정 → Docker 엔진에서 켜세요. 그 컨테이너·이미지·
볼륨·네트워크가 `wslc` 것과 함께 보입니다. 이 문서의 내용은 `wslc`에 대한 것이고, Docker 객체는
Docker대로 동작합니다.

## 명령 이름

| Docker / Podman | wslc | Haven Desktop |
|---|---|---|
| `docker ps -a` | `wslc list --all` | 컨테이너 화면 |
| `docker run -d …` | `wslc run --detach …` | 이미지 → 실행(▶), 고급 옵션 포함 |
| `docker start/stop/restart` | 같음 | 행의 버튼 또는 여러 개 골라서 |
| `docker kill` | 같음 | 컨테이너를 체크하고(하나만이어도) 선택 막대의 **강제 종료** |
| `docker rm` | `wslc remove` | 행의 버튼 또는 여러 개 골라서 |
| `docker logs -f` | `wslc logs --follow` | 컨테이너 상세 → 로그(따라가기, 복사, 저장) |
| `docker exec -it … sh` | `wslc exec --interactive --tty … sh` | 컨테이너 상세 → 터미널 또는 콘솔 |
| `docker attach` | `wslc attach` | 컨테이너 상세 → ⋯ → 연결 |
| `docker cp` | `wslc cp` | 컨테이너 상세 → 파일 |
| `docker stats` | `wslc stats` | 컨테이너 상세 → 사용량 |
| `docker images` | `wslc image list` | 이미지 화면 |
| `docker pull/push/tag/rmi` | `wslc pull/push/tag/rmi` | 이미지 화면 |
| `docker build` | `wslc build` | 이미지 → 빌드(Dockerfile, 빌드 인자, 빌드 단계) |
| `docker save/load` | `wslc save/load` | 이미지 → 저장, 더 보기 → 불러오기 |
| `docker export/import` | `wslc export/import` | 컨테이너 상세 → 내보내기, 이미지 → 더 보기 → 가져오기 |
| `docker volume …`, `docker network …` | 같음 | 볼륨·네트워크 화면 |
| `docker system prune` | 여러 `prune` 명령 | 사용량 → 정리할 것 고르기 |
| `docker compose up/down` | 없음 | 컨테이너 → Compose, 목록의 프로젝트 행 |
| `docker login` | `wslc registry login` | 이미지 → 더 보기 → 레지스트리 로그인 |
| `docker context use` | `wslc --session <이름>` | 아직 없음(아래 참고) |

## 다르게 동작하는 것

- **재시작 정책.** 3.1.0 전의 `wslc`는 `no`와 `always`만 받아 실행 양식에도 두 가지만 있습니다.
  Compose 파일의 `restart: unless-stopped`는 `always`로 바꾸고 `on-failure`는 무시하며, 둘 다
  시작하기 전에 경고로 보여 줍니다. 3.1.0부터는 네 가지 모두 Docker처럼 쓸 수 있습니다.
- **바인드 마운트는 Windows 경로.** 실행 양식에는 `C:\work\site:/usr/share/nginx/html`처럼,
  Compose 파일에는 상대 경로(Compose 파일 폴더 기준)로 적습니다.
- **Compose.** Haven Desktop이 Compose 파일을 직접 읽어 `wslc` 명령을 차례로 실행합니다.
  이미지, 포트, 볼륨, 서비스 이름 별칭이 붙는 네트워크, 조건이 있는 `depends_on`, 상태 검사,
  프로필, `.env` 치환, `build:`(context, dockerfile, args, target)를 지원합니다. 옮기지 못하는
  키(`deploy`, `secrets`, `configs` 등)는 미리 보기에 경고로 나옵니다. "만들 곳"에서 Docker 엔진을
  고르면 그 배포판의 `docker compose`가 파일 전체를 적용하며, 권한이나 접근 범위를 넓히는 설정은
  미리 보기에 이름을 적어 보입니다. 컨테이너에 표준 Compose
  라벨을 붙이므로 프로젝트별로 묶여 보입니다.
- **일부 명령은 세션의 Docker 엔진으로.** `wslc`에는 일시 중지, 프로세스(`top`), 바뀐
  파일(`diff`), 이미지로 만들기(`commit`), 이미지 기록, 제한 바꾸기(`update`) 명령이 없습니다.
  세션이 Docker 엔진으로 돌기 때문에 Haven Desktop은 이것들을 `wslc system session run docker …`로
  실행합니다. `wslc`가 문서로 약속한 기능은 아니어서, 나중 버전에서 없어지면 앱이 쓸 수 없다고
  알려 줍니다.

## 아직 없는 것과 대신할 방법

| 없는 것 | 까닭 | 대신 |
|---|---|---|
| 컨테이너 이름 바꾸기 | 세션 안에서 `docker rename`을 하면 `wslc`가 옛 이름을 그대로 둡니다 | ⋯ → 같은 설정으로 다시 만들기에서 이름을 바꿉니다 |
| 컨테이너의 포트·환경 변수·마운트 바꾸기 | Docker도 못 합니다 | ⋯ → 같은 설정으로 다시 만들기(양식이 채워지고 볼륨은 남습니다) |
| 메모리·CPU 제한 바꾸기 | — | ⋯ → 자원 제한 바꾸기(다시 만들지 않고 바로 적용) |
| Docker Hub 검색 | `wslc`에 없습니다 | hub.docker.com에서 찾아 이름을 이미지 → 받기에 붙여 넣습니다 |
| 컨텍스트(여러 엔진) | `wslc`는 대신 세션이 있습니다 | 앱은 기본 세션을 씁니다. 다른 세션은 설정 → wslc와 세션에 보입니다 |
| Docker API 소켓(`DOCKER_HOST`): VS Code Dev Containers, Testcontainers 등 | `wslc`가 Windows에 소켓을 열지 않습니다 | 아래 참고 |

### Docker API 소켓에 대해

세션의 엔진은 Windows가 아니라 세션 VM 안의 Unix 소켓에서 기다립니다.
`wslc system session run docker system dial-stdio`로 Windows에서 연결 하나씩 닿을 수는 있습니다.
하지만 그렇게 만든 컨테이너는 `wslc list`에 나오지 않고, 게시한 포트도 Windows로 이어지지
않습니다. 그래서 API로 컨테이너를 만든 뒤 그 포트에 붙는 도구(Testcontainers, Dev Containers)는 이
길로 쓸 수 없습니다. `wslc`가 소켓을 내줄 때까지는 `wslc`(또는 Haven Desktop)로 컨테이너를
실행하고, 도구에서는 게시한 포트로 연결하세요.

## 이미지와 데이터 옮기기

- **이미지:** Docker나 Podman에서 `docker save -o app.tar myapp:1.0`을 실행한 뒤, Haven Desktop의
  이미지 → 더 보기 → 불러오기에서 `app.tar`를 고릅니다. 이름과 태그가 그대로 남습니다.
- **볼륨:** 일회용 컨테이너로 데이터를 꺼냅니다. 예:
  `docker run --rm -v mydata:/data -v %cd%:/backup alpine tar czf /backup/mydata.tgz -C /data .`
  그다음 Haven Desktop에서 볼륨을 만들고, 그 볼륨을 붙인 컨테이너를 실행해 컨테이너 상세 → 파일로
  압축 파일을 올려 풉니다(또는 `wslc cp`).
- **Compose 프로젝트:** 같은 Compose 파일을 컨테이너 → Compose로 엽니다. `build:`가 있는 서비스는
  먼저 빌드합니다.
