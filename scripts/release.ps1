# 릴리스 파일을 만든다. 로컬에서 돌린다(GitHub Actions는 쓰지 않는다).
#
# 쓰는 법: pwsh -File scripts/release.ps1 [-Tag v0.1.0] [-IdentityName … -Publisher …] [-SkipChecks] [-SkipBuild]
#
# 먼저 scripts/check.ps1(서식·clippy·테스트·의존성 검사)을 돌린다. -SkipChecks로 뺄 수 있다.
#
# 만드는 것(target/release-artifacts):
#   haven-desktop-<버전>-windows-x64.zip      실행 파일 + README·CHANGELOG·라이선스·제3자 고지(서명 없음)
#   haven-desktop-<버전>-windows-x64-pdb.zip  디버그 기호. 패닉 백트레이스를 풀 때 쓴다
#   haven-desktop_<버전>.0_x64.msix            Store 제출용(서명 없음, Store가 서명한다)
#   SHA256SUMS.txt                            위 파일들의 SHA-256
#
# 실행 파일은 HAVEN_DESKTOP_DIST=zip으로 빌드한다. 앱은 이 값으로 zip 사본임을 알고(업데이트 동작),
# MSIX 안에서 돌 때는 패키지 정보가 우선하므로 같은 실행 파일을 MSIX에도 넣는다.
#
# -Tag를 주면 Cargo.toml 버전과 같은지 확인한다(v 접두사).
# Store 패키지 ID(-IdentityName, -Publisher)는 Partner Center에 나온 값. 주지 않으면 환경 변수
# MSIX_IDENTITY_NAME·MSIX_PUBLISHER를 보고, 그것도 없으면 시험용 임시 ID로 만든다.

param(
    [string]$Tag,
    [string]$OutDir = (Join-Path (Split-Path $PSScriptRoot) 'target/release-artifacts'),
    [string]$IdentityName = $env:MSIX_IDENTITY_NAME,
    [string]$Publisher = $env:MSIX_PUBLISHER,
    [switch]$SkipChecks,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot

$meta = cargo metadata --format-version 1 --no-deps --locked --manifest-path (Join-Path $repo 'Cargo.toml') |
    ConvertFrom-Json
$version = ($meta.packages | Where-Object name -eq 'haven-desktop').version
if ($Tag -and $Tag -ne "v$version") {
    throw "태그($Tag)가 Cargo.toml 버전(v$version)과 다릅니다."
}
Write-Output "버전 $version"

if (-not $SkipChecks) {
    & (Join-Path $PSScriptRoot 'check.ps1')
}

$exe = Join-Path $repo 'target/release/haven-desktop.exe'
$pdb = Join-Path $repo 'target/release/haven_desktop.pdb'
if (-not $SkipBuild) {
    $env:HAVEN_DESKTOP_DIST = 'zip'
    try {
        cargo build --release --locked -p haven-desktop --manifest-path (Join-Path $repo 'Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw "빌드 실패 ($LASTEXITCODE)" }
    } finally {
        Remove-Item Env:HAVEN_DESKTOP_DIST -ErrorAction SilentlyContinue
    }
}
foreach ($f in $exe, $pdb) { if (-not (Test-Path $f)) { throw "없음: $f" } }

# 실행 파일의 버전 정보가 Cargo 버전과 같은지 본다(오래된 빌드를 포장하지 않게).
$fileVersion = (Get-Item $exe).VersionInfo.ProductVersion
if ($fileVersion -ne $version) { throw "실행 파일 버전($fileVersion)이 $version 이 아닙니다." }

if (Test-Path $OutDir) { Remove-Item -Recurse -Force $OutDir }
New-Item -ItemType Directory -Force $OutDir | Out-Null

& (Join-Path $PSScriptRoot 'third-party-notices.ps1') | Out-Null
$notices = Join-Path $repo 'target/THIRD-PARTY-NOTICES.txt'

$name = "haven-desktop-$version-windows-x64"
$stage = Join-Path $OutDir $name
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe $stage
foreach ($f in 'README.md', 'CHANGELOG.md', 'LICENSE') { Copy-Item (Join-Path $repo $f) $stage }
Copy-Item $notices $stage
$zip = Join-Path $OutDir "$name.zip"
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Remove-Item -Recurse -Force $stage

$pdbZip = Join-Path $OutDir "$name-pdb.zip"
Compress-Archive -Path $pdb -DestinationPath $pdbZip

# Store 등록 뒤 Partner Center가 알려 주는 패키지 ID. 없으면 시험용 임시 ID라 Store에 낼 수 없다.
$msixArgs = @{ Exe = $exe; OutDir = (Join-Path $OutDir 'msix') }
if ($IdentityName -and $Publisher) {
    $msixArgs.IdentityName = $IdentityName
    $msixArgs.Publisher = $Publisher
} else {
    Write-Warning 'Store 패키지 ID(-IdentityName, -Publisher)가 없어 임시 ID로 만듭니다(Store 제출용 아님).'
}
& (Join-Path $PSScriptRoot 'package-msix.ps1') @msixArgs | Out-Null
$msix = Get-ChildItem (Join-Path $OutDir 'msix') -Filter *.msix | Select-Object -First 1
Move-Item $msix.FullName $OutDir
Remove-Item -Recurse -Force (Join-Path $OutDir 'msix')

# 체크섬은 zip들만. MSIX는 서명 전이고 Store가 서명해 배포한다.
$files = Get-ChildItem $OutDir -File | Where-Object Extension -ne '.msix' | Sort-Object Name
$sums = $files | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" }
[System.IO.File]::WriteAllLines((Join-Path $OutDir 'SHA256SUMS.txt'), [string[]]$sums)

Get-ChildItem $OutDir -File | ForEach-Object { '{0,-48} {1,8:N1} MB' -f $_.Name, ($_.Length / 1MB) }

# 릴리스 설명: CHANGELOG의 "## [버전]" 절. 태그로 만들 때는 반드시 있어야 한다
# (Unreleased를 버전으로 바꾸는 일을 잊지 않게).
$changelog = Get-Content (Join-Path $repo 'CHANGELOG.md') -Raw
$pattern = "(?ms)^## \[$([regex]::Escape($version))\][^\n]*\n(.*?)(?=^## \[|\z)"
$match = [regex]::Match($changelog, $pattern)
$notes = Join-Path $repo 'target/release-notes.md'
if ($match.Success) {
    [System.IO.File]::WriteAllText($notes, $match.Groups[1].Value.Trim() + "`n")
    Write-Output "릴리스 설명: $notes"
} elseif ($Tag) {
    throw "CHANGELOG.md에 '## [$version]' 절이 없습니다."
} else {
    Write-Warning "CHANGELOG.md에 '## [$version]' 절이 없습니다(태그 없이 만든 시험 빌드라 계속함)."
}
