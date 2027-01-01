#Requires -Version 7.4
# Builds and runs the test flavor without a window, real CLI, or credentials.
# Also checks the final non-test binary for the fake's command and selection keys.
#
#   ./scripts/fake-cli-tests.ps1 -Platform Windows
#   ./scripts/fake-cli-tests.ps1 -Platform Linux
#
# CI builds the Windows test executable on Linux, where there is Docker, and
# runs it on a Windows runner (.github/workflows/ci.yml), in two halves:
#
#   -Platform Windows -Build    build it into test-build\fake-cli-windows
#   -Platform Windows -Run      run the smoke on what is there, or in -Dir <path>
#
# Neither half compares the non-test binary, which takes a release build of its
# own. On a GitHub-hosted runner, which runs elevated, -Run makes a standard
# user for the smoke: Tonarius starts no CLI with administrator rights.
param(
    [Parameter(Mandatory)]
    [ValidateSet('Windows', 'Linux')]
    [string]$Platform,
    [switch]$Build,
    [switch]$Run,
    [string]$Dir = 'test-build/fake-cli-windows',
    # The script's own: the folder of the run as the standard user -Run makes.
    [string]$AsUser
)
. "$PSScriptRoot/lib.ps1"

if ($Platform -eq 'Linux') {
    if ($Build -or $Run -or $AsUser) { throw '-Build and -Run are the halves of -Platform Windows' }
    $stamp = Get-BuildStamp
    Use-BuildLock {
        $image = Build-Image tonarius-linuxcheck linux-check.Dockerfile
        Invoke-LinuxCargo 'Linux fake CLI smoke' $stamp $image @'
CARGO_CLEAN
timeout 1800 cargo build --locked --bin tonarius
stage=$(mktemp -d /tmp/fake-cli-XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
mkdir "$stage/test-build"
printf 'tonarius disposable fake accounts v1\n' > "$stage/test-build/tonarius-test-fake-root"
mkdir "$stage/test-build/accounts"
cp /target/debug/tonarius "$stage/test-build/tonarius"
chown -R nobody:nogroup "$stage"
timeout -k 5 180 runuser -u nobody -- env TONARIUS_FAKE_CLI=1 "$stage/test-build/tonarius" fake-cli-check
test ! -L /target/fake-cli-release
export TONARIUS_FLAVOR=release CARGO_TARGET_DIR=/target/fake-cli-release
CARGO_CLEAN
timeout 1800 cargo build --locked --bin tonarius
cmp "$stage/test-build/tonarius" /target/debug/tonarius
sh /app/scripts/fake-cli-exclusion.sh "$stage/test-build/tonarius" /target/fake-cli-release/debug/tonarius
echo 'Linux non-test binary excludes the fake dispatcher and selector'
'@.Replace('CARGO_CLEAN', $CargoClean)
    }
    return
}

# Neither half named: all of it.
$whole = -not ($Build -or $Run -or $AsUser)
if (($whole -or $Run -or $AsUser) -and -not $IsWindows) { throw 'running the Windows smoke needs a Windows host, for ConPTY' }
$testBuild = Join-Path $RepoRoot 'test-build'
$markers = 'fake-cli-check', 'fake-cli-provision', 'tonarius-test-fake-cli.json', 'tonarius-test-fake-root', 'TONARIUS_FAKE_CLI'
$smokeUser = 'tonarius-smoke'

# A folder of one run's own in $Parent, with the data folder and the provision
# the fakes ask for. Its executable goes in as test-build\tonarius.exe.
function New-Stage([string]$Parent) {
    $stage = Join-Path $Parent "fake-cli-$([Guid]::NewGuid().ToString('n'))"
    New-Item -ItemType Directory (Join-Path $stage 'test-build/accounts') -Force | Out-Null
    [IO.File]::WriteAllText((Join-Path $stage 'test-build/tonarius-test-fake-root'), "tonarius disposable fake accounts v1`r`n")
    $stage
}

function Remove-Stage([string]$Stage, [string]$Parent) {
    $resolved = (Resolve-Path -LiteralPath $Stage).Path
    if ([IO.Path]::GetDirectoryName($resolved) -ne $Parent -or [IO.Path]::GetFileName($resolved) -notlike 'fake-cli-*') {
        throw "Refusing to remove unexpected staging path $resolved"
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}

function Assert-Markers([string]$Exe, [bool]$Present) {
    $bytes = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($Exe))
    foreach ($marker in $markers) {
        if ($bytes.Contains($marker) -ne $Present) {
            throw "$($Present ? 'Test executable does not contain' : 'Release executable contains') $marker"
        }
    }
}

# Builds the test executable into $To, a folder in test-build/ named from there.
# The smoke runs a test build, of the profile the unit tests have.
function Build-Smoke([string]$To) {
    $testProfile = Get-TestProfile
    $stamp = Get-BuildStamp
    Use-BuildLock {
        $image = Build-Image tonarius-winbuild windows-build.Dockerfile
        Invoke-WinBuild 'Windows fake CLI smoke build' $stamp $image @"
cd src-tauri
timeout 1800 cargo xwin build --locked --profile $testProfile --bin tonarius --target x86_64-pc-windows-msvc
cp /app/test-build/target/x86_64-pc-windows-msvc/$testProfile/tonarius.exe /app/test-build/$To/tonarius.exe
"@ $TestBuildEnv
    }
    Assert-Markers (Join-Path $testBuild "$To/tonarius.exe") $true
}

function Invoke-Smoke([string]$Exe) {
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.ArgumentList.Add('fake-cli-check')
    $start.CreateNoWindow = $true
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.Environment['TONARIUS_FAKE_CLI'] = '1'
    $process = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(180000)) {
            $process.Kill($true)
            $process.WaitForExit()
            Show-Smoke $Exe $stdout $stderr
            throw 'Windows fake CLI smoke timed out'
        }
        Show-Smoke $Exe $stdout $stderr
        if ($process.ExitCode) { throw "Windows fake CLI smoke failed (exit $($process.ExitCode))" }
    } finally {
        if (-not $process.HasExited) { $process.Kill($true); $process.WaitForExit() }
        $process.Dispose()
    }
}

# What the smoke said, and the end of its log: the stage is removed after.
function Show-Smoke([string]$Exe, $Stdout, $Stderr) {
    Write-Host ($Stdout.GetAwaiter().GetResult())
    Write-Host ($Stderr.GetAwaiter().GetResult())
    $log = Join-Path (Split-Path $Exe) 'tonarius.log'
    if (Test-Path -LiteralPath $log) {
        Write-Host "-- the end of the smoke's tonarius.log"
        Get-Content -LiteralPath $log -Tail 40 | Write-Host
    }
}

# Stages $Exe in a folder of $Parent and runs the smoke there.
function Invoke-StagedSmoke([string]$Exe, [string]$Parent) {
    $stage = New-Stage $Parent
    try {
        Copy-Item -LiteralPath $Exe -Destination (Join-Path $stage 'test-build/tonarius.exe')
        Invoke-Smoke (Join-Path $stage 'test-build/tonarius.exe')
    } finally {
        Remove-Stage $stage $Parent
    }
}

# The smoke as a standard user made for it, on a runner that is thrown away:
# its own copy of this script runs it from a folder that user may write.
function Invoke-SmokeAsStandardUser([string]$Exe) {
    $work = Join-Path $env:SystemDrive "fake-cli-user-$([Guid]::NewGuid().ToString('n'))"
    New-Item -ItemType Directory (Join-Path $work 'scripts') | Out-Null
    Copy-Item -LiteralPath $PSCommandPath, "$PSScriptRoot/lib.ps1" -Destination (Join-Path $work 'scripts')
    Copy-Item -LiteralPath $Exe -Destination (Join-Path $work 'tonarius.exe')
    $password = ConvertTo-SecureString "Aa1!$([guid]::NewGuid())" -AsPlainText -Force
    New-LocalUser $smokeUser -Password $password | Out-Null
    try {
        Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $smokeUser -ErrorAction SilentlyContinue
        icacls $work /grant "${smokeUser}:(OI)(CI)M" /Q | Out-Null
        $started = @{
            FilePath               = (Get-Process -Id $PID).Path
            ArgumentList           = '-NoProfile', '-File', "$work\scripts\fake-cli-tests.ps1", '-Platform', 'Windows', '-AsUser', $work
            Credential             = [pscredential]::new($smokeUser, $password)
            WorkingDirectory       = $work
            RedirectStandardOutput = "$work\out.txt"
            RedirectStandardError  = "$work\err.txt"
            PassThru               = $true
            UseNewEnvironment      = $true
        }
        $process = Start-Process @started
        $null = $process.Handle
        $ended = $process.WaitForExit(5 * 60 * 1000)
        Get-Content "$work/out.txt", "$work/err.txt"
        if (-not $ended) { throw 'the smoke of the standard user did not end in 5 minutes' }
        if ($process.ExitCode) { throw "Windows fake CLI smoke failed as a standard user (exit $($process.ExitCode))" }
    } finally {
        Get-Process -IncludeUserName | Where-Object UserName -Like "*\$smokeUser" | Stop-Process -Force -ErrorAction SilentlyContinue
        Remove-LocalUser $smokeUser
        # What the smoke made private to that user may stay: the runner goes.
        Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if ($AsUser) {
    if ([Environment]::UserName -ne $smokeUser) { throw '-AsUser is for the user -Run makes' }
    Invoke-StagedSmoke (Join-Path $AsUser 'tonarius.exe') ([IO.Path]::GetFullPath($AsUser))
    return
}

New-Item -ItemType Directory -Force $testBuild | Out-Null
if ((Get-Item -LiteralPath $testBuild).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw "Refusing to stage through a junction or symlink: $testBuild"
}

if ($Build) {
    $built = Join-Path $testBuild 'fake-cli-windows'
    New-Item -ItemType Directory -Force $built | Out-Null
    if ((Get-Item -LiteralPath $built).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Refusing to build through a junction or symlink: $built"
    }
    Build-Smoke 'fake-cli-windows'
}

if ($Run) {
    $exe = Join-Path ([IO.Path]::GetFullPath($Dir, $RepoRoot)) 'tonarius.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "no test executable at $exe - build it with -Build" }
    $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')
    if ($admin -and $env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted') {
        Invoke-SmokeAsStandardUser $exe
    } else {
        Invoke-StagedSmoke $exe $testBuild
    }
}

if (-not $whole) { return }

# All of it: the exclusion check after the smoke is about the exe a release
# ships, so that one is always built as a release is.
$stage = New-Stage $testBuild
$name = Split-Path -Leaf $stage
try {
    $exe = Join-Path $stage 'test-build/tonarius.exe'
    Build-Smoke "$name/test-build"
    Invoke-Smoke $exe
    $testProfile = Get-TestProfile
    $stamp = Get-BuildStamp
    Use-BuildLock {
        $image = Build-Image tonarius-winbuild windows-build.Dockerfile
        $releaseTarget = Get-Item -LiteralPath (Join-Path $testBuild 'fake-cli-release-target') -ErrorAction SilentlyContinue
        if ($releaseTarget -and ($releaseTarget.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'The fake exclusion target must not link to another target'
        }
        $releaseBuild = @'
cd src-tauri
test_exe=/app/test-build/target/x86_64-pc-windows-msvc/TEST_PROFILE/tonarius.exe
before=$(sha256sum "$test_exe")
timeout 1800 cargo xwin build --locked --release --bin tonarius --target x86_64-pc-windows-msvc
test "$before" = "$(sha256sum "$test_exe")"
cp /app/test-build/fake-cli-release-target/x86_64-pc-windows-msvc/release/tonarius.exe /app/test-build/STAGE/release.exe
'@
        Invoke-WinBuild 'Windows release fake exclusion check' $stamp $image ($releaseBuild.Replace('STAGE', $name).Replace('TEST_PROFILE', $testProfile)) @(
            '-e', 'TONARIUS_FLAVOR=release', '-e', 'CARGO_TARGET_DIR=/app/test-build/fake-cli-release-target'
        )
    }
    Assert-Markers (Join-Path $stage 'release.exe') $false
    Write-Host 'Windows release binary excludes the fake dispatcher and selector'
} finally {
    Remove-Stage $stage $testBuild
}
