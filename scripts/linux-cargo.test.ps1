#Requires -Version 7.4
# Run: pwsh scripts/linux-cargo.test.ps1 (the gate runs it with the scripts group)
. "$PSScriptRoot/lib.ps1"

$shell = Get-Sh

# Run the real shell wrapper without Docker. Simulate a busy lock followed
# by acquisition, and keep both the lock file and output in this directory.
$scratch = New-Item -ItemType Directory -Force (Join-Path $RepoRoot "test-build/linux-cargo-$([guid]::NewGuid().ToString('n'))")
$stderr = Join-Path $scratch.FullName 'stderr.txt'
function docker {
    if ($args[0] -ceq 'info') { $global:LASTEXITCODE = 0; return '4' }
    if ($args[-3] -cne 'bash' -or $args[-2] -cne '-c') { throw 'Expected the Linux Cargo shell wrapper' }
    $wrapper = $args[-1].Replace('exec 9>/target/.linux-check.lock', 'exec 9>./linux-check.lock').Replace('cd /app/src-tauri', 'cd .')
    if ($wrapper -eq $args[-1] -or $wrapper.Contains('/target/')) { throw 'Could not isolate the wrapper lock file' }
    $flock = @'
flock() {
    case "$*" in
        '-n 9') return 1 ;;
        '9') return 0 ;;
        *) exit 2 ;;
    esac
}
'@
    Set-Content -LiteralPath 'wrapper.sh' -Value (ConvertTo-BashScript "$flock`n$wrapper") -Encoding utf8NoBOM -NoNewline
    & $shell ./wrapper.sh 2> $stderr
}

Push-Location $scratch.FullName
try {
    $json = Invoke-LinuxCargo 'baseline stdout under contention' 'test' 'unused' 'printf ''%s\n'' ''{"version":42}''' -Copy $false
    $baseline = ($json -join "`n") | ConvertFrom-Json
    if ($baseline.version -ne 42 -or (Get-Content -LiteralPath $stderr -Raw) -notmatch 'another Linux check is using these volumes; waiting for it') {
        throw 'Expected baseline JSON on stdout and the lock-wait notice on stderr'
    }
    Write-Output 'Linux Cargo lock-wait stream test passed'
} finally {
    Pop-Location
    foreach ($file in @('wrapper.sh', 'linux-check.lock', 'stderr.txt')) {
        Remove-Item -LiteralPath (Join-Path $scratch.FullName $file) -ErrorAction SilentlyContinue
    }
    Remove-Item -LiteralPath $scratch.FullName
}

# What linux-check.ps1 -Filter runs, on a made-up cargo that knows two tests and one it ignores.
$bash = Join-Path (Split-Path -Parent $shell) ($IsWindows ? 'bash.exe' : 'bash')
$cargo = @'
set -e
cargo() {
    local all="$*"
    case "$all" in
        'build '*' --keep-going '*) echo built ;;
        *' -- --list') printf 'live::signs_in: test\nmcp::size::fits: test\nrelay::ends: test\n\n3 tests, 0 benchmarks\n' ;;
        *' -- --list --ignored') printf 'live::signs_in: test\n\n1 test, 0 benchmarks\n' ;;
        *) echo "ran${all#*--tests}" ;;
    esac
}
'@
foreach ($case in @(
        @{ Filter = @(); Code = 0; Said = 'built ran --no-fail-fast' }
        @{ Filter = @('relay'); Code = 0; Said = 'built ran --no-fail-fast -- relay' }
        # As `pwsh -File` hands them over, and as a session does.
        @{ Filter = @('relay,size::fits'); Code = 0; Said = 'built ran --no-fail-fast -- relay size::fits' }
        @{ Filter = @('relay', 'mcp::'); Code = 0; Said = 'built ran --no-fail-fast -- relay mcp::' }
        @{ Filter = @('relay,rely'); Code = 1; Said = 'built -Filter rely matches no test that runs' }
        # In what the list says beside the names, and in no name.
        @{ Filter = @('benchmarks'); Code = 1; Said = 'built -Filter benchmarks matches no test that runs' }
        @{ Filter = @('relay,live::'); Code = 1; Said = 'built -Filter live:: matches no test that runs' })) {
    $said = & $bash -c (ConvertTo-BashScript "$cargo`n$(Get-LinuxTestScript $case.Filter)")
    if ($LASTEXITCODE -ne $case.Code -or "$said" -cne $case.Said) {
        throw "-Filter $($case.Filter -join ' + '): expected '$($case.Said)' ($($case.Code)), got '$said' ($LASTEXITCODE)"
    }
}
foreach ($refused in 'relay,', '', 'a b', '$(id)') {
    foreach ($filter in @('relay', $refused), @($refused)) {
        $threw = try { $null = Get-LinuxTestScript $filter; $false } catch { $true }
        if (-not $threw) { throw "-Filter took '$refused'" }
    }
}
# -Package takes the crates' place in every cargo call; -Repeat runs every
# round, whatever the ones before ended in, and fails for any of them.
$of = Get-LinuxTestScript @('relay') @('tonarius,tonarius-window') 2
if ($of -match '--workspace' -or ([regex]::Matches($of, 'cargo test --locked -p tonarius -p tonarius-window --lib')).Count -ne 2 -or
    $of -notmatch '(?m)^cargo build --locked --profile test --keep-going -p tonarius -p tonarius-window --tests ') { throw "-Package is not in every cargo call:`n$of" }
foreach ($refused in 'a b', '-p', '$(id)', 'tonarius,') {
    $threw = try { $null = Get-LinuxTestScript @() @($refused); $false } catch { $true }
    if (-not $threw) { throw "-Package took '$refused'" }
}
$flaky = @'
set -e
n=0
cargo() { [ "$1" = test ] || return 0; n=$((n + 1)); [ $n -ne 2 ]; }
'@
$said = & $bash -c (ConvertTo-BashScript "$flaky`n$(Get-LinuxTestScript @() @() 3)")
$expected = '== run 1 of 3 == run 2 of 3 == run 3 of 3 failed in 1 of 3 runs'
if ($LASTEXITCODE -ne 1 -or "$said" -cne $expected) { throw "-Repeat with one bad run: got '$said' ($LASTEXITCODE)" }
$said = & $bash -c (ConvertTo-BashScript "set -e`ncargo() { :; }`n$(Get-LinuxTestScript @() @() 2)")
if ($LASTEXITCODE -or "$said" -cne '== run 1 of 2 == run 2 of 2') { throw "-Repeat with good runs: got '$said' ($LASTEXITCODE)" }
# Several packages are built together, once, all their errors named; one that does
# not compile ends it before any test.
$calls = "set -e`ncargo() { echo `"ran `$*`"; }"
$said = & $bash -c (ConvertTo-BashScript "$calls`n$(Get-LinuxTestScript @() @('tonarius,tonarius-window'))")
if ($LASTEXITCODE -or "$said" -cne ('ran build --locked --profile test --keep-going -p tonarius -p tonarius-window --tests ' +
        'ran test --locked -p tonarius -p tonarius-window --lib --bins --tests --no-fail-fast')) {
    throw "Two packages: got '$said' ($LASTEXITCODE)"
}
foreach ($filter in @(), @('relay')) {
    $said = & $bash -c (ConvertTo-BashScript "cargo() { echo `"ran `$*`"; return 101; }`n$(Get-LinuxTestScript $filter @('tonarius,tonarius-window'))")
    if ($LASTEXITCODE -ne 101 -or "$said" -cnotlike 'ran build *' -or "$said" -clike '*ran test*') {
        throw "A package that does not compile: got '$said' ($LASTEXITCODE)"
    }
}
$global:LASTEXITCODE = 0
Write-Output 'Linux test filter test passed'

# A Windows checkout's copy step, run here on a made-up checkout, and what the
# run after it is given.
$scratch = New-Item -ItemType Directory -Force (Join-Path $RepoRoot "test-build/linux-cargo-$([guid]::NewGuid().ToString('n'))")
$kept = 'Cargo.toml', '.claude/settings.json', 'src-tauri/src/lib.rs', 'src-tauri/crates/target.rs'
$left = '.git/HEAD', '.claude/worktrees/other/Cargo.toml', 'test-build/tonarius-test.exe', 'src-tauri/target/debug/tonarius', 'src-tauri/fuzz/target/fuzzed'
foreach ($file in $kept + $left) {
    $path = Join-Path $scratch.FullName "checkout/$file"
    New-Item -ItemType Directory -Force (Split-Path -Parent $path) | Out-Null
    Set-Content -LiteralPath $path -Value $file
}
New-Item -ItemType Directory -Force (Join-Path $scratch.FullName 'app') | Out-Null

$calls = [Collections.Generic.List[string]]::new()
function docker {
    $global:LASTEXITCODE = 0
    if ($args[0] -ceq 'info') { return '4' }
    if ($args[0] -ceq 'volume') { $calls.Add("$args"); return }
    $mounts = @(for ($i = 0; $i -lt $args.Count; $i++) { if ($args[$i] -ceq '-v') { $args[$i + 1] } })
    if ($mounts -ccontains "${RepoRoot}:/checkout:ro") {
        $calls.Add("copy $($mounts[1])")
        $copy = $args[-1].Replace('-C /checkout', '-C ./checkout').Replace('-C /app', '-C ./app')
        Set-Content -LiteralPath 'copy.sh' -Value $copy -Encoding utf8NoBOM -NoNewline
        & $bash ./copy.sh
        return
    }
    $calls.Add("run $($mounts[0])")
    if ($args[-1] -match 'fails') { $global:LASTEXITCODE = 1 }
}

Push-Location $scratch.FullName
try {
    foreach ($script in 'passes', 'fails') {
        $calls.Clear()
        $threw = try { Invoke-LinuxCargo 'copy test' 'test' 'unused' $script -Copy $true; $false } catch { $true }
        if ($threw -ne ($script -eq 'fails')) { throw "A run that $script threw: $threw" }
        if ($calls.Count -ne 3 -or $calls[0] -cnotmatch '^copy (tonarius-checkout-[0-9a-f]{32}):/app$') { throw "Expected a copy into a volume first: $calls" }
        $volume = $Matches[1]
        if ($calls[1] -cne "run ${volume}:/app:ro") { throw "Expected the run to read the copy, read-only: $($calls[1])" }
        if ($calls[2] -cne "volume rm $volume") { throw "Expected the volume removed: $($calls[2])" }
    }
    foreach ($file in $kept) {
        if (-not (Test-Path -LiteralPath "app/$file")) { throw "The copy left out $file" }
    }
    foreach ($file in $left) {
        if (Test-Path -LiteralPath "app/$file") { throw "The copy took $file" }
    }
    Write-Output 'Linux Cargo checkout copy test passed'
} finally {
    Pop-Location
    Remove-Item -LiteralPath $scratch.FullName -Recurse -Force
}
