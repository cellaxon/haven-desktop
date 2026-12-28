# CELLAXON Haven Desktop

[English](README.md) | **한국어**

WSL에 들어 있는 명령줄 도구 `wslc`로 컨테이너를 관리하는 데스크톱 앱입니다. 컨테이너, 로그, 자원
사용량, 이미지, 볼륨, 네트워크, 세션처럼 터미널에서 하던 일상적인 작업을 화면에서 할 수 있습니다.

> **비공식 프로젝트입니다.** Microsoft나 Docker가 만들거나 후원·보증하는 제품이
> 아닙니다. 아래 [면책 조항](#면책-조항)을 보세요.

이 문서는 영문 [README.md](README.md)를 줄여 옮긴 것입니다. 내용이 다르면 영문판이 기준입니다.
소스에서 빌드하는 방법(관리자용)은 영문 문서([README.md](README.md#build-from-source-maintainers),
[DEVELOPMENT.md](DEVELOPMENT.md))를 보세요.

화면은 한국어와 영어로 나옵니다. Windows 표시 언어를 따르며(Windows가 한국어면 한국어, 아니면 영어),
설정 화면에서 직접 고를 수 있습니다. 바꾼 언어는 다음에 앱을 시작할 때 적용됩니다.

![컨테이너 목록과 상세 패널(어두운 테마)](docs/images/containers.png)

![파일 창: Windows 폴더와 컨테이너 폴더를 나란히(밝은 테마)](docs/images/files.png)

## 기능

- **컨테이너**: 실시간으로 바뀌는 목록, 필터, 라벨로 묶기(Compose 프로젝트 등), 시작·중지·다시 시작·
  강제 종료·삭제(여러 개 한꺼번에), 중지된 컨테이너 정리, 상세 정보, 상태 검사 결과(비정상이 되면
  알림).
- **파일 창**: 상세의 "파일" 버튼으로 엽니다. 왼쪽은 Windows 폴더, 오른쪽은 컨테이너 폴더입니다.
  여러 개를 골라 끌어다 놓거나 가운데 버튼으로 주고받고, 탐색기에서 끌어 놓아도 올라갑니다. 같은
  이름이 있으면 양쪽의 크기와 수정 시각을 표로 보여 주고 골라서 덮어쓰게 합니다. 목록을 읽으려면
  이미지 안에 셸과 `stat`이 있어야 합니다.
- **Compose**: `wslc`에는 Compose가 없어서, 앱이 Compose 파일을 읽어 같은 일을 하는 `network create`,
  `volume create`, `run` 명령을 차례로 실행합니다. 프로젝트를 다시 내릴 수도 있습니다. 자주 쓰는 설정
  (image, ports, volumes, networks, depends_on, environment와 `.env`, 상태 검사, restart 등)을
  다루고, `build`도 지원합니다. 다루지 않는 설정(deploy, secrets 등)은 실행 전에 경고로 보여 줍니다.
  바로 쓸 수 있는 예시는 [docs/compose-examples](docs/compose-examples/README.ko.md)에 있습니다.
- **활동**: 앱이 켜져 있는 동안 컨테이너·이미지·볼륨·네트워크에 생긴 일(시작, 종료 코드와 함께 끝남,
  상태 검사 변화, 이미지 받기 등)을 필터와 검색으로 봅니다.
- **파일 전송**: 컨테이너와 주고받은 파일, 이미지 tar 저장·불러오기, 파일 시스템 내보내기·가져오기를
  전체 경로·크기·결과와 함께 기록합니다. 탐색기에서 보기, 실패한 전송 다시 시도, 검색과 필터를
  쓸 수 있습니다.
- **알림**: 창이 앞에 있지 않을 때 컨테이너가 비정상이 되거나 뜻밖에 멈추면, 또 긴 이미지 작업이
  끝나면 Windows 알림을 보냅니다(종류별로 끌 수 있음).
- **로그와 사용량**: 로그 따라가기·필터·복사, 컨테이너별 CPU와 메모리(짧은 기록 포함).
- **터미널**: 실행 중인 컨테이너의 셸을 앱 창(색, 한글 입력과 출력, 크기 조절, 스크롤, 선택과 복사·
  붙여넣기)이나 Windows 콘솔 창에서 엽니다. 셸이 도는 중에 창을 닫으면 `wslc` 3.0.5는 그 셸을
  컨테이너가 멈출 때까지 남겨 두니, 먼저 `exit`로 끝내세요.
- **이미지**: 받기(진행 표시와 취소), Dockerfile로 빌드, 올리기, tar 파일로 저장·불러오기, 태그,
  이미지로 컨테이너 실행, 삭제, 정리, 상세 보기, 레지스트리에 새 버전이 있는지 확인(누를 때만,
  로그인 없이 볼 수 있는 이미지).
- **레지스트리**: 로그인과 로그아웃. 암호는 `wslc`의 표준 입력으로만 넘기며 명령 인자나 진단 로그에
  남지 않고, 앱이 저장하지도 않습니다.
- **볼륨과 네트워크**: 만들기, 상세 보기, 삭제, 정리, 컨테이너를 네트워크에 연결.
- **사용량**: 세션 디스크가 Windows 드라이브를 얼마나 쓰는지, 세션 안의 사용량과 비울 수 있는 양의
  추정치, 그리고 [wslc 설정 파일](https://learn.microsoft.com/windows/wsl/wsl-container-settings)의 세션
  자원 설정(디스크 한도, 메모리, CPU, 유휴 시간). 바꾼 항목만 고치고 원본은 `.bak`로 남깁니다.
- **WSL 배포판의 Docker Engine**: 설정 → Docker 엔진에서 Docker Engine(docker-ce)을 설치한 WSL
  배포판을 켜면, 그 컨테이너·이미지·볼륨·네트워크가 `wslc` 것과 함께 배포판 이름 표시와 함께 보이고
  같은 동작을 쓸 수 있습니다. 받기·빌드·실행·볼륨과 네트워크 만들기·Compose 올리기는 고른 엔진
  ("만들 곳")에서 하고, 그 배포판의 Compose 프로젝트는 그 배포판의 `docker compose`가 다룹니다.
  정리는 `wslc` 것만 합니다. Docker Desktop은 대상이 아니며, 앱은 Docker를 설치하거나 바꾸지 않습니다.
- **설정**: 왼쪽 트리로 `wslc`와 세션(세션 종료), Docker 엔진, 앱 설정(테마, 언어, 갱신 주기,
  묶음 라벨, 터미널 글꼴·크기·줄 간격·스크롤 기록·커서·셸, 백그라운드 실행), 진단 로그를 나눠 봅니다.

되돌릴 수 없는 동작은 모두 실행 전에 확인을 받습니다.

Docker나 Podman을 쓰다 왔다면 [Docker·Podman 사용자를 위한 안내](docs/docker-users.ko.md)에서 명령 이름,
다른 점, 대신할 방법을 보세요.

## 요구 사항

- Windows 10 또는 11, x64
- `PATH`에 있는 `wslc` 3.0.5 이상(WSL에 포함). `wslc`가 없거나 오래됐으면 앱이 설치 안내를 보여
  줍니다. 다른 위치의 `wslc`를 쓰려면 `HAVEN_DESKTOP_WSLC`에 전체 경로를 넣으세요.

## 설치

Microsoft Store에서 받을 수 있게 할 예정입니다. 아직 릴리스가 없습니다.

## 앱이 파일을 두는 곳

| 무엇 | 위치 |
|---|---|
| 설정 | `%APPDATA%\haven-desktop\settings.json` |
| 진단 로그 | `%LOCALAPPDATA%\haven-desktop\logs\haven-desktop.log` |
| 활동 기록 | `%LOCALAPPDATA%\haven-desktop\activity.jsonl`(컨테이너·이미지 이름, 종료 코드) |
| 파일 전송 기록 | `%LOCALAPPDATA%\haven-desktop\transfers.jsonl`(주고받은 파일의 전체 경로, 결과. 로밍하지 않음) |
| 알림 앱 ID(zip·소스 빌드) | `HKCU\Software\Classes\AppUserModelId\CELLAXON.HavenDesktop`, `%LOCALAPPDATA%\haven-desktop\toast-icon.png`, 시작 메뉴 바로가기 `%APPDATA%\Microsoft\Windows\Start Menu\Programs\CELLAXON Haven Desktop.lnk` |

Windows 10은 Store 밖의 앱 알림을 시작 메뉴가 그 앱을 알아야 화면에 보이므로, zip 빌드와
소스에서 만든 릴리스 빌드는 이 바로가기를 만듭니다(디버그 빌드는 만들지 않습니다). 바로가기가 없거나
Windows가 아직 알아보지 못하면 트레이 아이콘의 풍선으로 알립니다.

zip·소스 빌드를 완전히 지우려면 위 폴더·바로가기와 레지스트리 키를 지우세요
(`reg delete HKCU\Software\Classes\AppUserModelId\CELLAXON.HavenDesktop /f`). Store 판은 제거할 때
스스로 지웁니다.

MSIX 패키지(Microsoft Store)로 설치하면 설정, 진단 로그, 활동 기록, 파일 전송 기록이 모두
패키지 데이터 폴더(`%LOCALAPPDATA%\Packages\<패키지 패밀리 이름>\LocalState`)에 있고, 앱을 제거하면 Windows가 함께
지웁니다. 정확한 경로와 설치 방식은 **설정** → **진단**에 나옵니다.

진단 로그에는 앱이 실행한 `wslc` 명령과 결과가 남습니다. 환경 변수 값, 빌드 인자, 레지스트리 암호는
가려집니다. 문제를 알릴 때는 설정 화면의 **보낼 사본 만들기**를 누르세요. 사용자 폴더·이름·컴퓨터
이름까지 가린 `haven-desktop-report.log`를 로그 옆에 만듭니다. 보내기 전에 한 번 훑어봐 주세요.

앱은 하나만 실행됩니다. 다시 실행하면 이미 떠 있는 창이 앞으로 옵니다.

알림 영역(트레이)에 실행 중인 컨테이너 수를 보여 주는 아이콘이 있습니다. 창을 닫으면 트레이로
숨고, 끝내려면 트레이 메뉴의 **끝내기**를 고릅니다. 설정 화면에서 닫기 버튼으로 바로 끝내게 하거나,
Windows 로그인 때 트레이로 자동 시작하게 할 수 있습니다(Store 판은 Windows 설정 → 앱 → 시작 프로그램).

## 문제 신고와 보안

외부 코드 기여는 받지 않습니다. 버그 신고와 제안은 contact@cellaxon.com으로 보내 주세요(한국어 가능).
보안 문제는 [SECURITY.md](SECURITY.md)의 방법으로 알려 주세요.
앱이 정보를 다루는 방식은 [개인정보 처리방침](docs/privacy.ko.md)에 있습니다. 도움말은 [Haven Desktop 페이지](https://cellaxon.com/ko/products/haven-desktop/)에 있습니다.

## 면책 조항

CELLAXON Haven Desktop은 CELLAXON Inc.의 독립 프로젝트입니다. Microsoft의 제품이 아니며 Microsoft가 보증,
후원, 지원하지 않습니다. Microsoft, Windows, WSL은 Microsoft 그룹의 상표이며, 이 프로젝트는 무엇과
함께 동작하는지 설명하는 데에만 이 이름을 씁니다. 앱은 `wslc`나 WSL을 포함하거나 바꾸지 않고, 이미
설치된 `wslc` 명령을 실행할 뿐입니다. Docker는 Docker, Inc.의 상표입니다. CELLAXON Haven Desktop은 Docker, Inc.와
관계가 없으며, 사용자가 WSL 배포판에 설치한 Docker Engine을 실행할 뿐입니다.

앱은 사용자가 확인하면 컨테이너·이미지·볼륨을 지우고 파일을 덮어쓸 수 있습니다. 아래 라이선스에
적힌 대로 어떠한 보증도 없이 "있는 그대로" 제공됩니다. 중요한 데이터는 따로 백업해 두세요. 이 앱에
관한 문의는 Microsoft가 아니라 CELLAXON Inc.로 해 주세요.

## 라이선스

Copyright (c) 2026 CELLAXON Inc. Haven Desktop의 코드는 [MIT 라이선스](LICENSE)로 공개합니다(영문 원문이
기준).

MIT 라이선스는 우리가 만든 코드에만 적용됩니다. 나머지는 각자의 라이선스를 그대로 따릅니다.

- 의존성(GPUI와 GPUI Kit은 Apache-2.0 등): 패키지마다 적힌 라이선스
- 함께 넣은 D2Coding 글꼴: SIL Open Font License 1.1([assets/fonts](assets/fonts/README.md))
- 다른 프로젝트에서 가져온 색 테마: 각 프로젝트의 MIT 라이선스와 저작권 고지([assets/themes](assets/themes/README.md))

고지문은 앱과 함께 배포됩니다(`THIRD-PARTY-NOTICES.txt`).
