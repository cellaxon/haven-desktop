# 도움말에 넣는 화면 그림(assets/help/shots)을 다시 만든다.
#
# 쓰는 법: pwsh -File scripts/help-screenshots.ps1
#
# 화면 캡처 테스트(본보기 자료, 실제 wslc를 부르지 않음)를 한국어·영어로 돌려 target/help-shots에
# 찍고, 도움말이 쓰는 장면만 골라 폭 900px로 줄여 assets/help/shots/<언어>-<이름>.png로 둔다.
# 밝은 테마 장면만 쓴다. README 그림(docs/images) 두 장도 함께 만든다. 화면을 바꿨으면 다시 돌리고 그림도 함께 커밋한다.

param([int]$Width = 900)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$raw = Join-Path $repo 'target\help-shots'
$out = Join-Path $repo 'assets\help\shots'

# 도움말 그림 이름 -> 캡처 장면 이름(밝은 테마).
$scenes = [ordered]@{
    'containers'       = 'nav-containers'
    'container-detail' = 'container-detail'
    'run'              = 'run-form'
    'images'           = 'nav-images'
    'volumes'          = 'nav-volumes'
    'networks'         = 'nav-networks'
    'ports'            = 'nav-ports'
    'activity'         = 'nav-activity'
    'files'            = 'file-transfer'
    'transfers'        = 'transfers'
    'usage'            = 'nav-usage'
    'settings'         = 'settings-node-general'
}

# 지난 캡처가 섞이지 않게 비운다. 그림이 생겼는지로 성공을 본다: 캡처 테스트는 모든 장면을
# 저장한 뒤 끝내면서 GPUI 정리 중에 비정상 종료 코드를 낼 때가 있다.
Remove-Item -Recurse -Force $raw -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $raw, $out | Out-Null
foreach ($lang in 'ko', 'en') {
    Write-Output "== 캡처 ($lang)"
    $env:SCREENSHOT_DIR = $raw
    $env:HAVEN_DESKTOP_LANG = $lang
    try {
        cargo test -p haven-desktop --locked screenshots -- --ignored --nocapture | Out-Null
        $made = @(Get-ChildItem $raw -Filter "$lang-light-*.png").Count
        if ($made -eq 0) { throw "캡처 실패 ($lang, 종료 코드 $LASTEXITCODE)" }
    } finally {
        Remove-Item Env:SCREENSHOT_DIR, Env:HAVEN_DESKTOP_LANG -ErrorAction SilentlyContinue
    }
}

Add-Type -AssemblyName System.Drawing
foreach ($lang in 'ko', 'en') {
    foreach ($name in $scenes.Keys) {
        $src = Join-Path $raw "$lang-light-$($scenes[$name]).png"
        if (-not (Test-Path $src)) { throw "캡처가 없습니다: $src" }
        $image = [System.Drawing.Image]::FromFile($src)
        try {
            $height = [int][Math]::Round($image.Height * $Width / $image.Width)
            $small = New-Object System.Drawing.Bitmap $Width, $height
            $g = [System.Drawing.Graphics]::FromImage($small)
            $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $g.DrawImage($image, 0, 0, $Width, $height)
            $g.Dispose()
            $dst = Join-Path $out "$lang-$name.png"
            $small.Save($dst, [System.Drawing.Imaging.ImageFormat]::Png)
            $small.Dispose()
        } finally {
            $image.Dispose()
        }
    }
}
# README 그림(docs/images): 영어 캡처를 폭 1280px로. 컨테이너 상세는 어두운 테마, 파일 창은 밝은 테마.
$docs = Join-Path $repo 'docs\images'
$readme = [ordered]@{
    'containers' = 'en-dark-container-detail'
    'files'      = 'en-light-file-transfer'
}
foreach ($name in $readme.Keys) {
    $src = Join-Path $raw "$($readme[$name]).png"
    if (-not (Test-Path $src)) { throw "캡처가 없습니다: $src" }
    $image = [System.Drawing.Image]::FromFile($src)
    try {
        $w = [Math]::Min(1280, $image.Width)
        $height = [int][Math]::Round($image.Height * $w / $image.Width)
        $small = New-Object System.Drawing.Bitmap $w, $height
        $g = [System.Drawing.Graphics]::FromImage($small)
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.DrawImage($image, 0, 0, $w, $height)
        $g.Dispose()
        $small.Save((Join-Path $docs "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
        $small.Dispose()
    } finally {
        $image.Dispose()
    }
}

$kb = [Math]::Round(((Get-ChildItem $out -Filter *.png | Measure-Object Length -Sum).Sum) / 1KB)
Write-Output "만듦: $out ($kb KB)"
