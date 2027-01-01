#Requires -Version 7.4
# Builds Tonarius's Linux x86-64 executable in the pinned Debian 13 toolchain.
# No signing input is mounted or passed in. Before anything is bundled, run
# the executable in a Debian 13 container with only the runtime dependencies.
#
#   ./scripts/build-linux-core.ps1 -Out <directory>         release asset
#   ./scripts/build-linux-core.ps1 -Out test-build/environment-test -Test
param(
    [Parameter(Mandatory)][string]$Out,
    [string]$Source,
    [switch]$Test
)
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/release-lib.ps1"

$Source = if ($Source) { [IO.Path]::GetFullPath($Source, (Get-Location).Path) } else { $RepoRoot }
$Out = [IO.Path]::GetFullPath($Out, (Get-Location).Path)
Assert-PlainReleasePath $Out -AllowMissing
Assert-PlainReleasePath $Source
$version = Get-ReleaseVersion $Source
$name = if ($Test) { 'tonarius-test-linux-x86_64' } else { Get-LinuxCoreName $version }
$flavor = if ($Test) { 'test' } else { '' }
$profile = if ($Test) { 'quick' } else { 'release' }
$stamp = Get-BuildStamp
foreach ($file in $name, 'core-fingerprint.txt') {
    if (Test-Path -LiteralPath (Join-Path $Out $file)) { throw "$file already exists in $Out" }
}
New-Item -ItemType Directory -Force $Out | Out-Null
Assert-PlainReleasePath $Out
$owner = if ($IsWindows) { @() } else { @('-e', "OUT_OWNER=$(id -u):$(id -g)") }
$container = "tonarius-core-build-$([guid]::NewGuid().ToString('n'))"
# Docker removes the fresh anonymous target along with the release container.
# Test builds alone reuse the toolchain's shared target.
$targetMount = if ($Test) { 'tonarius-linux-target:/target' } else { '/target' }

Use-BuildLock {
    $build = Build-Image tonarius-linuxcheck linux-check.Dockerfile
    $runtime = Build-Image tonarius-linux-core-runtime linux-core-runtime.Dockerfile
    $cpus = @(Get-BuildCpuArgs)
    try {
        Assert-PlainReleasePath $Source
        Assert-PlainReleasePath $Out
        Invoke-Checked 'build Linux x86-64 core' {
            docker run --rm @cpus --name $container --platform linux/amd64 `
              -e TONARIUS_BUILD=$stamp -e "TONARIUS_FLAVOR=$flavor" -e CARGO_TARGET_DIR=/target `
              -e "TONARIUS_CORE_ASSET=$name" -e "TONARIUS_CORE_PROFILE=$profile" @owner `
              -v "${Source}:/app:ro" -v "${Out}:/out" -v $targetMount `
              -v tonarius-linux-cargo-registry:/usr/local/cargo/registry -w /app/src-tauri $build `
              bash -c (ConvertTo-BashScript @'
set -euo pipefail
if [ "$TONARIUS_FLAVOR" = test ]; then
    exec 9>/target/.linux-check.lock
    flock -w 1800 9
    CARGO_CLEAN --profile "$TONARIUS_CORE_PROFILE"
fi
cargo build --locked --profile "$TONARIUS_CORE_PROFILE" --bin tonarius
install -m 0755 "/target/$TONARIUS_CORE_PROFILE/tonarius" "/out/$TONARIUS_CORE_ASSET"
install -m 0644 "/target/$TONARIUS_CORE_PROFILE/core-fingerprint.txt" /out/core-fingerprint.txt
if [ -n "${OUT_OWNER:-}" ]; then chown "$OUT_OWNER" "/out/$TONARIUS_CORE_ASSET" /out/core-fingerprint.txt; fi
'@.Replace('CARGO_CLEAN', $CargoClean))
        }
        Assert-PlainReleasePath (Join-Path $Out $name)
        Assert-PlainReleasePath (Join-Path $Out 'core-fingerprint.txt')
        Assert-LinuxCoreFile (Join-Path $Out $name)
        Assert-CoreFingerprint ((Get-Content -LiteralPath (Join-Path $Out 'core-fingerprint.txt') -Raw).Trim()) $name
        Invoke-Checked 'load Linux core in the Debian 13 runtime' {
            docker run --rm --name "$container-runtime" --platform linux/amd64 --network none --read-only `
              --cap-drop ALL --user 1000:1000 --tmpfs '/tmp:exec,mode=1777' -e "TONARIUS_CORE_ASSET=$name" `
              -v "${Out}:/artifact:ro" $runtime sh -ec (ConvertTo-BashScript @'
install -m 0700 "/artifact/$TONARIUS_CORE_ASSET" /tmp/tonarius
/tmp/tonarius --core-fingerprint /tmp/actual
test "$(cat /tmp/actual)" = "$(cat /artifact/core-fingerprint.txt)"
'@)
        }
    } catch {
        if (Test-Path -LiteralPath $Out -PathType Container) {
            Assert-PlainReleasePath $Out
            foreach ($file in $name, 'core-fingerprint.txt') {
                Remove-Item -LiteralPath (Join-Path $Out $file) -Force -ErrorAction SilentlyContinue
            }
        }
        throw
    }
}
Write-Host "Linux x86-64 core -> $(Join-Path $Out $name)"
