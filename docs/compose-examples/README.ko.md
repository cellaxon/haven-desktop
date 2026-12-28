# Compose 예시

[English](README.md) | **한국어**

바로 고쳐 쓸 수 있는 작은 Compose 파일들입니다. CELLAXON Haven Desktop의 **컨테이너 → Compose**로 올리고,
고친 뒤에는 목록의 프로젝트 줄에서 파일을 다시 골라 올립니다. Haven Desktop이 `wslc`로 다루는
설정만 써서 미리 보기에 경고가 없고, Docker 엔진에 올리면 같은 파일을 `docker compose`가 씁니다.

| 파일 | 올리는 것 |
|---|---|
| [postgres.yaml](postgres.yaml) | `localhost:5432`의 PostgreSQL 17(상태 검사, 이름 있는 볼륨) |
| [web-db.yaml](web-db.yaml) | `site` 폴더를 `localhost:8080`으로 보여 주는 nginx(PostgreSQL이 정상이 된 뒤 시작). `tools` 프로필을 켜면 `localhost:8081`의 Adminer |
| [redis.yaml](redis.yaml) | `localhost:6379`의 Redis 7(append-only로 데이터 보존) |

`postgres.yaml`이나 `web-db.yaml`을 올리기 전에 [.env.example](.env.example)을 같은 폴더의 `.env`로
복사하고 암호를 바꾸세요. `.env`는 버전 관리에 넣지 마세요.

포트는 `127.0.0.1`에만 열어 다른 PC에서는 접속할 수 없습니다. 프로젝트를 내려도 이름 있는
볼륨(데이터)은 남습니다(볼륨도 지우도록 고른 경우에만 지웁니다).
