#Requires -Version 7.4
# Tests for gate.ps1's order of steps: a copy of it beside a made-up lib.ps1,
# whose builds only say what they were asked and fail where a test tells them
# to. Run: pwsh scripts/gate.test.ps1 (the gate runs it with the scripts group)
. "$PSScriptRoot/lib.ps1"

$failures = 0
function Check([string]$Name, [scriptblock]$Test) {
    try {
        & $Test
        Write-Host "ok   $Name"
    } catch {
        $script:failures++
        Write-Host "FAIL ${Name}: $_" -ForegroundColor Red
    }
}

$scratch = Join-Path $RepoRoot "test-build/gate-test-$([guid]::NewGuid().ToString('n'))"
New-Item -ItemType Directory -Force $scratch | Out-Null
Copy-Item -LiteralPath "$PSScriptRoot/gate.ps1" -Destination $scratch
Set-Content -LiteralPath (Join-Path $scratch 'lib.ps1') -Value @'
$RepoRoot = $PSScriptRoot
$CargoClean = 'clean'
$CargoFmt = 'fmt'
$TestBuildEnv = @()
function Invoke-Fake([string]$What) {
    Write-Host "ran: $What"
    if ($What -in ($env:GATE_TEST_FAILS -split ',')) { throw "$What failed" }
}
function Assert-ToolchainPins {}
function Get-BuildStamp { 'stamp' }
function Use-BuildLock([scriptblock]$Body) { & $Body }
function Build-Image($Name, $File) { Invoke-Fake $Name; $Name }
function Invoke-Checked($What) { Invoke-Fake $What }
function Invoke-LinuxCargo($What, $Build, $Image, $Script) {
    Invoke-Fake $(if ($Script -match 'cargo clippy') { 'linux clippy' } elseif ($Script -match 'cargo test') { 'linux test' } else { 'fmt' })
}
function Invoke-WinBuild($What, $Build, $Image, $Script) {
    Invoke-Fake $(if ($Script -match 'clippy') { 'windows clippy' } else { 'release check' })
}
'@

# The builds that ran, in order, and the exit code.
function Invoke-TestGate([string]$Group, [string]$Fails) {
    $env:GATE_TEST_FAILS = $Fails
    try {
        $out = pwsh -NoProfile -File (Join-Path $scratch 'gate.ps1') -Group $Group
        [pscustomobject]@{
            Code = $LASTEXITCODE
            Ran  = @($out | ForEach-Object { if ("$_" -match '^ran: (.+)$') { $Matches[1] } }) -join ', '
            Text = $out -join "`n"
        }
    } finally {
        Remove-Item Env:GATE_TEST_FAILS
    }
}
function Assert-Gate($Result, [int]$Code, [string]$Ran) {
    if ($Result.Code -ne $Code) { throw "exit $($Result.Code), not ${Code}:`n$($Result.Text)" }
    if ($Result.Ran -cne $Ran) { throw "ran '$($Result.Ran)', not '$Ran'" }
}

try {
    Check 'a failed clippy leaves the tests to run, and the gate red' {
        $r = Invoke-TestGate 'rust' 'linux clippy'
        Assert-Gate $r 1 'tonarius-linuxcheck, macos-app tests, fmt, linux clippy, linux test'
        if ($r.Text -notmatch 'gate failed at: cargo clippy \(Linux\)\s*$') { throw "no verdict on clippy:`n$($r.Text)" }
    }
    Check 'the lint group runs both clippies though the first failed, and names each' {
        $r = Invoke-TestGate 'lint' 'linux clippy,windows clippy'
        Assert-Gate $r 1 'tonarius-linuxcheck, linux clippy, tonarius-winbuild, windows clippy'
        if ($r.Text -notmatch 'gate failed at: cargo clippy \(Linux\), cargo clippy \(Windows\)') { throw "not both named:`n$($r.Text)" }
    }
    Check 'the lint group passes when both do' {
        Assert-Gate (Invoke-TestGate 'lint' '') 0 'tonarius-linuxcheck, linux clippy, tonarius-winbuild, windows clippy'
    }
    Check 'every crate is linted and tested, whatever an earlier one says' {
        $text = Get-Content -LiteralPath "$PSScriptRoot/gate.ps1"
        $lints = @($text -cmatch '^cargo (xwin )?clippy ')
        $tests = @($text -cmatch '^\s*cargo test ')
        if ($lints.Count -ne 4 -or $tests.Count -ne 2) { throw "found $($lints.Count) lint and $($tests.Count) test commands" }
        # A warning that is an error in its crate keeps cargo from those that use it.
        foreach ($line in $lints) { if ($line -cnotmatch ' --keep-going .* -- --cap-lints warn \|\| failed=1$') { throw "stops at a crate: $line" } }
        if (@($text -ceq 'export CARGO_BUILD_WARNINGS=deny').Count -ne 2) { throw 'a lint step lets warnings pass' }
        foreach ($line in $tests) { if ($line -cnotmatch ' --no-fail-fast .*\|\| failed=1$') { throw "stops at a crate: $line" } }
    }
    Check 'a script test that could not run is shown as SKIPPED, and a failed one fails' {
        # The gate with two made-up tests in place of its own.
        $text = (Get-Content -LiteralPath "$PSScriptRoot/gate.ps1" -Raw) -replace "`r`n", "`n"
        $own = [regex]'(?s)(?<=\n            \$tests = @\()\n.*?(?=\n            \)\n)'
        if ($own.Matches($text).Count -ne 1) { throw 'the list of script tests is not found in gate.ps1' }
        $made = "`n@{ Name = 'one'; File = 'one.sh' }`n@{ Name = 'two'; File = 'two.sh' }"
        Set-Content -LiteralPath (Join-Path $scratch 'gate.ps1') -Value $own.Replace($text, $made, 1)
        Add-Content -LiteralPath (Join-Path $scratch 'lib.ps1') -Value "function Get-Sh { '$((Get-Sh) -replace "'", "''")' }`nfunction Test-GitHubRunner { `$false }"
        New-Item -ItemType Directory -Force (Join-Path $scratch 'scripts'), (Join-Path $scratch 'third-party-licenses'), (Join-Path $scratch 'src-tauri') | Out-Null
        Set-Content -LiteralPath (Join-Path $scratch 'scripts/notices-lib.ps1') -Value 'function Assert-ComponentTies {}'
        Set-Content -LiteralPath (Join-Path $scratch 'third-party-licenses/components.json') -Value '{"components":[]}'
        Set-Content -LiteralPath (Join-Path $scratch 'src-tauri/Cargo.lock') -Value 'x'
        Set-Content -LiteralPath (Join-Path $scratch 'one.sh') -Value "echo 'SKIPPED: there is no tool here' >&2"
        Set-Content -LiteralPath (Join-Path $scratch 'two.sh') -Value 'echo fine'
        try {
            $r = Invoke-TestGate 'scripts' ''
            Assert-Gate $r 0 ''
            if ($r.Text -cnotmatch '(?m)^  one +SKIPPED: there is no tool here' -or $r.Text -cnotmatch '(?m)^  two +ok' -or $r.Text -cnotmatch 'not run: one') { throw $r.Text }
            Set-Content -LiteralPath (Join-Path $scratch 'two.sh') -Value "echo 'SKIPPED: half of it'; exit 3"
            $r = Invoke-TestGate 'scripts' ''
            Assert-Gate $r 1 ''
            if ($r.Text -cnotmatch '(?m)^  two +FAILED: exit 3') { throw $r.Text }
        } finally {
            Copy-Item -LiteralPath "$PSScriptRoot/gate.ps1" -Destination $scratch
        }
    }
    Check 'any other failed step still ends the run' {
        Assert-Gate (Invoke-TestGate 'rust' 'fmt') 1 'tonarius-linuxcheck, macos-app tests, fmt'
        Assert-Gate (Invoke-TestGate 'lint' 'tonarius-winbuild') 1 'tonarius-linuxcheck, linux clippy, tonarius-winbuild'
    }
} finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
}

if ($failures) { Write-Host "$failures failed" -ForegroundColor Red; exit 1 }
Write-Host 'all passed'
