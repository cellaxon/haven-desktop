# Development guide

CELLAXON Haven Desktop is made by CELLAXON Inc. and released under the [MIT License](LICENSE). This guide is for
the people who work on it; the project does not accept outside code contributions. Bug reports and
suggestions go to contact@cellaxon.com, and security problems through [SECURITY.md](SECURITY.md).

## Build and run

You need Windows 10 or 11, [Rust](https://rustup.rs/) (stable, MSVC) and the Visual Studio Build
Tools with "Desktop development with C++". The first build compiles the GPUI UI framework and takes
a long time (about 20 minutes); later builds are fast.

```bash
cargo run -p haven-desktop
```

To try the app against a different `wslc`, set `HAVEN_DESKTOP_WSLC` to its full path. To see the
English interface on a Korean Windows, set `HAVEN_DESKTOP_LANG=en`.

## Checks

There is no CI service (GitHub Actions is not used). Run the checks locally before you commit or
merge; `scripts/check.ps1` runs all of them, including the dependency check below:

```bash
pwsh -File scripts/check.ps1
```

They are:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Shipping code must not stop the app: `unwrap`, `expect`, `panic!`, `unreachable!` and `todo!` are
denied by the workspace lints in `Cargo.toml` (test code, examples and `tests/` may use them, see
`clippy.toml`). Return a `Result` and report the error instead. When an index comes from outside
(a length returned by a Windows API, a row number kept across an `await`, a column number after the
window was resized), use `get()` and handle `None`.

Dependency licenses and advisories are checked with [cargo-deny](https://github.com/EmbarkStudios/cargo-deny)
(`cargo deny check licenses advisories bans sources`, settings in `deny.toml`). New dependencies must
use a license from the allow list.

## Tests

- The tests don't need `wslc`. UI tests draw the real components in a headless GPUI window and
  click them, against a fake backend (`crates/haven-desktop/src/tests/fake.rs`). Add a test there
  for any new behavior.
- We don't use desktop automation (moving the real mouse, sending keys to real windows). It is
  slow, flaky and can act on the wrong window; headless tests cover the same ground reliably.
- Screenshots for design review: `cargo test -p haven-desktop screenshots -- --ignored` writes
  PNG files to `target/screenshots` (set `HAVEN_DESKTOP_LANG=en` for English).
- When you check something against a real `wslc`, use throwaway objects with your own names and
  remove them afterwards. Never stop, remove, pull over or retag containers, images or volumes
  you already use.
- Checks against the real tools, run by hand (each creates only objects named
  `wslc-desktop-probe…`, removes them at the end and exits with 1 on any failure):
  - `cargo run -p wslc-core --example wslc_check`: the `wslc` output formats and behavior the app
    relies on (lists, inspect, events, logs, files and file preview, cancelling a copy, session
    Docker, export). Run it whenever a new `wslc` version comes out, and before a release. Needs
    the `alpine:3.20` image; it doesn't pull.
  - `cargo run -p wslc-core --example docker_smoke -- <distribution>`: the Docker Engine backend in
    a WSL distribution (run with a Windows bind mount, files and file preview, export, `docker
    compose` up with streamed output and down). Needs `debian:bookworm-slim` in that distribution.
  - `cargo run -p wslc-core --example compose_check`: the app's Compose on `wslc`, with the same
    step rules the app uses (`compose_exec`): waiting for a healthy service and a finished one-shot
    service, skipping running services when brought up again, and nothing left after taking it
    down. Needs the `alpine:3.20` image.

## Code

- `crates/wslc-core` wraps the `wslc` command line and has no UI code. `crates/haven-desktop` is
  the app.
- `wslc` is always run with an argument list, never through a shell. Values that come from
  containers, files or users must not be able to become options or extra commands.
- Registry passwords go to `wslc` and `docker` on standard input only, never in command arguments.
- Environment variable values and build arguments are passed as command arguments (`--env KEY=value`,
  `--build-arg KEY=value`), so other programs can see them while the command runs; see
  [SECURITY.md](SECURITY.md#known-limitation-values-in-command-arguments). Passing only the name and
  putting the value in the environment is not a drop-in fix: the value would also apply to the
  `docker` command itself (`DOCKER_HOST`, for example).
- None of these may reach the diagnostic log or any other file the app writes. New options that carry
  such values must be added to `redact_args` in `crates/wslc-core/src/diag.rs`.
- User-visible text goes through `tr("한국어", "English")` so both languages stay complete.
- Code comments in this repository are mostly Korean. Comments in English are fine too.

## Built-in help

- The help window (`crates/haven-desktop/src/help.rs`) shows `assets/help/<ko|en>/<topic>.md`, both
  compiled into the app. Keep the two languages in step; a test checks that every topic exists in
  both and that `help:<topic>` links and `shots/<name>.png` images resolve.
- The pictures in `assets/help/shots` come from the screenshot test with sample data. After a visible
  change, run `pwsh -File scripts/help-screenshots.ps1` and commit the new pictures.
- Concept diagrams are Mermaid sources in `assets/help/diagrams/<lang>-<name>.mmd`. After editing one,
  run `python scripts/help-diagrams.py` (headless Microsoft Edge renders them with a pinned Mermaid
  from cdn.jsdelivr.net; needs Pillow) and commit the PNGs it writes to `assets/help/shots`.
- Write help for people who aren't developers: say when to use a screen, explain a term the first
  time it appears (or link to Key ideas), and match the button names in the app exactly.
- Each page header has a `?` button (`style::page_header` adds it) that opens its topic.

## Changes

- Keep a change to one thing, with tests, and describe what changed and how you checked it.
- Add a line to `CHANGELOG.md` under "Unreleased" for anything a user would notice.
