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
        Add-Content -LiteralPath (Join-Path $scratch 'lib.ps1') -Value "function Get-Sh { '$((Get-Sh) -replace "'", "''")' }`nfunction Test-GitHubRunner { `$false }`nfunction Get-TestsAtOnce { 2 }`nfunction Get-NiceArgs {}`nfunction Invoke-Sparing(`$Body) { & `$Body }"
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
    Check 'on a PC a quarter of the processors, and one of a few' {
        $was = $env:GITHUB_ACTIONS
        try {
            $env:GITHUB_ACTIONS = $null
            foreach ($case in @(1, 1), @(3, 1), @(7, 1), @(8, 2), @(16, 4), @(23, 5)) {
                if ((Get-TestsAtOnce $case[0]) -ne $case[1]) { throw "$(Get-TestsAtOnce $case[0]) at once of $($case[0]) processors" }
            }
            $env:GITHUB_ACTIONS = 'true'
            if ((Get-TestsAtOnce 4) -ne 4) { throw 'a runner does not give each processor one' }
        } finally { $env:GITHUB_ACTIONS = $was }
        foreach ($case in @(0xffff, 4, 0xf000), @(0x0f0f, 5, 0x0f08), @(1, 1, 1), @(-1, 1, [long]::MinValue), @(3, 9, 3)) {
            $got = Select-LastProcessors $case[0] $case[1]
            if ($got -ne $case[2]) { throw "the last $($case[1]) of $($case[0]) are not $got" }
        }
    }
    Check 'the script tests and what they start spare a PC, and the gate not after them' {
        # The gate itself, with made-up files in place of its tests: one of each
        # kind, whose own child says its priority and processors.
        $tree = Join-Path $scratch 'tree'
        New-Item -ItemType Directory -Force (Join-Path $tree 'scripts'), (Join-Path $tree 'third-party-licenses'), (Join-Path $tree 'src-tauri') | Out-Null
        $gate = Get-Content -LiteralPath "$PSScriptRoot/gate.ps1" -Raw
        $list = [regex]'(?s)(?<=\$tests = @\().*?\n {12}(?=\))'
        if ($list.Matches($gate).Count -ne 1) { throw 'the list of test files was not found' }
        $gate = $list.Replace($gate, "@{ Name = 'a'; File = 'scripts/a.ps1' }, @{ Name = 'b'; File = 'scripts/b.sh' }")
        # The gate says its own once the tests are over.
        $gate = $gate.Replace('Assert-ComponentTies $components', 'Get-Load; Assert-ComponentTies $components')
        $load = 'Write-Host load: ([Diagnostics.Process]::GetCurrentProcess().PriorityClass)'
        # What a process may run on: elsewhere the files' number is the limit alone.
        if ($IsWindows) { $load += ' ([Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity.ToInt64())' }
        $say = "pwsh -NoProfile -Command '$load'"
        foreach ($file in @{
                'gate.ps1' = $gate
                'lib.ps1' = ". '$($PSScriptRoot.Replace("'", "''"))/lib.ps1'`n`$RepoRoot = Split-Path `$PSScriptRoot`nfunction Assert-ToolchainPins {}`nfunction Get-BuildStamp { 'stamp' }"
                'notices-lib.ps1' = "function Assert-ComponentTies {}`nfunction Get-Load { $load }"
                'a.ps1' = $say
                'b.sh' = "$say | cat`n"
                '../third-party-licenses/components.json' = '{"components": []}'
                '../src-tauri/Cargo.lock' = '# none'
            }.GetEnumerator()) { [IO.File]::WriteAllText((Join-Path $tree 'scripts' $file.Key), $file.Value) }
        $was = $env:GITHUB_ACTIONS
        try {
            # This test may itself run on a part of the processors, or sparing.
            $self = [Diagnostics.Process]::GetCurrentProcess()
            $on = if ($IsWindows) { $self.ProcessorAffinity.ToInt64() }
            $part = $IsWindows -and (Get-ProcessorGroups) -eq 1
            $own = "$($self.PriorityClass)$(if ($IsWindows) { " $on" })"
            foreach ($case in $null, 'true') {
                $env:GITHUB_ACTIONS = $case
                $out = (pwsh -NoProfile -File (Join-Path $tree 'scripts/gate.ps1') -Group scripts) -join "`n"
                if ($LASTEXITCODE) { throw "exit ${LASTEXITCODE}:`n$out" }
                $said = [regex]::Matches($out, '(?m)^load: (.+?)\r?$').ForEach({ $_.Groups[1].Value }) -join ', '
                # Lower than asked for where this runs niced itself: that adds up.
                $test = if ($case) { [regex]::Escape($own) } else { "(BelowNormal|Idle)$(if ($part) { " $(Select-LastProcessors $on (Get-TestsAtOnce))" } elseif ($IsWindows) { " $on" })" }
                if ($said -cnotmatch "^$test, $test, $([regex]::Escape($own))$") { throw "GITHUB_ACTIONS '$case': '$said', not '$test' twice and '$own':`n$out" }
                if ($out -notmatch "side by side, $(Get-TestsAtOnce) at once: a, b") { throw "not said how many:`n$out" }
            }
        } finally { $env:GITHUB_ACTIONS = $was }
    }
    if ($IsWindows) {
        Check 'with more than one processor group the processors are left alone, and the priority is not' {
            function Get-ProcessorGroups { $groups }
            $self = [Diagnostics.Process]::GetCurrentProcess()
            $load = { $self.Refresh(); "$($self.PriorityClass) $($self.ProcessorAffinity)" }
            $was, $before = $env:GITHUB_ACTIONS, (& $load)
            $all = $self.ProcessorAffinity
            try {
                $env:GITHUB_ACTIONS = $null
                foreach ($groups in 2, 1) {
                    $in = Invoke-Sparing $load
                    $on = if ($groups -eq 1) { Select-LastProcessors $all.ToInt64() (Get-TestsAtOnce) } else { $all }
                    if ($in -cnotmatch "^(BelowNormal|Idle) $on$") { throw "$groups groups: '$in' inside, not on $on" }
                    if ((& $load) -cne $before) { throw "$groups groups: '$(& $load)' after, not '$before'" }
                }
            } finally { $env:GITHUB_ACTIONS = $was }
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
