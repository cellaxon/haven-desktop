# Haven Desktop element ids

Ids to pass to `click`, `type_text`, `hover`, `scroll`, `drag` (`id`), or to `scope`. `<ID>` is a container,
image or volume key; Docker Engine objects use `docker@<distro>::<key>` (e.g.
`docker@Ubuntu-24.04::111111111111…`). `snapshot` shows the exact ids on screen; prefer it when in
doubt. A test in `haven-desktop` checks that every id here still exists in the code.

## Everywhere

- Sidebar: `nav-containers`, `nav-images`, `nav-volumes`, `nav-networks`, `nav-ports`,
  `nav-activity`, `nav-transfers`, `nav-usage`, `nav-system` (Settings); `sidebar-theme` at the
  bottom opens the theme menu (`popup-menu`): item 0 follows the system, then a separator, the
  "Light" heading and five light themes (items 3–7), a separator, the "Dark" heading and ten dark
  themes (items 10–19), in the order of the `set_theme` names. `set_theme` switches without it.
- Dialogs (GPUI Kit): scope `dialog`; confirm `ok`, `cancel`; close `close`. Menus: scope
  `popup-menu`, items are numbered `0`, `1`, … (separators count).
- Text dialog (processes, changed files, raw JSON): `text-dialog`
- Help: F1 (`press_key` `f1`) opens the current page's topic; the setup guide has `setup-help`.
  Every page header has `help-open-<topic>` (the ? button; topics `containers`, `images`,
  `volumes`, `networks`, `ports`, `activity`, `transfers`, `usage`, `settings`). The help window
  (`windows`, then `window: <n>`) has `help`, `help-body` and `help-topic-<topic>` (also `start`,
  `concepts`, `tutorial`, `troubleshooting`, `automation`).

## Containers

- Header: `filter` (search), `compose-open`, `refresh`, `live-status`, `grouping` (group by project),
  `prune` (prune stopped — opens a confirmation)
- Table: rows `row-<n>`, cells `table-cell-<row>:<col>` (click a name cell to open details),
  `check-all`, `check-<ID>`
- Row actions: `toggle-<ID>` (start/stop), `restart-<ID>`, `remove-<ID>`
- Group rows: `group-<name>`, `compose-up-<project>`, `compose-restart-<project>`,
  `compose-down-<project>`
- Selection bar: `bulk-bar`, `bulk-start`, `bulk-stop`, `bulk-restart`, `bulk-kill`, `bulk-remove`,
  `bulk-clear`
- Details panel `container-detail`: `detail-terminal`, `detail-files`, `detail-external-terminal`
  (console), `detail-export`, `detail-more` (menu: attach, pause/resume, processes, changed files,
  recreate, save as image, limits), `detail-refresh`, `detail-close`, `detail-copy-id`,
  `detail-copy-image`, `detail-copy-command`, tabs `tab-info`, `tab-logs`,
  `tab-usage` (`usage-waiting` while the first reading of a running container is pending), `detail-resize` (left edge: drag to resize, double-click for the default width), `reveal-env`, `env-list`, `show-raw`, `endpoint-open-<ID>-…`, `endpoint-copy-<ID>-…`
- Logs: `log-filter`, `log-follow`, `log-timestamps`, `log-copy`, `log-save`, `log-clear`,
  `log-lines`, `log-empty`
- Save as image: `commit-name`, `commit-message`, `commit-submit`. Limits: `limits-memory`,
  `limits-cpus`, `limits-submit`
- Compose window: `compose-view`, `compose-up`, `compose-close`, `compose-rebuild`, `compose-retry`,
  `compose-warnings`, `compose-engine-note`, `compose-widening` (Docker engine only), `compose-profile-<name>`, `compose-step-<n>`

## Run dialog (from an image's run button)

Tabs: `run-tab-basic`, `run-tab-resources` (`run-network`, `run-network-alias`, `run-memory`,
`run-cpus`, `run-gpus`), `run-advanced` (`run-workdir`, `run-user`, `run-entrypoint`, `run-hostname`,
`run-env-file`, `run-health-cmd`, `run-health-interval`, `run-interactive`, `run-extra`). Basic
fields: `run-image`, `run-name`, `run-ports`, `run-env`, `run-volumes`, `run-command`, `restart-no`,
`restart-always`, `restart-unless-stopped` and `restart-on-failure` (wslc 3.1.0 or later, or a Docker
engine), `run-rm`, `run-replace`. Actions: `run-error`, `run-submit`

## Images

- Header: `image-build`, `image-updates-open`, `image-more`, `image-prune`, `images-refresh`, `images-filter`
- Pull: `pull-input`, `pull`, `pull-cancel`, `pull-progress`, target engine `images-engine-wslc`,
  `images-engine-<distro>`
- Selected image bar `selected-image`: `image-push`, `image-save`
- Row actions: `image-inspect-<ID>`, `image-history-<ID>`, `image-run-<ID>`, `image-tag-<ID>`,
  `image-remove-<ID>`; checks `image-check-<ID>|<reference>`, `image-check-all`;
  selection bar `image-bulk-bar`, `image-bulk-remove`, `image-bulk-clear`
- Build: `build-context`, `build-browse`, `build-tag`, `build-target`, `build-submit`
- Tag: `tag-input`, `tag-submit`. Import: `image-import-name`, `image-import-submit`
- Registry login: `login-server`, `login-user`, `login-password` (never with real credentials),
  `login-submit`, `registry-logout`
- Check for updates: `image-updates`, `image-updates-pull-all`, `image-update-<reference>`,
  `image-update-pull-<reference>`

## Volumes and networks

- Volumes: `volume-create`, `volume-name`, `volume-driver-guest`, `volume-driver-vhd`,
  `volume-size`, `volume-submit`, `volume-prune`, `volume-refresh`, `volumes-filter`, `volume-inspect-<ID>`,
  `volume-remove-<ID>`, checks `volume-check-<ID>`, `volume-check-all`, selection bar
  `volume-bulk-remove`, `volume-bulk-clear`, target engine `volume-engine-wslc`, `volume-engine-<distro>`
- Networks: `network-create`, `network-name`, `network-subnet`, `network-gateway`,
  `network-internal`, `network-submit`, `network-prune`, `network-refresh`, `networks-filter`,
  `network-inspect-<name>`, `network-connect-<name>` (connections dialog: `network-attach-list`,
  `attach-<ID>`), `network-remove-<name>`, checks `network-check-<name>`, `network-check-all`,
  selection bar `network-bulk-remove`, `network-bulk-clear`, target engine `network-engine-wslc`,
  `network-engine-<distro>`

## Files window (`windows`, then `window: <n>`)

- `transfer`, `transfer-upload`, `transfer-download`
- Windows side: `local-up`, `local-refresh`, `local-explorer`, `local-path-blank` (click, then type
  a path and press enter), `local-path-seg-<n>`, `local-drop`, `local-row-<name>`
- Container side: `files-up`, `files-refresh`, `files-path-blank`, `files-path-seg-<n>`,
  `files-drop`, `file-row-<name>`
- Name clash dialog: `clash-all`, `clash-check-<n>`, `clash-ok`, `clash-cancel`

## Ports, activity, file transfers

- Ports: `endpoints`, `endpoints-empty`, `endpoint-container-<ID>`, `endpoint-open-<ID>-…`, `endpoint-copy-<ID>-…`
- Activity: `activity-search`, `activity-filter-all`, `activity-filter-containers`,
  `activity-filter-images`, `activity-list`, `activity-empty`, `activity-clear`
- File transfers: `transfers-search`, `transfers-filter-all`, `transfers-filter-up`,
  `transfers-filter-down`, `transfers-list`, `transfers-empty`, `transfers-clear`,
  `transfer-<n>`, `transfer-detail`, `transfer-retry`

## Usage

`usage-refresh`, `usage-disk`, `usage-measure`, `usage-copy-vhdx`, `usage-reveal-vhdx`, `usage-goto-images`,
`usage-goto-containers`, `usage-goto-volumes`, `usage-cleanup` (choose what to clean up: never run it
against existing objects), `session-cpu`, `session-memory`, `session-max-storage`,
`session-settings-save` (never save on a real engine)

## Settings (`nav-system`)

- Tree: `settings-tree`, `settings-node-system`, `settings-node-engines`, `settings-node-general`,
  `settings-node-containers`, `settings-node-terminal`, `settings-node-background`,
  `settings-node-diagnostics`
- wslc and sessions: `system-info`, `system-refresh`, `open-wslc-settings`, `session-<name>`,
  `session-terminate-<name>` (never end a real session)
- Docker engines: `engines-refresh`, `engine-switch-<distro>`, `engine-check-<distro>`
- General: `settings-theme` (theme menu, same as `sidebar-theme`), `language-system`,
  `language-ko`, `language-en`
- Containers: `settings-poll`, `settings-keys`, `settings-apply`
- Terminal: `settings-shell`, `settings-font-list`, `terminal-font-<name>`, `settings-font-size`,
  `settings-line-height`, `settings-scrollback`, `cursor-block`, `cursor-underline`, `cursor-bar`,
  `terminal-preview`
- Background: `close-to-tray`, `autostart`, `notify-problems`, `notify-jobs`
- Diagnostics: `app-version`, `open-log`, `reveal-log`, `third-party-notices`, `share-log`,
  `reveal-app-settings`
