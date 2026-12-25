<#
.SYNOPSIS
    자동 점검용 MCP 서버(haven-mcp)와 점검용 앱을 빌드하고 Claude Code·Claude Desktop에 등록한다.

.DESCRIPTION
    - 빌드: target\automation 아래에 따로 빌드한다(cargo run으로 띄운 앱의 실행 파일과 섞이지
      않게). 앱은 automation 기능(GPUI 시험 지원 포함)으로 빌드한다. 배포 빌드에는 들어가지 않는다.
    - Claude Code: 저장소 맨 위에 .mcp.json을 만든다(이 PC의 절대 경로가 들어가므로 커밋하지 않는다).
    - Claude Desktop: %APPDATA%\Claude\claude_desktop_config.json의 mcpServers에 haven-desktop을
      넣는다. 바꾸기 전에 같은 폴더에 .bak-<시각> 사본을 남긴다. Claude Desktop을 다시 켜야 반영된다.

    앱이 MCP로 떠 있는 동안에는 앱 실행 파일이 잠겨 다시 빌드할 수 없다. MCP의 quit 도구로 앱을
    끈 뒤 빌드한다(haven-mcp 자체를 바꿨다면 Claude Desktop도 끈다).

.PARAMETER AllowReal
    실제 wslc·Docker 엔진으로 띄우는 것(launch backend=real)을 허락한다(HAVEN_MCP_ALLOW_REAL=1).
    없으면 본보기 자료(fake)로만 띄운다.

.PARAMETER SkipBuild
    빌드하지 않고 등록만 한다.

.PARAMETER NoDesktop
    Claude Desktop 설정은 건드리지 않는다.
#>
param(
    [switch]$AllowReal,
    [switch]$SkipBuild,
    [switch]$NoDesktop
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'target\automation'
$exe = Join-Path $target 'debug\haven-mcp.exe'

if (-not $SkipBuild) {
    Write-Output '== 빌드 (target\automation)'
    $env:CARGO_TARGET_DIR = $target
    try {
        cargo build -p haven-mcp -p haven-desktop --features haven-desktop/automation --locked
        if ($LASTEXITCODE -ne 0) { throw "빌드 실패 ($LASTEXITCODE)" }
    } finally {
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    }
}
if (-not (Test-Path $exe)) { throw "MCP 서버가 없습니다: $exe" }

$server = [ordered]@{ command = $exe; args = @() }
if ($AllowReal) { $server['env'] = [ordered]@{ HAVEN_MCP_ALLOW_REAL = '1' } }

# JSON 설정 파일에 mcpServers.haven-desktop을 넣는다. 다른 내용은 그대로 둔다.
function Set-McpServer([string]$path, [int]$depth) {
    $data = [ordered]@{}
    if (Test-Path $path) {
        $text = Get-Content $path -Raw
        if ($text -and $text.Trim()) { $data = ConvertFrom-Json -InputObject $text -AsHashtable }
    }
    if (-not $data.Contains('mcpServers') -or $data['mcpServers'] -isnot [System.Collections.IDictionary]) {
        $data['mcpServers'] = [ordered]@{}
    }
    $data['mcpServers']['haven-desktop'] = $server
    ConvertTo-Json -InputObject $data -Depth $depth | Set-Content -Path $path -Encoding utf8
}

# Claude Code(이 저장소에서 연 세션).
$mcpJson = Join-Path $root '.mcp.json'
Set-McpServer $mcpJson 20
Write-Output "== Claude Code: $mcpJson"

if (-not $NoDesktop) {
    $config = Join-Path $env:APPDATA 'Claude\claude_desktop_config.json'
    if (-not (Test-Path (Split-Path $config))) {
        Write-Warning 'Claude Desktop 설정 폴더가 없어 등록하지 않았습니다.'
    } else {
        if (Test-Path $config) {
            $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
            Copy-Item $config "$config.bak-$stamp"
            Write-Output "== 사본: $config.bak-$stamp"
        }
        Set-McpServer $config 50
        Write-Output "== Claude Desktop: $config (Claude Desktop을 다시 켜면 반영됩니다)"
    }
}
