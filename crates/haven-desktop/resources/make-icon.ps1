# 앱 아이콘(app.ico)과 MSIX 패키지 그림을 로고 원본(assets/brand)에서 만든다.
#
# 쓰는 법: pwsh -File crates/haven-desktop/resources/make-icon.ps1
#
# SVG를 Microsoft Edge(헤드리스)로 크기마다 따로 그린다. 24px 이하는 잔선을 뺀 icon-16.svg를,
# 그보다 크면 icon.svg를 쓴다. PNG로 압축한 항목을 ICO에 담는다(Windows Vista 이후 지원).
# 로고를 바꾸면 이 스크립트를 다시 돌리고 결과(app.ico, packaging/msix/Assets)를 커밋한다.

$ErrorActionPreference = 'Stop'
$sizes = 16, 24, 32, 48, 64, 128, 256
$out = Join-Path $PSScriptRoot 'app.ico'
$repo = Split-Path (Split-Path (Split-Path $PSScriptRoot))
$brand = Join-Path $repo 'assets/brand'

$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe",
    "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $edge) { throw 'Microsoft Edge를 찾지 못했습니다. SVG를 그리는 데 씁니다.' }

$work = Join-Path ([System.IO.Path]::GetTempPath()) "haven-desktop-icon-$PID"
New-Item -ItemType Directory -Force $work | Out-Null
$cache = @{}

# 한 변이 $s 픽셀인 투명 바탕 PNG(바이트 배열).
function New-IconPng([int]$s) {
    if ($cache.ContainsKey($s)) { return , $cache[$s] }
    $svg = Join-Path $brand $(if ($s -le 24) { 'icon-16.svg' } else { 'icon.svg' })
    $url = ([System.Uri](Resolve-Path $svg).Path).AbsoluteUri
    $page = Join-Path $work "$s.html"
    "<!doctype html><style>html,body{margin:0;background:transparent}img{display:block;width:${s}px;height:${s}px}</style><img src='$url'>" |
        Set-Content -Encoding utf8 $page
    $png = Join-Path $work "$s.png"
    # Edge가 그림을 쓰고도 끝나지 않을 때가 있어, 파일이 생기면 기다리지 않고 끝낸다.
    $proc = Start-Process -FilePath $edge -PassThru -WindowStyle Hidden -ArgumentList @(
        '--headless=new', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=1',
        '--default-background-color=00000000', "--window-size=$s,$s",
        "--user-data-dir=`"$(Join-Path $work 'profile')`"", "--screenshot=`"$png`"", ([System.Uri]$page).AbsoluteUri)
    for ($i = 0; $i -lt 150 -and -not ((Test-Path $png) -and (Get-Item $png).Length -gt 0); $i++) {
        Start-Sleep -Milliseconds 200
    }
    Start-Sleep -Milliseconds 300
    Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" |
        Where-Object { $_.CommandLine -like "*$work*" } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    if (-not $proc.HasExited) { $proc | Stop-Process -Force -ErrorAction SilentlyContinue }
    if (-not (Test-Path $png)) { throw "$s px 그림을 만들지 못했습니다." }
    $cache[$s] = [System.IO.File]::ReadAllBytes($png)
    , $cache[$s]
}

$images = foreach ($s in $sizes) { , (New-IconPng $s) }

# MSIX 패키지 그림(packaging/msix/Assets). 이름 끝의 한정자(targetsize·altform)는 makepri가 읽어
# 작업 표시줄·시작 메뉴 크기에 맞는 파일을 고르게 한다.
$assets = Join-Path $repo 'packaging/msix/Assets'
New-Item -ItemType Directory -Force $assets | Out-Null
$pngs = [ordered]@{
    'StoreLogo.png'         = 50
    'Square44x44Logo.png'   = 44
    'Square150x150Logo.png' = 150
}
foreach ($t in 16, 24, 32, 48, 256) {
    $pngs["Square44x44Logo.targetsize-$t.png"] = $t
    $pngs["Square44x44Logo.targetsize-${t}_altform-unplated.png"] = $t
}
foreach ($entry in $pngs.GetEnumerator()) {
    [System.IO.File]::WriteAllBytes((Join-Path $assets $entry.Key), (New-IconPng $entry.Value))
}
Write-Output "만듦: $assets (PNG $($pngs.Count)개)"

$fs = [System.IO.File]::Create($out)
$w = New-Object System.IO.BinaryWriter $fs
# ICONDIR
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $w.Write([byte]$dim); $w.Write([byte]$dim)
    $w.Write([byte]0); $w.Write([byte]0)          # 팔레트 없음, 예약
    $w.Write([uint16]1); $w.Write([uint16]32)     # 평면, 비트 수
    $w.Write([uint32]$images[$i].Length); $w.Write([uint32]$offset)
    $offset += $images[$i].Length
}
foreach ($img in $images) { $w.Write($img) }
$w.Close()
Write-Output "만듦: $out ($((Get-Item $out).Length) 바이트)"
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
