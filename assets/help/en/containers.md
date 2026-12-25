# Containers

**Use it to**: see your running programs (containers), start and stop them, read their logs or look inside.

![Containers screen](shots/containers.png)

## Reading the list

| Column | Meaning |
|---|---|
| Name | The container's name. When Docker Engine is shown too, an engine badge sits beside it: a distribution name (e.g. `Ubuntu-24.04`, hover to see **Docker**) means Docker Engine, `wslc` means wslc. |
| Image | Which blueprint (image) it was made from |
| State | Green dot = running, grey = stopped, yellow = busy, red = a problem. "Healthy/Unhealthy" is the result of the container's own health check. |
| CPU, Memory | What it uses while running |
| Status | When it started, or when and with which code it ended (code 0 means a normal finish) |

- Type a name, image or state ("Running", "Unhealthy", ...) in **Search** to filter.
- **Group by project** groups containers that were brought up together (Compose projects). The buttons on a group row restart or bring down the whole group.

## Everyday tasks

- **Run a new one**: press **Run** at the top right and type an image (e.g. `nginx:1.27`). It is the same form as **▶ (Run)** on the Images screen.
- **Start and stop**: the **▶ (Start)**, **■ (Stop)** and **↻ (Restart)** buttons on the right of each row.
- **Remove**: press the trash button (it turns red when you point at it), then the red **Remove** button in the confirmation dialog. A running container is stopped first.
- **Several at once**: tick the boxes on the left and a bar appears above the list to start, stop, restart, kill or remove them together. Kill is only on this bar, so tick a single container to kill just that one.
- **Remove all stopped ones**: **Prune stopped** at the top. It tells you how many first (wslc containers only).

## Details

Click a name to open the details on the right. The panel keeps its width when you switch tabs; drag its left edge to make it wider or narrower (double-click for the default width). The width is remembered. In a narrow window the details open on top of the list, so the list keeps its full width. Close them with the X at the top right or **Esc**.

![Container details](shots/container-detail.png)

- **Info** tab: state, image, command, published ports (open in browser, copy address), mounted folders and volumes, networks, environment variables (values appear only after **Show values**), labels and the raw information (JSON).
- **Logs** tab: what the program has written. With **Follow** on, the view keeps up with new lines. You can search, copy and save to a file. It loads the last 500 lines first; pick from 100 to 10,000 with the **Last 500 lines** button. If lines come in too fast to read, press **Pause**: new lines are kept aside, not dropped, and are added when you press it again.
- **Usage** tab: CPU and memory graphs plus network and disk activity while it runs.

Buttons at the top:

- **Terminal** opens a window for typing commands inside the container (for people who know Linux commands). **Console** does the same in a Windows console window.
- **Files** puts a Windows folder and a container folder side by side for copying files. See [File transfers](help:transfers).
- **Export** saves all files of a stopped container as a single tar file.
- **⋯ (More)**: pause and resume, running processes, changed files, **Recreate with the same settings** (handy when you want to change a setting), **Save as image** (the current state), **Change resource limits** (memory and CPU), **Attach** (advanced).

## Bringing up several containers (Compose)

**Compose** at the top lets you pick a Compose file (`compose.yaml`), shows what will be created, then brings it all up. Use it for containers that belong together, such as a website and its database. While it's bringing things up, **Stop** halts it; what was created so far is kept, and bringing up again skips finished parts.

If you turned on Docker Engine, you can pick that distribution under **Create in** to bring the project up with its own `docker compose`. The dialog then shows image pulls and container creation as they happen, and **Stop** halts it. Images pulled and containers created so far are kept; bringing up again finishes the rest.

In that case `docker compose` applies the whole file, including settings the preview doesn't show. Settings that give containers more privileges or access, such as `privileged` or `include`, are listed in a red box. Check them if the file came from someone else.
