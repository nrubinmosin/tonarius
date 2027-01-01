#Requires -Version 7.4
# The steps of the gate: formatting, lints and Rust tests in Docker, and
# PowerShell checks on the host. CI runs these groups by platform
# (.github/workflows/ci.yml), and CI on GitHub is the gate a change passes
# (scripts/ci-wait.ps1 reads it); a run here is for narrowing a failure down,
# one group at a time, as a run that builds holds the machine's build lock
# throughout. `-Group scripts` alone builds nothing and does not wait for it.
#
#   ./scripts/gate.ps1                    the scripts and Linux Rust checks
#   ./scripts/gate.ps1 -Windows           and CI's Windows clippy and
#                                         release-flavor check
#   ./scripts/gate.ps1 -Group scripts     script checks, with no Docker
#   ./scripts/gate.ps1 -Group release     check the Windows release flavor
#   ./scripts/gate.ps1 -Group lint        clippy alone, Linux and Windows
#                                         (quick.yml)
#
# Stops at the first step that fails, but for a clippy step: what it found says
# nothing against the steps after it, so they run, and the gate still fails.
# Ends on a summary of every step. The Windows unit tests are scripts/windows-tests.ps1: they run on a Windows host,
# not in a container.
[CmdletBinding()]
param(
    [switch]$Windows,
    [ValidateSet('scripts', 'rust', 'windows', 'release', 'lint')]
    [string[]]$Group = @()
)
. "$PSScriptRoot/lib.ps1"

if (-not $Group) {
    $Group = @('scripts', 'rust')
    # The other lints build the test flavor; only `release` sees what the
    # plain one leaves unused.
    if ($Windows) { $Group += 'windows', 'release' }
}

$build = Get-BuildStamp

# The Rust steps share linux-check's image, volumes and lock (Invoke-LinuxCargo),
# and rebuild the crate itself first, for the reason given there. The images are
# steps of their own, so a broken Dockerfile shows as that.
$images = @{}
$steps = @(
    @{
        Name  = 'toolchain pins agree'
        Group = 'scripts', 'rust', 'windows', 'release', 'lint'
        Run   = { Assert-ToolchainPins }
    }
    @{
        # The script checks, side by side: each is a process of its own and
        # writes only into folders of its own. A process start is slow on
        # Windows, so one after another they take minutes. All of them run
        # whatever fails, each one's output comes whole as it ends, and the
        # summary gives each its time. One that has not ended by the limit is
        # stopped and fails, with what it had written. One that says "SKIPPED:"
        # and why, for want of a tool, has not run, and the summary says so. On a
        # PC they leave most of it to whoever works there (Invoke-Sparing).
        Name  = 'script tests'
        Group = 'scripts'
        Spare = $true
        Run   = {
            $shell = Get-Sh
            # The longest first: they start in this order, so many at once.
            $tests = @(
                @{ Name = 'check-private tests'; File = 'scripts/check-private.test.sh' }
                @{ Name = 'private-names tests'; File = 'scripts/private-names.test.sh' }
                @{ Name = 'check-address tests'; File = 'scripts/check-address.test.sh' }
                @{ Name = 'gh-private tests'; File = '.agents/hooks/gh-private.test.sh' }
                @{ Name = 'check-commit-msg tests'; File = 'scripts/check-commit-msg.test.sh' }
                @{ Name = 'check-pr-message tests'; File = 'scripts/check-pr-message.test.sh' }
                @{ Name = 'check-changes tests'; File = 'scripts/check-changes.test.ps1' }
                @{ Name = 'docker-msys tests'; File = '.agents/hooks/docker-msys.test.sh' }
                # The release scripts' logic (release-lib.ps1) is PowerShell,
                # run on the host like the scripts themselves.
                @{ Name = 'release-lib tests'; File = 'scripts/release-lib.test.ps1' }
                @{ Name = 'security gate tests'; File = 'scripts/security-gate.test.ps1' }
                # These run check-text.ps1 over the tracked files too.
                @{ Name = 'check-text tests and tracked files'; File = 'scripts/check-text.test.ps1' }
                # These check the repository's own threat model too.
                @{ Name = 'threat model size and links'; File = 'scripts/check-threat-model.test.ps1' }
                @{ Name = 'check-changes'; File = 'scripts/check-changes.ps1' }
                @{ Name = 'environment image release tests'; File = 'scripts/env-image-verify.test.ps1' }
                @{ Name = 'toolchain pin tests'; File = 'scripts/toolchain-pins.test.ps1' }
                @{ Name = 'environment cleanup and probe tests'; File = 'scripts/environment-cleanup.test.ps1' }
                @{ Name = 'environment acceptance helper tests'; File = 'scripts/environment-acceptance.test.ps1' }
                @{ Name = 'environment leftovers tests'; File = 'scripts/environment-leftovers.test.ps1' }
                # What ci-wait.ps1 decides on (the run for a commit, the failed
                # jobs), on sample JSON: the script itself needs GitHub.
                @{ Name = 'ci-wait-lib tests'; File = 'scripts/ci-wait-lib.test.ps1' }
                # How a script's exit code, a hung test and a started app come
                # through (lib.ps1), with processes of the test's own.
                @{ Name = 'script process tests'; File = 'scripts/lib.test.ps1' }
                # What a quick run takes, does and brings back (quick-lib.ps1),
                # with gh made up and a repository of its own for git.
                @{ Name = 'quick run tests'; File = 'scripts/quick-lib.test.ps1' }
                # What the workflow files have to keep saying.
                @{ Name = 'workflow tests'; File = 'scripts/workflows.test.ps1' }
                # What runs after a step that failed, with made-up builds.
                @{ Name = 'gate step order tests'; File = 'scripts/gate.test.ps1' }
                # What the third-party notices are made of (notices-lib.ps1), on
                # a made-up tree: the notices script itself needs the registries.
                @{ Name = 'notices-lib tests'; File = 'scripts/notices-lib.test.ps1' }
                # How live-tests.ps1 finds the test build's managed CLIs, on
                # made-up trees: the live suite itself needs signed-in accounts.
                @{ Name = 'live-tests-lib tests'; File = 'scripts/live-tests-lib.test.ps1' }
                @{ Name = 'check-private-event tests'; File = 'scripts/check-private-event.test.sh' }
                @{ Name = 'nothing private in the tracked files'; File = 'scripts/check-private.sh'; Args = '--tree' }
                @{ Name = 'fake CLI exclusion tests'; File = 'scripts/fake-cli-exclusion.test.sh' }
                @{ Name = 'fake CLI build isolation tests'; File = 'scripts/fake-cli-build.test.ps1' }
                @{ Name = 'Windows test filter tests'; File = 'scripts/windows-tests.test.ps1' }
                @{ Name = 'Linux Cargo lock-wait stream test'; File = 'scripts/linux-cargo.test.ps1' }
                @{ Name = 'trim-target tests'; File = 'scripts/trim-target.test.sh' }
                @{ Name = 'stale build image tests'; File = 'scripts/build-images.test.ps1' }
                @{ Name = 'build processor limit tests'; File = 'scripts/build-cpus.test.ps1' }
                @{ Name = 'clean.ps1 tests'; File = 'scripts/clean-lib.test.ps1' }
                @{ Name = 'slice branch tests'; File = 'scripts/slice-branches.test.ps1' }
                @{ Name = 'pull request workflow tests'; File = 'scripts/pr-workflow.test.ps1' }
                @{ Name = 'repository settings tests'; File = 'scripts/repo-settings.test.ps1' }
            )
            # The slowest takes about a minute on a runner. A PC building
            # besides gets twice the time; CI ends the whole job after ten.
            $limit = [timespan]::FromMinutes($(if (Test-GitHubRunner) { 5 } else { 10 }))
            $atOnce = Get-TestsAtOnce
            $nice = @(Get-NiceArgs)
            Write-Host "side by side, $atOnce at once: $($tests.Name -join ', ')"
            $broken = [Collections.Generic.List[string]]::new()
            $skips = [Collections.Generic.List[string]]::new()
            $tests | ForEach-Object -ThrottleLimit $atOnce -Parallel {
                $test = $_
                $timer = [Diagnostics.Stopwatch]::StartNew()
                $lines = [Collections.Generic.List[string]]::new()
                try {
                    # A process of its own rather than a command of this
                    # pipeline: Ctrl+C then reaches it as it does the gate, and
                    # it cleans up after itself instead of being killed.
                    $file = Join-Path $using:RepoRoot $test.File
                    $start = [Diagnostics.ProcessStartInfo]::new()
                    $stopAt = $using:limit
                    if ($file -like '*.sh') {
                        # A kill from here misses what Git's sh started, which
                        # is no child of it to Windows: timeout stops the whole
                        # group, and the limit below stands behind it.
                        $start.FileName = $using:shell
                        $ahead = '-c', 'command -v timeout >/dev/null && exec timeout -k 5 "$0" sh "$@"; exec sh "$@"',
                            "$($stopAt.TotalSeconds)"
                        $stopAt += [timespan]::FromSeconds(15)
                    } else {
                        $start.FileName = 'pwsh'
                        $ahead = '-NoProfile', '-File'
                    }
                    $command = @($using:nice) + $start.FileName + @($ahead) + $file + @($test.Args | Where-Object { $_ })
                    $start.FileName, $arguments = $command
                    foreach ($argument in $arguments) { $start.ArgumentList.Add($argument) }
                    $start.WorkingDirectory = $using:RepoRoot
                    $start.RedirectStandardOutput = $start.RedirectStandardError = $true
                    $process = [Diagnostics.Process]::Start($start)
                    # Both streams line by line as they come, so that a file
                    # that hangs has still said how far it got.
                    $open = [Collections.Generic.List[IO.StreamReader]]@($process.StandardOutput, $process.StandardError)
                    $reads = [Collections.Generic.List[Threading.Tasks.Task]]::new()
                    foreach ($reader in $open) { $reads.Add($reader.ReadLineAsync()) }
                    $hung = $false
                    while ($open.Count -or -not $process.HasExited) {
                        if ($timer.Elapsed -gt $stopAt) {
                            # What the kill misses can hold a stream open.
                            if ($hung) { break }
                            $hung = $true
                            $process.Kill($true)
                            $stopAt = $timer.Elapsed + [timespan]::FromSeconds(5)
                        }
                        if (-not $open.Count) { Start-Sleep -Milliseconds 100; continue }
                        $i = [Threading.Tasks.Task]::WaitAny($reads.ToArray(), 200)
                        if ($i -lt 0) { continue }
                        $line = $reads[$i].Result
                        if ($null -eq $line) {
                            $open.RemoveAt($i)
                            $reads.RemoveAt($i)
                        } else {
                            $lines.Add($line)
                            $reads[$i] = $open[$i].ReadLineAsync()
                        }
                    }
                    # 124 is timeout's own exit, 137 when it had to kill.
                    if ($process.HasExited -and $process.ExitCode -in 124, 137 -and $timer.Elapsed -ge $using:limit) { $hung = $true }
                    $result = if ($hung) { "FAILED: still running after $($using:limit.TotalSeconds) s, stopped" }
                    elseif ($process.ExitCode) { "FAILED: exit $($process.ExitCode)" }
                    elseif ($skipped = $lines -cmatch '^SKIPPED: ') { $skipped[0] }
                    else { 'ok' }
                } catch {
                    $result = "FAILED: $_"
                }
                [pscustomobject]@{ Name = $test.Name; Result = $result; Output = $lines; Time = $timer.Elapsed }
            } | ForEach-Object {
                Write-Host "-- $($_.Name)" -ForegroundColor Cyan
                $_.Output | ForEach-Object { Write-Host $_ }
                if ($_.Result -clike 'SKIPPED: *') {
                    $skips.Add($_.Name)
                } elseif ($_.Result -ne 'ok') {
                    Write-Host "-- $($_.Name): $($_.Result)" -ForegroundColor Red
                    $broken.Add($_.Name)
                }
                $script:results += [pscustomobject]@{ Step = "  $($_.Name)"; Result = $_.Result; Time = '{0:mm\:ss}' -f $_.Time }
            }
            if ($skips) { Write-Host "-- not run: $($skips -join ', ')" -ForegroundColor Yellow }
            if ($broken) { throw "failed: $($broken -join ', ')" }
        }
    }
    @{
        Name  = 'third-party components listed'
        Group = 'scripts'
        Run   = {
            . (Join-Path $RepoRoot 'scripts/notices-lib.ps1')
            $components = @((Get-Content (Join-Path $RepoRoot 'third-party-licenses/components.json') -Raw | ConvertFrom-Json).components)
            Assert-ComponentTies $components (Get-Content (Join-Path $RepoRoot 'src-tauri/Cargo.lock') -Raw)
        }
    }
    @{
        Name  = 'Linux toolchain image'
        Group = 'rust', 'lint'
        Run   = { $images.linux = Build-Image tonarius-linuxcheck linux-check.Dockerfile }
    }
    @{
        # The macOS bundle script (scripts/macos-app.sh), dry-run here; the
        # macOS workflow (gpui.yml) makes the real bundle. No volume, no lock.
        Name  = 'macos-app tests'
        Group = 'rust'
        Run   = {
            Invoke-Checked 'macos-app tests' {
                docker run --rm -v "${RepoRoot}:/app:ro" -w /app $images.linux sh scripts/macos-app.test.sh
            }
        }
    }
    @{
        Name  = 'cargo fmt --check'
        Group = 'rust'
        # fmt.ps1 makes what this asks for.
        Run   = { Invoke-LinuxCargo 'cargo fmt' $build $images.linux "$CargoFmt -- --check" }
    }
    @{
        Name  = 'cargo clippy (Linux)'
        Group = 'rust', 'lint'
        GoOn  = $true
        Run   = {
            # The screenshot harness's code only builds with its feature.
            # Every crate says what it has: --keep-going, both commands, and
            # warnings that fail the command at its end (CARGO_BUILD_WARNINGS)
            # rather than their crate (-D warnings), without which cargo would
            # not come to the crates that use it. --cap-lints does the same
            # for the lints that are errors by themselves.
            Invoke-LinuxCargo 'cargo clippy' $build $images.linux @"
$CargoClean
export CARGO_BUILD_WARNINGS=deny
failed=0
cargo clippy --locked --keep-going --workspace --all-targets -- --cap-lints warn || failed=1
cargo clippy --locked --keep-going -p tonarius-window --features shots --all-targets -- --cap-lints warn || failed=1
exit `$failed
"@
        }
    }
    @{
        Name  = 'cargo test (Linux)'
        Group = 'rust'
        Run   = {
            # The window's tests keep their memory until their process ends. All
            # in one, they are killed for it on the 8 GB runner that a private
            # repository gets, so they run in several. What the first command
            # skips is what the others run. --no-fail-fast: the crates after one
            # whose tests fail run theirs too.
            Invoke-LinuxCargo 'cargo test' $build $images.linux @"
$CargoClean
failed=0
cargo test --locked --workspace --lib --bins --tests --no-fail-fast -- --skip panels:: --skip dialogs:: --skip fit_tests:: || failed=1
for part in panels:: dialogs:: fit_tests::; do
    cargo test --locked --workspace --lib --bins --tests --no-fail-fast -- `$part || failed=1
done
exit `$failed
"@
        }
    }
    @{
        Name  = 'Windows toolchain image'
        Group = 'windows', 'release', 'lint'
        Run   = { $images.windows = Build-Image tonarius-winbuild windows-build.Dockerfile }
    }
    @{
        Name  = 'cargo clippy (Windows)'
        Group = 'windows', 'lint'
        GoOn  = $true
        # The test build's target dir: this checkout's own, and already warm.
        # The warnings as on Linux.
        Run   = {
            Invoke-WinBuild 'cargo xwin clippy' $build $images.windows @'
cd src-tauri
export CARGO_BUILD_WARNINGS=deny
failed=0
cargo xwin clippy --locked --keep-going --workspace --all-targets --target x86_64-pc-windows-msvc -- --cap-lints warn || failed=1
cargo xwin clippy --locked --keep-going -p tonarius-window --features shots --all-targets --target x86_64-pc-windows-msvc -- --cap-lints warn || failed=1
exit $failed
'@ $TestBuildEnv
        }
    }
    @{
        Name  = 'cargo check (Windows release)'
        Group = 'release'
        # Use the same image, target and flavor as build-windows.ps1.
        Run   = {
            Invoke-WinBuild 'cargo xwin check' $build $images.windows @'
cd src-tauri
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="$CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS -D warnings"
cargo xwin check --locked --release --lib --bins --target x86_64-pc-windows-msvc
'@
        }
    }
)

$results = @()
$failed = @()
$stopped = $false
$runSteps = {
    foreach ($step in $steps) {
        if (-not ($step.Group | Where-Object { $_ -in $Group })) { continue }
        if ($stopped) {
            $script:results += [pscustomobject]@{ Step = $step.Name; Result = 'not run'; Time = '' }
            continue
        }
        Write-Host "== $($step.Name)" -ForegroundColor Cyan
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $result = 'ok'
        try {
            if ($step.Spare) { Invoke-Sparing $step.Run } else { & $step.Run $step }
        } catch {
            $result = "FAILED: $_"
            $script:failed += $step.Name
            if (-not $step.GoOn) { $script:stopped = $true }
        }
        $script:results += [pscustomobject]@{
            Step   = $step.Name
            Result = $result
            Time   = '{0:mm\:ss}' -f $timer.Elapsed
        }
    }
}
if ($Group.Count -eq 1 -and $Group[0] -eq 'scripts') {
    & $runSteps
} else {
    Use-BuildLock $runSteps
}

$results | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
if ($failed) {
    Write-Host "gate failed at: $($failed -join ', ')" -ForegroundColor Red
    exit 1
}
Write-Host "gate passed ($($Group -join ', '))" -ForegroundColor Green
