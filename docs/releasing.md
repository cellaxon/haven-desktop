# Making a release

Releases are built on a developer's Windows machine with `scripts/release.ps1`; GitHub Actions is
not used. Users get the app from the Microsoft Store. The zip build is unsigned and only for use inside the
team; it is not published.

You need what a normal build needs (see [DEVELOPMENT.md](../DEVELOPMENT.md)), plus the Windows SDK
tools `makeappx.exe` and `makepri.exe` (for the MSIX) and, for the dependency check, `cargo install cargo-deny --locked`.

1. Run the real-tool checks in [DEVELOPMENT.md](../DEVELOPMENT.md#tests) (`wslc_check`, and
   `docker_smoke` if a distribution with Docker Engine is available).
1. Update the version in the workspace `Cargo.toml` (`[workspace.package] version`) and run
   `cargo check` so `Cargo.lock` follows.
2. In `CHANGELOG.md`, rename `## [Unreleased]` to `## [x.y.z] - YYYY-MM-DD` and start a new empty
   `## [Unreleased]` above it. With a tag, the script fails if the section for the version is missing.
3. Commit and tag: `git tag vx.y.z`.
4. Build:

   ```bash
   pwsh -File scripts/release.ps1 -Tag vx.y.z -IdentityName <Package/Identity/Name> -Publisher "<Publisher>"
   ```

   The script first runs `scripts/check.ps1` (format, clippy, tests, dependency check), then builds
   and writes to `target/release-artifacts`:
   - `haven-desktop_x.y.z.0_x64.msix`: the package for the Microsoft Store, unsigned (the Store signs it)
   - `haven-desktop-x.y.z-windows-x64.zip`: the app, unsigned, with README, CHANGELOG, license and
     third-party notices (team use)
   - `haven-desktop-x.y.z-windows-x64-pdb.zip`: debug symbols, to read panic backtraces from the
     diagnostic log. Keep it for every released version.
   - `SHA256SUMS.txt` for the zips
   - `target/release-notes.md`: the changelog section, for the Store's "What's new" text
5. Submit the MSIX in Partner Center.
6. Push the commit and the tag when you are ready (`git push origin main` and `git push origin vx.y.z`;
   never `--all` or `--tags`).

Without a tag the script skips the version check and only warns when the changelog has no section
for the version, which is handy for a trial build. `-SkipChecks` skips `check.ps1` and `-SkipBuild`
reuses the last release build.

## Store package identity

Until the app is registered in the Microsoft Store, the MSIX uses a temporary identity
(`CELLAXON.HavenDesktop.Dev`) that the Store does not accept. After registration, pass the
Package/Identity/Name and Publisher values shown in Partner Center as `-IdentityName` and
`-Publisher` (or set the environment variables `MSIX_IDENTITY_NAME` and `MSIX_PUBLISHER`). They are
not secrets.

Test packages built before the rename used `CELLAXON.WslcDesktop.Dev`. That is a different package,
so its data is not carried over; remove it with `Get-AppxPackage *WslcDesktop* | Remove-AppxPackage`.

## Why the zip build is marked

The release builds with `HAVEN_DESKTOP_DIST=zip`. The app reads this at compile time to know it was
installed from the zip, which decides how it updates. A `cargo install` build has no mark and is
treated as a source build. Inside the MSIX the package identity takes precedence, so the same
executable is used for both.
