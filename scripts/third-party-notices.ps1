# 배포 파일에 함께 넣을 제3자 라이선스 고지(THIRD-PARTY-NOTICES.txt)를 만든다.
#
# 쓰는 법: pwsh -File scripts/third-party-notices.ps1 [-Out <경로>] [-Target <트리플>]
#
# `cargo metadata`만 쓰므로 따로 설치할 도구가 없다. Windows 실행 파일에 실제로 들어가는
# 의존성(개발·빌드 의존성 제외)을 따라가며, crate마다 LICENSE·COPYING·NOTICE 파일을 모은다.
#
# - 내용이 같은 라이선스 문서는 한 번만 싣고 해당 crate를 모두 적는다(Apache-2.0 본문 등).
#   저작권 줄이 다르면 다른 문서로 보므로 저작권 고지는 빠지지 않는다.
# - 라이선스 파일이 없는 crate는 Cargo.toml의 저자를 저작권자로 적고, 끝에 실은 표준
#   MIT·Apache-2.0 본문을 가리킨다.
# - 라이선스 허용 여부는 deny.toml(cargo-deny)이 따로 검사한다.

param(
    [string]$Out = (Join-Path (Split-Path $PSScriptRoot) 'target/THIRD-PARTY-NOTICES.txt'),
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$Root = 'haven-desktop'
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$meta = cargo metadata --format-version 1 --locked --filter-platform $Target --manifest-path (Join-Path $repo 'Cargo.toml') |
    ConvertFrom-Json
$packages = @{}
foreach ($p in $meta.packages) { $packages[$p.id] = $p }
$nodes = @{}
foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }

$rootId = ($meta.packages | Where-Object { $_.name -eq $Root -and $null -eq $_.source }).id
if (-not $rootId) { throw "작업 공간에서 $Root 를 찾지 못했습니다." }

# 일반 의존성만 따라간다(dep_kinds.kind가 null).
$seen = New-Object 'System.Collections.Generic.HashSet[string]'
$queue = New-Object 'System.Collections.Generic.Queue[string]'
$queue.Enqueue($rootId)
while ($queue.Count -gt 0) {
    $id = $queue.Dequeue()
    if (-not $seen.Add($id)) { continue }
    foreach ($dep in $nodes[$id].deps) {
        if ($dep.dep_kinds | Where-Object { $null -eq $_.kind }) { $queue.Enqueue($dep.pkg) }
    }
}

# 작업 공간 crate(우리 코드)는 빼고 이름·버전 순으로.
$thirdParty = @($seen | ForEach-Object { $packages[$_] } | Where-Object { $null -ne $_.source } |
        Sort-Object name, version)

function Get-LicenseFiles($p) {
    $dir = Split-Path $p.manifest_path
    $files = @(Get-ChildItem $dir -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)' } |
            Sort-Object Name)
    if ($p.license_file) {
        $declared = Join-Path $dir $p.license_file
        if ((Test-Path $declared) -and -not ($files.FullName -contains (Resolve-Path $declared).Path)) {
            $files += Get-Item $declared
        }
    }
    , $files
}

# 줄 끝과 앞뒤 공백만 맞춰 같은 문서를 알아본다.
function Normalize([string]$text) {
    (($text -replace "`r`n", "`n").Trim() -split "`n" | ForEach-Object { $_.TrimEnd() }) -join "`n"
}

$texts = [ordered]@{}      # 정규화한 본문 -> 해당 crate 목록
$noFile = @()
foreach ($p in $thirdParty) {
    $files = Get-LicenseFiles $p
    if ($files.Count -eq 0) { $noFile += $p; continue }
    foreach ($f in $files) {
        $body = Normalize (Get-Content $f.FullName -Raw)
        if (-not $texts.Contains($body)) { $texts[$body] = New-Object System.Collections.Generic.List[string] }
        $texts[$body].Add("$($p.name) $($p.version) ($($f.Name))")
    }
}

$line = '=' * 78
$sb = New-Object System.Text.StringBuilder
function W([string]$s = '') { [void]$sb.AppendLine($s) }

W 'CELLAXON Haven Desktop - third-party notices'
W "Target: $Target. Generated from Cargo.lock by scripts/third-party-notices.ps1; do not edit by hand."
W ''
W "This software includes the following $($thirdParty.Count) third-party components."
W 'Each is used under the license shown. Where a component offers a choice of licenses,'
W 'any one of them applies.'
W ''
foreach ($p in $thirdParty) {
    $source = if ($p.repository) { " - $($p.repository)" } else { '' }
    W "- $($p.name) $($p.version) [$($p.license)]$source"
}

W ''
W $line
W 'LICENSE TEXTS'
W $line
$i = 0
foreach ($entry in $texts.GetEnumerator()) {
    $i++
    W ''
    W "--- License text $i, applies to: ---"
    $entry.Value | ForEach-Object { W "  $_" }
    W ''
    W $entry.Key
}

if ($noFile.Count -gt 0) {
    W ''
    W $line
    W 'COMPONENTS THAT SHIP NO LICENSE FILE'
    W $line
    W 'These are used under the license named in their package metadata. The copyright'
    W 'holders are the authors listed in the package; the standard license texts follow.'
    W ''
    foreach ($p in $noFile) {
        $authors = if ($p.authors) { ($p.authors -replace '\s*<[^>]*>', '') -join ', ' } else { 'the package authors' }
        W "- $($p.name) $($p.version) [$($p.license)] Copyright (c) $authors"
    }
    $mit = (Get-Content (Join-Path $repo 'scripts\license-texts\MIT.txt') -Raw) -replace '(?m)^Copyright \(c\).*\r?\n\r?\n', ''
    W ''
    W '--- Standard MIT license text ---'
    W ''
    W (Normalize $mit)
    W ''
    W '--- Standard Apache License 2.0 text ---'
    W ''
    W (Normalize (Get-Content (Join-Path $repo 'scripts\license-texts\Apache-2.0.txt') -Raw))
}

# Cargo 밖에서 앱에 넣은 것: 글꼴(assets/fonts). 출처와 해시는 assets/fonts/README.md.
W ''
W $line
W 'BUNDLED FONTS'
W $line
W ''
W '- D2Coding 1.3.2 (regular) [OFL-1.1] - https://github.com/naver/d2-coding-font'
W ''
W (Normalize (Get-Content (Join-Path $repo 'assets\fonts\D2Coding-OFL.txt') -Raw))

# 색 테마(assets/themes): MIT 테마의 색 값. 출처와 고친 점은 assets/themes/README.md.
W ''
W $line
W 'COLOR THEMES'
W $line
W ''
W 'The themes other than Default Light and Default Dark use color values from the projects below,'
W 'adjusted for contrast (see assets/themes/README.md). Theme names identify the source only.'
W ''
foreach ($t in @(
        @('GitHub - primer/github-vscode-theme 6.3.5', 'LICENSE-github-vscode-theme.txt'),
        @('GitHub - @primer/primitives 7.10.0', 'LICENSE-primer-primitives.txt'),
        @('Solarized - microsoft/vscode built-in themes', 'LICENSE-solarized-vscode.txt'),
        @('Catppuccin - catppuccin/palette', 'LICENSE-catppuccin.txt'),
        @('Ayu - ayu-theme/vscode-ayu', 'LICENSE-ayu.txt'),
        @('One Dark Pro - Binaryify/OneDark-Pro', 'LICENSE-one-dark-pro.txt'),
        @('Dracula - dracula/visual-studio-code', 'LICENSE-dracula.txt'),
        @('Nord - nordtheme/visual-studio-code', 'LICENSE-nord.txt'),
        @('Tokyo Night - enkia/tokyo-night-vscode-theme', 'LICENSE-tokyo-night.txt'),
        @('Night Owl - sdras/night-owl-vscode-theme', 'LICENSE-night-owl.txt'),
        @('Gruvbox - jdinhify/vscode-theme-gruvbox', 'LICENSE-gruvbox.txt'))) {
    W "--- $($t[0]) [MIT] ---"
    W ''
    W (Normalize (Get-Content (Join-Path $repo "assets\themes\$($t[1])") -Raw))
    W ''
}

New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
[System.IO.File]::WriteAllText($Out, $sb.ToString(), (New-Object System.Text.UTF8Encoding $false))
$kb = [Math]::Round((Get-Item $Out).Length / 1KB)
Write-Output "만듦: $Out (구성 요소 $($thirdParty.Count)개, 서로 다른 라이선스 문서 $($texts.Count)개, 파일 없는 crate $($noFile.Count)개, $kb KB)"
