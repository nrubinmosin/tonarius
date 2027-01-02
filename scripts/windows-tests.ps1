#Requires -Version 7.4
# The unit tests of the workspace and its vendored GPUI Windows crate: built in the Windows toolchain
# image, run on a Windows host. The two halves run apart, on a Linux and a Windows
# machine in CI (.github/workflows/ci.yml), or one after the other here.
#
#   ./scripts/windows-tests.ps1 -Build      build them into test-build\windows-tests
#   ./scripts/windows-tests.ps1 -Run        run what is there
#   ./scripts/windows-tests.ps1 -Build -Run
#   ./scripts/windows-tests.ps1 -Check      type-check them as -Build compiles them,
#                                           without building: -Build's profile
#                                           lacks what debug_assertions gates
#   -Full                                    on a PC, -Build and -Check with the
#                                            release's profile (lib.ps1
#                                            Get-TestProfile), as GitHub's runners do
#   -Quick                                   the `quick` profile on a runner too,
#                                            Tonarius's own crates optimized less, so
#                                            that they compile sooner (quick.yml,
#                                            and ci.yml in a private repository)
#   -Dir <path>                             another folder (relative to the repo root)
#   -Filter <name>,<name>                    run tests whose names contain any filter;
#                                            one that no test's name contains fails
#                                            before any test is run. Tests behind
#                                            debug_assertions are in no build here:
#                                            it says which of them a filter names,
#                                            and runs the other filters
#   -Package <crate>,<crate>                 build those crates' tests alone (the vendored GPUI
#                                            crates only when named), into a folder of
#                                            their own, test-build\windows-tests-package;
#                                            -Run runs theirs alone, from that folder
#                                            (-Check takes -Package too)
#   -HangSeconds <n>                         -Run stops an executable still running
#                                            after this (900), naming the tests that
#                                            did not end
#   -Repeat <n>                              -Run runs them n times over, for a flaky
#                                            test: every round, then fails for any
#
# The results go to the output stream, so `> log` and `*> log` keep them.
#
# Which files are the tests is cargo's to say: its JSON messages name each test
# executable it built, so nothing here guesses by file name or time. -Build
# clears the folder's executables first, and -Run runs them from inside it, so a
# test that leans on the checkout or on the build tree fails here as in CI.
#
# -Build writes only into a folder directly in test-build/, and deletes nothing
# there but the executables it put there: -Dir is a path anyone may mistype, and
# a stray '.' must not cost the checkout. -Run only reads, so its -Dir may be
# anywhere, such as where CI downloads the build.
[CmdletBinding()]
param(
    [switch]$Check,
    [switch]$Build,
    [switch]$Run,
    [switch]$Full,
    [switch]$Quick,
    [ValidateRange(1, 20)][int]$Repeat = 1,
    [ValidateRange(1, 7200)][int]$HangSeconds = 900,
    [string]$Dir = 'test-build/windows-tests',
    [string[]]$Filter = @(),
    # Strings split at commas: `pwsh -File` hands a list over whole.
    [string[]]$Package = @()
)
. "$PSScriptRoot/lib.ps1"

if (-not ($Check -or $Build -or $Run)) { throw 'say -Check, -Build or -Run' }
if ($Full -and -not ($Check -or $Build)) { throw '-Run runs what was built last: build with -Full first, then -Run without it' }
if ($Quick -and -not ($Check -or $Build)) { throw '-Quick goes with -Build or -Check: -Run runs what was built last' }
if ($Full -and $Quick) { throw '-Full and -Quick exclude each other' }
$packages = @($Package -split ',' | ForEach-Object { $_.Trim() })
if ($PSBoundParameters.ContainsKey('Package')) {
    # The names go into the build's shell script as they are.
    if (-not $packages -or @($packages -notmatch '^[A-Za-z0-9_-]+$')) { throw '-Package needs a crate name in each position' }
    if (-not $PSBoundParameters.ContainsKey('Dir')) { $Dir = 'test-build/windows-tests-package' }
    # A build clears its folder: a few crates' would take the full set's place.
    elseif ($Build -and [IO.Path]::GetFullPath($Dir, $RepoRoot).TrimEnd('\', '/') -eq [IO.Path]::GetFullPath('test-build/windows-tests', $RepoRoot)) {
        throw '-Package stages beside the full set, not into test-build/windows-tests'
    }
} else {
    $packages = @()
}
$Dir = [IO.Path]::GetFullPath($Dir, $RepoRoot)

# Throws unless $Path is a folder directly in test-build/ that -Build may fill,
# with no junction or symlink on the way there that could lead the deletes
# elsewhere.
function Assert-StagingDir([string]$Path) {
    $testBuild = [IO.Path]::GetFullPath('test-build', $RepoRoot)
    $parent = [IO.Path]::GetDirectoryName($Path.TrimEnd('\', '/'))
    $case = if ($IsWindows) { [StringComparison]::OrdinalIgnoreCase } else { [StringComparison]::Ordinal }
    if (-not [string]::Equals($parent, $testBuild, $case)) {
        throw "-Build stages into a folder directly in $testBuild, not $Path"
    }
    foreach ($p in $testBuild, $Path) {
        $item = Get-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
        if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "-Build will not stage through a junction or symlink: $p"
        }
    }
}

# What -Check and -Build compile. The patched GPUI crates are dependencies outside
# the workspace, so they are taken on their own; the workspace's crates by name, or
# all of them.
$gpui = 'gpui_platform_windows', 'gpui_renderer_d3d11'
$members = if ($packages) { @($packages | Where-Object { $_ -notin $gpui } | ForEach-Object { "-p $_" }) -join ' ' } else { '--workspace' }
$patched = @($gpui | Where-Object { -not $packages -or $_ -in $packages } | ForEach-Object { "-p $_" }) -join ' '
$profileFlags = "--locked --profile $(Get-TestProfile -Full:$Full -Quick:$Quick) --target x86_64-pc-windows-msvc"

if ($Check) {
    Use-BuildLock {
        $image = Build-Image tonarius-winbuild windows-build.Dockerfile
        # --tests: the targets as test builds, the integration tests among
        # them, which -Build leaves out.
        $commands = @(
            'failed=0'
            if ($members) { "cargo xwin check $profileFlags --keep-going $members --tests || failed=1" }
            if ($patched) { "cargo xwin check $profileFlags --keep-going $patched --tests || failed=1" }
            'exit $failed'
        ) -join "`n"
        Invoke-WinBuild 'Windows test check' (Get-BuildStamp) $image "cd src-tauri`n$commands" $TestBuildEnv
    }
}

# A quick run waits mostly for Tonarius's own crates, which no cache holds: a lower
# optimization for them alone leaves the cached dependencies as they are.
$sooner = if ($Quick) { @('tonarius', 'tonarius-window', 'tonarius-docker-proxy' | ForEach-Object { "--config profile.quick.package.$_.opt-level=1" }) -join ' ' }

if ($Build) {
    Assert-StagingDir $Dir
    $stamp = Get-BuildStamp

    # stdout is cargo's JSON alone; the human-readable diagnostics go to
    # stderr. The messages file is this run's own, and the build, the reading
    # of it and the copies out of the shared target dir are one step under the
    # lock: another checkout's build in between would have this one stage its
    # executables.
    Use-BuildLock {
        $name = "windows-tests-$([guid]::NewGuid().ToString('n')).json"
        $messages = Join-Path $RepoRoot "test-build/$name"
        New-Item -ItemType Directory -Force (Split-Path $messages) | Out-Null
        try {
            $image = Build-Image tonarius-winbuild windows-build.Dockerfile
            $cargo = "cargo xwin test $profileFlags $sooner --no-run --message-format=json-render-diagnostics"
            # The crates of each kind are one build, as lib.ps1's
            # Get-LinuxTestScript says. `cargo test` stops at the first that does
            # not compile: then a build with --keep-going names the errors of
            # all. After, not before: its --tests takes in the integration
            # tests, which are not built here.
            $all = "cargo xwin build $profileFlags $sooner --keep-going"
            $commands = @(
                'failed=0'
                if ($members) { "$cargo $members --lib --bins >> /app/test-build/$name || { $all $members --tests || true; failed=1; }" }
                if ($patched) { "$cargo $patched --lib >> /app/test-build/$name || { $all $patched --tests || true; failed=1; }" }
                'exit $failed'
            ) -join "`n"
            Invoke-WinBuild 'Windows test build' $stamp $image "cd src-tauri`n$commands" $TestBuildEnv

            # Paths in the messages are the container's; /app is the repo root here.
            $artifacts = @(Get-Content -LiteralPath $messages | Where-Object { $_.StartsWith('{') } | ForEach-Object { $_ | ConvertFrom-Json } |
                    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable })
            if (-not $artifacts) { throw "cargo named no test executables in $messages" }

            New-Item -ItemType Directory -Force $Dir | Out-Null
            Get-ChildItem -LiteralPath $Dir -Filter *.exe -File -Force | ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force }
            $of = foreach ($artifact in $artifacts) {
                $exe = Join-Path $RepoRoot ($artifact.executable -replace '^/app/', '')
                Copy-Item -LiteralPath $exe -Destination $Dir
                Write-Host "test executable: $(Split-Path -Leaf $exe)"
                # A package id ends `#name@version`, or `name#version` where
                # the folder has the package's name.
                $id = $artifact.package_id
                $name = if ($id -match '#([^#@]+)@') { $Matches[1] } else { ($id -replace '#.*$', '') -replace '^.*/', '' }
                "$(Split-Path -Leaf $exe)`t$name"
            }
            # Which package each is of, for -Run -Package.
            Set-Content -LiteralPath (Join-Path $Dir 'packages.txt') -Value $of
        } finally {
            Remove-Item -LiteralPath $messages -Force -ErrorAction SilentlyContinue
        }
    }
}

if ($Run) {
    $filtered = $PSBoundParameters.ContainsKey('Filter')
    $filters = @($Filter -split ',' | ForEach-Object { $_.Trim() })
    if ($filtered -and (-not $filters -or $filters -contains '')) {
        throw '-Filter needs a test name fragment in each position'
    }
    $exes = @(Get-ChildItem -LiteralPath $Dir -Filter *.exe -File -ErrorAction SilentlyContinue)
    if (-not $exes) { throw "no test executables in $Dir - build them with -Build" }
    $missing = @()
    if ($packages) {
        $of = @{}
        Get-Content -LiteralPath (Join-Path $Dir 'packages.txt') -ErrorAction SilentlyContinue |
            ForEach-Object { $exe, $name = $_ -split "`t"; $of[$exe] = $name }
        $exes = @($exes | Where-Object { $of[$_.Name] -in $packages })
        $missing = @($packages | Where-Object { $_ -notin @($exes | ForEach-Object { $of[$_.Name] }) })
        $noExes = "no test executables of $($missing -join ', ') in $Dir - build them with -Build -Package"
        # The others run first; it fails after them.
        if ($missing -and -not $exes) { throw $noExes }
    }
    # A second run of these executables waits: it would empty the first's temp
    # folder under it.
    $key = [Text.Encoding]::UTF8.GetBytes([IO.Path]::GetFullPath($Dir, $RepoRoot).ToLowerInvariant())
    $id = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($key), 0, 4).ToLowerInvariant()
    $alone = [Threading.Mutex]::new($false, "Global\tonarius-windows-tests-$id")
    try {
        if (-not $alone.WaitOne(0)) {
            Write-Host "another run of $Dir is in progress; waiting for it"
            [void]$alone.WaitOne()
        }
    } catch [Threading.AbandonedMutexException] {
        # A run that died holding it: the mutex is ours now.
    }
    # A test makes its folders under temp_dir, and one that fails or is cut off
    # leaves them there. So the tests get a temp folder of this staging folder's
    # own, emptied before each run: no more than one run's leftovers ever stay.
    # In the system's temp, not test-build/: many tests need a folder with no git
    # checkout above it.
    $temp = Join-Path ([IO.Path]::GetTempPath()) "tonarius-windows-tests-$id"
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $temp | Out-Null
    $was = $env:TEMP, $env:TMP
    $passed = 0; $ignored = 0
    Push-Location -LiteralPath $Dir
    try {
        $env:TEMP = $env:TMP = $temp
        if ($filtered) {
            # Each fragment names a test, or what it was to run would be
            # missed with nothing said: a test's path is not always its file's.
            $names = @(foreach ($exe in $exes) { @(& $exe.FullName --list) -clike '*: test' -creplace ': test$' })
            $debugOnly = @(Get-DebugOnlyTests | Where-Object { -not $packages -or $_.Crate -in $packages } | ForEach-Object Name)
            $faults = Get-FilterFaults $filters $names $debugOnly $Dir
            # A filter may name a test of a package that is not there.
            if ($faults.Refused -and -not $missing) { throw $faults.Refused }
        }
        $broken = @()
        foreach ($round in 1..$Repeat) {
            if ($Repeat -gt 1) { Write-Output "== run $round of $Repeat" }
            foreach ($exe in $exes) {
                Write-Output "== $($exe.Name)"
                $argsForTest = $filters
                if ($exe.Name -like 'gpui_platform_windows-*.exe') {
                    # The upstream integration tests use the host clipboard and credential store.
                    $argsForTest += '--skip', 'platform::tests::test_clipboard',
                        '--skip', 'platform::tests::test_read_credential_'
                    # The upstream mapper test assumes specific host key positions.
                    $argsForTest += '--skip', 'keyboard::tests::test_keyboard_mapper'
                }
                # Passed on as it comes and kept for the counts below. To the output
                # stream, not the host: a redirection takes nothing from the host.
                $ended = @{}
                # Tee-Object leaves the variable as it was where nothing is printed.
                $lines = @()
                Invoke-Watched $exe.FullName $argsForTest $HangSeconds $ended | Tee-Object -Variable lines
                if ($ended.Hung) { Get-HungLines $exe.Name $lines $HangSeconds }
                if ($ended.Hung -or $ended.ExitCode) {
                    $how = if ($ended.Hung) { 'hung' } else { "exit $($ended.ExitCode)" }
                    Write-Output "FAILED: $($exe.Name) ($how)"
                    $broken += "$($exe.Name) ($how)$(if ($Repeat -gt 1) { " in run $round" })"
                }
                foreach ($line in $lines) {
                    if ($line -match '^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored') {
                        $passed += [int]$Matches[1]; $ignored += [int]$Matches[3]
                    }
                }
            }
        }
        if ($missing) { $broken += $noExes }
        if ($broken) { throw "failed$(if ($Repeat -gt 1) { " over $Repeat runs" }): $($broken -join '; ')" }
        # Every test passed and took its folders with it.
        $env:TEMP, $env:TMP = $was
        Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
    } finally {
        Pop-Location
        $env:TEMP, $env:TMP = $was
        $alone.ReleaseMutex()
        $alone.Dispose()
    }
    if ($filtered -and $passed -eq 0) { throw "no tests passed for -Filter $($filters -join ',')" }
    Write-Output "Windows unit tests: $passed passed, $ignored ignored, in $($exes.Count) executables$(if ($Repeat -gt 1) { ", over $Repeat runs" })"
    if ($filtered -and $faults.Missing) { Write-Output $faults.Missing }
}
