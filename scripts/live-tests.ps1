#Requires -Version 7.4
# The live suite (src-tauri/src/live.rs): background helpers run through Tonarius on
# the real CLIs, on throwaway accounts in test-build/accounts. Every turn of a
# signed-in account spends its quota; nothing here runs in CI (docs/testing.md).
#
#   ./scripts/live-tests.ps1 -ClaudeAccount live -CodexAccount live
#       build the Windows test executables into test-build\live-tests and run
#       every live test there
#   ./scripts/live-tests.ps1
#       only the tests that need no sign-in, which spend nothing
#   -ClaudeAccount or -CodexAccount alone    that provider's tests, and of the
#                                             other's those that need no sign-in
#   -FromGitHub                               take GitHub's build of HEAD, which is
#                                             pushed, instead of building (quick.ps1
#                                             live-tests). The tests run here all the
#                                             same: no account goes to GitHub
#   -FromGitHub -Push                         the same of a HEAD not pushed yet, which
#                                             quick.ps1 -Push brings there
#   -NoBuild                                  run what test-build\live-tests holds
#   -Filter a_hook,codex_resume               only the live tests whose names contain
#                                             any of these; one that no live test's
#                                             name contains fails before any test runs
#   -TimeoutS 240                             the most one test waits on its CLI
#   -Renew                                    also the test that has Claude Code renew the
#                                             throwaway account's token (TONARIUS_LIVE_RENEW)
#
# Exits 0 when every live test ran and passed (the renewal aside, unless
# -Renew), 2 when what ran passed but tests were left out, which the summary
# names (all of them, where no CLI is found; those a -Filter leaves out it
# counts), and 1 on a failure.
#
# Each test says in its ignore reason whether it needs a sign-in. An account is
# a name in test-build/accounts/<anthropic|openai>/ (make one with
# scripts/test-accounts.ps1 clone and give it its own fresh sign-in). Before
# anything runs, the script checks that each account named exists and has no
# junction or symlink on the way to it. Where a provider has no signed-in
# account named, its tests that need no sign-in run in an account of the
# script's own, live-signed-out: it holds no login, carries the marker
# .live-tests-account and goes when the run ends. A folder of that name with no
# marker, or signed into, is never removed. One run at a time in a checkout
# (test-build\live-tests.lock).
#
# The tests run from test-build\live-tests, which is then their data folder
# (paths.rs `data_dir`): their hub, settings and log (tonarius.log there) share
# nothing with a test build running beside them. The CLI is the test build's
# managed copy when it has one (test-build\claude-cli, test-build\codex-cli),
# or else whatever is on PATH, resolved here and named to the tests by its full
# path (TONARIUS_LIVE_CLAUDE_CLI, TONARIUS_LIVE_CODEX_CLI; cli.rs `live_cli`): Tonarius
# itself starts nothing but its managed copy.
[CmdletBinding()]
param(
    [string]$ClaudeAccount,
    [string]$CodexAccount,
    [switch]$NoBuild,
    [switch]$FromGitHub,
    [switch]$Push,
    # Strings split at commas: `pwsh -File` hands a list over whole.
    [string[]]$Filter = @(),
    [int]$TimeoutS = 240,
    [switch]$Renew
)
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/live-tests-lib.ps1"

if ($Push -and -not $FromGitHub) { throw '-Push goes with -FromGitHub: it brings HEAD there for the build' }
if ($FromGitHub -and $NoBuild) { throw '-FromGitHub brings a build and -NoBuild takes the one there: give one of them' }
$filters = Get-LiveFilters $Filter $PSBoundParameters.ContainsKey('Filter')
if (-not $IsWindows) { throw 'the live tests are built as Windows executables: run this on a Windows host' }
# The tests would refuse each start (src-tauri/src/elevation.rs); said here
# before a build. An admin's ordinary token holds Administrators deny-only,
# so only an elevated one is in the role.
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'this terminal runs as administrator, and Tonarius starts no CLI so: run the live tests from an ordinary one'
}

$testBuild = Join-Path $RepoRoot 'test-build'
$dir = Join-Path $testBuild 'live-tests'

$accounts = Join-Path $testBuild 'accounts'
function Assert-PlainFolder([string[]]$Paths) {
    foreach ($at in $Paths) {
        if (Test-Link $at) { throw "$at is a junction or symlink: the live tests run on throwaway accounts only" }
    }
}

# Each provider: its account named, if any, the CLI found for it, the variables
# that name both to the tests, and those that would sign a CLI in, or send it to
# another service, past its account. An apiKeyHelper is a setting of the account,
# which the script's own has none of.
$providers = @{
    claude = @{ Name = $ClaudeAccount; Dir = 'anthropic'; Var = 'TONARIUS_LIVE_CLAUDE_ACCOUNT'; CliVar = 'TONARIUS_LIVE_CLAUDE_CLI'
        Home = 'claude-cli'; Bin = 'claude.exe'
        Keys = 'ANTHROPIC_API_KEY', 'ANTHROPIC_AUTH_TOKEN', 'CLAUDE_CODE_OAUTH_TOKEN', 'CLAUDE_CODE_USE_BEDROCK', 'CLAUDE_CODE_USE_VERTEX', 'CLAUDE_CODE_USE_FOUNDRY' }
    codex  = @{ Name = $CodexAccount; Dir = 'openai'; Var = 'TONARIUS_LIVE_CODEX_ACCOUNT'; CliVar = 'TONARIUS_LIVE_CODEX_CLI'
        Home = 'codex-cli'; Bin = 'bin/codex.exe'; Keys = 'OPENAI_API_KEY', 'CODEX_API_KEY', 'CODEX_ACCESS_TOKEN' }
}
$signedIn = @{}; $clis = @{}
foreach ($key in $providers.Keys) {
    $p = $providers[$key]
    if ($p.Name) {
        $p.Account = Join-Path $accounts $p.Dir $p.Name
        foreach ($at in $testBuild, $accounts, (Join-Path $accounts $p.Dir), $p.Account) {
            if (-not (Test-Path -LiteralPath $at -PathType Container)) {
                throw "$($p.Account) is not there: make it with ./scripts/test-accounts.ps1 clone -Provider $($p.Dir) -Name $($p.Name) -Source <account folder>"
            }
            Assert-PlainFolder $at
        }
        $signedIn[$key] = Test-AccountSignedIn $p.Dir $p.Account
        if (-not $signedIn[$key]) {
            Write-Warning "$($p.Account) is not signed in (./scripts/test-accounts.ps1 clone prints the one step that does it): only the tests that need no sign-in run, in an account of their own"
        }
    }
    $cli = Get-ManagedCli (Join-Path $testBuild $p.Home) $p.Bin
    if (-not $cli) {
        $onPath = Get-Command ([IO.Path]::GetFileNameWithoutExtension($p.Bin)) -CommandType Application -ErrorAction SilentlyContinue |
            Where-Object { $_.Source -like '*.exe' } | Select-Object -First 1
        if ($onPath) { $cli = $onPath.Source }
        elseif ($p.Name) { throw "no $($p.Bin) in $testBuild\$($p.Home) nor on PATH: start the test build once to download it" }
    }
    $clis[$key] = $cli
}

$saved = @{}; $made = @{}; $endpoint = $null; $pushed = $false
$passed = 0; $failed = @(); $left = @(); $taken = 0; $unasked = 0
Assert-PlainFolder @($testBuild | Where-Object { Test-Path -LiteralPath $_ })
$lock = Lock-LiveRun (Join-Path $testBuild 'live-tests.lock')
try {
    if ($FromGitHub) {
        Get-GitHubBuild 'live-tests' $Push
    } elseif (-not $NoBuild) {
        & "$PSScriptRoot/windows-tests.ps1" -Build -Dir $dir
    }
    $exes = @(Get-ChildItem -LiteralPath $dir -Filter *.exe -File -ErrorAction SilentlyContinue)
    if (-not $exes) { throw "no test executables in $dir - run without -NoBuild" }
    Push-Location -LiteralPath $dir
    $pushed = $true

    # What each executable holds. Run without --ignored it runs the suite's own
    # checks, the guard on accounts among them, and lists the live tests.
    $held = @(foreach ($exe in $exes) {
            $lines = @(& $exe.FullName 'live::' --test-threads=1 2>&1 | ForEach-Object { "$_" })
            if ($LASTEXITCODE) { $lines | Out-Host; throw "the live suite's own checks failed in $($exe.Name): nothing was run" }
            @{ Exe = $exe; Tests = @(Get-LiveTests $lines) }
        })
    $all = @($held | ForEach-Object { $_.Tests })
    $picked = @(Select-LiveTests $all $filters | ForEach-Object Name)
    $unasked = $all.Count - $picked.Count
    $plan = @(foreach ($part in $held) {
            $exe = $part.Exe
            $names = @(foreach ($test in $part.Tests | Where-Object Name -CIn $picked) {
                    $why = Get-LiveLeftOut $test $signedIn $clis $Renew.IsPresent
                    if ($why) { $left += $why } else { $test }
                })
            if ($names) { @{ Exe = $exe; Tests = $names } }
        })
    $run = @($plan | ForEach-Object { $_.Tests })
    # With every test left out there is nothing to run, which is said below.
    if (-not $run -and -not $left) { throw "no live test in $dir" }

    $set = @{ TONARIUS_LIVE = '1'; TONARIUS_LIVE_TIMEOUT_S = "$TimeoutS" }
    # Empty unsets it (Set-EnvVars), so a value left in this shell does not turn the test on.
    $set.TONARIUS_LIVE_RENEW = if ($Renew) { '1' } else { '' }
    foreach ($key in $providers.Keys) {
        $p = $providers[$key]
        if (-not $signedIn[$key]) {
            $p.Account = $null
            foreach ($name in $p.Keys) { $set[$name] = '' }
        }
        if (-not $p.Account -and @($run | Where-Object Provider -eq $key)) {
            $p.Account = Join-Path $accounts $p.Dir $OwnAccountName
            foreach ($at in $testBuild, $accounts, (Join-Path $accounts $p.Dir), $p.Account) {
                if (Test-Path -LiteralPath $at) { Assert-PlainFolder $at }
            }
            New-OwnAccount $p.Dir $p.Account
            $made[$p.Account] = $p.Dir
            # Codex opens on its sign-in screen unless the account's model
            # provider asks for no sign-in. This one refuses every request:
            # these tests need a turn to start and to end, not an answer.
            if ($key -eq 'codex') {
                $endpoint = Start-RefusingEndpoint
                Set-Content -LiteralPath (Join-Path $p.Account 'config.toml') -Value @"
model_provider = "no-sign-in"

[model_providers.no-sign-in]
name = "no sign-in"
base_url = "$($endpoint.Url)"
request_max_retries = 0
stream_max_retries = 0
"@
            }
        }
        $set[$p.Var] = "$($p.Account)"
        $set[$p.CliVar] = "$($clis[$key])"
        if ($p.Account) { Write-Host "$($p.Dir): account $($p.Account)$(if (-not $signedIn[$key]) { ' (no sign-in)' }), CLI $($clis[$key])" }
    }
    $dirs = @($clis.Values | Where-Object { $_ } | ForEach-Object { Split-Path -Parent $_ } | Select-Object -Unique)
    $set.PATH = ($dirs + $env:PATH) -join [IO.Path]::PathSeparator
    $saved = Set-EnvVars $set

    if ($signedIn.Values -contains $true) { Write-Warning 'the live tests spend the quota of the accounts named, a few short turns each' }
    foreach ($part in $plan) {
        $taken += $part.Tests.Count
        # One at a time: a burst of turns at once is a burst on the account's limits.
        & $part.Exe.FullName --ignored --exact --test-threads=1 @($part.Tests.Name) 2>&1 | ForEach-Object { "$_" } |
            Tee-Object -Variable lines | Out-Host
        if ($LASTEXITCODE) { $failed += $part.Exe.Name }
        foreach ($line in $lines) {
            if ($line -match '^test result: \w+\. (\d+) passed') { $passed += [int]$Matches[1] }
        }
    }
} finally {
    $null = Set-EnvVars $saved
    if ($endpoint) { Stop-RefusingEndpoint $endpoint }
    foreach ($at in $made.Keys) { Remove-OwnAccount $made[$at] $at }
    if ($pushed) { Pop-Location }
    $lock.Dispose()
}

# Named whether the run passed or not: what it says nothing about.
$partial = @($left | Where-Object { -not $_.Optional })
if ($left) {
    Write-Host "NOT RUN, $($left.Count) of the live tests:" -ForegroundColor Yellow
    foreach ($group in $left | Group-Object Why) {
        Write-Host "  $($group.Name):" -ForegroundColor Yellow
        foreach ($name in $group.Group.Name) { Write-Host "    $name" }
    }
}
if ($unasked) { Write-Host "NOT RUN, $unasked more: -Filter $($filters -join ',') does not name them" -ForegroundColor Yellow }
if ($failed) { throw "live tests failed in $($failed -join ', '); the helpers' log is $dir\tonarius.log" }
if ($passed -ne $taken) { throw "$taken live tests were to run and $passed passed" }
if ($partial -or $unasked) {
    if (-not $passed) { Write-Host 'Nothing ran: name a signed-in account, or start the test build once for a CLI.' -ForegroundColor Yellow }
    Write-Host "PARTIAL live run: $passed passed, $($left.Count + $unasked) not run. This is not a full run." -ForegroundColor Yellow
    exit 2
}
Write-Host "live tests: $passed passed$(if ($left) { ", $($left.Count) not run (named above)" })" -ForegroundColor Green
exit 0
