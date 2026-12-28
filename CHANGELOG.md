# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

Not released yet: this section describes what the first release will contain. CELLAXON Haven Desktop is open
source under the MIT License (see `LICENSE`) and will be distributed through the Microsoft Store. It
needs Windows 10 2004 or later with WSL and `wslc` 3.0.5 or later; without them it shows a setup
guide.

Development builds were called WSLC Desktop. Their settings, logs and start-at-sign-in registration
are moved to the new `haven-desktop` names on first start, and the old `WSLC_DESKTOP_*`
environment variables are still read.

### Added

- **Containers**
  - Live list (events, with polling when they drop): filter, sorting, grouping by label (Compose
    projects), health state, CPU and memory.
  - Actions: start, stop, restart, kill and remove, one at a time or for several selected
    containers, and pruning of stopped containers.
  - Details panel: state, health check results, image, command, ports, mounts, networks,
    environment variables (masked until you show them), labels and the raw JSON.
  - The details panel keeps one width across its tabs (sized for the logs) and can be resized by
    dragging its left edge; the width is remembered. Page headers wrap their buttons when narrow.
- **Logs and usage**: follow logs with filter, copy and save to a file. Choose how many recent
  lines to load (100 to 10,000), and pause to read while new lines are held back. CPU and memory history per
  container.
- **Terminal**: a shell in a container in an app window (colors, Korean input, resizing,
  scrollback, selection, paste) or in a Windows console window. Font, size, line height,
  scrollback and cursor can be set, and the D2Coding font (SIL Open Font License 1.1) is bundled.
- **Files window**: a Windows folder and a container folder side by side.
  - Upload and download several items with the middle buttons, by dragging across, or by dropping
    files from File Explorer. Each list works with the keyboard.
  - When names already exist, a table compares both sides so you can choose what to overwrite.
  - Double-click a container file to preview it read-only (text files, first 256 KiB). It is read
    inside the container, so nothing is copied to Windows or opened with a Windows program.
  - Dropping files or a folder from File Explorer on the Windows side opens that place (no copy).
- **File transfers page**
  - Records uploads, downloads, image tar save and load, and filesystem export and import, with
    full paths, size and result.
  - Show in Explorer, try a failed or cancelled transfer again, filter and search.
  - Cancel a transfer in progress (files window or this page): the running copy is stopped, the
    rest is skipped, and a partly downloaded new file is removed.
- **Images**
  - Pull with progress and cancel, build (with target stage and build args), push, tag, save and
    load tar files, import a filesystem tar, run a container, remove (one or several), prune and
    inspect.
  - Build history.
  - **Check for updates**: asks each image's registry, anonymously, whether its tag points to a
    newer image, and offers to pull the changed ones.
- **Run a container**: ports, volumes, environment variables, command and restart policy. Advanced
  options cover network and alias, limits, working folder, user, entrypoint, host name, env file,
  labels, health check, GPUs, `-it` and extra options.
  - Recreate an existing container with the same settings.
  - Restart policies "Unless stopped" and "On failure" with `wslc` 3.1.0 or later and on Docker
    engines. The details panel shows the policy and how many times it restarted the container.
    Compose files use `unless-stopped` and `on-failure` as written on `wslc` 3.1.0 or later.
  - Through the Docker engine inside the wslc session: pause and resume, processes, changed files,
    commit, and memory and CPU limits.
- **Compose**: bring up a project from a Compose file.
  - Covers images, `build`, ports, volumes, networks with aliases, `depends_on` with
    healthy/completed conditions, environment and `.env`, health checks, restart and profiles.
  - Preview first, with warnings for unsupported keys. Bringing up can be stopped; what was
    created so far is kept.
  - Restart (dependencies first) and take down from the project's group in the list.
- **Volumes and networks**
  - Create, inspect, remove (one or several), prune, and connect or disconnect containers.
  - `vhd` volumes ask for their size.
- **Ports page**: every port that running containers publish, with open in browser and copy
  address.
- **Activity page**
  - Starts, exits with exit codes, health changes, pulls and volume and network changes.
  - Newest first, with filters and search. The last 500 are kept.
  - Gaps are marked when the live connection dropped or the app was closed.
- **Usage page**
  - How much space the session disk takes and what it holds, and an estimate of reclaimable space.
  - Choose what to clean up.
  - Session resource settings (disk limit, memory, CPUs, idle timeout) are edited in the wslc
    settings file, which keeps its comments and makes a `.bak` copy first.
- **Docker Engine in WSL distributions**
  - Settings → Docker engines finds the WSL distributions without starting them. It shows whether
    Docker is installed, reachable and running, and turns a distribution on or off.
  - That engine's containers, images, volumes and networks show beside `wslc`'s, marked with the
    distribution's name, and the same actions work on them.
  - "Create in" picks the engine for pulls, builds, new volumes and networks, and Compose. Compose
    projects there use the distribution's `docker compose`, with its progress shown as it
    runs and a Stop button. The preview says that `docker compose` applies the whole file and names
    the settings that widen privileges or access, such as `privileged` and `include`.
  - Pruning and cleanup only touch `wslc`. Docker Desktop isn't supported.
- **Title bar**: every window draws its own title bar in the theme colors, so the top of the
  window matches the rest of it (as in VS Code). Minimize, maximize, close and dragging work as
  before.
- **Notifications**: Windows notifications while the window isn't in front.
  - Sent when a container turns unhealthy or stops unexpectedly, and when an image pull, build or
    push finishes.
  - Each kind can be turned off.
- **App**
  - Tray icon with the running container count. Closing the window hides it to the tray (can be
    changed), and the app can start at Windows sign-in.
  - Sidebar counts for containers, images, volumes, networks and ports from the start, kept
    current by events and re-read every minute.
  - Single instance.
  - English and Korean, following the Windows display language unless chosen in Settings.
  - Fifteen themes in a menu at the bottom of the sidebar (also in Settings > General), with color
    swatches: Default Light and Dark (from the logo colors), which "Follow system" switches between,
    and colors from MIT-licensed VS Code themes (GitHub, Solarized, Catppuccin, Ayu, One Dark Pro,
    Dracula, Nord, Tokyo Night, Night Owl, Gruvbox), adjusted for WCAG AA contrast.
- **Help**: a help window with screenshots for every screen, in Korean and English. The **?** button
  on each screen opens its topic. Includes a guide to the automated check tooling (MCP) for
  developers.
- **Diagnostics**
  - A diagnostic log of the commands the app runs, with secrets masked.
  - **Make a copy to send** masks your user folder, user name and computer name.
- **Safety**
  - Every destructive action asks first.
  - Registry passwords go to `wslc` or Docker on standard input only and are never stored or
    logged.
  - File jobs write to a temporary file first, so a failure never replaces the file you chose.

### Changed

- **Visual hierarchy and surface elevation**: Added a subtle `card` surface tier across all 15
  palettes for detail panels, cards, settings sections, and dual-pane transfer views, while keeping
  WCAG AA contrast checks intact.
- **Sidebar & navigation**: Grouped sidebar items into labeled sections (*Resources*, *Monitoring*,
  *System*) with an active left accent bar, card-styled theme switcher, and left accent bar in
  Settings and Help sidebars.
- **Containers, details & ports**: Moved the container filter to a toolbar row below the header,
  compacted Docker Engine chips in tables, added one-click copy buttons for container ID, image and
  command, aligned CPU/memory columns and sparkline history to the right, and made Ports container
  headers clickable to jump to container details.
- **Images, volumes, networks & run dialog**: Added quick search/filter boxes on Images, Volumes and
  Networks, loading overlays matching the table frame, monospace rendering on Windows path inputs,
  and a 3-tab layout (*Basic*, *Resources & network*, *Advanced*) with active counts and error
  tab switching in the Run container dialog.
- **Usage, file transfers & settings**: Added a 3-column KPI strip, VHDX copy button and low drive
  space warning on Usage, kept File Transfers side-by-side down to 960 px width, added symmetric
  column headers in the Files window, and reorganized Settings > Terminal (3-column numeric inputs
  without cutoff at 1280×800) and Background (2-column switch rows).
