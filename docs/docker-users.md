# CELLAXON Haven Desktop for Docker and Podman users

Haven Desktop is a window for Microsoft's `wslc`. If you know Docker or Podman, most things work the
way you expect, because a `wslc` session runs a Docker-compatible engine. This page lists what is
named differently, what works differently, and what isn't there yet (with the workaround).

Checked with wslc 3.0.5.

Already running Docker Engine inside a WSL distribution? Turn it on under Settings → Docker engines
and its containers, images, volumes and networks show beside `wslc`'s. Everything on this page is
about `wslc`; Docker objects behave like Docker.

## Command names

| Docker / Podman | wslc | In Haven Desktop |
|---|---|---|
| `docker ps -a` | `wslc list --all` | Containers page |
| `docker run -d …` | `wslc run --detach …` | Images → Run (the ▶ button), with Advanced options |
| `docker start/stop/restart` | same | Row buttons, or select several |
| `docker kill` | same | Tick the container(s), even just one, and press **Kill** on the selection bar |
| `docker rm` | `wslc remove` | Row button, or select several |
| `docker logs -f` | `wslc logs --follow` | Container details → Logs (Follow, Copy, Save) |
| `docker exec -it … sh` | `wslc exec --interactive --tty … sh` | Container details → Terminal or Console |
| `docker attach` | `wslc attach` | Container details → ⋯ → Attach |
| `docker cp` | `wslc cp` | Container details → Files |
| `docker stats` | `wslc stats` | Container details → Usage |
| `docker images` | `wslc image list` | Images page |
| `docker pull/push/tag/rmi` | `wslc pull/push/tag/rmi` | Images page |
| `docker build` | `wslc build` | Images → Build (Dockerfile, build args, target stage) |
| `docker save/load` | `wslc save/load` | Images → Save, More → Load |
| `docker export/import` | `wslc export/import` | Container details → Export, Images → More → Import |
| `docker volume …`, `docker network …` | same | Volumes and Networks pages |
| `docker system prune` | several `prune` commands | Usage → Choose what to clean up |
| `docker compose up/down` | none | Containers → Compose, and the project's row in the list |
| `docker login` | `wslc registry login` | Images → More → Registry sign-in |
| `docker context use` | `wslc --session <name>` | Not yet (see below) |

## What works differently

- **Restart policy.** `wslc` before 3.1.0 accepts only `no` and `always`, so the run form offers
  those two. In Compose files `restart: unless-stopped` becomes `always` and `on-failure` is
  ignored; both are listed as warnings before anything starts. From 3.1.0 on, all four work as in
  Docker.
- **Bind mounts use Windows paths.** Write `C:\work\site:/usr/share/nginx/html` in the run form,
  or a relative path in a Compose file (relative to the Compose file's folder).
- **Compose.** Haven Desktop reads the Compose file itself and runs `wslc` commands in order:
  images, ports, volumes, networks with service-name aliases, `depends_on` with conditions,
  health checks, profiles, `.env` interpolation and `build:` (context, dockerfile, args, target).
  Keys it can't map (for example `deploy`, `secrets`, `configs`) are listed as warnings in the
  preview. With a Docker engine picked under "Create in", that distribution's `docker compose` applies
  the whole file instead, and the preview names settings that widen privileges or access. Containers get the standard Compose labels, so they group by project.
- **Some commands go through the session's Docker engine.** `wslc` has no command for pause,
  processes (`top`), changed files (`diff`), commit, image history or changing limits (`update`).
  Haven Desktop runs these with `wslc system session run docker …`, which works because the
  session runs a Docker engine. This isn't a documented part of `wslc`; if a later version drops
  it, the app says the feature isn't available.

## Not there yet, and what to do instead

| Missing | Why | Instead |
|---|---|---|
| Rename a container | `docker rename` inside the session confuses `wslc` (it keeps the old name) | ⋯ → Recreate with the same settings, and change the name in the form |
| Change ports, environment variables or mounts of a container | Docker can't do this either | ⋯ → Recreate with the same settings (the form is filled in; volumes are kept) |
| Change memory or CPU limits | — | ⋯ → Change resource limits (applies without recreating) |
| Docker Hub search | not in `wslc` | Search on hub.docker.com, then paste the name into Images → Pull |
| Contexts (several engines) | `wslc` has sessions instead | The app uses the default session; other sessions are listed under Settings → wslc and sessions |
| Docker API socket (`DOCKER_HOST`) for tools like VS Code Dev Containers or Testcontainers | `wslc` doesn't expose one on Windows | See below |

### About the Docker API socket

The session's engine listens on a Unix socket inside the session VM, not on Windows. It is
reachable from Windows one connection at a time with
`wslc system session run docker system dial-stdio`, but containers created that way aren't
shown by `wslc list` and their published ports aren't forwarded to Windows. So tools that create
containers through the API and then connect to their ports (Testcontainers, Dev Containers) don't
work through it. Until `wslc` offers a socket, use `wslc` (or Haven Desktop) to run containers and
connect to their published ports from your tools.

## Moving your images and data over

- **Images:** in Docker or Podman run `docker save -o app.tar myapp:1.0`, then in Haven Desktop
  Images → More → Load and pick `app.tar`. The image keeps its name and tags.
- **Volumes:** copy the data out with a throwaway container, for example
  `docker run --rm -v mydata:/data -v %cd%:/backup alpine tar czf /backup/mydata.tgz -C /data .`,
  then create the volume in Haven Desktop, run a container with it and use Container details →
  Files to upload and unpack the archive (or `wslc cp`).
- **Compose projects:** open the same Compose file with Containers → Compose. Services with
  `build:` are built first.
