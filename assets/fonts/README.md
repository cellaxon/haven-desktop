# Bundled fonts

## D2Coding (terminal default font)

| | |
|---|---|
| File | `D2Coding-Regular.ttf` (unmodified copy of `D2Coding/D2Coding-Ver1.3.2-20180524.ttf`) |
| Source | NAVER, <https://github.com/naver/d2-coding-font> (formerly `naver/d2codingfont`), release `VER1.3.2`, asset `D2Coding-Ver1.3.2-20180524.zip` |
| Release zip SHA-256 | `0f1c9192eac7d56329dddc620f9f1666b707e9c8ed38fe1f988d0ae3e30b24e6` |
| Font file SHA-256 | `8b1b23e5de4dff652fb0b938528150d2f531edfda281d3944618b655711aba84` |
| Family name | `D2Coding` (Reserved Font Name; the file is not modified or renamed) |
| License | SIL Open Font License 1.1, full text in `D2Coding-OFL.txt` (copied from the repository's `OFL.txt`) |
| Retrieved | 2026-11-17 |

Only the regular weight is bundled (about 4 MB); bold text is drawn by emboldening it. The app
registers the font at start-up (`terminal::look::register_bundled_font`), so it does not need to
be installed in Windows.

The OFL allows bundling and redistributing the font with other software, including commercial
software, as long as the license is included and the font is not sold on its own. Release builds
add `D2Coding-OFL.txt` to the third-party notices (`scripts/third-party-notices.ps1`).
