# CELLAXON Haven Desktop

**English** | [한국어](README.ko.md)

A desktop app for managing containers with the `wslc` command-line tool that ships with
WSL. It covers the everyday work you would otherwise do in a terminal: containers, logs,
resource usage, images, volumes, networks and sessions.

> **Unofficial.** This project is not made by, affiliated with, or endorsed by Microsoft or Docker.
> See the [disclaimer](#disclaimer) below.

The user interface is in English and Korean. It follows the Windows display language (Korean if
Windows is in Korean, English otherwise); you can choose a language on the Settings page, and it
applies the next time the app starts. Diagnostic log messages are mostly in Korean.

![Container list with a Compose project and the details panel (dark theme)](docs/images/containers.png)

![Files window: a Windows folder and a container folder side by side (light theme)](docs/images/files.png)

## Features

- **Containers**: list with live updates, filter, group by label (for example Compose projects),
  start, stop, restart, kill, remove (one or many), prune stopped containers, details, and
  health-check status with a warning when a container turns unhealthy.
- **Files window** (Files button in the details): a Windows folder and a container folder side by side.
  Select several items and drag them across or use the middle buttons, or drop files from File
  Explorer. When names already exist, a table compares sizes and times and lets you pick what to
  overwrite. Copies use `wslc cp`; listing needs a shell and `stat` in the image.
- **Compose**: `wslc` has no Compose, so the app reads a Compose file and runs the equivalent
  `network create`, `volume create` and `run` commands, then lets you take the project down again.
  It covers the common keys (image, ports, volumes, networks, depends_on, environment and `.env`,
  health checks, restart, `build`, …). Keys it doesn't support (deploy, secrets, …) are shown as
  warnings before anything runs. Ready-made examples are in [docs/compose-examples](docs/compose-examples/README.md).
- **Activity**: what happened to containers, images, volumes and networks while the app ran
  (starts, exits with their exit codes, health changes, pulls), with filters and search.
- **File transfers**: a record of files sent to and received from containers, image tar save and
  load, and filesystem export and import, with full paths, size and result. Show in Explorer, retry
  a failed transfer, search and filter.
- **Notifications**: Windows notifications while the window isn't in front, when a container turns
  unhealthy or stops unexpectedly and when a long image job finishes (each kind can be turned off).
- **Logs and usage**: follow logs with filter and copy; CPU and memory per container with a short history.
- **Terminal**: open a shell in a running container in an app window (the bundled D2Coding font or
  any monospaced font, colors, Korean input and output,
  resizing, scrollback, selection and copy/paste), or in a Windows console window. If you close the
  window while the shell is still running, `wslc` 3.0.5 leaves that shell process inside the container
  until the container stops; type `exit` first to end it cleanly.
- **Images**: pull (with progress and cancel), build from a Dockerfile, push, save to and load
  from a tar file, tag, run a container from an image, remove, prune, inspect, and check whether a
  tag has a newer image in its registry (on request; public images only).
- **Registries**: log in and out. The password is passed to `wslc` on standard input only; it never
  appears in command arguments or the diagnostic log, and the app doesn't store it.
- **Volumes and networks**: create, inspect, remove, prune; connect containers to networks.
- **Usage**: how much of the Windows drive the session disk takes, usage inside the session and
  an estimate of the space you could reclaim, plus the session resource settings (disk limit,
  memory, CPUs, idle timeout) from the [wslc settings file](https://learn.microsoft.com/windows/wsl/wsl-container-settings).
  The app edits only the keys you change and keeps a `.bak` copy of the original file. It doesn't
  compact the disk: `wslc` has no compaction command yet, and doing it by hand needs the session
  stopped and administrator rights.
- **Docker Engine in WSL distributions**: turn on, under Settings → Docker engines, a WSL
  distribution where you installed Docker Engine (docker-ce); its containers, images, volumes and
  networks then appear together with `wslc`'s, marked with the distribution's name, and the same
  actions work on them. Pull, build, run, create a volume or network, and bring up a Compose file in
  the engine you pick ("Create in"); Compose projects there use that distribution's `docker compose`.
  Prune and Clean up only touch `wslc`. Docker Desktop isn't supported, and the app doesn't install
  or change Docker.
- **Settings**: a tree with `wslc` and session versions (sessions can be ended), Docker engines, app
  settings (theme, language, refresh interval, grouping labels, terminal font, size, line height,
  scrollback, cursor and shell, background behavior) and the diagnostic log.

Every destructive action asks for confirmation first.

Coming from Docker or Podman? See [Haven Desktop for Docker and Podman users](docs/docker-users.md)
for command names, differences and workarounds.

## Requirements

- Windows 10 or 11, x64
- WSL with `wslc` 3.0.5 or later on `PATH`. The app shows a setup guide if `wslc` is missing or too old.
  To use a `wslc` somewhere else, set `HAVEN_DESKTOP_WSLC` to its full path.

## Install

Haven Desktop will be available from the Microsoft Store. There is no release yet.

## Build from source (maintainers)

You need:

- [Rust](https://rustup.rs/) (stable, MSVC toolchain)
- Visual Studio Build Tools with the "Desktop development with C++" workload, which includes the
  Windows SDK (`rc.exe` is used to embed the icon and version information)

```bash
cargo build --release
```

The executable is `target/release/haven-desktop.exe`. The first build compiles the GPUI UI
framework and takes a long time (about 20 minutes on a typical laptop); later builds are fast.

Run the tests (they use a fake backend and don't need `wslc`):

```bash
cargo test --workspace
```

## Where the app keeps its files

| What | Where |
|---|---|
| Settings | `%APPDATA%\haven-desktop\settings.json` |
| Diagnostic log | `%LOCALAPPDATA%\haven-desktop\logs\haven-desktop.log` |
| Activity history | `%LOCALAPPDATA%\haven-desktop\activity.jsonl` (container and image names, exit codes) |
| File transfer log | `%LOCALAPPDATA%\haven-desktop\transfers.jsonl` (full paths of files moved in and out, results; not roamed) |
| Notification app ID (zip and source builds) | `HKCU\Software\Classes\AppUserModelId\CELLAXON.HavenDesktop`, `%LOCALAPPDATA%\haven-desktop\toast-icon.png` and the Start menu shortcut `%APPDATA%\Microsoft\Windows\Start Menu\Programs\CELLAXON Haven Desktop.lnk` |

Windows 10 shows notifications from apps outside the Store only once the Start menu knows the app,
so zip builds and release builds from source add that shortcut (debug builds don't). Without the
shortcut, or until Windows picks it up, notifications appear as a balloon from the tray icon instead.

To remove a zip or source build completely, delete the folders and shortcut above and the registry key
(`reg delete HKCU\Software\Classes\AppUserModelId\CELLAXON.HavenDesktop /f`). The Microsoft Store
version removes its own data when uninstalled.

Development builds from before the rename (WSLC Desktop) kept these in `wslc-desktop` folders;
the app moves them, and a "start at sign-in" registration, to the new name the first time it starts.

When the app is installed as an MSIX package (Microsoft Store), the settings, diagnostic log,
activity history and file transfer log are all in the package's own data folder,
`%LOCALAPPDATA%\Packages\<package family name>\LocalState`, and Windows removes them when the app is
uninstalled. **Settings** → **Diagnostics** shows the exact paths and how the app was
installed.

The diagnostic log records the `wslc` commands the app runs and how they ended. Environment
variable values, build arguments and registry passwords are masked. When you report a problem, use
**Make a copy to send** on the Settings page: it writes `haven-desktop-report.log` next to the log,
with your user folder, user name and computer name masked as well. Look it over before sending it.

Only one copy of the app runs at a time; starting it again brings the existing window to the front.

The app has a notification area (tray) icon showing how many containers are running. Closing the
window hides it to the tray; choose **Quit** from the tray menu to exit. On the Settings page you can
make the close button quit instead, and turn on starting at Windows sign-in (the app then starts
in the tray without a window). The Microsoft Store version is turned on under Windows Settings →
Apps → Startup instead.

## Project layout

- `crates/wslc-core`: the `wslc` wrapper. Runs commands, parses their JSON output, and has no UI code.
- `crates/haven-desktop`: the app, built with GPUI (the UI framework of the
  [Zed](https://github.com/zed-industries/zed) editor) through
  [GPUI Kit](https://github.com/longbridge/gpui-kit).
- `crates/haven-fonts`: the bundled D2Coding font, kept apart so that it is compiled only once.
- `crates/haven-mcp`: an MCP server that lets an AI agent drive a test build of the app
  ([docs/automation.md](docs/automation.md), in Korean). It isn't part of the released app.

## Feedback and security

This project doesn't accept outside code contributions. Bug reports and suggestions are welcome
at contact@cellaxon.com. Report security problems as described in [SECURITY.md](SECURITY.md).
What the app does with information is in the [privacy policy](docs/privacy.md). For help, see the [Haven Desktop page](https://cellaxon.com/products/haven-desktop/).
Notes for the maintainers on building and testing are in [DEVELOPMENT.md](DEVELOPMENT.md).

## Disclaimer

CELLAXON Haven Desktop is an independent project by CELLAXON Inc. It is not a Microsoft product and is not
endorsed, sponsored or supported by Microsoft. Microsoft, Windows and WSL are trademarks of the
Microsoft group of companies; this project uses these names only to say what it works with. The app
does not include or change `wslc` or WSL; it runs the `wslc` command you already have installed.
Docker is a trademark of Docker, Inc.; CELLAXON Haven Desktop is not affiliated with Docker, Inc. and only runs
the Docker Engine you installed in a WSL distribution.

The app can remove containers, images and volumes and overwrite files when you confirm it. It is
provided "as is", without warranty of any kind, as stated in the license below. Keep backups of data
you care about. Questions about this app go to CELLAXON Inc., not to Microsoft.

## License

Copyright (c) 2026 CELLAXON Inc. The code of Haven Desktop is released under the
[MIT License](LICENSE).

The MIT License covers only our own code. Everything else keeps its own license:

- Dependencies (such as GPUI and GPUI Kit, Apache-2.0): the license named in each package.
- The bundled D2Coding font: SIL Open Font License 1.1 ([assets/fonts](assets/fonts/README.md)).
- Color themes taken from other projects: the MIT License of each project, with its own copyright
  notice ([assets/themes](assets/themes/README.md)).

Their notices ship with the app (`THIRD-PARTY-NOTICES.txt`, generated by
`scripts/third-party-notices.ps1`).
