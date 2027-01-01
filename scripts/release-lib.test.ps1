#Requires -Version 7.4
# Tests for release-lib.ps1, on copies of the repo's own version files in a
# folder of their own in the system's temp.
# Run: pwsh scripts/release-lib.test.ps1 (the gate runs it with the scripts group)
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/release-lib.ps1"
# The build scripts called below run against a fake docker.
$TonariusBuildLockName = "Local\tonarius-release-lib-tests-$PID"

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
function Assert-Equal($Actual, $Expected) {
    if ($Actual -cne $Expected) { throw "expected '$Expected', got '$Actual'" }
}
function Assert-Throws([scriptblock]$Block, [string]$Like) {
    try { & $Block } catch {
        if ("$_" -notlike "*$Like*") { throw "threw '$_', not *$Like*" }
        return
    }
    throw 'did not throw'
}

# Not under test-build/, as other tests' folders are: git and OpenSSL on Windows
# fail on a path of 260 characters, and what is made here is deep enough to
# reach that in a checkout that is in a deep folder itself, as a worktree's.
$work = Join-Path ([IO.Path]::GetTempPath()) "tonarius-release-lib-$([guid]::NewGuid().ToString('n').Substring(0, 8))"

# A fresh tree holding copies of the repo's version files, and of
# updater.json, whose endpoint names the repo.
function New-Tree([string]$Name) {
    $root = Join-Path $work $Name
    foreach ($file in @(Get-ReleaseVersionFiles) + $UpdaterSource) {
        $to = Join-Path $root $file
        New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
        Copy-Item -LiteralPath (Join-Path $RepoRoot $file) -Destination $to
    }
    $root
}

# The lines of two texts that differ, in order; both split on LF only, so a
# changed line ending shows as a changed line.
function Compare-Lines([string]$Before, [string]$After) {
    $a = $Before -split "`n"; $b = $After -split "`n"
    if ($a.Count -ne $b.Count) { throw "line count changed: $($a.Count) -> $($b.Count)" }
    @(for ($i = 0; $i -lt $a.Count; $i++) { if ($a[$i] -cne $b[$i]) { $b[$i] } })
}

# A workflow's jobs, read by indentation as YAML nests them (no YAML parser
# ships with pwsh or the toolchain images): each job, two spaces in under
# `jobs:`, with Lines, its own lines, comments dropped, and Steps, each item
# of its `steps:` list with Keys, every key of the step and its whole value:
# the text after the colon and every line indented deeper than the key, which
# takes in block scalars (`run: |`, `>-`), quoted and plain multi-line values
# and nested maps alike. Header holds the lines before `jobs:`.
function Read-WorkflowJobs([string]$Text) {
    $lines = @($Text -split '\r?\n' | Where-Object { $_ -notmatch '^\s*#' })
    $jobsAt = [array]::IndexOf($lines, ($lines | Where-Object { $_ -match '^jobs:\s*$' } | Select-Object -First 1))
    if ($jobsAt -lt 0) { throw 'no jobs:' }
    $indent = { param($line) $line.Length - $line.TrimStart(' ').Length }
    $jobs = [ordered]@{}
    $job = $null
    for ($i = $jobsAt + 1; $i -lt $lines.Count; $i++) {
        $line = $lines[$i]
        if ($line -match '^  ([A-Za-z0-9_-]+):\s*$') {
            $job = [pscustomobject]@{ Lines = [System.Collections.Generic.List[string]]::new(); Steps = [System.Collections.Generic.List[object]]::new() }
            $jobs[$Matches[1]] = $job
            continue
        }
        if ($line.Trim() -and (& $indent $line) -lt 2) { throw "line $($i + 1) is outside any job: $line" }
        if ($job) { $job.Lines.Add($line) }
    }
    foreach ($job in $jobs.Values) {
        $body = $job.Lines
        $stepsAt = -1
        for ($i = 0; $i -lt $body.Count; $i++) { if ($body[$i] -match '^    steps:\s*$') { $stepsAt = $i; break } }
        if ($stepsAt -lt 0) { continue }
        # Each item: its lines, its "- " opening taken as two more spaces of
        # indentation, so its first key sits with the others.
        $items = [System.Collections.Generic.List[object]]::new()
        for ($i = $stepsAt + 1; $i -lt $body.Count; $i++) {
            $line = $body[$i]
            if ($line.Trim() -and (& $indent $line) -le 4) { break }
            if ($line -match '^(\s*)- (.*)$' -and $Matches[1].Length -eq 6) {
                $items.Add([System.Collections.Generic.List[string]]::new())
                $items[-1].Add((' ' * 8) + $Matches[2])
            } elseif ($items.Count) {
                $items[-1].Add($line)
            } elseif ($line.Trim()) {
                throw "a step line before any step: $line"
            }
        }
        foreach ($item in $items) {
            $keys = [ordered]@{}
            for ($i = 0; $i -lt $item.Count; $i++) {
                if ($item[$i] -notmatch '^        ([A-Za-z0-9_-]+):(.*)$') {
                    if ($item[$i].Trim() -and (& $indent $item[$i]) -le 8) { throw "not a step key: $($item[$i])" }
                    continue
                }
                $name = $Matches[1]
                $value = [System.Collections.Generic.List[string]]::new()
                $value.Add($Matches[2].Trim())
                while ($i + 1 -lt $item.Count -and (-not $item[$i + 1].Trim() -or (& $indent $item[$i + 1]) -gt 8)) {
                    $i++
                    $value.Add($item[$i].Trim())
                }
                $keys[$name] = ($value -join "`n").Trim()
            }
            $job.Steps.Add([pscustomobject]@{ Keys = $keys })
        }
    }
    [pscustomobject]@{ Header = @($lines[0..([math]::Max($jobsAt - 1, 0))]); Jobs = $jobs }
}

# The sign job as release.yml has to have it, step for step: every key of
# every step and its whole value as Read-WorkflowJobs gives it (a `uses:`
# without its version comment). An allowlist, not a list of what is barred:
# a step, a key or a value that is not here is refused, however its command
# is spelled. A change to the sign job changes this list in the same commit.
$SignJob = @'
    needs: [verify, build]
    runs-on: ubuntu-24.04
    timeout-minutes: 95 # up to 80 of them waiting for the security checks
    environment: ${{ needs.verify.outputs.signed == 'true' && 'release' || '' }}
    permissions:
      contents: read
      actions: read # the runs of security.yml on the commit
    outputs:
      sums: ${{ steps.sums.outputs.sums }}
    steps:
'@
# How a job hands the next one the checksums of the folder it uploads.
function New-SumsStep([string]$Dir) {
    [ordered]@{
        id                  = 'sums'
        shell               = 'bash'
        'working-directory' = $Dir
        run                 = @'
|
delimiter="sums-$(openssl rand -hex 16)"
{ echo "sums<<$delimiter"; sha256sum -- *; echo "$delimiter"; } >> "$GITHUB_OUTPUT"
sha256sum -- *
'@
    }
}
$SignSteps = @(
    [ordered]@{
        uses = 'actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1'
        with = @'
persist-credentials: false
sparse-checkout-cone-mode: false
sparse-checkout: |
/scripts/lib.ps1
/scripts/release-lib.ps1
/scripts/release-sign.ps1
/scripts/security-gate.ps1
/src-tauri/updater.json
'@
    }
    [ordered]@{
        uses = 'actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333'
        with = @'
name: unsigned
path: ${{ runner.temp }}/assets
'@
    }
    [ordered]@{
        name = 'Check the bundle against its checksums'
        env  = 'SUMS: ${{ needs.build.outputs.sums }}'
        run  = @'
|
. ./scripts/lib.ps1
. ./scripts/release-lib.ps1
Assert-AssetChecksums "$env:RUNNER_TEMP/assets" $env:SUMS
'@
    }
    [ordered]@{
        name = 'The security checks passed on this commit within a day'
        if   = 'needs.verify.outputs.signed == ''true'''
        env  = 'GH_TOKEN: ${{ github.token }}'
        run  = @'
|
. ./scripts/security-gate.ps1
Assert-SecurityPassed -Repo $env:GITHUB_REPOSITORY -Sha $env:GITHUB_SHA -Ref $env:GITHUB_REF
'@
    }
    [ordered]@{
        name = 'Sign the installer and Linux core'
        if   = 'needs.verify.outputs.signed == ''true'''
        env  = @'
VERSION: ${{ needs.verify.outputs.version }}
TONARIUS_UPDATER_TRUSTED_PUBKEY: ${{ vars.UPDATER_TRUSTED_PUBKEY }}
TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}
TONARIUS_CORE_SIGNING_PRIVATE_KEY: ${{ secrets.TONARIUS_CORE_SIGNING_PRIVATE_KEY }}
TONARIUS_CORE_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TONARIUS_CORE_SIGNING_PRIVATE_KEY_PASSWORD }}
'@
        run  = './scripts/release-sign.ps1 -Dir "$env:RUNNER_TEMP/assets" -Version $env:VERSION -RequireTrustedPubkey'
    }
    [ordered]@{
        name = 'Sign a copy with a throwaway key'
        if   = 'needs.verify.outputs.signed != ''true'''
        env  = 'VERSION: ${{ needs.verify.outputs.version }}'
        run  = @'
|
Copy-Item -Recurse "$env:RUNNER_TEMP/assets" "$env:RUNNER_TEMP/throwaway"
./scripts/release-sign.ps1 -Dir "$env:RUNNER_TEMP/throwaway" -Version $env:VERSION -Throwaway
Remove-Item -Recurse -Force "$env:RUNNER_TEMP/throwaway"
'@
    }
    New-SumsStep '${{ runner.temp }}/assets'
    [ordered]@{
        uses = 'actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9'
        with = @'
name: assets
path: ${{ runner.temp }}/assets/
if-no-files-found: error
retention-days: 7
'@
    }
)

# The attest job, held the same way: it has the run's identity, and what it
# attests is what sign and sbom gave the checksums of. The two artifacts come
# down apart and meet only in Join-ReleaseAssets.
$AttestJob = @'
    needs: [verify, sign, sbom]
    runs-on: ubuntu-24.04
    timeout-minutes: 15
    permissions:
      contents: read
      id-token: write # the Sigstore certificate for this run's identity
      attestations: write # to keep the attestations with the repo
    outputs:
      sums: ${{ steps.sums.outputs.sums }}
    steps:
'@
$AttestSteps = @(
    [ordered]@{
        uses = 'actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1'
        with = @'
persist-credentials: false
sparse-checkout-cone-mode: false
sparse-checkout: |
/scripts/lib.ps1
/scripts/release-lib.ps1
'@
    }
    [ordered]@{
        uses = 'actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333'
        with = @'
name: assets
path: ${{ runner.temp }}/signed
'@
    }
    [ordered]@{
        uses = 'actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333'
        with = @'
name: sbom
path: ${{ runner.temp }}/sbom
'@
    }
    [ordered]@{
        name = 'Put the assets together'
        env  = @'
VERSION: ${{ needs.verify.outputs.version }}
SIGNED: ${{ needs.verify.outputs.signed }}
SIGNED_SUMS: ${{ needs.sign.outputs.sums }}
SBOM_SUMS: ${{ needs.sbom.outputs.sums }}
'@
        run  = @'
|
. ./scripts/lib.ps1
. ./scripts/release-lib.ps1
Join-ReleaseAssets -Version $env:VERSION -Out assets -SumsFile "$env:RUNNER_TEMP/SHA256SUMS" -Signed:($env:SIGNED -eq 'true') `
-SignedDir "$env:RUNNER_TEMP/signed" -SignedSums $env:SIGNED_SUMS `
-DocumentsDir "$env:RUNNER_TEMP/sbom" -DocumentsSums $env:SBOM_SUMS
Get-Content "$env:RUNNER_TEMP/SHA256SUMS"
'@
    }
    New-SumsStep 'assets'
    [ordered]@{
        if   = 'needs.verify.outputs.publish == ''true'''
        uses = 'actions/attest-build-provenance@4d101475d8b20a2381f78447822ac1eab6504dd8'
        with = 'subject-checksums: ${{ runner.temp }}/SHA256SUMS'
    }
    [ordered]@{
        if   = 'needs.verify.outputs.publish == ''true'''
        uses = 'actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6'
        with = @'
subject-path: assets/tonarius_${{ needs.verify.outputs.version }}_x64-setup.exe
sbom-path: ${{ runner.temp }}/sbom/tonarius-${{ needs.verify.outputs.version }}-cargo.cdx.json
'@
    }
    [ordered]@{
        if   = 'needs.verify.outputs.publish == ''true'''
        uses = 'actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6'
        with = @'
subject-path: assets/tonarius-${{ needs.verify.outputs.version }}-linux-x86_64
sbom-path: ${{ runner.temp }}/sbom/tonarius-${{ needs.verify.outputs.version }}-linux-x86_64-cargo.cdx.json
'@
    }
    [ordered]@{
        uses = 'actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9'
        with = @'
name: release-${{ needs.verify.outputs.tag }}
path: assets/
if-no-files-found: error
retention-days: 14
'@
    }
)

# How sbom ends: its folder held to the files expected, zipped, hashed, uploaded.
$SbomLastSteps = @(
    [ordered]@{
        name = 'Check the SBOMs and notices, and zip them'
        env  = 'VERSION: ${{ needs.verify.outputs.version }}'
        run  = @'
|
. ./scripts/lib.ps1
. ./scripts/release-lib.ps1
Assert-ReleaseDocuments "$env:RUNNER_TEMP/sbom" $env:VERSION
New-ReleaseLicenses "$env:RUNNER_TEMP/sbom" (Get-ReleaseDocumentNames $env:VERSION) "$env:RUNNER_TEMP/sbom/$(Get-ReleaseLicensesName $env:VERSION)"
'@
    }
    New-SumsStep '${{ runner.temp }}/sbom'
    [ordered]@{
        uses = 'actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9'
        with = @'
name: sbom
path: ${{ runner.temp }}/sbom/
if-no-files-found: error
retention-days: 7
'@
    }
)

# How publish takes the assets, between its checkout and the draft.
$PublishTakes = @(
    [ordered]@{
        uses = 'actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333'
        with = @'
name: release-${{ needs.verify.outputs.tag }}
path: ${{ runner.temp }}/assets
'@
    }
    [ordered]@{
        name = 'Check the assets against their checksums'
        env  = 'SUMS: ${{ needs.attest.outputs.sums }}'
        run  = @'
|
. ./scripts/lib.ps1
. ./scripts/release-lib.ps1
Assert-AssetChecksums "$env:RUNNER_TEMP/assets" $env:SUMS
'@
    }
)

# Throws unless a job's lines before its steps are $Want.
function Assert-JobSettings([string]$Name, $Job, [string]$Want) {
    $head = @($Job.Lines) -join "`n"
    $at = $head.IndexOf("`n    steps:")
    $head = if ($at -ge 0) { $head.Substring(0, $at + "`n    steps:".Length) } else { $head }
    if ($head -cne ($Want -replace "`r`n", "`n")) { throw "the $Name job's settings are not the ones allowed:`n$head" }
}

# Throws unless the steps are $Want, key for key and value for value, with no
# `${{ }}` in a `run:` and none in an `env:` but the job's token or a plain
# needs, secrets or vars reference.
function Assert-JobSteps([string]$Name, [object[]]$Steps, [object[]]$Want) {
    if ($Steps.Count -ne $Want.Count) { throw "$Name has $($Steps.Count) steps, not the $($Want.Count) allowed" }
    for ($i = 0; $i -lt $Want.Count; $i++) {
        $step = $Steps[$i].Keys
        $allowed = $Want[$i]
        $got = @($step.Keys) -join ','
        if ($got -cne (@($allowed.Keys) -join ',')) { throw "$Name step $($i + 1) has the keys $got, not $(@($allowed.Keys) -join ',')" }
        foreach ($key in $allowed.Keys) {
            $value = if ($key -eq 'uses') { $step[$key] -replace '\s+#.*$', '' } else { $step[$key] }
            if ($value -cne ($allowed[$key] -replace "`r`n", "`n").Trim()) { throw "$Name step $($i + 1)'s $key is not the one allowed: $value" }
        }
        if ($step['run'] -match '\$\{\{') { throw "$Name step $($i + 1) puts an expression in its run" }
        foreach ($line in @($step['env'] -split "`n" | Where-Object { $_ })) {
            if ($line -cnotmatch '^[A-Z_]+: \$\{\{ (github\.token|needs\.[a-z]+\.outputs\.[a-z]+|secrets\.[A-Z_]+|vars\.[A-Z_]+) \}\}$') {
                throw "$Name step $($i + 1) sets $line"
            }
        }
    }
}

# What release.yml has to keep (docs/releasing.md): no YAML anchor, alias or
# merge key anywhere, so what a step says is what it runs; no job but sign
# names a secret, a variable or an environment, or mentions the signing key;
# sign is exactly $SignJob and $SignSteps, and attest $AttestJob and
# $AttestSteps; and each artifact is held to checksums its own job gave as an
# output, sbom's and publish's included. Throws naming the breach.
function Assert-ReleaseWorkflow([string]$Text) {
    $plain = @($Text -split "`n" | Where-Object { $_ -notmatch '^\s*#' }) -join "`n"
    if ($plain -match '(?m)(^\s*-\s+|:\s+)[&*][A-Za-z0-9_-]+|^\s*<<\s*:') { throw 'release.yml uses a YAML anchor, alias or merge key' }
    $workflow = Read-WorkflowJobs $Text
    if (($workflow.Header -join "`n") -match 'secrets\.|vars\.|environment:|TAURI_SIGNING|TONARIUS_CORE_SIGNING') { throw 'the workflow''s header reaches for a secret' }
    foreach ($name in $workflow.Jobs.Keys) {
        if ($name -eq 'sign') { continue }
        if (($workflow.Jobs[$name].Lines -join "`n") -match 'secrets\.|vars\.|environment:|TAURI_SIGNING|TONARIUS_CORE_SIGNING') {
            throw "the $name job references a secret, a variable, an environment or the signing key"
        }
    }
    $sign = $workflow.Jobs['sign']
    if (-not $sign) { throw 'no sign job' }
    Assert-JobSettings 'sign' $sign $SignJob
    Assert-JobSteps 'sign' $sign.Steps $SignSteps
    foreach ($name in 'attest', 'sbom', 'publish') { if (-not $workflow.Jobs[$name]) { throw "no $name job" } }
    Assert-JobSettings 'attest' $workflow.Jobs['attest'] $AttestJob
    Assert-JobSteps 'attest' $workflow.Jobs['attest'].Steps $AttestSteps
    $sbom = $workflow.Jobs['sbom']
    if (($sbom.Lines -join "`n") -notmatch '(?m)^    outputs:\n      sums: \$\{\{ steps\.sums\.outputs\.sums \}\}$') { throw 'the sbom job gives no checksums' }
    Assert-JobSteps 'the end of sbom' @($sbom.Steps | Select-Object -Last $SbomLastSteps.Count) $SbomLastSteps
    $publish = $workflow.Jobs['publish']
    if ($publish.Steps.Count -ne 4) { throw "publish has $($publish.Steps.Count) steps, not 4" }
    Assert-JobSteps 'publish after its checkout' @($publish.Steps[1..2]) $PublishTakes
    # The draft goes under a tag asked for in the line before it.
    $draft = $publish.Steps[3].Keys
    if ((@($draft.Keys) -join ',') -cne 'name,env,run') { throw "publish's last step has the keys $(@($draft.Keys) -join ',')" }
    $run = @($draft['run'] -split "`n" | Where-Object { $_ -and $_ -notmatch '^#' })
    if (($run[0..2] -join "`n") -cne "|`n. ./scripts/lib.ps1`n. ./scripts/release-lib.ps1") { throw 'publish does not load the release scripts for its draft' }
    $creates = @(0..($run.Count - 1) | Where-Object { $run[$_] -cmatch '^gh release create ' })
    if ($creates.Count -ne 1 -or $run[$creates[0] - 1] -cne 'Assert-GitHubTag $env:GH_REPO $env:TAG $env:GITHUB_SHA') {
        throw 'publish does not ask what the tag names right before its draft'
    }
}

try {
    $current = (Find-VersionLine ([IO.File]::ReadAllText((Join-Path $RepoRoot 'src-tauri/Cargo.toml'))) 'cargo-toml').Groups[2].Value

    Check 'the repo''s version files agree' {
        Assert-Equal (Get-ReleaseVersion) $current
    }

    Check 'the version files are Cargo.toml and Cargo.lock, and a tree needs both' {
        $root = New-Tree cargo-only
        Assert-Equal ((Get-ReleaseVersionFiles $root) -join ',') 'src-tauri/Cargo.toml,src-tauri/Cargo.lock'
        Set-ReleaseVersion '7.8.9' $root
        Assert-Equal (Get-ReleaseVersion $root) '7.8.9'
        Remove-Item -LiteralPath (Join-Path $root 'src-tauri/Cargo.lock')
        Assert-Throws { Get-ReleaseVersion $root } 'no src-tauri/Cargo.lock'
        Assert-Throws { Set-ReleaseVersion '7.8.10' $root } 'no src-tauri/Cargo.lock'
        Assert-Equal (Find-VersionLine ([IO.File]::ReadAllText((Join-Path $root 'src-tauri/Cargo.toml'))) 'cargo-toml').Groups[2].Value '7.8.9'
    }

    Check 'a bump changes the version line of each file and nothing else' {
        $root = New-Tree bump
        $before = @{}
        foreach ($file in Get-ReleaseVersionFiles $root) { $before[$file] = [IO.File]::ReadAllText((Join-Path $root $file)) }
        Set-ReleaseVersion '12.34.56-rc.1' $root
        Assert-Equal (Get-ReleaseVersion $root) '12.34.56-rc.1'
        foreach ($file in Get-ReleaseVersionFiles $root) {
            $changed = @(Compare-Lines $before[$file] ([IO.File]::ReadAllText((Join-Path $root $file))))
            if ($changed.Count -ne 1 -or $changed[0] -notmatch '12\.34\.56-rc\.1') { throw "$file changed in: $($changed -join ' | ')" }
        }
    }

    Check 'a bump keeps CRLF line endings' {
        $root = New-Tree crlf
        foreach ($file in 'src-tauri/Cargo.toml', 'src-tauri/Cargo.lock') {
            $path = Join-Path $root $file
            [IO.File]::WriteAllText($path, ([IO.File]::ReadAllText($path) -replace "`r?`n", "`r`n"))
        }
        Set-ReleaseVersion '2.0.0' $root
        Assert-Equal (Get-ReleaseVersion $root) '2.0.0'
        foreach ($file in 'src-tauri/Cargo.toml', 'src-tauri/Cargo.lock') {
            $text = [IO.File]::ReadAllText((Join-Path $root $file))
            if ($text -match "[^`r]`n") { throw "$file has a bare LF after the bump" }
        }
    }

    Check 'versions that disagree are refused, each file named' {
        $root = New-Tree disagree
        $path = Join-Path $root 'src-tauri/Cargo.toml'
        $text = [IO.File]::ReadAllText($path)
        [IO.File]::WriteAllText($path, $text.Replace("version = `"$current`"", 'version = "9.8.7"'))
        Assert-Throws { Get-ReleaseVersion $root } "src-tauri/Cargo.toml 9.8.7"
    }

    Check 'only versions of the form x.y.z(-pre) are written' {
        $root = New-Tree format
        Assert-Throws { Set-ReleaseVersion 'v1.2.3' $root } 'not a version'
        Assert-Throws { Set-ReleaseVersion '1.2' $root } 'not a version'
        Assert-Equal (Get-ReleaseVersion $root) $current
    }

    Check 'a v* tag rehearses with the protected release key without publishing in a dry run' {
        $plan = Get-ReleasePlan 'refs/tags/v1.2.3' '1.2.3' $false
        Assert-Equal "$($plan.Tag) $($plan.Signed) $($plan.Publish)" 'v1.2.3 True True'
        $plan = Get-ReleasePlan 'refs/tags/v1.2.3' '1.2.3' $true
        Assert-Equal "$($plan.Tagged) $($plan.Signed) $($plan.Publish)" 'True True False'
        Assert-Throws { Get-ReleasePlan 'refs/tags/v1.2.4' '1.2.3' $false } 'does not name the version'
        Assert-Throws { Get-ReleasePlan 'refs/tags/V1.2.3' '1.2.3' $true } 'does not name the version'
    }

    Check 'a branch is only ever an unsigned dry run' {
        $plan = Get-ReleasePlan 'refs/heads/master' '1.2.3' $true
        Assert-Equal "$($plan.Tag) $($plan.Signed) $($plan.Publish)" 'v1.2.3 False False'
        Assert-Throws { Get-ReleasePlan 'refs/heads/master' '1.2.3' $false } 'from its v* tag'
    }

    Check 'CI is green once a run of the commit has succeeded' {
        $run = { param($s, $c) [pscustomobject]@{ status = $s; conclusion = $c } }
        Assert-Equal (Get-CiVerdict @()) 'missing'
        Assert-Equal (Get-CiVerdict $null) 'missing'
        Assert-Equal (Get-CiVerdict @((& $run 'in_progress' $null))) 'pending'
        Assert-Equal (Get-CiVerdict @((& $run 'completed' 'failure'), (& $run 'queued' $null))) 'pending'
        Assert-Equal (Get-CiVerdict @((& $run 'completed' 'failure'), (& $run 'completed' 'timed_out'))) 'red'
        Assert-Equal (Get-CiVerdict @((& $run 'completed' 'failure'), (& $run 'completed' 'success'))) 'green'
    }

    Check 'versions compare as semver, a release above its pre-releases' {
        Assert-Equal (Compare-ReleaseVersion '1.10.0' '1.9.10') 1
        Assert-Equal (Compare-ReleaseVersion '1.9.10' '1.10.0') -1
        Assert-Equal (Compare-ReleaseVersion '1.2.3' '1.2.3') 0
        Assert-Equal (Compare-ReleaseVersion '1.2.3' '1.2.3-rc.1') 1
        Assert-Equal (Compare-ReleaseVersion '1.2.3-rc.1' '1.2.3-rc.2') -1
        # SemVer 2.0.0 section 11: identifiers one by one, numbers as numbers
        # and below words, the shorter set lower.
        Assert-Equal (Compare-ReleaseVersion '1.2.3-rc.2' '1.2.3-rc.10') -1
        Assert-Equal (Compare-ReleaseVersion '1.2.3-rc.10' '1.2.3-rc.10') 0
        $chain = '1.0.0-alpha', '1.0.0-alpha.1', '1.0.0-alpha.beta', '1.0.0-beta', '1.0.0-beta.2', '1.0.0-beta.11', '1.0.0-rc.1', '1.0.0'
        for ($i = 1; $i -lt $chain.Count; $i++) {
            if ((Compare-ReleaseVersion $chain[$i - 1] $chain[$i]) -ne -1) { throw "$($chain[$i - 1]) should come before $($chain[$i])" }
            if ((Compare-ReleaseVersion $chain[$i] $chain[$i - 1]) -ne 1) { throw "$($chain[$i]) should come after $($chain[$i - 1])" }
        }
    }

    # A CHANGELOG as the repo writes it: the Unreleased section, a version with
    # code fences (headings and a definition shown as text), a nested list and
    # reference links, three versions with subsections, a bare one, an empty
    # one, and the link definitions.
    $changelog = @'
# Changelog

All notable changes are recorded here.

## [Unreleased]

### Fixed

- Not out yet.

## [1.10.2] - 2026-11-10

Tooling notes, with a code block.

### Changed

- A nested list:
  - with a child item
  - and another

  ```sh
  ## example heading
  ### not a heading
  [1.9.10]: nope
  ```

- Run ```make check``` first: an inline code span, not a fence.
- The [details] are elsewhere; see [the docs][details] and [details][], the
  [spec] and the [notes].

~~~
## another heading, in tildes
```
still inside the tilde fence
~~~

## [1.10.1] - 2026-11-09

A small release.

### Fixed

- The sample view keeps its place.

## [1.10.0] - 2026-11-08

A release with a sample view. The view opens from the menu.

### Security

- The sample view asks before it opens a file.

### Added

- A sample view (`SAMPLE.md`).

## [1.9.11] - 2026-11-07

## [1.9.10] - 2026-11-06

- Fixes and refinements.

[Unreleased]: https://github.com/nrubinmosin/tonarius/compare/v1.10.2...HEAD
[1.10.2]: https://github.com/nrubinmosin/tonarius/compare/v1.10.1...v1.10.2
[1.10.1]: https://github.com/nrubinmosin/tonarius/compare/v1.10.0...v1.10.1
[1.10.0]: https://github.com/nrubinmosin/tonarius/compare/v1.9.11...v1.10.0
[1.9.11]: https://github.com/nrubinmosin/tonarius/compare/v1.9.10...v1.9.11
[1.9.10]: https://github.com/nrubinmosin/tonarius/compare/v1.9.9...v1.9.10
[details]: https://example.com/details "More details"
[Details]: https://example.com/second-definition-is-ignored
[spec]: <https://example.com/spec> 'The spec'
[notes]: https://example.com/notes (Notes)
[unused]: https://example.com/unused
'@ -replace "`r`n", "`n"
    $tree = New-Tree notes
    Set-Content (Join-Path $tree 'CHANGELOG.md') $changelog -NoNewline

    Check 'fragments collect by heading and filename, with compare links from the previous section' {
        $root = New-Tree fragments
        $dir = New-Item -ItemType Directory (Join-Path $root 'changes')
        $repo = Get-RepoUrl $root
        $before = @"
# Changelog

## [Unreleased]

## [1.2.3] - 2026-11-08

Previous notes.

## [1.2.2] - 2026-11-07

Older notes.

[Unreleased]: $repo/compare/v1.2.3...HEAD
[1.2.3]: $repo/compare/v1.2.2...v1.2.3
[1.2.2]: $repo/compare/v1.2.1...v1.2.2
"@ -replace '\r?\n', "`r`n"
        $log = Join-Path $root 'CHANGELOG.md'
        Set-Content -LiteralPath $log $before -NoNewline
        Set-Content -LiteralPath (Join-Path $dir 'README.md') 'Instructions.'
        Set-Content -LiteralPath (Join-Path $dir 'z.md') "### Fixed`n`n- Last fix.`n`n### Added`n`n- A new view."
        Set-Content -LiteralPath (Join-Path $dir 'a-1.md') "### Fixed`r`n- First fix.`r`n`r`n- Second fix.`r`n`r`n### Changed`r`n- A setting."
        Set-Content -LiteralPath (Join-Path $dir 'internal.md') "### None`n`nAn internal change."
        $fragments = @(Get-ChangeFragments $root)
        Assert-Equal ($fragments.Name -join ' ') 'a-1.md internal.md z.md'

        $date = (Get-Date).ToString('yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
        $expected = @"
# Changelog

## [Unreleased]

## [1.2.4] - $date

### Added

- A new view.

### Changed

- A setting.

### Fixed

- First fix.
- Second fix.
- Last fix.

## [1.2.3] - 2026-11-08

Previous notes.

## [1.2.2] - 2026-11-07

Older notes.

[Unreleased]: $repo/compare/v1.2.4...HEAD
[1.2.4]: $repo/compare/v1.2.3...v1.2.4
[1.2.3]: $repo/compare/v1.2.2...v1.2.3
[1.2.2]: $repo/compare/v1.2.1...v1.2.2
"@ -replace '\r?\n', "`r`n"
        Assert-Equal (New-ReleaseChangelog '1.2.4' $fragments $root) $expected
        Assert-Equal ([IO.File]::ReadAllText($log)) $before
        Assert-Throws { New-ReleaseChangelog '1.2.3' $fragments $root } 'already has'
    }

    Check 'the first release collects into a changelog with no release yet, and takes late fragments' {
        $root = New-Tree first-release
        $dir = New-Item -ItemType Directory (Join-Path $root 'changes')
        $log = Join-Path $root 'CHANGELOG.md'
        $repo = Get-RepoUrl $root
        Set-Content -LiteralPath $log "# Changelog`n`n## [Unreleased]`n" -NoNewline
        Set-Content -LiteralPath (Join-Path $dir 'first.md') "### Added`n`n- A first view."
        $date = (Get-Date).ToString('yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
        $bumped = New-ReleaseChangelog '1.0.0' @(Get-ChangeFragments $root) $root
        Assert-Equal $bumped "# Changelog`n`n## [Unreleased]`n`n## [1.0.0] - $date`n`n### Added`n`n- A first view.`n`n[Unreleased]: $repo/compare/v1.0.0...HEAD`n[1.0.0]: $repo/releases/tag/v1.0.0`n"

        Set-Content -LiteralPath $log $bumped -NoNewline
        Set-ReleaseVersion '1.0.0' $root
        Set-Content -LiteralPath (Join-Path $dir 'first.md') "### Added`n`n- A late view."
        $late = New-ReleaseChangelog '1.0.0' @(Get-ChangeFragments $root) $root
        if (-not $late.Contains("- A first view.`n- A late view.`n")) { throw "the late entry did not join: $late" }
        $next = New-ReleaseChangelog '1.1.0' @(Get-ChangeFragments $root) $root
        if (-not $next.Contains("[1.1.0]: $repo/compare/v1.0.0...v1.1.0`n[1.0.0]: $repo/releases/tag/v1.0.0")) { throw "links: $next" }

        # One of the two without the other is a broken file, not a first release.
        Set-Content -LiteralPath $log "# Changelog`n`n## [Unreleased]`n`n[Unreleased]: $repo/compare/v1.0.0...HEAD`n" -NoNewline
        Assert-Throws { New-ReleaseChangelog '1.0.0' @() $root } 'needs the previous release section'
    }

    Check 'with no release published yet there is no previous tag, and any other failure of the question stops' {
        $asked = @{ Code = 1; Says = 'gh: Not Found (HTTP 404)' }
        function gh { $asked.Says; $global:LASTEXITCODE = $asked.Code }
        Assert-Equal (Get-LatestReleaseTag 'quillfern/wren') ''
        $asked.Says = 'gh: Bad gateway (HTTP 502)'
        Assert-Throws { Get-LatestReleaseTag 'quillfern/wren' } 'HTTP 502'
        $asked.Code = 0; $asked.Says = 'v1.0.0'
        Assert-Equal (Get-LatestReleaseTag 'quillfern/wren') 'v1.0.0'
    }

    Check 'the bump refuses a missing historical link or a stale Unreleased comparison' {
        $root = New-Tree changelog-links
        $log = Join-Path $root 'CHANGELOG.md'
        $before = $changelog.Replace("### Fixed`n`n- Not out yet.`n`n", '')
        $missing = $before -creplace '(?m)^\[1\.10\.0\]: .*\n', ''
        Set-Content -LiteralPath $log $missing -NoNewline
        Assert-Throws { New-ReleaseChangelog '1.10.3' @() $root } 'no link definition for `[1.10.0`]'
        $stale = $before.Replace('v1.10.2...HEAD', 'v1.10.1...HEAD')
        Set-Content -LiteralPath $log $stale -NoNewline
        Assert-Throws { New-ReleaseChangelog '1.10.3' @() $root } 'must compare from v1.10.2 to HEAD'
    }

    Check 'both release modes require late fragments to be collected into the current version' {
        $root = New-Tree uncollected
        Set-ReleaseVersion '1.2.3' $root
        $scripts = New-Item -ItemType Directory (Join-Path $root 'scripts')
        foreach ($file in 'lib.ps1', 'release-lib.ps1', 'release.ps1') {
            Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $scripts
        }
        $dir = New-Item -ItemType Directory (Join-Path $root 'changes')
        $late = Join-Path $dir 'late.md'
        Set-Content -LiteralPath $late "### Fixed`n- A late fix.`n`n### Added`n- A new pane.`n`n### Changed`n- A new default."
        $log = Join-Path $root 'CHANGELOG.md'
        $repo = Get-RepoUrl $root
        $before = @"
# Changelog

## [Unreleased]

## [1.2.3] - 2026-11-08

A handwritten intro.

### Fixed

- An earlier fix.

## [1.2.2] - 2026-11-07

The previous release.

[Unreleased]: $repo/compare/v1.2.3...HEAD
[1.2.3]: $repo/compare/v1.2.2...v1.2.3
[1.2.2]: $repo/compare/v1.2.1...v1.2.2
"@
        Set-Content -LiteralPath $log $before -NoNewline
        $release = Join-Path $scripts 'release.ps1'
        $advice = 'Run ./scripts/release.ps1 -Bump 1.2.3 to collect them into this release'
        Assert-Throws { & $release -DryRun } $advice
        Assert-Throws { & $release -Local -DryRun } $advice

        # An intro over the limits stops the bump, and nothing is written.
        $over = $before.Replace('A handwritten intro.', ((1..11 | ForEach-Object { "- Change $_." }) -join "`n"))
        Set-Content -LiteralPath $log $over -NoNewline
        Assert-Throws { & $release -Bump '1.2.3' } 'The 1.2.3 intro in CHANGELOG.md has 11 lines. The limit is 10 lines'
        Assert-Equal ([IO.File]::ReadAllText($log)) $over
        Assert-Equal (Test-Path -LiteralPath $late) $true
        # One still to be written does not.
        Set-Content -LiteralPath $log $before.Replace('A handwritten intro.', '') -NoNewline
        New-ReleaseChangelog '1.2.3' @(Get-ChangeFragments $root) $root | Out-Null
        Set-Content -LiteralPath $log $before -NoNewline

        & $release -Bump '1.2.3' 6>$null
        $expected = @"
# Changelog

## [Unreleased]

## [1.2.3] - 2026-11-08

A handwritten intro.

### Added

- A new pane.

### Changed

- A new default.

### Fixed

- An earlier fix.
- A late fix.

## [1.2.2] - 2026-11-07

The previous release.

[Unreleased]: $repo/compare/v1.2.3...HEAD
[1.2.3]: $repo/compare/v1.2.2...v1.2.3
[1.2.2]: $repo/compare/v1.2.1...v1.2.2
"@
        Assert-Equal ([IO.File]::ReadAllText($log)) $expected
        Assert-Equal (Get-ReleaseVersion $root) '1.2.3'
        Assert-Equal (Test-Path -LiteralPath $late) $false
    }

    Check 'both release modes and their dry runs require the current version intro' {
        $root = New-Tree release-intro
        Set-ReleaseVersion '1.2.3' $root
        $scripts = New-Item -ItemType Directory (Join-Path $root 'scripts')
        foreach ($file in 'lib.ps1', 'release-lib.ps1', 'release.ps1') {
            Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $scripts
        }
        # Stand in for a clean, merged checkout and stop at the notes lookup.
        function git {
            $global:LASTEXITCODE = 0
            switch ($args[0]) {
                status { }
                fetch { }
                rev-parse { 'test-commit' }
                rev-list { '0' }
                default { throw "Unexpected git command: $args" }
            }
        }
        function gh { throw 'The release notes lookup was reached.' }

        $release = Join-Path $scripts 'release.ps1'
        $path = Join-Path $root 'CHANGELOG.md'
        $opening = "# Changelog`n`n## [1.2.3] - 2026-11-08`n`n"
        $entries = "### Fixed`n`n- A fix."
        $modes = @(@{}, @{ DryRun = $true }, @{ Local = $true }, @{ Local = $true; DryRun = $true })
        foreach ($body in $entries, '') {
            Set-Content -LiteralPath $path ($opening + $body)
            foreach ($mode in $modes) {
                Assert-Throws { & $release @mode } 'Write it before the first ### heading'
            }
            Set-Content -LiteralPath $path ($opening + "A handwritten intro.`n`n" + $body)
            foreach ($mode in $modes) {
                Assert-Throws { & $release @mode } 'The release notes lookup was reached.'
            }
        }
    }

    Check 'fragment format rejects invalid slugs, headings, entries and exemptions' {
        $root = New-Tree bad-fragments
        $dir = New-Item -ItemType Directory (Join-Path $root 'changes')
        $path = Join-Path $dir 'Bad_slug.MD'
        Set-Content -LiteralPath $path "### Added`n- A view."
        Assert-Throws { Get-ChangeFragments $root } 'lowercase slug'
        Remove-Item -LiteralPath $path
        $path = Join-Path $dir 'bad.md'
        foreach ($invalid in @(
            ''
            "### fixed`n- A view."
            "### Fixed`n- "
            "### Added`n### Fixed`n- A view."
            "### Added`n- A view.`nA bare paragraph."
            "### None`n"
            "### None`nNo entry.`n### Fixed`n- A view."
        )) {
            Set-Content -LiteralPath $path $invalid
            Assert-Throws { Get-ChangeFragments $root } 'changes/bad.md'
        }
        # At the limits.
        $longest = '- ' + ('a' * 158)
        Set-Content -LiteralPath $path "### Added`n$longest`n- B.`n`n### Fixed`n- C.`n- D."
        Assert-Equal @((Get-ChangeFragments $root).Sections.Lines).Count 4
    }

    # A version's section as Read-Changelog has it, its lines as written.
    $bodyOf = { param([string]$Version) (((Read-Changelog $tree).Sections | Where-Object { $_.Version -ceq $Version }).Lines -join "`n").Trim() }

    Check 'a CHANGELOG section is extracted exactly, intro and subsections' {
        $section = Get-ChangelogSection '1.10.0' $tree
        Assert-Equal $section.Date '2026-11-08'
        Assert-Equal $section.Heading '[1.10.0] - 2026-11-08'
        Assert-Equal $section.Intro 'A release with a sample view. The view opens from the menu.'
        $expected = @'
A release with a sample view. The view opens from the menu.

### Security

- The sample view asks before it opens a file.

### Added

- A sample view (`SAMPLE.md`).
'@ -replace "`r`n", "`n"
        Assert-Equal (& $bodyOf '1.10.0') $expected.Trim()
        # The last section ends before the link definitions; with no ### in it, all of it is the intro.
        Assert-Equal (& $bodyOf '1.9.10') '- Fixes and refinements.'
        Assert-Equal (Get-ChangelogSection '1.9.10' $tree).Intro '- Fixes and refinements.'
        Assert-Equal ((Get-ChangelogVersions $tree) -join ' ') '1.10.2 1.10.1 1.10.0 1.9.11 1.9.10'
    }

    Check 'a heading or a definition inside a code fence is text, not structure' {
        $section = Get-ChangelogSection '1.10.2' $tree
        Assert-Equal $section.Intro 'Tooling notes, with a code block.'
        $expected = @'
Tooling notes, with a code block.

### Changed

- A nested list:
  - with a child item
  - and another

  ```sh
  ## example heading
  ### not a heading
  [1.9.10]: nope
  ```

- Run ```make check``` first: an inline code span, not a fence.
- The [details] are elsewhere; see [the docs][details] and [details][], the
  [spec] and the [notes].

~~~
## another heading, in tildes
```
still inside the tilde fence
~~~
'@ -replace "`r`n", "`n"
        Assert-Equal (& $bodyOf '1.10.2') $expected.Trim()
        # The section after the fences and the inline code span is still found whole.
        Assert-Equal (Get-ChangelogSection '1.10.1' $tree).Intro 'A small release.'
        # The definition shown in the fence is not one: 1.9.10 keeps its real body.
        Assert-Equal (& $bodyOf '1.9.10') '- Fixes and refinements.'
    }

    Check 'an intro is there and within its limits, each refused by name' {
        $root = New-Tree intro-limits
        $path = Join-Path $root 'CHANGELOG.md'
        $with = {
            param([string]$Intro)
            [IO.File]::WriteAllText($path, "# Changelog`n`n## [1.2.3] - 2026-11-08`n`n$Intro`n`n### Fixed`n`n- $('A long entry. ' * 200)`n")
            Get-ChangelogSection '1.2.3' $root
            New-ReleaseNotes -Version '1.2.3' -Root $root | Out-Null
        }
        # All three limits met at once; blank lines are not counted.
        $ten = (1..8 | ForEach-Object { '- ' + 'x' * 98 }) + ('- ' + 'x' * 198), '' + 'After updating: restart it.'
        Assert-Equal (& $with ($ten -join "`n")).Intro ($ten -join "`n")
        $most = (1..5 | ForEach-Object { 'x' * 200 }) + ('x' * 195)
        Assert-Equal (& $with ($most -join "`n")).Intro.Length 1200
        $limits = 'The limit is 10 lines (blank ones not counted), 200 characters a line and 1200 in all.'
        Assert-Throws { & $with ((1..11 | ForEach-Object { "- $_" }) -join "`n") } "The 1.2.3 intro in CHANGELOG.md has 11 lines. $limits"
        Assert-Throws { & $with ('x' * 201) } "has a line of 201 characters ('$('x' * 40)...'). $limits"
        Assert-Throws { & $with (($most + 'x') -join "`n") } "has 1202 characters. $limits"
        Assert-Throws { & $with '' } "needs an intro. Write it before the first ### heading*$limits"
        # HTML, which can show nothing or hide the links after the intro.
        foreach ($html in '<!-- to be written -->', "- A change.`n<!-- never closed", '- A change. <!-- never closed', "- A change.`n<details>", "- A change.`n  <div hidden>") {
            Assert-Throws { & $with $html } "The 1.2.3 intro in CHANGELOG.md has an HTML comment or a line starting with '<'"
        }
        & $with '- Fewer than 5 (a < b) stay.' | Out-Null
        # The one of a version never published goes into the text too.
        $older = "# Changelog`n`n## [1.2.4] - 2026-11-09`n`nShort.`n`n## [1.2.3] - 2026-11-08`n`n$('x' * 201)`n"
        [IO.File]::WriteAllText($path, $older)
        Assert-Throws { New-ReleaseNotes -Version '1.2.4' -Previous 'v1.2.2' -Root $root } 'The 1.2.3 intro in CHANGELOG.md has a line of 201'
        New-ReleaseNotes -Version '1.2.4' -Previous 'v1.2.3' -Root $root | Out-Null
    }

    Check 'release-notes.ps1 writes the notes into a folder that is not there yet' {
        $root = New-Tree notes-out
        Set-ReleaseVersion '1.2.3' $root
        $scripts = New-Item -ItemType Directory (Join-Path $root 'scripts')
        foreach ($file in 'lib.ps1', 'release-lib.ps1', 'release-notes.ps1') {
            Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $scripts
        }
        [IO.File]::WriteAllText((Join-Path $root 'CHANGELOG.md'), "# Changelog`n`n## [1.2.3] - 2026-11-08`n`n- A change.`n")
        $out = Join-Path $root 'new/folder/notes.md'
        foreach ($time in 1, 2) { & (Join-Path $scripts 'release-notes.ps1') -Previous 'v1.2.2' -Out $out 6>$null }
        Assert-Equal ([IO.File]::ReadAllText($out)) (New-ReleaseNotes -Version '1.2.3' -Previous 'v1.2.2' -Root $root)
    }

    Check 'the link definitions a lifted intro uses come with it, once, as written' {
        # Titles in quotes or parentheses and a <destination> are kept as
        # written; of two definitions of a label (case-insensitive) the first
        # counts; the one shown inside the fence is none.
        $definitions = "[details]: https://example.com/details `"More details`"`n[spec]: <https://example.com/spec> 'The spec'`n[notes]: https://example.com/notes (Notes)`n"
        $linked = New-Tree notes-links
        $intro = "- The [details] are elsewhere; see [the docs][details] and [details][].`n- And the [spec] and the [notes]."
        Set-Content (Join-Path $linked 'CHANGELOG.md') $changelog.Replace('Tooling notes, with a code block.', $intro).Replace('A small release.', 'A small [details] release.') -NoNewline
        $notes = New-ReleaseNotes -Version '1.10.2' -Previous 'v1.10.1' -Root $linked
        $tail = "docs/releasing.md#verifying-a-release).`n`n$definitions"
        if (-not $notes.EndsWith($tail)) { throw "the definitions are not appended once at the end, as written:`n$notes" }
        if ($notes -match '\[unused\]|second-definition|\[1\.10\.[12]\]: |\[1\.9\.10\]: https') { throw "a definition nothing refers to was appended:`n$notes" }
        Assert-Equal ([regex]::Matches($notes, '\[details\]: ').Count) 1
        # Still once across several intros.
        $notes = New-ReleaseNotes -Version '1.10.2' -Previous 'v1.9.11' -Root $linked
        if (-not $notes.EndsWith($tail)) { throw "the definitions are not once at the end:`n$notes" }
        Assert-Equal ([regex]::Matches($notes, '\[details\]: ').Count) 1
        # Notes without references get none, whatever the rest of the section refers to.
        if ((New-ReleaseNotes -Version '1.10.2' -Previous 'v1.10.1' -Root $tree) -match '\]: https') { throw 'a definition only the subsections use was appended' }
        if ((New-ReleaseNotes -Version '1.10.1' -Previous 'v1.10.0' -Root $tree) -match '\]: https') { throw 'a definition appended to notes without references' }
    }

    Check 'a release behind the latest published one is refused' {
        Assert-Throws { New-ReleaseNotes -Version '1.10.0' -Previous 'v1.10.1' -Root $tree } 'v1.10.1, the latest published release, is not older than 1.10.0'
        Assert-Throws { New-ReleaseNotes -Version '1.10.1' -Previous 'v1.10.1' -Root $tree } 'not older than 1.10.1'
        # An older baseline named on purpose renders.
        if ((New-ReleaseNotes -Version '1.10.1' -Previous 'v1.9.11' -Root $tree) -notmatch 'Also from 1\.10\.0') { throw 'an explicit older baseline did not render' }
    }

    Check 'a missing or empty CHANGELOG section is refused, and Unreleased never taken' {
        Assert-Throws { Get-ChangelogSection '1.9.9' $tree } 'no section for 1.9.9'
        Assert-Throws { Get-ChangelogSection '1.9.11' $tree } '1.9.11 section in CHANGELOG.md needs an intro'
        Assert-Throws { Get-ChangelogSection 'Unreleased' $tree } 'not a version'
        $bare = Join-Path $work 'no-changelog'
        New-Item -ItemType Directory -Force $bare | Out-Null
        Assert-Throws { Get-ChangelogSection '1.10.0' $bare } 'no CHANGELOG.md'
        Assert-Throws { New-ReleaseNotes -Version '1.9.11' -Previous 'v1.9.10' -Root $tree } 'needs an intro'
        # An empty section among those the notes cover is refused too: 1.9.11
        # lies between 1.10.1 and the published 1.9.10.
        Assert-Throws { New-ReleaseNotes -Version '1.10.1' -Previous 'v1.9.10' -Root $tree } '1.9.11 section in CHANGELOG.md needs an intro'
    }

    Check 'release notes span every CHANGELOG version since the last published release' {
        # 1.10.0 was tagged but never published: 1.10.1's notes tell of it.
        # Intros alone, links and nothing else: no entries, no checksums.
        $notes = New-ReleaseNotes -Version '1.10.1' -Previous 'v1.9.11' -Root $tree
        $expected = @'
A small release.

## Also from 1.10.0

1.10.0 had no published release of its own; its changes first ship here.

A release with a sample view. The view opens from the menu.

Full changes: [v1.9.11...v1.10.1](https://github.com/nrubinmosin/tonarius/compare/v1.9.11...v1.10.1) and the [CHANGELOG](https://github.com/nrubinmosin/tonarius/blob/v1.10.1/CHANGELOG.md#1101---2026-11-09).

To check the files: [Verifying a release](https://github.com/nrubinmosin/tonarius/blob/v1.10.1/docs/releasing.md#verifying-a-release).

'@ -replace "`r`n", "`n"
        Assert-Equal $notes $expected
        # The heading that link goes to is there.
        if ([IO.File]::ReadAllText((Join-Path $RepoRoot 'docs/releasing.md')) -notmatch '(?m)^## Verifying a release\r?$') { throw 'docs/releasing.md has no "Verifying a release"' }
        # With 1.10.0 published, 1.10.1's notes stop at its own intro.
        $notes = New-ReleaseNotes -Version '1.10.1' -Previous 'v1.10.0' -Root $tree
        if ($notes -match 'Also from') { throw "1.10.0's section was included: $notes" }
        if ($notes -notmatch '\[v1\.10\.0\.\.\.v1\.10\.1\]') { throw "no compare link from v1.10.0: $notes" }
        # Nothing published yet: the version's intro alone, no compare link.
        $notes = New-ReleaseNotes -Version '1.10.1' -Previous '' -Root $tree
        if ($notes -match 'Also from|compare/') { throw "an unpublished repo got a span or compare link: $notes" }
        if ($notes -notmatch 'Full changes: the \[CHANGELOG\]') { throw "no CHANGELOG link: $notes" }
        # Unreleased is not a version: a span never reaches it, and it cannot be released.
        if ($notes -match 'Not out yet') { throw 'the Unreleased section leaked into the notes' }
        Assert-Throws { New-ReleaseNotes -Version 'Unreleased' -Previous '' -Root $tree } 'not a version'
    }

    # The exact shape and values, byte for byte: the updater on every installed
    # Tonarius reads this shape.
    Check 'latest.json has the shape the updater reads' {
        $json = New-UpdaterManifest -Version '1.9.10' -CoreFingerprint '0123456789abcdef' -Signature 'c2lnbmF0dXJl' `
            -SetupName 'tonarius_1.9.10_x64-setup.exe' -Endpoint (Get-UpdaterEndpoint) `
            -PubDate ([datetime]::new(2026, 11, 7, 12, 30, 5, [DateTimeKind]::Utc))
        $expected = @'
{
  "version": "1.9.10",
  "core_fingerprint": "0123456789abcdef",
  "notes": "Tonarius 1.9.10",
  "pub_date": "2026-11-07T12:30:05Z",
  "platforms": {
    "windows-x86_64": {
      "signature": "c2lnbmF0dXJl",
      "url": "https://github.com/nrubinmosin/tonarius/releases/download/v1.9.10/tonarius_1.9.10_x64-setup.exe"
    }
  }
}
'@ -replace "`r`n", "`n"
        Assert-Equal ($json -replace "`r`n", "`n") $expected
        $notes = New-UpdaterManifest -Version '1.0.0' -CoreFingerprint '0123456789abcdef' -Signature 's' -SetupName 'x' `
            -Endpoint (Get-UpdaterEndpoint) -Notes "Line one`nLine two" | ConvertFrom-Json
        Assert-Equal $notes.notes "Line one`nLine two"
        Assert-Throws {
            New-UpdaterManifest -Version '1.0.0' -CoreFingerprint 'f' -Signature 's' -SetupName 'x' -Endpoint 'https://example.com/latest.json'
        } 'not a GitHub latest-release'
    }

    Check 'the release build''s artifacts are found by version' {
        $dir = Join-Path $work 'build'
        # A build's folder is one of its checkout's.
        $RepoRoot = $work
        $nsis = New-Item -ItemType Directory -Force (Join-Path $dir 'bundle/nsis')
        foreach ($name in 'other_1.9.10_x64-setup.exe', 'tonarius_1.9.1_x64-setup.exe', 'tonarius_1.9.1_x64-setup.exe.sig', 'tonarius_1.9.10_x64-setup.exe') {
            Set-Content (Join-Path $nsis $name) 'x'
        }
        Set-Content (Join-Path $nsis 'other_1.9.2_x64-setup.exe') 'x'
        Assert-Throws { Find-ReleaseArtifacts '1.9.10' -Dir $dir } 'core-fingerprint.txt'
        Set-Content (Join-Path $dir 'core-fingerprint.txt') '0123456789abcdef' -NoNewline
        # No exe: nothing the build made is run, so nothing asks for one.
        $found = Find-ReleaseArtifacts '1.9.10' -Dir $dir
        Assert-Equal (Split-Path -Leaf $found.Setup) 'tonarius_1.9.10_x64-setup.exe'
        $found = Find-ReleaseArtifacts '1.9.1' -Dir $dir
        Assert-Equal (Split-Path -Leaf $found.Setup) 'tonarius_1.9.1_x64-setup.exe'
        Assert-Equal (@($found.PSObject.Properties.Name) -join ',') 'Setup,Fingerprint'
        Assert-Throws { Find-ReleaseArtifacts '1.9.2' -Dir $dir } 'no installer for 1.9.2'
    }

    Check 'the release source is the commit''s tree, without .git or the skill links' {
        $to = Join-Path $work 'source'
        Export-ReleaseSource 'HEAD' $to
        foreach ($file in 'src-tauri/Cargo.toml', 'src-tauri/Cargo.lock', 'src-tauri/updater.json', 'scripts/release-lib.ps1') {
            if (-not (Test-Path -LiteralPath (Join-Path $to $file) -PathType Leaf)) { throw "no $file in the export" }
        }
        foreach ($absent in '.git', '.claude') {
            if (Test-Path -LiteralPath (Join-Path $to $absent)) { throw "$absent in the export" }
        }
        # An ASCII file: git's output reaches pwsh in the console's encoding.
        $tracked = git -C $RepoRoot show 'HEAD:src-tauri/updater.json'
        Assert-Equal ((Get-Content -LiteralPath (Join-Path $to 'src-tauri/updater.json')) -join "`n") ($tracked -join "`n")
        Assert-Equal (Test-Path -LiteralPath "$to.tar") $false
        Assert-Throws { Export-ReleaseSource 'HEAD' $to } 'there already'
    }

    Check 'a build artifact reached through a link is refused' {
        # What a build in a container could leave in the tree it wrote: an
        # artifact, or a folder on the way to it, that is a link elsewhere.
        $root = Join-Path $work 'linked'
        $dir = Join-Path $root 'release'
        $nsis = New-Item -ItemType Directory -Force (Join-Path $dir 'bundle/nsis')
        Set-Content (Join-Path $nsis 'tonarius_1.9.10_x64-setup.exe') 'x'
        $outside = New-Item -ItemType Directory -Force (Join-Path $work 'outside')
        Set-Content (Join-Path $outside 'secret.txt') '0123456789abcdef' -NoNewline
        # A link as each OS makes one without privileges: a junction on
        # Windows (a symlink there needs Developer Mode or elevation), so a
        # folder holding the file stands in for a link to the file; a symlink
        # elsewhere, where pwsh makes no junction and says nothing about it.
        # Checked to be there, so a link never made cannot pass for refused.
        $link = {
            param($path, $folder, $file)
            if ($IsWindows) { New-Item -ItemType Junction -Path $path -Target $folder | Out-Null }
            else { New-Item -ItemType SymbolicLink -Path $path -Target $(if ($file) { $file } else { $folder }) | Out-Null }
            if (-not (Test-Link $path)) { throw "no link made at $path" }
        }
        # The link itself goes, never what it points at: a junction or a
        # folder symlink is removed as a folder on Windows, unlinked elsewhere.
        $unlink = { param($path) if ($IsWindows) { [IO.Directory]::Delete($path) } else { [IO.File]::Delete($path) } }
        & $link (Join-Path $root 'elsewhere') $outside
        Set-Content (Join-Path $dir 'core-fingerprint.txt') '0123456789abcdef' -NoNewline
        Find-ReleaseArtifacts '1.9.10' -Dir $dir -Root $root | Out-Null
        Assert-Throws { Find-ReleaseArtifacts '1.9.10' -Dir (Join-Path $root 'elsewhere') -Root $root } 'through a link'
        Remove-Item -LiteralPath (Join-Path $dir 'core-fingerprint.txt')
        & $link (Join-Path $dir 'core-fingerprint.txt') $outside (Join-Path $outside 'secret.txt')
        Assert-Throws { Find-ReleaseArtifacts '1.9.10' -Dir $dir -Root $root } 'through a link'
        & $unlink (Join-Path $root 'elsewhere')
        & $unlink (Join-Path $dir 'core-fingerprint.txt')
        Assert-Equal (Test-Path -LiteralPath (Join-Path $outside 'secret.txt')) $true
    }

    Check 'the Linux release build refuses a linked output ancestor before mounting or creating anything' {
        $root = Join-Path $work 'linux-output-ancestor'
        $real = Join-Path $root 'real'
        New-Item -ItemType Directory -Force $real | Out-Null
        $via = Join-Path $root 'via'
        $kind = if ($IsWindows) { 'Junction' } else { 'SymbolicLink' }
        New-Item -ItemType $kind -Path $via -Target $real | Out-Null
        if (-not (Test-Link $via)) { throw 'the test did not make its link' }
        function docker { throw 'Docker was reached through a linked output ancestor' }
        try {
            Assert-Throws { & "$RepoRoot/scripts/build-linux-core.ps1" -Out (Join-Path $via 'new/stage') } 'through a link'
            Assert-Equal @(Get-ChildItem -LiteralPath $real -Force).Count 0
        } finally {
            if ($IsWindows) { [IO.Directory]::Delete($via) } else { [IO.File]::Delete($via) }
        }
        $export = Join-Path $root 'release-source'
        $stage = Get-LocalLinuxCoreStage $export
        Assert-Equal (Split-Path -Parent $stage) (Split-Path -Parent $export)
        if ($stage -eq $export) { throw 'the Linux output is the Windows export' }
    }

    Check 'Linux release and test builds mount different target volumes' {
        $capture = [Collections.Generic.List[object]]::new()
        $root = Join-Path $work 'linux-target-mount'
        function docker {
            $global:LASTEXITCODE = 0
            if ($args[0] -ne 'run' -or ($args -contains '--network')) { return }
            $capture.Add(@($args))
            $asset = ($args | Where-Object { $_ -like 'TONARIUS_CORE_ASSET=*' }) -replace '^TONARIUS_CORE_ASSET=', ''
            $elf = [byte[]]::new(64)
            [array]::Copy([byte[]](127, 69, 76, 70, 2, 1, 1), $elf, 7)
            $elf[16] = 3
            $elf[18] = 62
            [IO.File]::WriteAllBytes((Join-Path $captureOut $asset), $elf)
            Set-Content -LiteralPath (Join-Path $captureOut 'core-fingerprint.txt') '0123456789abcdef'
        }
        $wasCpus = $env:TONARIUS_BUILD_CPUS
        $env:TONARIUS_BUILD_CPUS = '3'
        try {
            $captureOut = Join-Path $root 'release'
            & "$RepoRoot/scripts/build-linux-core.ps1" -Out $captureOut
            $captureOut = Join-Path $root 'test'
            & "$RepoRoot/scripts/build-linux-core.ps1" -Out $captureOut -Test
        } finally {
            $env:TONARIUS_BUILD_CPUS = $wasCpus
        }
        Assert-Equal $capture.Count 2
        Assert-Equal ($capture[0] -contains '--rm') $true
        foreach ($run in $capture) { Assert-Equal $run[$run.IndexOf('--cpus') + 1] '3' }
        Assert-Equal (@($capture[0] | Where-Object { $_ -eq '/target' -or $_ -like '*:/target' }) -join ',') '/target'
        Assert-Equal (@($capture[1] | Where-Object { $_ -eq '/target' -or $_ -like '*:/target' }) -join ',') 'tonarius-linux-target:/target'
    }

    # The files in a zip by name, with their text.
    $unzip = {
        param([string]$Path)
        $zip = [IO.Compression.ZipFile]::OpenRead($Path)
        try {
            $found = [ordered]@{}
            foreach ($entry in $zip.Entries) {
                $reader = [IO.StreamReader]::new($entry.Open())
                try { $found[$entry.FullName] = $reader.ReadToEnd() } finally { $reader.Dispose() }
            }
            $found
        } finally { $zip.Dispose() }
    }
    # A release-sign.ps1 for the -Local fixtures: the files it leaves, signed by nothing.
    $signStub = @'
param($Dir, $Version, $UpdaterKey, $TrustedPubkey, $LinuxCoreKey)
[IO.File]::WriteAllText((Join-Path $Dir "tonarius_${Version}_x64-setup.exe.sig"), 'installer signature')
[IO.File]::WriteAllText((Join-Path $Dir "tonarius-$Version-linux-x86_64.sig"), 'core signature')
$manifest = Get-Content -LiteralPath (Join-Path $Dir 'latest.json') -Raw | ConvertFrom-Json -AsHashtable
$manifest.platforms.'windows-x86_64'.signature = 'installer signature'
$manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $Dir 'latest.json')

'@

    Check 'the local release requires the Linux target notices and zips them' {
        $core = New-Item -ItemType Directory -Force (Join-Path $work 'local-notices-source')
        $bundle = New-Item -ItemType Directory -Force (Join-Path $work 'local-notices-bundle')
        $name = Get-LinuxCoreNoticesName '1.1.0'
        Assert-Throws { Add-LocalLicenses $core $bundle '1.1.0' } 'missing Linux core notices'
        $file = Join-Path $core $name
        Set-Content -LiteralPath $file 'Third-party notices for Tonarius 1.2.0'
        Assert-Throws { Add-LocalLicenses $core $bundle '1.1.0' } 'do not match'
        Set-Content -LiteralPath $file @('Third-party notices for Tonarius 1.1.0', 'Linux dependency notices')
        Set-Content -LiteralPath (Join-Path $core 'other.txt') 'not asked for'
        Add-LocalLicenses $core $bundle '1.1.0'
        $held = & $unzip (Join-Path $bundle 'tonarius-1.1.0-licenses.zip')
        Assert-Equal ($held.Keys -join ',') $name
        Assert-Equal $held[$name] (Get-Content -LiteralPath $file -Raw)
        Assert-Throws { Add-LocalLicenses $core $bundle '1.1.0' } 'already exists'
    }

    Check 'the local release ignores a builder notices link and refuses a builder executable link' {
        $version = '1.2.3'
        $coreName = Get-LinuxCoreName $version
        $noticesName = Get-LinuxCoreNoticesName $version
        $outside = New-Item -ItemType Directory (Join-Path $work 'local-linux-outside')
        $target = Join-Path $outside 'keep.txt'
        [IO.File]::WriteAllText($target, 'leave this host file alone')
        function New-BuilderLink($Path) {
            if ($IsWindows) { New-Item -ItemType Junction -Path $Path -Target $outside | Out-Null }
            else { New-Item -ItemType SymbolicLink -Path $Path -Target $target | Out-Null }
            Assert-Equal (Test-Link $Path) $true
        }
        function git {
            $global:LASTEXITCODE = 0
            switch ($args[0]) {
                status { }
                'fetch' { }
                'diff' { }
                'rev-list' { '0' }
                'rev-parse' { if ("$args" -match 'refs/tags/') { $global:LASTEXITCODE = 1 } else { 'test-commit' } }
                'ls-remote' { }
                '-C' {
                    Assert-Equal $args[2] 'archive'
                    [System.Formats.Tar.TarFile]::CreateFromDirectory($archiveSource, $args[5], $false)
                }
                default { throw "Unexpected git command: $args" }
            }
        }
        function gh {
            if ($args[0] -eq 'api') { $global:LASTEXITCODE = 0; return 'v1.2.2' }
            if ($args[0] -eq 'release' -and $args[1] -eq 'view') { $global:LASTEXITCODE = 1; return 'release not found' }
            throw "Unexpected gh command: $args"
        }
        function docker { throw 'the release fixture must not run Docker' }

        $archiveSource = New-Tree 'local-linux-archive'
        $signed = [Collections.Generic.List[string]]::new()
        foreach ($linkExe in $false, $true) {
            $root = New-Tree "local-linux-links-$linkExe"
            Set-ReleaseVersion $version $root
            $scripts = New-Item -ItemType Directory (Join-Path $root 'scripts')
            foreach ($file in 'lib.ps1', 'release-lib.ps1', 'release.ps1', 'release-bundle.ps1') {
                Copy-Item -LiteralPath (Join-Path $RepoRoot "scripts/$file") -Destination $scripts
            }
            Set-Content -LiteralPath (Join-Path $root 'CHANGELOG.md') "# Changelog`n`n## [1.2.3] - 2026-11-08`n`nThe new release."
            $fixtureKey = Join-Path $root 'placeholder.key'
            Set-Content -LiteralPath $fixtureKey 'not a signing key'
            $export = Join-Path $root 'src-tauri/target/release-source'
            $coreStage = Get-LocalLinuxCoreStage $export
            $noticesStage = Join-Path $root 'src-tauri/target/release-linux-notices'
            Set-Content -LiteralPath (Join-Path $scripts 'build-linux-core.ps1') @'
param($Source, $Out)
Assert-Equal $Source $export
Assert-Equal $Out $coreStage
New-BuilderLink (Join-Path $Out $noticesName)
$exe = Join-Path $Out $coreName
if ($linkExe) { New-BuilderLink $exe }
else {
    $elf = [byte[]]::new(64)
    [array]::Copy([byte[]](127, 69, 76, 70, 2, 1, 1), $elf, 7)
    $elf[16] = 3
    $elf[18] = 62
    [IO.File]::WriteAllBytes($exe, $elf)
}
Set-Content -LiteralPath (Join-Path $Out 'core-fingerprint.txt') '0123456789abcdef'
'@
            Set-Content -LiteralPath (Join-Path $scripts 'third-party-notices.ps1') @'
param([switch]$LinuxCore, $Source, $Out)
Assert-Equal ([bool]$LinuxCore) $true
Assert-Equal $Source $export
Assert-Equal (Test-Link (Join-Path $coreStage $noticesName)) $true
Assert-Equal $Out (Join-Path $noticesStage $noticesName)
New-Item -ItemType Directory -Force (Split-Path -Parent $Out) | Out-Null
[IO.File]::WriteAllText($Out, 'Third-party notices for Tonarius 1.2.3')
'@
            Set-Content -LiteralPath (Join-Path $scripts 'build-windows.ps1') @'
param([switch]$Installer, $Source)
$out = Join-Path $Source 'src-tauri/target/x86_64-pc-windows-msvc/release'
$nsis = New-Item -ItemType Directory -Force (Join-Path $out 'bundle/nsis')
Set-Content -LiteralPath (Join-Path $nsis 'tonarius_1.2.3_x64-setup.exe') 'test setup'
Set-Content -LiteralPath (Join-Path $out 'core-fingerprint.txt') '0123456789abcdef'
'@
            Set-Content -LiteralPath (Join-Path $scripts 'release-sign.ps1') ($signStub + '$signed.Add($Dir)')
            $release = Join-Path $scripts 'release.ps1'
            $bundle = Join-Path $root 'src-tauri/target/release-bundle'
            try {
                if ($linkExe) {
                    Assert-Throws { & $release -Local -DryRun -UpdaterKey $fixtureKey } "$coreName is reached through a link"
                    Assert-Throws { & $release -Local -DryRun -SkipBuild -UpdaterKey $fixtureKey } "$coreName is reached through a link"
                    Assert-Equal (Test-Path -LiteralPath $bundle) $false
                } else {
                    & $release -Local -DryRun -UpdaterKey $fixtureKey 6>$null
                    Assert-LinuxCoreFile (Join-Path $bundle $coreName)
                    $held = & $unzip (Join-Path $bundle 'tonarius-1.2.3-licenses.zip')
                    Assert-Equal ($held.Keys -join ',') $noticesName
                    Assert-Equal $held[$noticesName] 'Third-party notices for Tonarius 1.2.3'
                    # What a release publishes, the installer's .sig not among it.
                    Assert-Equal (@(Get-ChildItem -LiteralPath $bundle -Force | ForEach-Object Name | Sort-Object) -join ',') `
                        (@('tonarius_1.2.3_x64-setup.exe', 'latest.json', $coreName, "$coreName.sig", 'tonarius-1.2.3-licenses.zip' | Sort-Object) -join ',')
                }
                Assert-Equal ([IO.File]::ReadAllText($target)) 'leave this host file alone'
                Assert-Equal $signed.Count 1
            } finally {
                foreach ($name in $noticesName, $coreName) {
                    $path = Join-Path $coreStage $name
                    if (Test-Link $path) {
                        if ($IsWindows) { [IO.Directory]::Delete($path) } else { [IO.File]::Delete($path) }
                    }
                }
            }
        }
    }

    Check 'the signature goes into latest.json only as the build wrote it for the version' {
        $endpoint = Get-UpdaterEndpoint
        $at = [datetime]::new(2026, 11, 7, 12, 30, 5, [DateTimeKind]::Utc)
        $made = { param($sig, $version = '1.9.10', $setup = 'tonarius_1.9.10_x64-setup.exe')
            New-UpdaterManifest -Version $version -CoreFingerprint '0123456789abcdef' -Signature $sig -SetupName $setup `
                -Endpoint $endpoint -Notes "Line one`nLine two" -PubDate $at }
        $sign = { param($manifest, $version = '1.9.10', $setup = 'tonarius_1.9.10_x64-setup.exe')
            Set-UpdaterManifestSignature -Manifest $manifest -Signature "c2lnbmF0dXJl`n" -Version $version -SetupName $setup -Endpoint $endpoint }
        Assert-Equal (& $sign (& $made '')) (& $made 'c2lnbmF0dXJl')
        Assert-Throws { & $sign (& $made 'old') } 'carries a signature already'
        Assert-Throws { & $sign (& $made '') '1.9.11' } "for version '1.9.10', not 1.9.11"
        Assert-Throws { & $sign (& $made '' '1.9.10' 'tonarius_1.9.1_x64-setup.exe') } 'points at'
        Assert-Throws { Set-UpdaterManifestSignature -Manifest (& $made '') -Signature ' ' -Version '1.9.10' -SetupName 'x' -Endpoint $endpoint } 'no signature'
        $json = & $made '' | ConvertFrom-Json -AsHashtable
        $json.platforms['darwin-aarch64'] = $json.platforms['windows-x86_64']
        Assert-Throws { & $sign ($json | ConvertTo-Json -Depth 5) } 'one platform'
        $json = & $made '' | ConvertFrom-Json -AsHashtable
        $json.extra = 1
        Assert-Throws { & $sign ($json | ConvertTo-Json -Depth 5) } 'has the fields'
        $json = & $made '' | ConvertFrom-Json -AsHashtable
        $json.pub_date = 'soon'
        Assert-Throws { & $sign ($json | ConvertTo-Json -Depth 5) } 'not a date'
    }

    Check 'the updater''s endpoint and key are read from updater.json, which the updater compiles in' {
        $source = Read-UpdaterSource
        Assert-Equal (Get-UpdaterEndpoint) $source.Endpoint
        Assert-Equal (Get-UpdaterPubkey) $source.Pubkey
        Assert-Equal (Get-RepoUrl) 'https://github.com/nrubinmosin/tonarius'
        Assert-Equal (Resolve-TrustedPubkey $source.Pubkey) $source.Pubkey
        # The one file both read: desktop/updater.rs takes its endpoint and key
        # from it and no other, and its own test holds the two to it.
        $updater = [IO.File]::ReadAllText((Join-Path $RepoRoot 'src-tauri/src/desktop/updater.rs')) -replace "`r`n", "`n"
        $updater = $updater.Substring(0, $updater.IndexOf("`n#[cfg(test)]`npub(crate) mod tests {"))
        Assert-Equal ([regex]::Matches($updater, 'include_str!\("\.\./\.\./updater\.json"\)').Count) 1
        $root = New-Item -ItemType Directory -Force (Join-Path $work 'source/src-tauri')
        Set-Content (Join-Path $root 'updater.json') '{"endpoint":"https://github.com/a/b/releases/latest/download/latest.json","pubkey":"x","extra":1}'
        Assert-Throws { Read-UpdaterSource (Split-Path $root) } 'endpoint and pubkey, and nothing else'
        Set-Content (Join-Path $root 'updater.json') '{"endpoint":"","pubkey":"x"}'
        Assert-Throws { Read-UpdaterSource (Split-Path $root) } 'has no endpoint'
    }

    # A signature in the signing's form, its signatures zeros: the form check
    # reads the lines, never the cryptography (OpenSSL checks that).
    $formed = {
        param([string]$Pubkey, [string]$Comment, [string]$Algorithm = 'ED', [int]$Global = 64)
        $key = [Convert]::FromBase64String(([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($Pubkey)) -split '\r?\n')[1])
        $bin = [byte[]]([Text.Encoding]::ASCII.GetBytes($Algorithm) + $key[2..9] + [byte[]]::new(64))
        $file = "untrusted comment: signature from tauri secret key`n$([Convert]::ToBase64String($bin))`ntrusted comment: $Comment`n$([Convert]::ToBase64String([byte[]]::new($Global)))`n"
        [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($file))
    }
    $ourComment = "timestamp:1795000000`tfile:tonarius_1.9.10_x64-setup.exe`tversion:1.9.10`tcore_fingerprint:0123456789abcdef"
    $fixtures = Join-Path $RepoRoot 'src-tauri/fixtures/updater'
    $fixture = { param($name) (Get-Content -LiteralPath (Join-Path $fixtures $name) -Raw).Trim() }
    $setupBytes = [Convert]::FromBase64String((& $fixture 'setup.b64'))
    # A key the Tauri CLI made with no password, and one in the same form with a
    # password, made by the release scripts (fixtures/updater/README.md).
    $fixtureKey = Join-Path $fixtures 'tauri.key'
    $fixturePub = & $fixture 'tauri.key.pub'
    $passwordKey = & $fixture 'password.key'
    $passwordPub = & $fixture 'password.key.pub'
    $password = 'tonarius fixture password'
    # One with a password beyond ASCII and beyond any ANSI code page: Latin, a
    # dash, Cyrillic and an emoji, as escapes (fixtures/updater/README.md).
    $unicodeKey = & $fixture 'unicode.key'
    $unicodePub = & $fixture 'unicode.key.pub'
    $unicodePassword = "T`u{F6}narius `u{2014} `u{43A}`u{43B}`u{44E}`u{447} `u{1F511} fixture"
    # What the release's signing made with tauri.key over the decoded setup as
    # tonarius_1.1.0_x64-setup.exe for 1.1.0 and the core 0123456789abcdef,
    # dated $signedAt; and one with the same key and date whose signer chose
    # its own nonces (fixtures/updater/README.md).
    $openSslSig = & $fixture 'release-1.1.0.sig'
    $chosenSig = & $fixture 'release-1.1.0.chosen-nonce.sig'
    $signedAt = { [DateTimeOffset]::FromUnixTimeSeconds(1798700400) }
    $openssl = Get-OpenSsl -ForKey
    # The decoded fixture under the name a release gives its installer.
    $setupCopy = {
        param([string]$Name)
        $dir = New-Item -ItemType Directory -Force (Join-Path $work $Name)
        $path = Join-Path $dir 'tonarius_1.1.0_x64-setup.exe'
        [IO.File]::WriteAllBytes($path, $setupBytes)
        $path
    }

    Check 'OpenSSL 3 and 4 are taken, an older or a later one and LibreSSL are not' {
        foreach ($version in 'OpenSSL 3.0.13 30 Jan 2024', 'OpenSSL 3.5.7 1 Jul 2026', 'OpenSSL 4.1.0 23 Oct 2026') {
            if (-not (Test-OpenSslVersion $version)) { throw "refused $version" }
        }
        foreach ($version in 'OpenSSL 1.1.1w  11 Sep 2023', 'OpenSSL 5.0.0 1 Jan 2030', 'OpenSSL 30.0.0', 'LibreSSL 3.3.6', '') {
            if (Test-OpenSslVersion $version) { throw "took '$version'" }
        }
    }

    Check 'the key is handled by the system''s OpenSSL alone, found with no PATH and no process run' {
        if ($IsWindows) {
            # Git for Windows' install, in either registry view, as the signing reads it.
            $installs = foreach ($view in [Microsoft.Win32.RegistryView]::Registry64, [Microsoft.Win32.RegistryView]::Registry32) {
                $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine, $view)
                $key = $base.OpenSubKey('SOFTWARE\GitForWindows')
                if ($key) { $key.GetValue('InstallPath'); $key.Dispose() }
                $base.Dispose()
            }
            $under = @($installs | Where-Object { $_ -and $openssl.StartsWith((Join-Path $_ ''), [StringComparison]::OrdinalIgnoreCase) })
            if (-not $under) { throw "signing takes $openssl, not one under Git for Windows' $($installs -join ' or ')" }
        } else {
            Assert-Equal $openssl '/usr/bin/openssl'
        }
        if (-not (Test-OpenSslVersion "$(& $openssl version)")) { throw "$openssl is not an OpenSSL the signing takes" }
        # Found the same with nothing on PATH, and with git, were it run,
        # failing the test: the lookup starts no process but OpenSSL's own.
        function git { throw 'git was run' }
        $path = $env:PATH
        try {
            $env:PATH = ''
            Assert-Equal (Get-OpenSsl -ForKey) $openssl
        } finally {
            $env:PATH = $path
        }
    }

    Check 'BLAKE2b is RFC 7693''s, the 512-bit one as OpenSSL makes it' {
        $hex = { param([byte[]]$b) [Convert]::ToHexString($b).ToLowerInvariant() }
        Assert-Equal (& $hex (Get-Blake2b ([Text.Encoding]::ASCII.GetBytes('abc')) 64)) 'ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923'
        Assert-Equal (& $hex (Get-Blake2b ([byte[]]@()) 32)) '0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8'
        $dir = New-Item -ItemType Directory -Force (Join-Path $work 'blake2b')
        foreach ($length in 0, 1, 127, 128, 129, 300) {
            $data = [byte[]]::new($length)
            for ($i = 0; $i -lt $length; $i++) { $data[$i] = ($i * 7 + 3) % 256 }
            $path = Join-Path $dir "$length.bin"
            [IO.File]::WriteAllBytes($path, $data)
            Assert-Equal (& $hex (Get-Blake2b $data 64)) (& $hex (Invoke-OpenSsl $openssl 'hashing' @('dgst', '-blake2b512', '-binary', $path)))
        }
        Assert-Throws { Get-Blake2b ([byte[]]@()) 65 } '1 to 64 bytes'
    }

    Check 'an updater key opens, with its password or none, and anything else is refused in fixed words' {
        $key = Read-UpdaterSecretKey $openssl (Get-Content -LiteralPath $fixtureKey -Raw) ''
        $pub = Read-UpdaterPubkey $fixturePub
        Assert-Equal ([Convert]::ToHexString($key.KeyId)) ([Convert]::ToHexString($pub.KeyId))
        Assert-Equal ([Convert]::ToHexString($key.Public)) ([Convert]::ToHexString($pub.Public))
        Assert-Equal $key.Seed.Length 32
        $withPassword = Read-UpdaterSecretKey $openssl $passwordKey $password
        Assert-Equal ([Convert]::ToHexString($withPassword.Public)) ([Convert]::ToHexString((Read-UpdaterPubkey $passwordPub).Public))
        # A password beyond ASCII is the UTF-8 bytes minisign derives the key
        # from: not another normalization of the text, nor what the ANSI code
        # page would make of it.
        $unicode = Read-UpdaterSecretKey $openssl $unicodeKey $unicodePassword
        Assert-Equal ([Convert]::ToHexString($unicode.Public)) ([Convert]::ToHexString((Read-UpdaterPubkey $unicodePub).Public))
        Assert-Equal ([Convert]::ToHexString($unicode.KeyId)) ([Convert]::ToHexString((Read-UpdaterPubkey $unicodePub).KeyId))
        $ansi = [Text.Encoding]::GetEncoding(1252).GetString([Text.Encoding]::GetEncoding(1252).GetBytes($unicodePassword))
        foreach ($wrong in $unicodePassword.Normalize([Text.NormalizationForm]::FormD), $ansi, $unicodePassword.Substring(0, 6)) {
            Assert-Throws { Read-UpdaterSecretKey $openssl $unicodeKey $wrong } 'the updater key does not open with the password given'
        }
        # What OpenSSL could not be handed whole on its input is refused, in
        # fixed words.
        foreach ($cut in "$password`n", "a`rb", "a`tb", "a$([char]0x1A)b", "a$([char]0)b") {
            try { Read-UpdaterSecretKey $openssl $passwordKey $cut; throw 'took it' } catch {
                Assert-Equal "$_" 'the updater key''s password has a line break or another control character, which OpenSSL cannot be handed on its input'
            }
        }
        Assert-Throws { Read-UpdaterSecretKey $openssl $passwordKey ('x' * 1024) } 'longer than the 1023 bytes'
        Assert-Throws { Read-UpdaterSecretKey $openssl $passwordKey "a$([char]0xD800)b" } 'not valid Unicode'
        # A key file with a line break after it, as an editor saves one.
        Read-UpdaterSecretKey $openssl "$(Get-Content -LiteralPath $fixtureKey -Raw)`n" '' | Out-Null
        foreach ($wrong in '', 'tonarius fixture password ', 'TONARIUS FIXTURE PASSWORD') {
            Assert-Throws { Read-UpdaterSecretKey $openssl $passwordKey $wrong } 'the updater key does not open with the password given'
        }
        Assert-Throws { Read-UpdaterSecretKey $openssl (Get-Content -LiteralPath $fixtureKey -Raw) 'a password' } 'the updater key does not open with the password given'
        # Not a key, or one whose public half is not its own: fixed words,
        # never the text given.
        foreach ($bad in 'not a key', $fixturePub, [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("untrusted comment: x`nAAAA`n"))) {
            try { Read-UpdaterSecretKey $openssl $bad ''; throw 'took it' } catch {
                Assert-Equal "$_" 'the updater key is not a secret key in the form `tauri signer generate` writes'
            }
        }
        # The public key in the file changed, the checksum made to match: the
        # seed's public key is not it.
        $text = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String((Get-Content -LiteralPath $fixtureKey -Raw).Trim())) -split "`n"
        $bin = [Convert]::FromBase64String($text[1])
        $stream = Get-ScryptStream $openssl ([byte[]]$bin[6..37]) (Get-MinisignScryptParams 1048576 33554432) ''
        $plain = [byte[]]::new(104)
        for ($i = 0; $i -lt 104; $i++) { $plain[$i] = $bin[54 + $i] -bxor $stream[$i] }
        $plain[40] = $plain[40] -bxor 1
        $sum = Get-Blake2b ([byte[]]([byte[]](0x45, 0x64) + $plain[0..71])) 32
        [Array]::Copy($sum, 0, $plain, 72, 32)
        for ($i = 0; $i -lt 104; $i++) { $bin[54 + $i] = $plain[$i] -bxor $stream[$i] }
        $damaged = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("$($text[0])`n$([Convert]::ToBase64String($bin))`n"))
        Assert-Throws { Read-UpdaterSecretKey $openssl $damaged '' } 'the public key it carries is not its own'
    }

    Check 'scrypt''s parameters are libsodium''s and minisign''s, and a key past what Tauri''s make is refused, saying so' {
        $params = Get-MinisignScryptParams 1048576 33554432
        Assert-Equal "$($params.LogN) $($params.R) $($params.P)" '15 8 1'
        # opslimit below memlimit / 32: N from opslimit, p 1 (libsodium's pickparams).
        $params = Get-MinisignScryptParams 65536 33554432
        Assert-Equal "$($params.LogN) $($params.R) $($params.P)" '11 8 1'
        # Above it: N from memlimit (1 MiB, N = 2^10), p from what opslimit leaves.
        $params = Get-MinisignScryptParams (512 * 1024 * 4) 1048576
        Assert-Equal "$($params.LogN) $($params.R) $($params.P)" '10 8 64'
        $refused = 'not ones the release scripts open: they take memlimit up to 1 GiB, N up to 2^20 and p up to 64'
        # p = 65: scrypt and minisign would take it; refused on purpose.
        Assert-Throws { Get-MinisignScryptParams (520 * 1024 * 4) 1048576 } $refused
        # (opslimit / 4) / N just past 2^32: minisign, narrowing it to 32 bits
        # first, would take p = 1, libsodium, capping it first, 2^30 - 1 over
        # 8; refused rather than opened either way.
        Assert-Throws { Get-MinisignScryptParams ([uint64]4294967304 * 4096) 1048576 } $refused
        Assert-Throws { Get-MinisignScryptParams 1048576 2147483648 } $refused
        Assert-Throws { Get-MinisignScryptParams ([uint64]::MaxValue) 1073741824 } $refused
    }

    Check 'neither the key nor its password is ever on OpenSSL''s command line, and the password only on its input' {
        $real = ${function:Invoke-OpenSsl}
        $runs = [System.Collections.Generic.List[object]]::new()
        # Shadows the function for what this test calls: PowerShell finds a
        # command in the caller's scopes first.
        function Invoke-OpenSsl {
            param([string]$OpenSsl, [string]$What, [string[]]$Arguments, [byte[]]$Stdin = @(), [hashtable]$Environment = @{})
            $runs.Add([pscustomobject]@{ Arguments = $Arguments -join ' '; Environment = $Environment.Clone(); Stdin = [byte[]]$Stdin.Clone() })
            & $real @PSBoundParameters
        }
        $key = Read-UpdaterSecretKey $openssl $passwordKey $password
        $path = & $setupCopy 'argv'
        New-UpdaterSignature -OpenSsl $openssl -Key $key -Path $path -Version '1.1.0' -Fingerprint '0123456789abcdef' -Work (Split-Path $path) -Now $signedAt | Out-Null
        $secrets = @($password, [Convert]::ToHexString($key.Seed), [Convert]::ToBase64String($key.Seed), $passwordKey.Substring(120, 40))
        $secrets += @($runs | ForEach-Object { $_.Environment.Values })
        if ($runs.Count -lt 4) { throw "only $($runs.Count) OpenSSL runs seen" }
        foreach ($run in $runs) {
            foreach ($secret in $secrets) {
                if ($run.Arguments.Contains($secret, [StringComparison]::OrdinalIgnoreCase)) { throw "a secret is on the command line: $($run.Arguments)" }
            }
        }
        $line = [Convert]::ToHexString([Text.Encoding]::UTF8.GetBytes("$password`n"))
        $passed = @($runs | Where-Object { [Convert]::ToHexString($_.Stdin) -ceq $line })
        Assert-Equal $passed.Count 1
        if ($passed[0].Arguments -notmatch '-pkeyopt_passin pass:stdin$') { throw 'the password is not taken from OpenSSL''s input' }
        foreach ($run in $runs) {
            if (@($run.Environment.Values) -contains $password) { throw 'the password is in an OpenSSL run''s environment' }
        }
        Assert-Equal @(Get-ChildItem -LiteralPath (Split-Path $path) -Filter '*.pem').Count 0
    }

    Check 'the release''s signing makes the fixture''s signature again, byte for byte, the same every time' {
        $key = Read-UpdaterSecretKey $openssl (Get-Content -LiteralPath $fixtureKey -Raw) ''
        $path = & $setupCopy 'again'
        $sign = { New-UpdaterSignature -OpenSsl $openssl -Key $key -Path $path -Version '1.1.0' -Fingerprint '0123456789abcdef' -Work (Split-Path $path) -Now $signedAt }
        $made = & $sign
        Assert-Equal $made.Signature $openSslSig
        Assert-Equal $made.Timestamp 1798700400
        Assert-Equal (& $sign).Signature $openSslSig
        Assert-UpdaterSignatureVerifies $path $made.Signature $fixturePub
    }

    Check 'a signature RFC 8032 does not make for the key is not used, valid or not' {
        $key = Read-UpdaterSecretKey $openssl (Get-Content -LiteralPath $fixtureKey -Raw) ''
        $setup = & $setupCopy 'signing-nonces'
        $hash = Invoke-OpenSsl $openssl 'hashing' @('dgst', '-blake2b512', '-binary', $setup)
        $sig = { param($s) [byte[]]([Convert]::FromBase64String(([Text.Encoding]::ASCII.GetString([Convert]::FromBase64String($s)) -split "`n")[1])[10..73]) }
        Assert-Rfc8032Signature $key.Seed $key.Public $hash (& $sig $openSslSig)
        # This one with the same key over the same installer verifies, but its
        # nonce is the signer's own choice: what a signer leaking the key would
        # make looks just like it.
        Assert-UpdaterSignatureVerifies $setup $chosenSig $fixturePub
        Assert-Throws { Assert-Rfc8032Signature $key.Seed $key.Public $hash (& $sig $chosenSig) } 'not the one RFC 8032 makes'
        $bent = & $sig $openSslSig
        $bent[40] = $bent[40] -bxor 1
        Assert-Throws { Assert-Rfc8032Signature $key.Seed $key.Public $hash $bent } 'not the one RFC 8032 makes'
    }

    Check 'only a signature in the signing''s form, for this installer, version and core, goes out' {
        $pubkey = Get-UpdaterPubkey
        $check = { param($sig, [Nullable[long]]$at) Assert-UpdaterSignatureForm $sig $pubkey 'tonarius_1.9.10_x64-setup.exe' '1.9.10' '0123456789abcdef' -Timestamp $at }
        & $check (& $formed $pubkey $ourComment) 1795000000
        & $check (& $formed $pubkey $ourComment) $null
        Assert-Throws { & $check (& $formed $pubkey $ourComment) 1795000001 } 'not dated as it was signed'
        Assert-Throws { & $check "$(& $formed $pubkey $ourComment)`n" $null } 'nothing around it'
        Assert-Throws { & $check " $(& $formed $pubkey $ourComment)" $null } 'nothing around it'
        # Legacy (over the file itself), another key, a short global signature.
        Assert-Throws { & $check (& $formed $pubkey $ourComment 'Ed') $null } 'not a prehashed'
        Assert-Throws { & $check (& $formed $fixturePub $ourComment) $null } 'another key id'
        Assert-Throws { & $check (& $formed $pubkey $ourComment 'ED' 63) $null } 'global signature'
        # A comment for another file, version or core, without the core, with
        # more, or with a timestamp of other digits or more of them.
        $arabicThree = [string][char]0x0663
        foreach ($comment in ($ourComment -replace '1\.9\.10_', '1.9.1_'), ($ourComment -replace 'version:1\.9\.10', 'version:1.9.1'),
            ($ourComment -replace 'abcdef$', 'abcdee'), ($ourComment -replace '\tcore_fingerprint:.*$', ''), "$ourComment`tx:y",
            ($ourComment -replace 'timestamp:\d+', 'timestamp:'), ($ourComment -replace 'timestamp:\d+', 'timestamp:17950000000'),
            ($ourComment -replace 'timestamp:\d+', 'timestamp:+1795000000'), ($ourComment -replace 'timestamp:\d+', 'timestamp: 1795000000')) {
            Assert-Throws { & $check (& $formed $pubkey $comment) $null } 'trusted comment'
        }
        Assert-Throws { & $check (& $formed $pubkey ($ourComment -replace 'timestamp:17', "timestamp:1$arabicThree")) $null } 'printable ASCII'
        # A date far ahead of this clock, without -Timestamp.
        Assert-Throws { & $check (& $formed $pubkey ($ourComment -replace 'timestamp:\d+', 'timestamp:9999999999')) $null } 'ahead of this clock'
        # More lines, or lines ended otherwise than minisign ends them.
        $text = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String((& $formed $pubkey $ourComment)))
        $again = { param($t) [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($t)) }
        Assert-Throws { & $check (& $again "$text`n") $null } 'does not have the 4 lines'
        Assert-Throws { & $check (& $again ($text -replace "`n", "`r`n")) $null } 'printable ASCII'
        # Another untrusted comment, refused in fixed words, not its own.
        try { & $check (& $again ($text -replace 'tauri secret key', 'someone')) $null; throw 'took it' } catch {
            Assert-Equal "$_" 'the signature''s untrusted comment is not Tauri''s'
        }
        Assert-UpdaterSignatureForm $openSslSig $fixturePub 'tonarius_1.1.0_x64-setup.exe' '1.1.0' '0123456789abcdef' -Timestamp 1798700400
        Assert-UpdaterSignatureForm $chosenSig $fixturePub 'tonarius_1.1.0_x64-setup.exe' '1.1.0' '0123456789abcdef' -Timestamp 1798700400
    }

    Check 'OpenSSL verifies a signature, and refuses other bytes, another comment or key' {
        $setup = & $setupCopy 'verify-signature'
        Assert-UpdaterSignatureVerifies $setup $openSslSig $fixturePub
        # One by a signer that chose its own nonces verifies the same way.
        Assert-UpdaterSignatureVerifies $setup $chosenSig $fixturePub
        $dir = New-Item -ItemType Directory -Force (Join-Path $work 'openssl')
        $other = Join-Path $dir 'other.bin'
        $bytes = [IO.File]::ReadAllBytes($setup); $bytes[5] = $bytes[5] -bxor 1
        [IO.File]::WriteAllBytes($other, $bytes)
        Assert-Throws { Assert-UpdaterSignatureVerifies $other $openSslSig $fixturePub } 'does not verify over the installer'
        # The comment changed after signing, the signatures left as they were.
        $text = [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String($openSslSig))
        $edited = [Convert]::ToBase64String([Text.Encoding]::ASCII.GetBytes(($text -replace '0123456789abcdef', 'fedcba9876543210')))
        Assert-Throws { Assert-UpdaterSignatureVerifies $setup $edited $fixturePub } 'not the one signed'
        # Another key, given the signature's key id so only the cryptography tells.
        Assert-Throws { Assert-UpdaterSignatureVerifies $setup $openSslSig $passwordPub } 'does not verify over the installer'
    }

    # A tree as the sign job checks it out, its updater.json holding the
    # fixture key's public half (or $Pubkey), and a bundle as the build leaves
    # it, with the decoded setup fixture as its installer.
    $signFixture = {
        param([string]$Name, [string]$Pubkey = $fixturePub)
        $root = Join-Path $work $Name
        New-Item -ItemType Directory -Force (Join-Path $root 'src-tauri') | Out-Null
        $source = Read-UpdaterSource
        [ordered]@{ endpoint = $source.Endpoint; pubkey = $Pubkey } | ConvertTo-Json | Set-Content (Join-Path $root $UpdaterSource)
        $bundle = New-Item -ItemType Directory -Force (Join-Path $root 'bundle')
        [IO.File]::WriteAllBytes((Join-Path $bundle 'tonarius_1.1.0_x64-setup.exe'), $setupBytes)
        # Same fixed x86-64 ELF header as artifact.rs's signature tests.
        $elf = [byte[]]::new(64)
        [array]::Copy([byte[]](127, 69, 76, 70, 2, 1, 1), $elf, 7)
        $elf[16] = 3
        $elf[18] = 62
        [IO.File]::WriteAllBytes((Join-Path $bundle (Get-LinuxCoreName '1.1.0')), $elf)
        New-UpdaterManifest -Version '1.1.0' -CoreFingerprint '0123456789abcdef' -Signature '' -SetupName 'tonarius_1.1.0_x64-setup.exe' `
            -Endpoint (Get-UpdaterEndpoint $root) | Set-Content (Join-Path $bundle 'latest.json') -Encoding utf8
        [pscustomobject]@{ Root = $root; Bundle = $bundle.FullName }
    }
    $sign = {
        param($f, [hashtable]$More = @{})
        $params = @{ Dir = $f.Bundle; Version = '1.1.0'; Root = $f.Root; Now = $signedAt }
        foreach ($name in $More.Keys) { $params[$name] = $More[$name] }
        Invoke-ReleaseSign @params
    }
    $sigOf = { param($f) Get-Content -LiteralPath (Join-Path $f.Bundle 'tonarius_1.1.0_x64-setup.exe.sig') -Raw }
    $signingWork = { param($f) @(Get-ChildItem -LiteralPath (Join-Path $f.Root 'src-tauri/target/release-signing') -Recurse -Force -ErrorAction SilentlyContinue) }
    $unsigned = {
        param($f)
        Assert-Equal (Test-Path -LiteralPath (Join-Path $f.Bundle 'tonarius_1.1.0_x64-setup.exe.sig')) $false
        Assert-Equal (Test-Path -LiteralPath (Join-Path $f.Bundle "$(Get-LinuxCoreName '1.1.0').sig")) $false
        Assert-Equal ((Get-Content -LiteralPath (Join-Path $f.Bundle 'latest.json') -Raw | ConvertFrom-Json).platforms.'windows-x86_64'.signature) ''
        Assert-Equal (& $signingWork $f).Count 0
    }
    # The release environment's secrets, set for $Block alone.
    $withSecrets = {
        param([string]$Key, [string]$Password, [scriptblock]$Block)
        $env:TAURI_SIGNING_PRIVATE_KEY = $Key
        $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $Password
        try { & $Block } finally {
            Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
        }
    }

    Check 'the release key file signs the installer, OpenSSL checks it, and latest.json takes it' {
        $f = & $signFixture 'sign-file'
        & $sign $f @{ UpdaterKey = $fixtureKey }
        Assert-Equal (& $sigOf $f) $openSslSig
        $manifest = Get-Content -LiteralPath (Join-Path $f.Bundle 'latest.json') -Raw | ConvertFrom-Json
        Assert-Equal $manifest.platforms.'windows-x86_64'.signature $openSslSig
        Assert-Equal $manifest.core_fingerprint '0123456789abcdef'
        Assert-Equal (& $signingWork $f).Count 0
        # The draft check makes the same checks from the published files, which
        # the installer's .sig is not one of.
        $sigFile = Join-Path $f.Bundle 'tonarius_1.1.0_x64-setup.exe.sig'
        $manifestFile = Join-Path $f.Bundle 'latest.json'
        $signedManifest = [IO.File]::ReadAllText($manifestFile)
        Rename-Item -LiteralPath $sigFile 'aside'
        Assert-ReleaseSignature $f.Bundle '1.1.0' -Root $f.Root
        [IO.File]::WriteAllText($manifestFile, $signedManifest.Replace($openSslSig, ''))
        Assert-Throws { Assert-ReleaseSignature $f.Bundle '1.1.0' -Root $f.Root } 'latest.json carries no signature'
        [IO.File]::WriteAllText($manifestFile, $signedManifest.Replace($openSslSig, (& $formed $passwordPub "timestamp:1798700400`tfile:tonarius_1.1.0_x64-setup.exe`tversion:1.1.0`tcore_fingerprint:0123456789abcdef")))
        Assert-Throws { Assert-ReleaseSignature $f.Bundle '1.1.0' -Root $f.Root } 'another key id'
        [IO.File]::WriteAllText($manifestFile, $signedManifest)
        Rename-Item -LiteralPath (Join-Path $f.Bundle 'aside') 'tonarius_1.1.0_x64-setup.exe.sig'
        Assert-Throws { Assert-ReleaseSignature $f.Bundle '1.1.0' -Pubkey $passwordPub -Root $f.Root } 'another key id'
        $core = Join-Path $f.Bundle (Get-LinuxCoreName '1.1.0')
        $coreSig = Get-Content -LiteralPath "$core.sig" -Raw
        $setup = Join-Path $f.Bundle 'tonarius_1.1.0_x64-setup.exe'
        Assert-Throws { Assert-UpdaterSignatureVerifies $core $coreSig $fixturePub $f.Root } 'does not verify'
        Assert-Throws { Assert-UpdaterSignatureVerifies $setup $coreSig $fixturePub $f.Root } 'does not verify'
        Assert-Throws { Assert-UpdaterSignatureForm $openSslSig $fixturePub (Split-Path -Leaf $core) '1.1.0' -EnvironmentCore } 'trusted comment'
        $frame = Join-Path $f.Root 'core-frame'
        Write-LinuxCoreSigningFrame $core $frame
        $hash = Invoke-OpenSsl $openssl 'hashing the framed fixture' @('dgst', '-blake2b512', '-binary', $frame)
        Assert-Equal ([Convert]::ToHexString($hash).ToLowerInvariant()) '0c71321816348e2e50e74451c31efb92600b52161602f93cea056812ab2d7cf625077abc3b5e1a0543ab519c7e97a03f75789f847cb6db913697b6e70a6072f4'
        Assert-Throws { & $sign $f @{ UpdaterKey = $fixtureKey } } 'is signed already'
    }

    Check 'the release environment''s key signs with its password, and a wrong one signs nothing' {
        $f = & $signFixture 'sign-secret' $passwordPub
        & $withSecrets $passwordKey 'wrong' { Assert-Throws { & $sign $f } 'does not open with the password given' }
        & $unsigned $f
        & $withSecrets $passwordKey $password { & $sign $f }
        Assert-UpdaterSignatureVerifies (Join-Path $f.Bundle 'tonarius_1.1.0_x64-setup.exe') (& $sigOf $f) $passwordPub
        Assert-ReleaseSignature $f.Bundle '1.1.0' -Root $f.Root
    }

    Check 'a key installed copies would refuse signs nothing, and a rotation''s bridge is checked against the trusted key' {
        # The release embeds another key; the signature is by the old one.
        $newKey = Join-Path $work 'bridge/updater.key'
        $embedded = New-UpdaterKey $newKey
        $f = & $signFixture 'sign-bridge' $embedded
        Assert-Throws { & $sign $f @{ UpdaterKey = $fixtureKey } } 'is not the one the signature is checked against'
        & $unsigned $f
        Assert-Throws { & $sign $f @{ UpdaterKey = $fixtureKey; TrustedPubkey = $fixturePub } } 'a rotation bridge needs the key'
        Assert-Throws { & $sign $f @{ UpdaterKey = $fixtureKey; TrustedPubkey = $fixturePub; LinuxCoreKey = $fixtureKey } } 'does not match the key this release embeds'
        & $unsigned $f
        & $sign $f @{ UpdaterKey = $fixtureKey; TrustedPubkey = $fixturePub; LinuxCoreKey = $newKey }
        Assert-Equal (& $sigOf $f) $openSslSig
        Assert-ReleaseSignature $f.Bundle '1.1.0' -Pubkey $fixturePub -Root $f.Root
        $core = Join-Path $f.Bundle (Get-LinuxCoreName '1.1.0')
        $coreSig = Get-Content -LiteralPath "$core.sig" -Raw
        Assert-Throws { Assert-UpdaterSignatureForm $coreSig $fixturePub (Split-Path -Leaf $core) '1.1.0' -EnvironmentCore } 'another key id'
    }

    Check 'a throwaway key is made for the run, signs, and is what the signature is checked against' {
        $f = & $signFixture 'sign-throwaway'
        & $withSecrets 'the real key' '' { & $sign $f @{ Throwaway = $true } }
        $sig = & $sigOf $f
        $lines = [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String($sig)) -split "`n"
        if ([Convert]::ToHexString([byte[]]([Convert]::FromBase64String($lines[1])[2..9])) -ceq [Convert]::ToHexString((Read-UpdaterPubkey $fixturePub).KeyId)) {
            throw 'the throwaway signature is under the release key'
        }
        Assert-Equal $lines[2] "trusted comment: timestamp:1798700400`tfile:tonarius_1.1.0_x64-setup.exe`tversion:1.1.0`tcore_fingerprint:0123456789abcdef"
        $sig = Get-Content -LiteralPath (Join-Path $f.Bundle "$(Get-LinuxCoreName '1.1.0').sig") -Raw
        $coreLines = [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String($sig)) -split "`n"
        Assert-Equal $coreLines[2] "trusted comment: timestamp:1798700400`tpurpose:environment-core`ttonarius_version:1.1.0`ttarget:linux-x86_64`tfile:tonarius-1.1.0-linux-x86_64"
        Assert-Equal ([Convert]::ToHexString([byte[]]([Convert]::FromBase64String($coreLines[1])[2..9]))) ([Convert]::ToHexString([byte[]]([Convert]::FromBase64String($lines[1])[2..9])))
        Assert-Equal (Get-Content -LiteralPath (Join-Path $f.Bundle 'latest.json') -Raw | ConvertFrom-Json).platforms.'windows-x86_64'.signature (& $sigOf $f)
        Assert-Equal (& $signingWork $f).Count 0
    }

    Check 'the trusted comment is dated as it is signed, the key open and handed to OpenSSL' {
        $f = & $signFixture 'sign-dated'
        $root = $f.Root
        $asked = [System.Collections.Generic.List[bool]]::new()
        $clock = {
            $asked.Add(@(Get-ChildItem -LiteralPath (Join-Path $root 'src-tauri/target/release-signing') -Recurse -Filter 'signing-key.pem').Count -eq 1)
            [DateTimeOffset]::FromUnixTimeSeconds(1800000000)
        }.GetNewClosure()
        & $sign $f @{ UpdaterKey = $fixtureKey; Now = $clock }
        Assert-Equal ($asked -join ',') 'True,True'
        $lines = [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String((& $sigOf $f))) -split "`n"
        if (-not $lines[2].StartsWith("trusted comment: timestamp:1800000000`t")) { throw "dated otherwise: $($lines[2])" }
    }

    Check 'a bundle that changes while it is signed is refused' {
        $f = & $signFixture 'sign-changed'
        $bundle = $f.Bundle
        $planting = { Set-Content (Join-Path $bundle 'planted.exe') 'x' -NoNewline; [DateTimeOffset]::FromUnixTimeSeconds(1798700400) }.GetNewClosure()
        Assert-Throws { & $sign $f @{ UpdaterKey = $fixtureKey; Now = $planting } } 'changed while the release was signed'
        Assert-Equal (Test-Path -LiteralPath (Join-Path $f.Bundle 'tonarius_1.1.0_x64-setup.exe.sig')) $false
        Assert-Equal (& $signingWork $f).Count 0
    }

    Check 'nothing is signed without a key or a core fingerprint' {
        $f = & $signFixture 'sign-nothing'
        & $withSecrets '' '' { Assert-Throws { & $sign $f } 'needs the updater''s private key' }
        Assert-Throws { & $sign $f @{ UpdaterKey = (Join-Path $f.Root 'missing.key') } } 'no updater key at'
        & $withSecrets 'not a key' '' { Assert-Throws { & $sign $f } 'not a secret key in the form' }
        $manifest = Join-Path $f.Bundle 'latest.json'
        (Get-Content -LiteralPath $manifest -Raw) -replace '0123456789abcdef', 'NOTAFINGERPRINT0' | Set-Content -LiteralPath $manifest
        Assert-Throws { & $sign $f @{ UpdaterKey = $fixtureKey } } 'not a core fingerprint'
        & $unsigned $f
    }

    Check 'a rotation''s new key is in the Tauri CLI''s form, readable by this user alone, and signs' {
        $path = Join-Path $work 'rotation/updater.key'
        $pubkey = New-UpdaterKey $path
        Assert-Equal (Get-Content -LiteralPath "$path.pub" -Raw) $pubkey
        Resolve-TrustedPubkey $pubkey | Out-Null
        $secret = Get-Content -LiteralPath $path -Raw
        Assert-Equal ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($secret)) -split "`n")[0] 'untrusted comment: rsign encrypted secret key'
        if ($IsWindows) {
            # Protected, nothing inherited from the folder: this user, SYSTEM
            # and Administrators alone, as Tonarius's private files.
            # Windows writes the ACEs back in an order of its own.
            $sddl = [IO.FileSystemAclExtensions]::GetAccessControl([IO.FileInfo]::new($path)).GetSecurityDescriptorSddlForm('Access')
            $aces = { param($d) (@([regex]::Matches($d, '\([^)]*\)') | ForEach-Object Value | Sort-Object) -join '') }
            Assert-Equal (& $aces $sddl) (& $aces (Get-PrivateSddl))
            if ($sddl -cnotmatch '^D:P\(') { throw "the key's DACL is not protected: $sddl" }
        } else {
            Assert-Equal ([IO.File]::GetUnixFileMode($path)) ([IO.UnixFileMode]'UserRead, UserWrite')
        }
        Assert-Throws { New-UpdaterKey $path } 'there already'
        if ($IsWindows) {
            # This folder's volume keeps permissions; one that keeps none
            # (FAT, exFAT) is refused before any key file is there.
            Assert-Equal (Test-PersistentAcls (Split-Path $path)) $true
            function Test-PersistentAcls { $false }
            $fat = Join-Path $work 'rotation-fat/updater.key'
            Assert-Throws { New-UpdaterKey $fat } 'its volume keeps no file permissions'
            Assert-Equal (Test-Path -LiteralPath $fat) $false
            Assert-Equal (Test-Path -LiteralPath "$fat.pub") $false
        }
        $f = & $signFixture 'sign-rotated' $pubkey
        & $sign $f @{ UpdaterKey = $path }
        Assert-ReleaseSignature $f.Bundle '1.1.0' -Root $f.Root
    }

    Check 'the bundle is held to the build''s checksums, file for file' {
        $dir = New-Item -ItemType Directory -Force (Join-Path $work 'sums')
        Set-Content (Join-Path $dir 'tonarius_1.9.10_x64-setup.exe') 'setup' -NoNewline
        Set-Content (Join-Path $dir 'latest.json') '{}' -NoNewline
        $sha = { param($text) [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($text))).ToLowerInvariant() }
        $sums = "$(& $sha 'setup')  tonarius_1.9.10_x64-setup.exe`n$(& $sha '{}')  latest.json`n"
        Assert-AssetChecksums $dir $sums
        Assert-AssetChecksums $dir ($sums -replace '  latest', ' *latest')
        Set-Content (Join-Path $dir 'latest.json') '{"x":1}' -NoNewline
        Assert-Throws { Assert-AssetChecksums $dir $sums } 'latest.json has sha256'
        Set-Content (Join-Path $dir 'latest.json') '{}' -NoNewline
        Set-Content (Join-Path $dir 'tonarius_1.9.10_x64-setup.exe.sig') 'x'
        Assert-Throws { Assert-AssetChecksums $dir $sums } 'do not list: tonarius_1.9.10_x64-setup.exe.sig'
        Remove-Item -LiteralPath (Join-Path $dir 'tonarius_1.9.10_x64-setup.exe.sig')
        Remove-Item -LiteralPath (Join-Path $dir 'latest.json')
        Assert-Throws { Assert-AssetChecksums $dir $sums } 'latest.json is missing'
        Assert-Throws { Assert-AssetChecksums $dir '' } 'no checksums'
        Assert-Throws { Assert-AssetChecksums $dir "$(& $sha 'setup')  ../setup.exe" } 'not a sha256sum line'
        # A name of another case is another file.
        Set-Content (Join-Path $dir 'latest.json') '{}' -NoNewline
        Assert-Throws { Assert-AssetChecksums $dir ($sums -creplace 'latest', 'Latest') } 'do not list: latest.json'
        # A link is refused, whatever it leads to.
        if (-not $IsWindows) {
            Move-Item (Join-Path $dir 'latest.json') (Join-Path $work 'elsewhere.json')
            New-Item -ItemType SymbolicLink -Path (Join-Path $dir 'latest.json') -Target (Join-Path $work 'elsewhere.json') | Out-Null
            Assert-Throws { Assert-AssetChecksums $dir $sums } 'latest.json in'
        }
    }

    # What the sbom job hands over for 1.2.3, in a new folder.
    $newDocuments = {
        param([string]$Name)
        $dir = New-Item -ItemType Directory (Join-Path $work $Name)
        $bom = '{"bomFormat":"CycloneDX","specVersion":"1.5","serialNumber":"urn:uuid:755d855a-6e1c-4bd8-84fe-56baa8b7d251","x":"' + ('x' * 2KB) + '"}'
        $notices = "Third-party notices for Tonarius 1.2.3`n" + ('text ' * 1KB)
        foreach ($target in '', 'linux-x86_64-') {
            [IO.File]::WriteAllText((Join-Path $dir "tonarius-1.2.3-${target}cargo.cdx.json"), $bom)
            [IO.File]::WriteAllText((Join-Path $dir "tonarius-1.2.3-${target}third-party-notices.txt"), $notices)
        }
        $dir.FullName
    }
    # A folder's checksums, as a job hands them over.
    $sumsOf = {
        param([string]$Dir)
        (Get-ChildItem -LiteralPath $Dir -File | ForEach-Object { "$((Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant())  $($_.Name)" }) -join "`n"
    }

    Check 'the SBOMs and notices are the four files expected, each plain, of a sane size and this version''s' {
        $dir = & $newDocuments 'documents'
        Assert-ReleaseDocuments $dir '1.2.3'
        Assert-Throws { Assert-ReleaseDocuments $dir '1.2.4' } 'holds more than the SBOMs and notices'

        foreach ($name in 'tonarius_1.2.3_x64-setup.exe', 'latest.json', '.hidden', 'TONARIUS-1.2.3-cargo.cdx.json.txt') {
            $extra = Join-Path $dir $name
            Set-Content -LiteralPath $extra 'x'
            Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } "notices: $name"
            Remove-Item -LiteralPath $extra -Force
        }
        $file = Join-Path $dir 'tonarius-1.2.3-cargo.cdx.json'
        $good = [IO.File]::ReadAllText($file)
        Remove-Item -LiteralPath $file
        Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } 'tonarius-1.2.3-cargo.cdx.json is missing'
        New-Item -ItemType Directory $file | Out-Null
        Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } 'not a plain file'
        Remove-Item -LiteralPath $file
        if (-not $IsWindows) {
            [IO.File]::WriteAllText((Join-Path $work 'linked.json'), $good)
            New-Item -ItemType SymbolicLink -Path $file -Target (Join-Path $work 'linked.json') | Out-Null
            Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } 'not a plain file'
            Remove-Item -LiteralPath $file
        }
        [IO.File]::WriteAllText($file, '{}')
        Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } 'has 2 bytes'
        $stream = [IO.File]::Create($file)
        try { $stream.SetLength(16MB + 1) } finally { $stream.Dispose() }
        Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } 'not 1 KB to 16 MB'
        [IO.File]::WriteAllText($file, $good.Replace('CycloneDX', 'Other'))
        Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } 'not CycloneDX'
        [IO.File]::WriteAllText($file, $good)
        $notices = Join-Path $dir 'tonarius-1.2.3-linux-x86_64-third-party-notices.txt'
        [IO.File]::WriteAllText($notices, [IO.File]::ReadAllText($notices).Replace('Tonarius 1.2.3', 'Tonarius 1.2.2'))
        Assert-Throws { Assert-ReleaseDocuments $dir '1.2.3' } 'does not open as the notices of Tonarius 1.2.3'
    }

    Check 'the licenses zip is the same for the same files, and holds them alone' {
        $names = @(Get-ReleaseDocumentNames '1.2.3')
        $one = & $newDocuments 'zip-one'
        $zip = Join-Path $one 'tonarius-1.2.3-licenses.zip'
        New-ReleaseLicenses $one $names $zip
        # Made later, of files with other dates and named in another order.
        $two = & $newDocuments 'zip-two'
        foreach ($file in Get-ChildItem -LiteralPath $two -File) { $file.LastWriteTimeUtc = [datetime]::new(2020, 5, 17, 3, 4, 5, [DateTimeKind]::Utc) }
        [array]::Reverse($names)
        $again = Join-Path $two 'tonarius-1.2.3-licenses.zip'
        New-ReleaseLicenses $two $names $again
        Assert-Equal (Get-FileHash -LiteralPath $again).Hash (Get-FileHash -LiteralPath $zip).Hash
        $held = & $unzip $zip
        Assert-Equal ($held.Keys -join ',') 'tonarius-1.2.3-cargo.cdx.json,tonarius-1.2.3-linux-x86_64-cargo.cdx.json,tonarius-1.2.3-linux-x86_64-third-party-notices.txt,tonarius-1.2.3-third-party-notices.txt'
        foreach ($name in $names) { Assert-Equal $held[$name] ([IO.File]::ReadAllText((Join-Path $one $name))) }
        # Stored as they are: the size is the files' and their headers'.
        $size = 22 + ($names | ForEach-Object { (Get-Item -LiteralPath (Join-Path $one $_)).Length + 76 + 2 * $_.Length } | Measure-Object -Sum).Sum
        Assert-Equal (Get-Item -LiteralPath $zip).Length $size
        Assert-Throws { New-ReleaseLicenses $one $names $zip } 'already exists'

        # Beside the four files it has to be the zip they make.
        Assert-ReleaseDocuments $one '1.2.3' -Zipped
        Assert-Throws { Assert-ReleaseDocuments $one '1.2.3' } 'notices: tonarius-1.2.3-licenses.zip'
        $good = [IO.File]::ReadAllBytes($zip)
        [IO.File]::WriteAllBytes($zip, [byte[]]($good + 0))
        Assert-Throws { Assert-ReleaseDocuments $one '1.2.3' -Zipped } 'is not the zip the SBOMs and notices beside it make'
        Remove-Item -LiteralPath $zip
        New-ReleaseLicenses $one @($names[0..2]) $zip
        Assert-Throws { Assert-ReleaseDocuments $one '1.2.3' -Zipped } 'is not the zip the SBOMs and notices beside it make'
        Remove-Item -LiteralPath $zip
        Assert-Throws { Assert-ReleaseDocuments $one '1.2.3' -Zipped } 'tonarius-1.2.3-licenses.zip is missing'
        New-Item -ItemType Directory $zip | Out-Null
        Assert-Throws { Assert-ReleaseDocuments $one '1.2.3' -Zipped } 'not a plain file'
    }

    Check 'the assets are the five published, as sign and sbom gave their checksums, and SHA256SUMS is those checksums' {
        $signed = (New-Item -ItemType Directory (Join-Path $work 'join-signed')).FullName
        $signedNames = 'tonarius_1.2.3_x64-setup.exe', 'tonarius_1.2.3_x64-setup.exe.sig', 'tonarius-1.2.3-linux-x86_64', 'tonarius-1.2.3-linux-x86_64.sig', 'latest.json'
        $manifestOf = { param([string]$Signature) @{ version = '1.2.3'; platforms = @{ 'windows-x86_64' = @{ signature = $Signature } } } | ConvertTo-Json -Depth 5 }
        foreach ($name in $signedNames) { [IO.File]::WriteAllText((Join-Path $signed $name), "signed $name") }
        $manifestFile = Join-Path $signed 'latest.json'
        $manifest = & $manifestOf "signed $($signedNames[1])"
        [IO.File]::WriteAllText($manifestFile, $manifest)
        $documents = & $newDocuments 'join-documents'
        $zipName = 'tonarius-1.2.3-licenses.zip'
        New-ReleaseLicenses $documents (Get-ReleaseDocumentNames '1.2.3') (Join-Path $documents $zipName)
        $sumsFile = Join-Path $work 'join-SHA256SUMS'
        $given = @{ Version = '1.2.3'; Signed = $true; SignedDir = $signed; SignedSums = (& $sumsOf $signed); DocumentsDir = $documents; DocumentsSums = (& $sumsOf $documents); SumsFile = $sumsFile }
        $out = Join-Path $work 'join-out'
        Join-ReleaseAssets @given -Out $out
        $names = [string[]]('tonarius_1.2.3_x64-setup.exe', 'latest.json', 'tonarius-1.2.3-linux-x86_64', 'tonarius-1.2.3-linux-x86_64.sig', $zipName)
        [array]::Sort($names, [StringComparer]::Ordinal)
        $published = [string[]]@(Get-ChildItem -LiteralPath $out -Force | ForEach-Object Name)
        [array]::Sort($published, [StringComparer]::Ordinal)
        Assert-Equal ($published -join ',') ($names -join ',')
        $want = ($names | ForEach-Object { "$((Get-FileHash -LiteralPath (Join-Path $out $_)).Hash.ToLowerInvariant())  $_`n" }) -join ''
        Assert-Equal ([IO.File]::ReadAllText($sumsFile)) $want
        Assert-Throws { Join-ReleaseAssets @given -Out $out } 'is there already'
        Remove-Item -LiteralPath $sumsFile

        # Each refusal leaves nothing to attest.
        $refused = Join-Path $work 'join-refused'
        $refuse = {
            param([string]$Like)
            Assert-Throws { Join-ReleaseAssets @given -Out $refused } $Like
            Assert-Equal (Test-Path -LiteralPath $refused) $false
            Assert-Equal (Test-Path -LiteralPath $sumsFile) $false
        }
        $setup = Join-Path $signed $signedNames[0]
        [IO.File]::WriteAllText($setup, 'another')
        & $refuse 'x64-setup.exe has sha256'
        [IO.File]::WriteAllText($setup, "signed $($signedNames[0])")
        # The signed files by name, though the checksums list what is there.
        $resum = { $given.SignedSums = & $sumsOf $signed }
        $extra = Join-Path $signed 'extra.exe'
        [IO.File]::WriteAllText($extra, 'x')
        & $resum
        & $refuse 'not one of them: extra.exe'
        Remove-Item -LiteralPath $extra
        foreach ($name in $signedNames) {
            Move-Item -LiteralPath (Join-Path $signed $name) (Join-Path $work 'join-aside')
            & $resum
            & $refuse "missing or not one of them: $name"
            Move-Item -LiteralPath (Join-Path $work 'join-aside') (Join-Path $signed $name)
        }
        # latest.json has to carry the .sig that is left out.
        foreach ($other in 'another signature', '') {
            [IO.File]::WriteAllText($manifestFile, (& $manifestOf $other))
            & $resum
            & $refuse 'latest.json carries another signature than tonarius_1.2.3_x64-setup.exe.sig'
        }
        [IO.File]::WriteAllText("$setup.sig", '')
        & $resum
        & $refuse 'tonarius_1.2.3_x64-setup.exe.sig is empty'
        [IO.File]::WriteAllText("$setup.sig", "signed $($signedNames[1])")
        [IO.File]::WriteAllText($manifestFile, $manifest)
        & $resum
        # A signed asset's name among the documents, even one listed there.
        Copy-Item -LiteralPath (Join-Path $signed 'latest.json') $documents
        & $refuse 'notices: latest.json'
        $given.DocumentsSums = & $sumsOf $documents
        & $refuse 'notices: latest.json'
        Remove-Item -LiteralPath (Join-Path $documents 'latest.json')
        & $refuse 'latest.json is missing'
        $given.DocumentsSums = & $sumsOf $documents
        # A notices file changed after the zip was made, listed so or not.
        Add-Content -LiteralPath (Join-Path $documents 'tonarius-1.2.3-third-party-notices.txt') 'more'
        & $refuse 'is not the zip the SBOMs and notices beside it make'
        Remove-Item -LiteralPath (Join-Path $documents $zipName)
        New-ReleaseLicenses $documents (Get-ReleaseDocumentNames '1.2.3') (Join-Path $documents $zipName)
        & $refuse 'has sha256'
        $given.DocumentsSums = & $sumsOf $documents
        $sums = $given.SignedSums
        $given.SignedSums = ''
        & $refuse 'no checksums'
        $given.SignedSums = $sums
        Join-ReleaseAssets @given -Out $refused

        # A dry run without the key: no .sig files, an empty signature, and
        # neither passes for the other.
        Remove-Item -LiteralPath $sumsFile
        $refused = Join-Path $work 'join-unsigned'
        $given.Signed = $false
        & $refuse 'the unsigned bundle should hold'
        Remove-Item -LiteralPath "$setup.sig", (Join-Path $signed 'tonarius-1.2.3-linux-x86_64.sig')
        & $resum
        & $refuse 'latest.json carries a signature in a run that signs nothing'
        [IO.File]::WriteAllText($manifestFile, (& $manifestOf ''))
        & $resum
        $given.Signed = $true
        & $refuse 'the signed bundle should hold'
        $given.Signed = $false
        Join-ReleaseAssets @given -Out $refused
        Assert-Equal @(Get-ChildItem -LiteralPath $refused -Force).Count 4
    }

    Check 'release.yml keeps the key in the sign job, and the sign job as allowed' {
        $text = [IO.File]::ReadAllText((Join-Path $RepoRoot '.github/workflows/release.yml')) -replace "`r`n", "`n"
        $workflow = Read-WorkflowJobs $text
        Assert-Equal ($workflow.Jobs.Keys -join ',') 'verify,build,sign,sbom,attest,publish'
        Assert-ReleaseWorkflow $text

        # Each breach, as an edit of the real file.
        $edit = { param($from, $to) if (-not $text.Contains($from)) { throw "no '$from' in release.yml" }; $text.Replace($from, $to) }
        $beforeSign = '      # The key goes to this step alone'
        $signRun = '        run: ./scripts/release-sign.ps1 -Dir "$env:RUNNER_TEMP/assets" -Version $env:VERSION -RequireTrustedPubkey'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $beforeSign "      - name: Install`n        run: |`n          echo ready`n          pnpm install --frozen-lockfile`n$beforeSign") } 'sign has 9 steps'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $beforeSign "      - uses: actions/setup-node@0123456789abcdef0123456789abcdef01234567`n$beforeSign") } 'sign has 9 steps'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $signRun "$signRun`n          pnpm install") } 'run is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $signRun "        run: `${{ format('{0}{1} install', 'pn', 'pm') }}") } 'run is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $signRun ($signRun -replace ' -RequireTrustedPubkey', '')) } 'run is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $signRun '        run: *command') } 'anchor, alias'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '      - name: Sign the installer and Linux core' '      - name: &step Sign the installer and Linux core') } 'anchor, alias'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit "        if: needs.verify.outputs.signed == 'true'" "        <<: *defaults`n        if: needs.verify.outputs.signed == 'true'") } 'anchor, alias'
        Assert-Throws {
            Assert-ReleaseWorkflow (& $edit '          VERSION: ${{ needs.verify.outputs.version }}' "          VERSION: `${{ needs.verify.outputs.version }}`n          BASH_ENV: `${{ format('x') }}")
        } 'env is not the one allowed'
        # The check of the security runs is there, and the token is its alone.
        $keyEnv = '          TONARIUS_UPDATER_TRUSTED_PUBKEY:'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $keyEnv "          GH_TOKEN: `${{ github.token }}`n$keyEnv") } 'env is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit ' -Ref $env:GITHUB_REF' ' -Ref $env:GITHUB_REF || $true') } 'run is not the one allowed'
        $named = '      - name: The security checks passed on this commit within a day'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $named "$named`n        continue-on-error: true") } 'step 4 has the keys'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit "          sparse-checkout-cone-mode: false`n" '') } 'with is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit "    runs-on: ubuntu-24.04`n    timeout-minutes: 95" "    runs-on: ubuntu-24.04`n    container: node:24`n    timeout-minutes: 95") } 'settings are not the ones allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit "    environment: `${{ needs.verify.outputs.signed == 'true' && 'release' || '' }}`n" '') } 'settings are not the ones allowed'
        Assert-Throws {
            Assert-ReleaseWorkflow (& $edit '        run: ./scripts/build-windows.ps1 -Installer' "        env:`n          KEY: `${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}`n        run: ./scripts/build-windows.ps1 -Installer")
        } 'the build job references a secret'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit "  build:`n    needs: verify`n" "  build:`n    needs: verify`n    environment: release`n") } 'the build job references'
    }

    Check 'release.yml holds every artifact to the checksums its job gave' {
        $text = [IO.File]::ReadAllText((Join-Path $RepoRoot '.github/workflows/release.yml')) -replace "`r`n", "`n"
        Assert-ReleaseWorkflow $text
        $edit = { param($from, $to) if (-not $text.Contains($from)) { throw "no '$from' in release.yml" }; $text.Replace($from, $to) }
        # The two artifacts in one folder; a checksum from nowhere, or from another job.
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '          path: ${{ runner.temp }}/signed' '          path: ${{ runner.temp }}/sbom') } 'attest step 2''s with is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '          SIGNED_SUMS: ${{ needs.sign.outputs.sums }}' '          SIGNED_SUMS: ${{ needs.sbom.outputs.sums }}') } 'attest step 4''s env is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '          SIGNED: ${{ needs.verify.outputs.signed }}' '          SIGNED: ${{ needs.verify.outputs.publish }}') } 'attest step 4''s env is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '          subject-checksums: ${{ runner.temp }}/SHA256SUMS' '          subject-path: assets/*') } 'attest step 6''s with is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '      # What publish has to find' "      - run: ./scripts/sbom.ps1 -Out assets`n      # What publish has to find") } 'attest has 10 steps'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '          Assert-ReleaseDocuments "$env:RUNNER_TEMP/sbom" $env:VERSION' '          Get-ChildItem "$env:RUNNER_TEMP/sbom"') } 'the end of sbom step 1''s run is not the one allowed'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '          SUMS: ${{ needs.attest.outputs.sums }}' '          SUMS: ${{ needs.sign.outputs.sums }}') } 'publish after its checkout step 2''s env is not the one allowed'
        $asks = '          Assert-GitHubTag $env:GH_REPO $env:TAG $env:GITHUB_SHA'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit "$asks`n" '') } 'right before its draft'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $asks "$asks`n          Start-Sleep 60") } 'right before its draft'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit $asks ($asks -replace 'GITHUB_SHA', 'TAG')) } 'right before its draft'
        Assert-Throws { Assert-ReleaseWorkflow (& $edit '      - name: Draft the release' "      - name: Draft the release`n        continue-on-error: true") } 'last step has the keys'
        # Every job that downloads an artifact is one of those held here.
        $takers = foreach ($entry in (Read-WorkflowJobs $text).Jobs.GetEnumerator()) {
            foreach ($step in $entry.Value.Steps) { if ("$($step.Keys['uses'])" -match '^actions/download-artifact@') { $entry.Key } }
        }
        Assert-Equal ($takers -join ',') 'sign,attest,attest,publish'
    }

    Check 'the draft''s tag has to name the commit built, by GitHub''s own answer' {
        $built = 'a' * 40
        $other = 'b' * 40
        $object = 'c' * 40
        $refs = @{}
        function gh {
            Assert-Equal "$($args[0]) $($args[2..3])" 'api --jq .object.type, .object.sha'
            $global:LASTEXITCODE = 0
            $path = $args[1] -replace '^repos/owner/name/git/', ''
            if (-not $refs.ContainsKey($path)) { $global:LASTEXITCODE = 1; return '{"message":"Not Found"}' }
            $refs[$path]
        }
        $ask = { Assert-GitHubTag 'owner/name' 'v1.2.3' $built }
        $refs['ref/tags/v1.2.3'] = 'commit', $built
        & $ask
        $refs['ref/tags/v1.2.3'] = 'commit', $other
        Assert-Throws $ask "names commit $other on GitHub, not $built"
        $refs['ref/tags/v1.2.3'] = 'tag', $object
        $refs["tags/$object"] = 'commit', $built
        & $ask
        $refs["tags/$object"] = 'commit', $other
        Assert-Throws $ask "names commit $other on GitHub, not $built"
        $refs["tags/$object"] = 'tree', $built
        Assert-Throws $ask 'names tree'
        $refs["tags/$object"] = $null
        Assert-Throws $ask 'did not say'
        $refs.Remove("tags/$object")
        Assert-Throws $ask 'failed (exit 1)'
        $refs.Clear()
        Assert-Throws $ask 'failed (exit 1)'
        Assert-Throws { Assert-GitHubTag 'owner/name' 'v1.2.3' '' } 'not a full commit sha'
    }

    Check 'both release modes release the commit they checked, under a tag nothing else holds' {
        # Real repositories: an origin, and a clone of it that releases.
        $fixture1 = Join-Path $work 'release-git'
        New-Item -ItemType Directory $fixture1 | Out-Null
        $saved = @{}
        $set = @{ GIT_CONFIG_GLOBAL = (Join-Path $fixture1 'gitconfig'); GIT_CONFIG_NOSYSTEM = '1'; GIT_DIR = $null; GIT_WORK_TREE = $null; GIT_INDEX_FILE = $null }
        foreach ($name in $set.Keys) {
            $saved[$name] = [Environment]::GetEnvironmentVariable($name)
            [Environment]::SetEnvironmentVariable($name, ($set[$name] ?? [NullString]::Value))
        }
        try {
            [IO.File]::WriteAllText($set.GIT_CONFIG_GLOBAL, "[user]`nname = Fixture`nemail = fixture@example.invalid`n[core]`nautocrlf = false`n")
            function G([string]$Dir, [string[]]$GitArgs) {
                $out = git -C $Dir @GitArgs 2>&1
                if ($LASTEXITCODE) { throw "git $GitArgs failed: $out" }
                "$out".Trim()
            }
            $seed = New-Tree 'release-git/seed'
            Set-ReleaseVersion '1.2.3' $seed
            Set-Content -LiteralPath (Join-Path $seed 'CHANGELOG.md') "# Changelog`n`n## [1.2.3] - 2026-11-08`n`nThe new release."
            Set-Content -LiteralPath (Join-Path $seed '.gitignore') "src-tauri/target/`nkey"
            $scripts = New-Item -ItemType Directory (Join-Path $seed 'scripts')
            foreach ($file in 'lib.ps1', 'release-lib.ps1', 'release.ps1', 'release-bundle.ps1') {
                Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $scripts
            }
            Set-Content -LiteralPath (Join-Path $scripts 'build-linux-core.ps1') @'
param($Source, $Out)
$state.Built++
$elf = [byte[]]::new(64)
[array]::Copy([byte[]](127, 69, 76, 70, 2, 1, 1), $elf, 7)
$elf[16] = 3
$elf[18] = 62
[IO.File]::WriteAllBytes((Join-Path $Out 'tonarius-1.2.3-linux-x86_64'), $elf)
Set-Content -LiteralPath (Join-Path $Out 'core-fingerprint.txt') '0123456789abcdef'
'@
            Set-Content -LiteralPath (Join-Path $scripts 'third-party-notices.ps1') @'
param([switch]$LinuxCore, $Source, $Out)
New-Item -ItemType Directory -Force (Split-Path -Parent $Out) | Out-Null
[IO.File]::WriteAllText($Out, 'Third-party notices for Tonarius 1.2.3')
'@
            Set-Content -LiteralPath (Join-Path $scripts 'build-windows.ps1') @'
param([switch]$Installer, $Source)
$out = Join-Path $Source 'src-tauri/target/x86_64-pc-windows-msvc/release'
$nsis = New-Item -ItemType Directory -Force (Join-Path $out 'bundle/nsis')
Set-Content -LiteralPath (Join-Path $nsis 'tonarius_1.2.3_x64-setup.exe') 'test setup'
Set-Content -LiteralPath (Join-Path $out 'core-fingerprint.txt') '0123456789abcdef'
if ($state.DuringBuild) { & $state.DuringBuild }
'@
            Set-Content -LiteralPath (Join-Path $scripts 'release-sign.ps1') $signStub
            $flow = '.github/workflows/ci.yml'
            New-Item -ItemType Directory (Split-Path (Join-Path $seed $flow)) | Out-Null
            Set-Content -LiteralPath (Join-Path $seed $flow) 'name: CI'
            G $fixture1 @('init', '-q', '--template=', '-b', 'master', $seed) | Out-Null
            G $seed @('add', '-A') | Out-Null
            G $seed @('commit', '-qm', 'Tonarius 1.2.3') | Out-Null

            # A new origin and clone, both at the seed's commit; -Moved gives
            # origin's master one more commit, which the clone has not fetched.
            $state = @{ Built = 0; Origin = ''; Uploads = [Collections.Generic.List[string]]::new(); DuringBuild = $null; TagInstead = ''; AfterUpload = $null; Scopes = '' }
            function New-Checkout([string]$Name, [switch]$Moved, [scriptblock]$Change) {
                $origin = Join-Path $fixture1 "$Name.git"
                $clone = Join-Path $fixture1 $Name
                G $fixture1 @('clone', '-q', '--template=', '--bare', $seed, $origin) | Out-Null
                G $fixture1 @('clone', '-q', '--template=', $origin, $clone) | Out-Null
                if ($Moved) {
                    $other = Join-Path $fixture1 "$Name-other"
                    G $fixture1 @('clone', '-q', '--template=', $origin, $other) | Out-Null
                    if ($Change) { & $Change $other; G $other @('add', '-A') | Out-Null }
                    G $other @('commit', '-q', '--allow-empty', '-m', 'Merged since') | Out-Null
                    G $other @('push', '-q', 'origin', 'master') | Out-Null
                }
                Set-Content -LiteralPath (Join-Path $clone 'key') 'not a signing key'
                $state.Built = 0; $state.Origin = $origin; $state.Uploads.Clear(); $state.DuringBuild = $null; $state.TagInstead = ''; $state.AfterUpload = $null; $state.Scopes = ''
                $clone
            }
            # GitHub, as `gh release create` finds it: a tag that is there is
            # taken as it is, a missing one is made at --target.
            function gh {
                $global:LASTEXITCODE = 0
                if ("$args" -eq 'api --include rate_limit') { return @('HTTP/2.0 200 OK'; $state.Scopes; ''; '{}') }
                if ($args[0] -eq 'api') { return 'v1.2.2' }
                if ("$($args[0..1])" -eq 'release view') { $global:LASTEXITCODE = 1; return 'release not found' }
                if ("$($args[0..1])" -ne 'release create') { throw "Unexpected gh command: $args" }
                $state.Files = @($args | Where-Object { "$_" -like '*release-bundle*' } | Split-Path -Leaf | Sort-Object) -join ','
                $target = $args[[array]::IndexOf($args, '--target') + 1]
                $state.Uploads.Add($target)
                if ($state.TagInstead) { $target = $state.TagInstead }
                git -C $state.Origin rev-parse --quiet --verify "refs/tags/$($args[2])" | Out-Null
                if ($LASTEXITCODE) { G $state.Origin @('tag', $args[2], $target) | Out-Null }
                if ($state.AfterUpload) { & $state.AfterUpload }
                $global:LASTEXITCODE = 0
            }
            function docker { throw 'the release fixture must not run Docker' }
            $release = {
                param([string]$Clone, [hashtable]$Mode)
                if ($Mode.Local) { $Mode.UpdaterKey = Join-Path $Clone 'key' }
                & (Join-Path $Clone 'scripts/release.ps1') @Mode 3>$null 6>$null
            }

            # master moves on: the release is still of the commit checked.
            $clone = New-Checkout 'moved' -Moved
            $head = G $clone @('rev-parse', 'HEAD')
            & $release $clone @{ Local = $true }
            Assert-Equal ($state.Uploads -join ',') $head
            Assert-Equal $state.Files (@(Get-ReleaseAssetNames '1.2.3' | Sort-Object) -join ',')
            Assert-Equal (G $state.Origin @('rev-parse', 'v1.2.3^{commit}')) $head
            if ((G $state.Origin @('rev-parse', 'master')) -ceq $head) { throw 'the fixture''s master did not move' }
            $clone = New-Checkout 'moved-tag' -Moved
            & $release $clone @{}
            Assert-Equal (G $clone @('rev-parse', 'v1.2.3^{commit}')) $head

            # A commit origin's master does not have, whatever the clone's own
            # record of it says.
            $clone = New-Checkout 'unmerged'
            G $clone @('commit', '-q', '--allow-empty', '-m', 'Not merged') | Out-Null
            G $clone @('update-ref', 'refs/remotes/origin/master', 'HEAD') | Out-Null
            foreach ($mode in @{}, @{ DryRun = $true }, @{ Local = $true }, @{ Local = $true; DryRun = $true }) {
                Assert-Throws { & $release $clone $mode } 'HEAD is ahead of origin/master'
            }
            Assert-Equal $state.Built 0

            # A leftover tag, on origin or here, stops both before the build.
            foreach ($where in 'origin', 'here') {
                $clone = New-Checkout "tag-$where"
                G $(if ($where -eq 'origin') { $state.Origin } else { $clone }) @('tag', 'v1.2.3', 'HEAD') | Out-Null
                foreach ($mode in @{}, @{ DryRun = $true }, @{ Local = $true }, @{ Local = $true; DryRun = $true }) {
                    Assert-Throws { & $release $clone $mode } "v1.2.3 already exists $(if ($where -eq 'origin') { 'on origin' } else { 'here' })"
                }
                Assert-Equal $state.Built 0
            }

            # One that turned up while the build ran stops the upload.
            $clone = New-Checkout 'late'
            $state.DuringBuild = { G $state.Origin @('tag', 'v1.2.3', 'master') | Out-Null }
            Assert-Throws { & $release $clone @{ Local = $true } } 'already exists on origin'
            Assert-Equal $state.Built 1
            Assert-Equal $state.Uploads.Count 0

            # And a tag that came out elsewhere is told, not called released.
            $clone = New-Checkout 'elsewhere' -Moved
            $state.TagInstead = 'master'
            Assert-Throws { & $release $clone @{ Local = $true } } "not $head, which was built*gh release delete v1.2.3 --cleanup-tag"

            # One that cannot be read back is not called wrong: the release is out.
            $clone = New-Checkout 'unanswered'
            $state.AfterUpload = { G $state.Origin @('tag', '-d', 'v1.2.3') | Out-Null }
            Assert-Throws { & $release $clone @{ Local = $true } } "is released, with every asset*could not be read back (origin has no such tag)*names $head"
            $clone = New-Checkout 'unreachable'
            $state.AfterUpload = { Move-Item -LiteralPath $state.Origin "$($state.Origin)-gone" }
            Assert-Throws { & $release $clone @{ Local = $true } } "is released, with every asset*could not be read back (git ls-remote origin failed*names $head"

            # master's workflow files changed since: the token has to be one
            # GitHub makes a tag there for, asked before the build.
            $edited = { param($tree) Set-Content -LiteralPath (Join-Path $tree $flow) 'name: Another' }
            $clone = New-Checkout 'flow' -Moved -Change $edited
            foreach ($scopes in 'X-Oauth-Scopes: gist, repo', 'x-oauth-scopes: ', 'X-Oauth-Scopes: repo, workflow-like') {
                $state.Scopes = $scopes
                Assert-Throws { & $release $clone @{ Local = $true } } "($flow)*gh auth refresh --scopes workflow"
            }
            Assert-Equal $state.Built 0
            & $release $clone @{}
            Assert-Equal (G $clone @('rev-parse', 'v1.2.3^{commit}')) $head
            $clone = New-Checkout 'flow-scope' -Moved -Change $edited
            $state.Scopes = 'X-Oauth-Scopes: repo, workflow'
            & $release $clone @{ Local = $true }
            Assert-Equal ($state.Uploads -join ',') $head
            # A fine-grained token names no scopes: a warning, and on it goes.
            $clone = New-Checkout 'flow-unsaid' -Moved -Change $edited
            $said = & (Join-Path $clone 'scripts/release.ps1') -Local -UpdaterKey (Join-Path $clone 'key') 3>&1 6>$null
            if ("$said" -notlike '*needs the Workflows permission*') { throw "said '$said'" }
            Assert-Equal ($state.Uploads -join ',') $head
            # A file only master has needs nothing.
            $clone = New-Checkout 'flow-added' -Moved -Change { param($tree) Set-Content -LiteralPath (Join-Path $tree '.github/workflows/new.yml') 'name: New' }
            $state.Scopes = 'X-Oauth-Scopes: repo'
            & $release $clone @{ Local = $true }
            Assert-Equal ($state.Uploads -join ',') $head
        } finally {
            foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name, ($saved[$name] ?? [NullString]::Value)) }
        }
    }

    Check 'the trusted public key is the embedded one unless a key is given, and required where asked' {
        $pubkey = Get-UpdaterPubkey
        Assert-Equal (Resolve-TrustedPubkey '') $null
        Assert-Equal (Resolve-TrustedPubkey 'embedded') $null
        Assert-Equal (Resolve-TrustedPubkey 'embedded' -Required) $null
        Assert-Equal (Resolve-TrustedPubkey " $pubkey`n") $pubkey
        Assert-Equal (Resolve-TrustedPubkey $pubkey -Required) $pubkey
        # Empty where it is required: the `release` environment does not
        # define the variable, so a repository-level one would have stood in.
        Assert-Throws { Resolve-TrustedPubkey '' -Required } 'UPDATER_TRUSTED_PUBKEY'
        Assert-Throws { Resolve-TrustedPubkey 'yes' } 'not a minisign public key'
        Assert-Throws { Resolve-TrustedPubkey 'dW50cnVzdGVkIGNvbW1lbnQ6IHgKUldRCg==' } 'not a minisign public key'
    }

    Check 'the local rehearsal uses the configured updater and bridge keys, never a throwaway' {
        $ast = [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $RepoRoot 'scripts/release.ps1'), [ref]$null, [ref]$null)
        $param = $ast.ParamBlock.Parameters | Where-Object { $_.Name.VariablePath.UserPath -eq 'TrustedPubkey' }
        if (-not $param) { throw 'release.ps1 has no -TrustedPubkey' }
        Assert-Equal $param.DefaultValue.Extent.Text '$env:TONARIUS_UPDATER_TRUSTED_PUBKEY'
        $calls = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.CommandAst] -and $n.Extent.Text -match 'release-sign\.ps1' }, $true))
        Assert-Equal $calls.Count 1
        $elements = @($calls[0].CommandElements | ForEach-Object { $_.Extent.Text })
        $at = [array]::IndexOf($elements, '-TrustedPubkey')
        if ($at -lt 0 -or $elements[$at + 1] -cne '$TrustedPubkey') { throw "release-sign.ps1 is called as $($calls[0].Extent.Text)" }
        foreach ($name in 'UpdaterKey', 'LinuxCoreKey') {
            $at = [array]::IndexOf($elements, "-$name")
            if ($at -lt 0 -or $elements[$at + 1] -cne ('$', $name -join '')) { throw "the local rehearsal omits $name" }
        }
        if ($calls[0].Extent.Text -match '-Throwaway') { throw 'the local rehearsal does not check the configured keys' }
        $guards = @($ast.FindAll({ param($n) $n -is [Management.Automation.Language.IfStatementAst] }, $true) |
            ForEach-Object Clauses | Where-Object { $_.Item1.Extent.Text -match 'Test-Path.*\$UpdaterKey' })
        if ($guards.Count -ne 1 -or $guards[0].Item1.Extent.Text -match '\$DryRun') { throw 'the local rehearsal must require the updater key before building' }
    }

    Check 'an SBOM is checked the way actions/attest checks it' {
        $dir = New-Item -ItemType Directory -Force (Join-Path $work 'sbom')
        $sbom = { param($name, $json) $path = Join-Path $dir $name; Set-Content $path $json; $path }
        Assert-AttestableSbom (& $sbom 'cargo.cdx.json' '{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"serialNumber":"urn:uuid:755d855a-6e1c-4bd8-84fe-56baa8b7d251","metadata":{}}')
        # Reproducible CycloneDX output has no serial number.
        Assert-Throws {
            Assert-AttestableSbom (& $sbom 'npm.cdx.json' '{"$schema":"http://cyclonedx.org/schema/bom-1.5.schema.json","bomFormat":"CycloneDX","specVersion":"1.5","version":1}')
        } 'npm.cdx.json has no serialNumber'
        Assert-Throws {
            Assert-AttestableSbom (& $sbom 'empty.cdx.json' '{"bomFormat":"CycloneDX","specVersion":"","serialNumber":""}')
        } 'no serialNumber, specVersion'
        Assert-Throws {
            Assert-AttestableSbom (& $sbom 'spdx.json' '{"spdxVersion":"SPDX-2.3","SPDXID":"SPDXRef-DOCUMENT"}')
        } 'not CycloneDX'
        Assert-Throws { Assert-AttestableSbom (& $sbom 'list.json' '[]') } 'not a JSON object'
    }

    Check 'the scripts load in the sign job''s checkout, which holds only its own files' {
        # The files its sparse checkout takes, as the allowlist above has them.
        $files = @($SignSteps[0].with -split '\r?\n' | Where-Object { $_ -match '^/' } | ForEach-Object { $_.TrimStart('/') })
        if (-not ($files -contains 'scripts/lib.ps1')) { throw 'the allowlist no longer names scripts/lib.ps1' }
        # An apostrophe in the path, as a checkout under O'Brien would have:
        # the path goes to the child as an argument, never into its source.
        $tree = Join-Path $work "sign-checkout-O'Brien"
        foreach ($file in $files) {
            $to = Join-Path $tree $file
            New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
            Copy-Item -LiteralPath (Join-Path $RepoRoot $file) -Destination $to
        }
        $out = pwsh -NoProfile -Command {
            param($tree)
            . (Join-Path $tree 'scripts/lib.ps1')
            . (Join-Path $tree 'scripts/release-lib.ps1')
            Get-OpenSsl
            Get-UpdaterPubkey
        } -args $tree 2>&1
        if ($LASTEXITCODE) { throw "loading failed: $out" }
        if ("$($out[0])" -notmatch 'openssl') { throw "Get-OpenSsl gave '$($out[0])'" }
        Assert-Equal "$($out[1])" (Get-UpdaterPubkey)
    }

    Check 'a core fingerprint is 16 lowercase hex digits' {
        Assert-CoreFingerprint '0123456789abcdef' 'test'
        Assert-Throws { Assert-CoreFingerprint '0123456789ABCDEF' 'x.txt' } 'x.txt holds'
        Assert-Throws { Assert-CoreFingerprint '' 'x.txt' } 'x.txt holds'
    }
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}

if ($failures) {
    Write-Host "$failures release-lib test(s) failed" -ForegroundColor Red
    exit 1
}
Write-Host 'release-lib tests passed' -ForegroundColor Green
