# 커밋·릴리스 전에 로컬에서 돌리는 검사. GitHub Actions를 쓰지 않으므로 이것이 CI를 대신한다.
#
# 쓰는 법: pwsh -File scripts/check.ps1 [-SkipDeny]
#
# 순서: 서식(cargo fmt --check) → clippy(경고도 실패) → 테스트 → 자동 점검 모드(automation 기능)의
# clippy·테스트 → 의존성 검사(cargo deny).
# cargo-deny가 없으면 설치 방법을 알리고 그 단계만 건너뛴다(-SkipDeny로 일부러 뺄 수도 있다).

param([switch]$SkipDeny)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
Push-Location $repo
try {
    function Step([string]$name, [scriptblock]$run) {
        Write-Output "== $name"
        & $run
        if ($LASTEXITCODE -ne 0) { throw "$name 실패 ($LASTEXITCODE)" }
    }
    Step 'fmt' { cargo fmt --all --check }
    Step 'clippy' { cargo clippy --workspace --all-targets --locked -- -D warnings }
    Step 'test' { cargo test --workspace --locked }
    # 자동 점검 모드(docs/automation.md)는 배포 빌드에 없는 기능이라 따로 검사한다.
    Step 'clippy (automation)' { cargo clippy -p haven-desktop --features automation --all-targets --locked -- -D warnings }
    Step 'test (automation)' { cargo test -p haven-desktop --features automation --locked automation }
    if ($SkipDeny) {
        Write-Output '== deny (건너뜀)'
    } elseif (Get-Command cargo-deny -ErrorAction SilentlyContinue) {
        # 라이선스(허용 목록), 알려진 취약점, 출처. 설정은 deny.toml.
        Step 'deny' { cargo deny check licenses advisories bans sources }
    } else {
        Write-Warning 'cargo-deny가 없어 의존성 검사를 건너뜁니다. 설치: cargo install cargo-deny --locked'
    }
    Write-Output '모든 검사 통과'
} finally {
    Pop-Location
}
