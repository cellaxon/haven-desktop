# MSIX 패키지를 만든다(서명하지 않음). Store에 올리면 Microsoft가 서명한다.
#
# 쓰는 법:
#   pwsh -File scripts/package-msix.ps1                 # target/release/haven-desktop.exe를 포장
#   pwsh -File scripts/package-msix.ps1 -LayoutOnly     # 폴더만 만든다(로컬 시험용, 아래 참고)
#
# 로컬 시험: 서명 없는 패키지는 설치되지 않으므로, 개발자 모드를 켠 PC에서 폴더째 등록한다.
#   Add-AppxPackage -Register target/msix/layout/AppxManifest.xml
#   Get-AppxPackage *HavenDesktop* | Remove-AppxPackage      # 지우기
#
# Identity 값은 Store 등록 전까지 임시 값이다. Partner Center의 "제품 ID" 화면에 나오는
# Package/Identity/Name과 Publisher를 -IdentityName·-Publisher로 넘긴다.
#
# 필요: Windows SDK(makeappx.exe, makepri.exe). 릴리스 빌드는 먼저 해 둔다
# (cargo build --release -p haven-desktop).

param(
    [string]$Exe = (Join-Path (Split-Path $PSScriptRoot) 'target/release/haven-desktop.exe'),
    [string]$OutDir = (Join-Path (Split-Path $PSScriptRoot) 'target/msix'),
    [string]$IdentityName = 'CELLAXON.HavenDesktop.Dev',
    [string]$Publisher = 'CN=CELLAXON Inc.',
    [string]$PublisherDisplayName = 'CELLAXON Inc.',
    [string]$DisplayName = 'CELLAXON Haven Desktop',
    [ValidateSet('x64', 'arm64')]
    [string]$Arch = 'x64',
    [switch]$LayoutOnly
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$src = Join-Path $repo 'packaging/msix'

function Find-SdkTool([string]$name) {
    $root = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $hostArch = if ([Environment]::Is64BitOperatingSystem) { 'x64' } else { 'x86' }
    $found = Get-ChildItem $root -Directory -Filter '10.*' -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName "$hostArch/$name" } |
        Where-Object { Test-Path $_ } |
        Select-Object -First 1
    if (-not $found) { throw "$name 을 찾지 못했습니다. Windows SDK를 설치하세요." }
    $found
}

# Cargo 버전(0.1.0) -> 패키지 버전(0.1.0.0). Store는 네 번째 자리를 0으로 둬야 한다.
$meta = cargo metadata --format-version 1 --no-deps --manifest-path (Join-Path $repo 'Cargo.toml') | ConvertFrom-Json
$cargoVersion = ($meta.packages | Where-Object name -eq 'haven-desktop').version
if ($cargoVersion -notmatch '^(\d+)\.(\d+)\.(\d+)') { throw "버전을 읽지 못했습니다: $cargoVersion" }
$version = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"

if (-not (Test-Path $Exe)) { throw "실행 파일이 없습니다: $Exe (먼저 cargo build --release -p haven-desktop)" }

# 실행 파일의 실제 아키텍처가 -Arch와 같은지 본다(PE 헤더의 Machine 필드).
# 다르면 Store에 엉뚱한 아키텍처로 올라가 그 PC에서 실행되지 않는다.
$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $Exe))
$pe = [BitConverter]::ToInt32($bytes, 0x3C)
$machine = [BitConverter]::ToUInt16($bytes, $pe + 4)
$exeArch = switch ($machine) { 0x8664 { 'x64' } 0xAA64 { 'arm64' } default { '0x{0:X4}' -f $machine } }
if ($exeArch -ne $Arch) {
    throw "실행 파일은 $exeArch 인데 -Arch는 $Arch 입니다. arm64는 -Exe target/aarch64-pc-windows-msvc/release/haven-desktop.exe 처럼 넘기세요."
}

$layout = Join-Path $OutDir 'layout'
if (Test-Path $layout) { Remove-Item -Recurse -Force $layout }
New-Item -ItemType Directory -Force $layout | Out-Null

Copy-Item $Exe (Join-Path $layout 'haven-desktop.exe')
Copy-Item (Join-Path $src 'Assets') (Join-Path $layout 'Assets') -Recurse
Copy-Item (Join-Path $repo 'LICENSE') $layout
# 제3자 고지(OFL 글꼴 포함)는 모든 사본에 함께 가야 한다. 의존성이 바뀌었을 수 있으므로
# 지난 파일을 쓰지 않고 매번 새로 만든다.
$notices = Join-Path $repo 'target/THIRD-PARTY-NOTICES.txt'
Remove-Item $notices -ErrorAction SilentlyContinue
& (Join-Path $PSScriptRoot 'third-party-notices.ps1') | Out-Null
if (-not (Test-Path $notices)) { throw "제3자 고지를 만들지 못했습니다: $notices" }
Copy-Item $notices $layout

# XML 특수 문자는 이스케이프해서 넣는다.
$values = @{
    IdentityName         = $IdentityName
    Publisher            = $Publisher
    PublisherDisplayName = $PublisherDisplayName
    DisplayName          = $DisplayName
    Version              = $version
    Arch                 = $Arch
}
$manifest = Get-Content (Join-Path $src 'AppxManifest.xml') -Raw
foreach ($k in $values.Keys) {
    $manifest = $manifest.Replace("{{$k}}", [System.Security.SecurityElement]::Escape($values[$k]))
}
if ($manifest -match '\{\{\w+\}\}') { throw "채우지 못한 자리: $($Matches[0])" }
$manifestPath = Join-Path $layout 'AppxManifest.xml'
[System.IO.File]::WriteAllText($manifestPath, $manifest, (New-Object System.Text.UTF8Encoding $false))

# resources.pri: 크기별 아이콘(targetsize 한정자)을 고르게 한다.
$makepri = Find-SdkTool 'makepri.exe'
$priConfig = Join-Path $OutDir 'priconfig.xml'
& $makepri createconfig /cf $priConfig /dq ko-KR /pv 10.0.0 /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makepri createconfig 실패 ($LASTEXITCODE)" }
& $makepri new /pr $layout /cf $priConfig /mn $manifestPath /of (Join-Path $layout 'resources.pri') /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makepri new 실패 ($LASTEXITCODE)" }

if ($LayoutOnly) {
    Write-Output "만듦: $layout (버전 $version). 등록: Add-AppxPackage -Register `"$manifestPath`""
    return
}

$makeappx = Find-SdkTool 'makeappx.exe'
$msix = Join-Path $OutDir "haven-desktop_${version}_$Arch.msix"
& $makeappx pack /d $layout /p $msix /o /h SHA256 | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makeappx pack 실패 ($LASTEXITCODE)" }
$mb = [Math]::Round((Get-Item $msix).Length / 1MB, 1)
Write-Output "만듦: $msix ($mb MB, 버전 $version, 서명 없음)"
