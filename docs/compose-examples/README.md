# Compose examples

**English** | [한국어](README.ko.md)

Small Compose files to start from. Bring one up with **Containers → Compose** in CELLAXON Haven Desktop, or
pick the file again from the project's row to bring it up after a change. They only use keys that
Haven Desktop supports with `wslc`, so the preview shows no warnings; the same files also work with
`docker compose` when you bring them up in a Docker engine.

| File | What it starts |
|---|---|
| [postgres.yaml](postgres.yaml) | PostgreSQL 17 on `localhost:5432` with a health check and a named volume |
| [web-db.yaml](web-db.yaml) | nginx on `localhost:8080` serving the `site` folder, started once PostgreSQL is healthy; Adminer on `localhost:8081` with the `tools` profile |
| [redis.yaml](redis.yaml) | Redis 7 on `localhost:6379` with append-only persistence |

Before bringing up `postgres.yaml` or `web-db.yaml`, copy [.env.example](.env.example) to `.env` in
the same folder and set your own password. Keep `.env` out of version control.

Ports are published on `127.0.0.1` only, so nothing is reachable from other PCs. Taking a
project down keeps its named volumes (your data) unless you choose to remove volumes.
