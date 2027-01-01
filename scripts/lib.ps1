# What the scripts in this folder share. Each one dot-sources it first:
#
#   . "$PSScriptRoot/lib.ps1"
#
# Everything here goes by $RepoRoot, never by the current directory, so every
# script runs the same from wherever it is started.
$ErrorActionPreference = 'Stop'

$RepoRoot = Split-Path -Parent $PSScriptRoot

# The commit a build is made from, resolved on the host rather than in build.rs:
# inside the container the repo's .git may be a worktree pointer at a path that
# only exists here. A trailing + means the tree had uncommitted changes.
function Get-BuildStamp {
    $stamp = (git -C $RepoRoot rev-parse --short HEAD)
    if ($LASTEXITCODE) { throw "git rev-parse failed (exit $LASTEXITCODE)" }
    $stamp = $stamp.Trim()
    # Empty output means a clean tree only when git ran at all.
    $changes = git -C $RepoRoot status --porcelain
    if ($LASTEXITCODE) { throw "git status failed (exit $LASTEXITCODE)" }
    if ($changes) { $stamp = "$stamp+" }
    $stamp
}

# Runs a native command and throws when it fails. A native command's exit code
# does not trip $ErrorActionPreference, so without this a failed step would go
# on to the next one with whatever the last run left behind.
#
#   Invoke-Checked 'docker build' { docker build ... }
#
# The block looks its variables up through the call stack, this function's own
# parameters first: hence names no caller would use for a variable of its own.
function Invoke-Checked([string]$CheckedWhat, [scriptblock]$CheckedBlock) {
    & $CheckedBlock
    if ($LASTEXITCODE) {
        # 125 is docker's own: the container never started.
        $hint = if ($LASTEXITCODE -eq 125) { "; $(Get-MountHint)" }
        throw "$CheckedWhat failed (exit $LASTEXITCODE)$hint"
    }
}

# What to do when Docker Desktop refused a mount. It asks to share each new
# folder a script mounts unless a folder above it is shared; the main checkout
# covers its worktrees in .claude/worktrees. A shared folder that is gone at
# Docker Desktop's next start stops it ("Shared folder invalid"), so not a
# worktree's or a temporary one.
function Get-MountHint {
    $common = git -C $RepoRoot rev-parse --path-format=absolute --git-common-dir 2>$null
    $main = if ($common) { [IO.Path]::GetFullPath((Split-Path -Parent $common)) } else { $RepoRoot }
    "if Docker refused a mount, add $main once under Docker Desktop's Settings > Resources > File sharing; it covers the worktrees in it"
}

# The base images the Dockerfiles in docker/ build on, one per FROM line:
# File, Line, Repo, Tag and Digest. Each FROM names its image by
# tag and digest, the tag for people, the digest so the tag cannot move under a
# build; both are bumped by hand (docs/adr/0029-dependencies-move-by-hand.md).
function Get-BaseImages {
    foreach ($file in Get-ChildItem (Join-Path $RepoRoot 'docker') -Filter *.Dockerfile) {
        foreach ($from in Select-String -Path $file.FullName -Pattern '^FROM\s+(\S+)') {
            $ref = $from.Matches[0].Groups[1].Value
            $parsed = $ref -match '^(?<repo>[^:@]+):(?<tag>[^@]+)(@(?<digest>sha256:[0-9a-f]{64}))?$'
            [pscustomobject]@{
                File   = "docker/$($file.Name)"
                Line   = $from.Line
                Ref    = $ref
                Repo   = if ($parsed) { $Matches.repo }
                Tag    = if ($parsed) { $Matches.tag }
                Digest = if ($parsed) { $Matches.digest }
            }
        }
    }
}

# Tonarius's own build images, one per Dockerfile Build-Image is given: the only
# ones it ever removes a tag of.
$TonariusBuildImages = 'tonarius-linuxcheck', 'tonarius-winbuild', 'tonarius-linux-core-runtime', 'tonarius-fuzz'

# Drops the tags older Dockerfiles left behind once no build used them for a
# week. Every build tags its image anew, so Docker's tag time is when it was
# last used, and a worktree still on an older Dockerfile keeps that one. Only
# hash tags of the images above go, never $Keep, and never one a container
# holds (`docker image rm` refuses without -f).
function Remove-StaleBuildImages([string]$Keep, [timespan]$Unused = '7.00:00:00') {
    $pattern = "^($($TonariusBuildImages -join '|')):[0-9a-f]{12}$"
    foreach ($tag in @(docker image ls --format '{{.Repository}}:{{.Tag}}') -cmatch $pattern) {
        if ($tag -ceq $Keep) { continue }
        $json = docker image inspect --format '{{json .Metadata.LastTagTime}}' $tag
        if ($LASTEXITCODE) { continue }
        $used = [datetimeoffset]::new(($json | ConvertFrom-Json))
        # Year 1: never tagged here, so nothing says when it was last used.
        if ($used.Year -lt 2000 -or [datetimeoffset]::UtcNow - $used -lt $Unused) { continue }
        docker image rm $tag | Out-Null
        if (-not $LASTEXITCODE) { Write-Host "removed $tag, a build image unused since $($used.ToString('yyyy-MM-dd'))" }
    }
    # A tag that would not go fails nothing: callers read this.
    $global:LASTEXITCODE = 0
}

# Whether this is one of GitHub's runners rather than a person's PC.
function Test-GitHubRunner { $env:GITHUB_ACTIONS -ceq 'true' }

# How many of the script tests' files gate.ps1 runs at once: on a runner, which
# has nothing else to do, a processor each. On a PC someone is working, and a
# process start, which these tests are full of, costs Windows a whole processor:
# at most a quarter of them.
function Get-TestsAtOnce([int]$Processors = [Environment]::ProcessorCount) {
    if (Test-GitHubRunner) { return $Processors }
    [Math]::Max(1, [Math]::Floor($Processors / 4))
}

# The last $Count processors of an affinity mask, as a mask: the first ones take
# more of Windows' own work, and are the fast ones where they differ.
function Select-LastProcessors([long]$Mask, [int]$Count) {
    $of = [long]0
    for ($bit = 63; $bit -ge 0 -and $Count -gt 0; $bit--) {
        $one = [long]1 -shl $bit
        if ($Mask -band $one) { $of = $of -bor $one; $Count-- }
    }
    $of
}

# How many processor groups Windows has: each is at most 64 processors.
# https://learn.microsoft.com/windows/win32/procthread/processor-groups
function Get-ProcessorGroups {
    Add-Type -Namespace Tonarius -Name Processors -MemberDefinition '[DllImport("kernel32.dll")] public static extern ushort GetActiveProcessorGroupCount();'
    [Tonarius.Processors]::GetActiveProcessorGroupCount()
}

# Runs $Body so that a PC stays usable beside it: with this process below normal
# priority and on Get-TestsAtOnce of the processors. On Windows what it starts
# takes both over, and so does all that those start: a file that runs its cases
# side by side takes no more than its share, and there is no moment between a
# start and a change to it. With more than one processor group the processors
# are left alone: a mask is of one group, and giving it back would keep the
# caller to that one. Elsewhere a process cannot take its own priority
# back, so there $Body starts its processes through Get-NiceArgs.
function Invoke-Sparing([scriptblock]$Body) {
    if (-not $IsWindows -or (Test-GitHubRunner)) { return & $Body }
    $self = [Diagnostics.Process]::GetCurrentProcess()
    $was = $self.PriorityClass
    $on = if ((Get-ProcessorGroups) -eq 1) { $self.ProcessorAffinity }
    try {
        if ("$was" -ne 'Idle') { $self.PriorityClass = 'BelowNormal' }
        if ($null -ne $on) { $self.ProcessorAffinity = [IntPtr](Select-LastProcessors $on.ToInt64() (Get-TestsAtOnce)) }
        & $Body
    } finally {
        $self.PriorityClass = $was
        if ($null -ne $on) { $self.ProcessorAffinity = $on }
    }
}

# The words before a command that Invoke-Sparing runs, for the priority off Windows.
function Get-NiceArgs { if (-not $IsWindows -and -not (Test-GitHubRunner)) { 'nice', '-n', '10' } }

# The cargo profile the builds for tests use, which is also the name of the
# folder it builds into. On a PC, where a build holds everyone's build lock, the
# `quick` one (Cargo.toml). GitHub's runners build as the release does, and so
# does a script's -Full, for measuring speed or load; a quick run there
# (quick.yml) asks for `quick` with -Quick. debug_assertions are off in both.
function Get-TestProfile([switch]$Full, [switch]$Quick) {
    if (-not $Quick -and ($Full -or (Test-GitHubRunner))) { 'release' } else { 'quick' }
}

# How many of Docker's processors a container that compiles may use, 0 for all:
# half of them, so that a build leaves room for the other work on a person's
# PC. GitHub's runners do nothing else and give all. TONARIUS_BUILD_CPUS overrides
# both: a number, or `none` for no limit.
function Get-BuildCpus {
    $set = "$env:TONARIUS_BUILD_CPUS".Trim()
    if ($set -eq 'none') { return 0 }
    if ($set) {
        # A cast reads the point as the decimal sign in any culture.
        if ($set -match '^\d{1,4}(\.\d{1,2})?$' -and [double]$set) { return [double]$set }
        throw "TONARIUS_BUILD_CPUS takes a number of processors above 0, or none, not '$set'"
    }
    if (Test-GitHubRunner) { return 0 }
    # Docker's own count: Docker Desktop's machine may have fewer than the PC.
    $count = "$(docker info --format '{{.NCPU}}')"
    if ($LASTEXITCODE -or $count -notmatch '^[1-9]\d*$') { throw "docker info did not say how many processors Docker has (exit $LASTEXITCODE)" }
    [math]::Max(1, [math]::Floor([int]$count / 2))
}

# That limit as `docker run` arguments. Cargo and the test harness read
# the quota it sets and start as many jobs, rounded down. Of two --cpus Docker
# takes the last, so a caller's own goes after these.
function Get-BuildCpuArgs {
    $cpus = Get-BuildCpus
    if ($cpus) { '--cpus', $cpus.ToString([cultureinfo]::InvariantCulture) }
}

# The same limit for `docker build`, which counts in microseconds of each
# 100 ms. A Docker without --resource builds unlimited. The flag is no part of
# the layer cache's key.
function Get-ImageCpuArgs {
    $cpus = Get-BuildCpus
    if ($cpus -and "$(docker build --help)" -match '--resource\b') { '--resource', "cpu-quota=$([int]($cpus * 100000))" }
}

# Builds one of the toolchain images in docker/
# and returns the image to run. The tag is a hash of what the image is built
# from, the Dockerfile: every checkout on the machine shares Docker, and under a
# plain name a checkout with another Dockerfile, building in between, would have
# this one run in its image.
function Build-Image([string]$Name, [string]$Dockerfile) {
    $file = Join-Path $RepoRoot "docker/$Dockerfile"
    $text = (Get-Content $file -Raw) -replace "`r`n", "`n"
    $sha = [Security.Cryptography.SHA256]::Create()
    $hash = -join ($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($text))[0..5] | ForEach-Object { $_.ToString('x2') })
    $image = "${Name}:$hash"
    $cpus = @(Get-ImageCpuArgs)
    Invoke-Checked "docker build of $image" {
        docker build @cpus -t $image -f $file (Join-Path $RepoRoot 'docker') | Out-Host
    }
    Remove-StaleBuildImages $image
    $image
}

# A bash script for `bash -c`, with the CRLFs a Windows checkout gives a here-string
# taken out. The scripts keep double quotes out of these: Windows PowerShell breaks
# up a native argument with one in it.
function ConvertTo-BashScript([string]$Script) {
    $Script -replace "`r`n", "`n"
}

# The named volumes the Windows toolchain image (windows-build.Dockerfile) caches
# into. Every checkout on the machine shares them, hence Use-BuildLock.
function Get-WinBuildVolumes {
    @(
        '-v', 'tonarius-xwin-cache:/xwin-cache',
        '-v', 'tonarius-cargo-registry:/usr/local/cargo/registry'
    )
}

# The workspace members, by name: a plain `cargo fmt` would take the root
# package alone, and `--all` the vendored crates too (fmt.ps1, gate.ps1).
$CargoMembers = '-p tonarius -p tonarius-window -p tonarius-docker-proxy'
$CargoFmt = "cargo fmt $CargoMembers"
# What a build in the target volume every checkout shares starts with, so that
# it takes no member as another checkout left it (Invoke-LinuxCargo).
$CargoClean = "cargo clean --locked $CargoMembers"

# The test flavor's build environment (test-build.ps1, windows-tests.ps1), with
# a cargo target dir of its own in test-build/, so a test build never overwrites
# the release exe.
$TestBuildEnv = @(
    '-e', 'TONARIUS_FLAVOR=test',
    '-e', 'CARGO_TARGET_DIR=/app/test-build/target'
)

# The directories a container run mounts into, or makes inside, the checkout.
# The containers run as root (the toolchain images keep their caches under root's
# cargo and home), so on a Linux host whatever the container creates there is
# root-owned, and the host user could then neither write into it nor clear it:
# a CI runner failed on test-build/ exactly so. Docker Desktop maps ownership and
# never shows it. Making them first, as the invoking user, leaves root free to
# write in them and the user free to as well. Running the containers as the host
# user instead would need every cache volume and /usr/local/cargo to be theirs.
function Initialize-HostDirs([string[]]$Names = @('test-build', 'src-tauri/target'), [string]$Root = $RepoRoot) {
    foreach ($name in $Names) {
        New-Item -ItemType Directory -Force (Join-Path $Root $name) | Out-Null
    }
}

# LNK4099 is lld-link saying the MSVC CRT import libraries ship without debug
# info; it comes by the hundred and means nothing for us. Only that warning is
# ignored, and only for the MSVC target, which is the one these builds make.
# Runs a bash script at the repo root in a Windows toolchain image, the checkout
# (or the tree $Root names) mounted at /app with the shared caches. $DockerArgs
# are extra `docker run` arguments (environment, mounts). Call it inside
# Use-BuildLock.
function Invoke-WinBuild([string]$What, [string]$Build, [string]$Image, [string]$Script, [string[]]$DockerArgs = @(), [string]$Root = $RepoRoot) {
    $cmd = ConvertTo-BashScript "set -e`n$Script"
    Initialize-HostDirs -Root $Root
    $volumes = Get-WinBuildVolumes
    $cpus = @(Get-BuildCpuArgs)
    Invoke-Checked $What {
        docker run --rm @cpus `
          -e TONARIUS_BUILD=$Build `
          -e CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C link-arg=/IGNORE:4099" `
          @DockerArgs `
          -v "${Root}:/app" `
          @volumes `
          -w /app `
          $Image `
          bash -c $cmd
    }
}

# The target volume is held to this size (trim-target.sh): the units used longest
# ago go after a run, and never one used in the last two days. A warm set of
# checks and shots is some 14 GB.
$LinuxTargetMaxMiB = 20 * 1024

# Runs a bash script in src-tauri/ in a Linux toolchain image (linux-check.Dockerfile),
# with the checkout read-only, so it leaves nothing behind there. Call it inside
# Use-BuildLock. CI and CARGO_PROFILE_TEST_DEBUG go in as the host has them.
#
# On Windows the script runs on a copy of the checkout in the container's own
# file system, not on the bind mount: the mount answers a name no Windows file
# can have (`C:\acc`, which tests use for a path that is not there) with
# "Invalid argument" rather than "not found", and tests that pass on a Linux
# host fail. The copy leaves out what git and the builds keep.
#
# Every checkout shares the target volume under the same /app path, and cargo goes
# by file times: a checkout whose sources are older than the last build would pass
# for up to date. So a script that builds the crates starts with $CargoClean,
# which takes every member; their dependencies stay cached. A volume to each
# checkout would cost a full build and 6 GB apiece. That clean takes the
# incremental folders too, so none would ever be read back: CARGO_INCREMENTAL=0.
#
# That rebuild and what it makes are one step, under a lock in the volume itself:
# with another check's build landing between the two, this one would run that
# one's tests and report them as its own. Use-BuildLock cannot promise that: off
# Windows it stops at the user, and a Docker daemon may have several. This lock
# goes with the container, however it ends.
#
# A Windows checkout (-Copy) is not mounted as it is: its mount answers a name
# Windows cannot hold with "Invalid argument" instead of "not found", which
# tests then see. It is copied first into a volume of the run's own, mounted
# read-only at /app like CI's checkout.
$LinuxCheckoutCopy = @'
set -e -o pipefail
tar -C /checkout --exclude=./.git --exclude=./.claude/worktrees --exclude=./test-build --exclude=./src-tauri/target --exclude=./src-tauri/fuzz/target -cf - . | tar -C /app -xf -
'@

function Invoke-LinuxCargo([string]$What, [string]$Build, [string]$Image, [string]$Script, [string[]]$DockerArgs = @(), [bool]$Copy = $IsWindows) {
    $cmd = ConvertTo-BashScript @"
set -e
exec 9>/target/.linux-check.lock
flock -n 9 || { echo 'another Linux check is using these volumes; waiting for it' >&2; flock 9; }
# After the run, so that what it used counts as used; still under the lock.
trap 'if [ -f /app/scripts/trim-target.sh ]; then bash /app/scripts/trim-target.sh /target $LinuxTargetMaxMiB >&2 || true; fi' EXIT
cd /app/src-tauri
$Script
"@
    $cpus = @(Get-BuildCpuArgs)
    $volume = if ($Copy) { "tonarius-checkout-$([guid]::NewGuid().ToString('n'))" }
    $source = if ($volume) { $volume } else { $RepoRoot }
    try {
        if ($volume) {
            Invoke-Checked "$What (copying the checkout)" {
                docker run --rm -v "${RepoRoot}:/checkout:ro" -v "${volume}:/app" $Image bash -c (ConvertTo-BashScript $LinuxCheckoutCopy)
            }
        }
        # --init: the keeper's tests leave orphans to PID 1, and only a real init
        # reaps them; otherwise they stay zombies and look alive to kill(pid, 0).
        Invoke-Checked $What {
            docker run --rm --init @cpus `
              -e CI `
              -e CARGO_PROFILE_TEST_DEBUG `
              -e TONARIUS_BUILD=$Build `
              -e TONARIUS_FLAVOR=test `
              -e CARGO_TARGET_DIR=/target `
              -e CARGO_INCREMENTAL=0 `
              @DockerArgs `
              -v "${source}:/app:ro" `
              -v tonarius-linux-target:/target `
              -v tonarius-linux-cargo-registry:/usr/local/cargo/registry `
              -w /app `
              $Image `
              bash -c $cmd
        }
    } finally {
        if ($volume) { docker volume rm $volume | Out-Null }
    }
}

# The sh that shell scripts run with: the one on PATH, else Git's own. Callers
# may be in strict mode, where nothing found has no .Source to read.
function Get-Sh {
    $sh = Get-Command sh -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1 | ForEach-Object { $_.Source }
    if ($sh) { return $sh }
    if (-not $IsWindows) { throw 'the shell script tests need sh, and there is none on PATH' }
    # Git for Windows puts git on PATH without its Unix tools.
    if (-not (Get-Command git -CommandType Application -ErrorAction SilentlyContinue)) {
        throw 'the shell script tests need sh, which Git for Windows has: neither sh nor git is on PATH'
    }
    $sh = [IO.Path]::GetFullPath((Join-Path (git --exec-path) '../../../bin/sh.exe'))
    if (-not (Test-Path -LiteralPath $sh -PathType Leaf)) {
        throw "the shell script tests need sh: none is on PATH, and the git there has none at $sh (Git for Windows does)"
    }
    $sh
}

# The bash that builds the workspace's tests and runs them, or those whose names
# contain any of $Filter. Each of those must be in the name of one that runs, not
# only of ignored ones, or what it was to run would be missed with nothing said.
# $Package builds and runs those crates' tests alone. $Repeat runs what was built
# that many times over, every round whatever the ones before ended in, and fails
# for any. The strings are split at commas: `pwsh -File` hands a list over whole.
function Get-LinuxTestScript([string[]]$Filter = @(), [string[]]$Package = @(), [int]$Repeat = 1) {
    $of = '--workspace'
    if ($Package.Count) {
        $packages = @($Package -split ',' | ForEach-Object { $_.Trim() })
        # They go into the script as they are.
        if (@($packages -cnotmatch '^[A-Za-z0-9_][A-Za-z0-9_-]*$').Count) { throw '-Package needs a crate name in each position' }
        $of = @($packages | ForEach-Object { "-p $_" }) -join ' '
    }
    # Several packages are one build: cargo picks the dependencies' features for
    # the packages asked for together, so each by itself would build most of the
    # tree anew, which takes the time of each and the disk of a runner.
    # `cargo test` stops compiling at the first crate that fails and takes no
    # --keep-going, so a build by its profile comes first and names the errors of
    # every crate; the tests run only once all compile. --no-fail-fast: a test
    # executable that fails does not stop the next.
    $build = "cargo build --locked --profile test --keep-going $of --tests || exit"
    $cargo = "cargo test --locked $of --lib --bins --tests --no-fail-fast"
    $filters = @()
    if ($Filter.Count) {
        $filters = @($Filter -split ',' | ForEach-Object { $_.Trim() })
        if (@($filters -cnotmatch '^[a-zA-Z0-9_:]+$').Count) { throw '-Filter needs a test name fragment in each position' }
    }
    $run = if ($filters) { "$cargo -- $($filters -join ' ')" } else { $cargo }
    if ($Repeat -gt 1) {
        $run = @"
failed=0
for run in `$(seq 1 $Repeat); do
    echo "== run `$run of $Repeat"
    $run || failed=`$((failed + 1))
done
[ `$failed -eq 0 ] || { echo "failed in `$failed of $Repeat runs"; exit 1; }
"@
    }
    if (-not $filters) { return "$build`n$run" }
    @"
$build
list() { $cargo -- --list "`$@" 2>/dev/null | sed -n 's/: test`$//p'; }
ignored=`$(list --ignored)
names=`$(list | grep -vxF -e "`$ignored" || true)
for part in $($filters -join ' '); do
    case "`$names" in
        *"`$part"*) ;;
        *) echo "-Filter `$part matches no test that runs"; exit 1 ;;
    esac
done
$run
"@
}

# The tests behind `#[cfg(debug_assertions)]`, on themselves, their module or
# their file: Linux's builds and CI's `rust-linux` hold them, and no Windows
# build for tests does (Get-TestProfile). Read off the sources, so no build is
# needed to name them: a module is where its file is (no `#[path]`), and an end
# of one in a file is at its own indent, as rustfmt leaves it. A test that a
# macro makes is not found. Each as its crate and the name its executable lists.
function Get-DebugOnlyTests([string]$Workspace = (Join-Path $RepoRoot 'src-tauri')) {
    $gate = '^\s*#!?\[cfg\((?!.*\bnot\().*\bdebug_assertions\b'
    foreach ($manifest in Get-Item (Join-Path $Workspace 'Cargo.toml'), (Join-Path $Workspace 'crates/*/Cargo.toml') -ErrorAction SilentlyContinue) {
        $source = Join-Path $manifest.DirectoryName 'src'
        if (-not (Test-Path -LiteralPath $source)) { continue }
        $crate = if ((Get-Content -LiteralPath $manifest.FullName -Raw) -match '(?m)^name\s*=\s*"([^"]+)"') { $Matches[1] }
        # By module, those with a gate in them; a gated `mod x;` adds x's files.
        # (PSBase, as a module may be called `keys`.)
        $files = [Collections.Generic.Dictionary[string, string]]::new()
        $lib = Test-Path -LiteralPath (Join-Path $source 'lib.rs')
        foreach ($file in [IO.Directory]::EnumerateFiles($source, '*.rs', 'AllDirectories')) {
            $module = [IO.Path]::GetRelativePath($source, $file) -replace '\.rs$'
            # An executable over the library, whose tests are the library's.
            if ($lib -and $module -match '^(main$|bin\b)') { continue }
            $module = $module -replace '[\\/]', '::' -replace '(^|::)(lib|main|mod)$'
            $files[$module] = $file
        }
        $todo = [Collections.Generic.Queue[object]]::new()
        foreach ($module in $files.PSBase.Keys) {
            if ([IO.File]::ReadAllText($files[$module]).Contains('debug_assertions')) { $todo.Enqueue(@($module, $false)) }
        }
        $names = [Collections.Generic.HashSet[string]]::new()
        while ($todo.Count) {
            $module, $all = $todo.Dequeue()
            # The modules open around a line, each with its indent and gate.
            $in = [Collections.Generic.Stack[object]]::new()
            $in.Push(@{ Name = $module; Indent = -1; Gated = $all })
            $gated = $false; $test = $false
            foreach ($line in [IO.File]::ReadAllLines($files[$module])) {
                if ($line -match '^\s*#!?\[') {
                    if ($line -match $gate) { if ($line.TrimStart().StartsWith('#!')) { $in.Peek().Gated = $true } else { $gated = $true } }
                    elseif ($line -match '^\s*#\[(\w+::)*test\b') { $test = $true }
                    continue
                }
                if ($line -match '^\s*(//|$)') { continue }
                $here = $in.Peek()
                if ($line -match '^( *)\}' -and $Matches[1].Length -eq $here.Indent) { [void]$in.Pop() }
                elseif ($line -match '^( *)(?:pub(?:\([^)]*\))? )?mod (\w+)( \{$|;)') {
                    $inner = @($here.Name, $Matches[2] -ne '') -join '::'
                    $gated = $gated -or $here.Gated
                    if ($Matches[3] -ne ';') { $in.Push(@{ Name = $inner; Indent = $Matches[1].Length; Gated = $gated }) }
                    elseif ($gated) {
                        foreach ($child in $files.PSBase.Keys) { if ($child -ceq $inner -or $child.StartsWith("${inner}::")) { $todo.Enqueue(@($child, $true)) } }
                    }
                } elseif ($test -and ($gated -or $here.Gated) -and $line -match '^\s*(?:pub(?:\([^)]*\))? )?(?:async )?fn (\w+)') {
                    [void]$names.Add((@($here.Name, $Matches[1] -ne '') -join '::'))
                }
                $gated = $false; $test = $false
            }
        }
        foreach ($name in $names) { [pscustomobject]@{ Crate = $crate; Name = $name } }
    }
}

# What windows-tests.ps1 -Filter says of its $Filters, the build holding $Names
# and lacking $DebugOnly: Refused, why the run cannot be (a fragment that is in
# no test's name, or no fragment with a test to run), or Missing, what it leaves
# out: the tests, and the fragments that named nothing else.
function Get-FilterFaults([string[]]$Filters, [string[]]$Names, [string[]]$DebugOnly, [string]$Dir) {
    $of = { param($Part, $All) @($All | Where-Object { $_ -and $_.Contains($Part) }) }
    $some = { param($All) (@($All | Select-Object -First 3) -join ', ') + $(if ($All.Count -gt 3) { ", and $($All.Count - 3) more" }) }
    $lacking = @($DebugOnly | Where-Object { $_ -cnotin $Names })
    $ran = 0; $unknown = 0; $left = @()
    $faults = foreach ($part in $Filters) {
        if (& $of $part $Names) { $ran++; continue }
        $behind = @(& $of $part $lacking)
        if (-not $behind) {
            $unknown++
            "-Filter $part matches no test in $Dir (one that a macro makes behind debug_assertions is not told apart: ./scripts/linux-check.ps1 -Filter $part has those)"
            continue
        }
        $left += $part
        "-Filter $part names only tests that need debug_assertions, which no Windows build for tests has, in CI either: " +
        "$(& $some $behind). Run them with ./scripts/linux-check.ps1 -Filter $part, or push and read CI's rust-linux"
    }
    $missing = @($lacking | Where-Object { $name = $_; $Filters.Where({ $name.Contains($_) }, 'First') })
    $notRun = @(
        if ($missing) {
            "NOT RUN: at least $($missing.Count) that -Filter names need debug_assertions, which this build lacks: $(& $some $missing). " +
            "./scripts/linux-check.ps1 -Filter $($Filters -join ',') runs them, and so does CI's rust-linux"
        }
        if ($left -and $ran) { "NOT RUN: -Filter $($left -join ',') names only such tests; the other filters ran" }
    )
    [pscustomobject]@{
        # Filters that only this build cannot serve do not stop the others.
        Refused = if ($unknown -or -not $ran) { @($faults) -join "`n" } else { '' }
        Missing = $notRun -join "`n"
    }
}

# The Rust toolchain is pinned in rust-toolchain.toml, the Docker images and
# Cargo.toml. Agreement keeps rustup from fetching another toolchain at build
# time. Each base image also needs a digest to pin its contents.
function Assert-ToolchainPins {
    $toolchain = Get-Content (Join-Path $RepoRoot 'src-tauri/rust-toolchain.toml') -Raw
    if ($toolchain -notmatch '(?m)^channel\s*=\s*"(\d+\.\d+\.\d+)"') {
        throw 'src-tauri/rust-toolchain.toml should pin an exact channel = "x.y.z"'
    }
    $rust = $Matches[1]
    $problems = @()
    $manifest = Get-Content (Join-Path $RepoRoot 'src-tauri/Cargo.toml') -Raw
    if ($manifest -notmatch "(?m)^rust-version\s*=\s*`"$([regex]::Escape($rust))`"") {
        $problems += "src-tauri/Cargo.toml rust-version is not $rust"
    }
    foreach ($base in Get-BaseImages) {
        if (-not $base.Digest) {
            $problems += "$($base.File) has $($base.Line), with no @sha256: digest"
        } elseif ($base.Repo -eq 'rust' -and $base.Tag -notmatch "^$([regex]::Escape($rust))-") {
            $problems += "$($base.File) has $($base.Line), not rust:$rust-* (rust-toolchain.toml)"
        }
    }
    # The environment image's recipe is no *.Dockerfile of docker/, and the
    # proxy's build test takes buildx and Compose from the image the recipe
    # copies them from.
    $recipe = 'docker/env-tonarius/Dockerfile'
    $plugins = $null
    foreach ($from in Select-String -LiteralPath (Join-Path $RepoRoot $recipe) -Pattern '^FROM\s+(\S+)(?:\s+AS\s+(\S+))?') {
        $ref, $stage = $from.Matches[0].Groups[1, 2].Value
        if ($ref -cnotmatch '@sha256:[0-9a-f]{64}$') { $problems += "$recipe has $($from.Line), with no @sha256: digest" }
        if ($stage -ceq 'plugins') { $plugins = $ref }
    }
    $test = 'scripts/docker-proxy-build-test.ps1'
    $client = (Select-String -LiteralPath (Join-Path $RepoRoot $test) -Pattern "^\`$client = '([^']+)'").Matches
    if (!$plugins -or !$client -or $client[0].Groups[1].Value -cne $plugins) {
        $problems += "$test `$client is not the plugins image of $recipe ($plugins)"
    }
    if ($problems) {
        throw "the toolchain pins disagree: $($problems -join '; ')"
    }
    Write-Host "Rust $rust, base images pinned by digest"
}

# Runs $Body as the only Tonarius build on this machine, from any checkout: the named
# volumes are shared, and two builds setting up the MSVC CRT in tonarius-xwin-cache at
# once break each other ("Failed to setup MSVC CRT"). Linux builds have their
# own volumes but share the machine's CPU and Docker's disk. Off Windows a named
# mutex reaches only the user's own processes, so the Linux check also locks its
# volumes. A test that runs a build script against a fake docker sets
# $TonariusBuildLockName to a name of its own, which the scripts it calls see: it
# builds nothing, so it does not wait behind a build.
function Use-BuildLock([scriptblock]$Body) {
    # Looked up in place: $Body would see a local of this function's.
    $lock = [System.Threading.Mutex]::new($false,
        (Get-Variable TonariusBuildLockName -ValueOnly -ErrorAction SilentlyContinue) ?? 'Global\tonarius-docker-build')
    $held = $false
    try {
        try {
            if (-not $lock.WaitOne(0)) {
                Write-Host 'another Tonarius build is running; waiting for it'
                [void]$lock.WaitOne()
            }
        } catch [System.Threading.AbandonedMutexException] {
            # A build that died holding it: the mutex is ours now.
        }
        $held = $true
        & $Body
    } finally {
        if ($held) { $lock.ReleaseMutex() }
        $lock.Dispose()
    }
}

# Removes $Shortcut if it points at $Exe: another checkout's test build may have
# written its own under the name since this one did.
function Remove-ShortcutOf([string]$Shortcut, [string]$Exe) {
    if (-not (Test-Path -LiteralPath $Shortcut)) { return }
    if ((New-Object -ComObject WScript.Shell).CreateShortcut($Shortcut).TargetPath -eq $Exe) {
        Remove-Item -LiteralPath $Shortcut -Force
    }
}

# Removes a test build's $Shortcut whose build is not running: one a logoff or a
# reboot left, having ended the watcher along with it.
function Remove-LeftShortcut([string]$Shortcut) {
    if (-not (Test-Path -LiteralPath $Shortcut)) { return }
    $target = (New-Object -ComObject WScript.Shell).CreateShortcut($Shortcut).TargetPath
    if ([IO.Path]::GetFileName($target) -ne 'tonarius-test.exe') { return }
    if (Get-Process -Name tonarius-test -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $target }) { return }
    Remove-ShortcutOf $Shortcut $target
}

# Waits until no process runs $Exe, then removes $Shortcut if it still points
# there. A test build that restarts itself starts the new window before
# the old one is gone, and a second look a poll later covers the rest.
function Remove-ShortcutAfter([string]$Shortcut, [string]$Exe, [int]$PollSeconds = 2) {
    $name = [IO.Path]::GetFileNameWithoutExtension($Exe)
    $running = { [bool](Get-Process -Name $name -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe }) }
    do {
        do { Start-Sleep -Seconds $PollSeconds } while (& $running)
        Start-Sleep -Seconds $PollSeconds
    } while (& $running)
    Remove-ShortcutOf $Shortcut $Exe
}

# Remove-ShortcutAfter in a hidden pwsh of its own, which outlives the script.
# Started through the shell, so it holds none of the caller's output handles: a
# caller that reads them would otherwise wait for the test build to exit.
function Start-ShortcutRemoval([string]$Shortcut, [string]$Exe) {
    $quoted = { param($Text) "'$($Text -replace "['\u2018\u2019\u201a\u201b]", '$0$0')'" }
    $command = ". $(& $quoted (Join-Path $PSScriptRoot 'lib.ps1')); Remove-ShortcutAfter $(& $quoted $Shortcut) $(& $quoted $Exe)"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
    Start-Process -FilePath ([Environment]::ProcessPath) -WindowStyle Hidden -ArgumentList '-NoProfile', '-EncodedCommand', $encoded
}

# The account live-tests.ps1 makes, empties and removes for itself, under each
# provider's folder of test-build/accounts: test-accounts.ps1 makes none by it.
$OwnAccountName = 'live-signed-out'

# Whether an account folder holds a login its CLI can start on, by the rule
# Tonarius's own spawns go by (agents/spawn/account.rs `signed_in`): Claude Code's
# OAuth refresh token, not past its refreshTokenExpiresAt, or Codex's ChatGPT
# access and refresh tokens or API key, none of them blank (Claude Code blanks
# its tokens once a refresh is refused). Under auth_mode chatgptAuthTokens
# (tokens a host application supplies, which carry an empty refresh token) the
# access token alone counts: Codex 0.169.0 keeps those in memory and writes no
# such auth.json, but would load one. A file that is there and cannot be read
# counts as signed in, so that nothing takes a login for absent. $Provider is
# the accounts folder's name for it, anthropic or openai.
function Test-AccountSignedIn([string]$Provider, [string]$Path) {
    $file = if ($Provider -eq 'anthropic') { '.credentials.json' } else { 'auth.json' }
    try { $raw = Get-Content -LiteralPath (Join-Path $Path $file) -Raw -ErrorAction Stop }
    catch [Management.Automation.ItemNotFoundException] { return $false }
    catch { return $true }
    $json = try { $raw | ConvertFrom-Json -AsHashtable } catch { $null }
    if (-not $json) { return $false }
    $text = { param($Value) $Value -is [string] -and $Value.Trim() -ne '' }
    if ($Provider -eq 'anthropic') {
        $oauth = $json.claudeAiOauth
        if (-not ($oauth -is [hashtable] -and (& $text $oauth.refreshToken))) { return $false }
        # An end that is no whole number of milliseconds is no end, as in Rust.
        $end = $oauth.refreshTokenExpiresAt
        return -not ($end -is [long] -or $end -is [int]) -or $end -lt 0 -or [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() -lt $end
    }
    $tokens = $json.tokens
    $external = $json.auth_mode -ceq 'chatgptAuthTokens'
    ($tokens -is [hashtable] -and (& $text $tokens.access_token) -and ($external -or (& $text $tokens.refresh_token))) -or (& $text $json.OPENAI_API_KEY)
}

# Whether this pwsh was started to run one command and end (-Command or
# -EncodedCommand, without -NoExit), from its command line.
function Test-CommandHost([string[]]$CommandLine) {
    foreach ($word in $CommandLine | Select-Object -Skip 1) {
        if ($word -match '^(--?|/)noe(x|xi|xit)?$') { return $false }
        if ($word -match '^(--?|/)(c|co|com|comm|comma|comman|command|commandwithargs|cwa|e|ec|en|enc|enco|encod|encode|encoded\w*)$') { return $true }
        if ($word -match '^(--?|/)(f|fi|fil|file)$' -or $word -like '*.ps1') { return $false }
    }
    $false
}

# Makes $Code the process's exit code however the script was called. Under
# `pwsh -Command` a script's `exit` ends the script alone: pwsh then says 1 for
# any failure, or 0 where what ran last succeeded, which a block with a
# redirection around the script, or any command after it, does. In a session a
# person goes on in this does nothing, as it would close it.
function Set-HostExitCode([int]$Code) {
    if ($Code -and (Test-CommandHost ([Environment]::GetCommandLineArgs()))) { $Host.SetShouldExit($Code) }
}

# GitHub's build of HEAD of the kind $What, by quick.ps1; with $Push HEAD is pushed
# for it. Throws without one. quick.ps1's own code is not left as the process's:
# the caller's codes say other things (live-tests.ps1's 2).
function Get-GitHubBuild([string]$What, [bool]$Push, [string]$Quick = "$PSScriptRoot/quick.ps1") {
    & $Quick $What -Push:$Push
    $code = $LASTEXITCODE
    if (-not $code) { return }
    Set-HostExitCode 1
    if ($code -eq 4) { throw 'GitHub built HEAD, but a check of pushed commits did not pass, as said above; -NoBuild takes the build, if its download did not fail (quick.ps1 exit 4)' }
    throw "no build of HEAD from GitHub (quick.ps1 exit $code)"
}

# Runs a test executable in the current folder, its output and errors passed on
# line by line as they come. One still running after $TimeoutS is killed, with
# what it started. $Result takes ExitCode and Hung.
function Invoke-Watched([string]$File, [string[]]$Arguments, [int]$TimeoutS, [hashtable]$Result) {
    $start = [Diagnostics.ProcessStartInfo]::new($File)
    foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
    $start.WorkingDirectory = (Get-Location).ProviderPath
    $start.UseShellExecute = $false
    # From a caller with no console Windows would show one for each executable.
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($start)
    $Result.Hung = $false
    try {
        $open = [Collections.Generic.List[IO.StreamReader]]@($process.StandardOutput, $process.StandardError)
        $reads = [Collections.Generic.List[Threading.Tasks.Task]]::new()
        foreach ($reader in $open) { $reads.Add($reader.ReadLineAsync()) }
        $until = [timespan]::FromSeconds($TimeoutS)
        while ($open.Count -or -not $process.HasExited) {
            if ($timer.Elapsed -gt $until) {
                # What the kill misses can hold a stream open.
                if ($Result.Hung -or $process.HasExited) { break }
                $Result.Hung = $true
                $process.Kill($true)
                $until = $timer.Elapsed + [timespan]::FromSeconds(5)
            }
            if (-not $open.Count) { Start-Sleep -Milliseconds 100; continue }
            $i = [Threading.Tasks.Task]::WaitAny($reads.ToArray(), 200)
            if ($i -lt 0) { continue }
            $line = $reads[$i].Result
            if ($null -eq $line) {
                $open.RemoveAt($i)
                $reads.RemoveAt($i)
            } else {
                $line
                $reads[$i] = $open[$i].ReadLineAsync()
            }
        }
        $Result.ExitCode = if ($process.HasExited) { $process.ExitCode } else { 1 }
    } finally {
        if (-not $process.HasExited) { $process.Kill($true) }
        $process.Dispose()
    }
}

# What to say of a test executable that was stopped for hanging, from what it
# printed: the tests libtest said were running long and never reported.
function Get-HungLines([string]$Exe, [string[]]$Lines, [int]$TimeoutS) {
    $done = [Collections.Generic.HashSet[string]]::new()
    $long = [Collections.Generic.List[string]]::new()
    foreach ($line in $Lines) {
        if ($line -cmatch '^test (.+) has been running for over \d+ seconds$') { $long.Add($Matches[1]) }
        elseif ($line -cmatch '^test (.+?)(?: - should panic)? \.\.\. ') { [void]$done.Add($Matches[1]) }
    }
    $stuck = @($long | Where-Object { -not $done.Contains($_) } | Select-Object -Unique)
    foreach ($name in $stuck) { "HUNG: $name did not end ($Exe, stopped after $TimeoutS s)" }
    if (-not $stuck) { "HUNG: $Exe was stopped after $TimeoutS s, with no test named as running long ($($done.Count) had reported)" }
}

# Starts $Exe in $WorkingDirectory with no window and none of this process's
# handles, and returns its process id. Process.Start hands every inheritable
# handle on, the caller's output pipe among them, and whoever reads that pipe
# then waits for $Exe to end. The environment goes on as it is. Windows only.
function Start-Detached([string]$Exe, [string]$WorkingDirectory, [string[]]$Arguments = @()) {
    if (-not ('TonariusDetached' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class TonariusDetached {
    [StructLayout(LayoutKind.Sequential)] struct StartupInfo {
        public int cb; public IntPtr reserved, desktop, title;
        public int x, y, xSize, ySize, xChars, yChars, fill, flags;
        public short show, reserved2Size; public IntPtr reserved2, input, output, error;
    }
    [StructLayout(LayoutKind.Sequential)] struct ProcessInfo { public IntPtr process, thread; public int pid, tid; }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessW(string app, StringBuilder line, IntPtr pa, IntPtr ta, bool inherit,
        uint flags, IntPtr env, string cwd, ref StartupInfo si, out ProcessInfo pi);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    public static int Start(string exe, string line, string cwd) {
        var si = new StartupInfo();
        si.cb = Marshal.SizeOf<StartupInfo>();
        ProcessInfo pi;
        const uint NoWindow = 0x08000000;
        if (!CreateProcessW(exe, new StringBuilder(line), IntPtr.Zero, IntPtr.Zero, false, NoWindow, IntPtr.Zero, cwd, ref si, out pi))
            throw new Win32Exception();
        CloseHandle(pi.thread);
        CloseHandle(pi.process);
        return pi.pid;
    }
}
'@
    }
    $line = (@($Exe) + $Arguments | ForEach-Object { "`"$_`"" }) -join ' '
    [TonariusDetached]::Start($Exe, $line, $WorkingDirectory)
}

# Whether $Path is a junction or symlink (any reparse point), not following it.
function Test-Link([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    [bool]($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint))
}
