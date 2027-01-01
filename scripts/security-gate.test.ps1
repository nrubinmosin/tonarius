#Requires -Version 7.4
# Tests for security-gate.ps1, with GitHub's answers, the clock and the sleeping
# made up. Under strict mode, as env-image.yml's scripts set it.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/security-gate.ps1"

$failures = 0
function Check([string]$Name, [scriptblock]$Test) {
    try {
        & $Test
        Write-Host "ok   $Name"
    } catch {
        $script:failures++
        Write-Host "FAIL $($Name): $_" -ForegroundColor Red
    }
}

$sha = '1111111111111111111111111111111111111111'
$start = [DateTimeOffset]::Parse('2027-03-10T12:00:00Z', [cultureinfo]::InvariantCulture)

function Get-SecurityNow { $script:now }
function Start-SecuritySleep([int]$Seconds) {
    $script:now = $script:now.AddSeconds($Seconds)
    $script:slept++
    if ($script:slept -gt 1000) { throw 'it waits for good' }
    if ($script:onSleep) { & $script:onSleep }
}
# Through JSON and back, as gh's answer comes.
function Get-SecurityApi([string]$Path) {
    $script:asked.Add($Path)
    $answer = if ($Path -cmatch '^repos/quillfern/wren/actions/workflows/security\.yml/runs\?head_sha=1{40}&event=(\w+)&per_page=100&page=(\d+)$') {
        $event, $page = $Matches[1], [int]$Matches[2]
        $of = @($script:runs | Where-Object { $_.event -ceq $event })
        @{ total_count = $of.Count + $script:unlisted; workflow_runs = @($of | Select-Object -Skip (100 * ($page - 1)) -First 100) }
        if ($script:onPage) { & $script:onPage }
    } elseif ($Path -cmatch '^repos/quillfern/wren/actions/runs/(\d+)/jobs\?filter=latest&per_page=100$') {
        @{ jobs = @($script:jobs[$Matches[1]]) }
        if ($script:onJobs) { & $script:onJobs }
    } else { throw "asked for $Path" }
    $answer | ConvertTo-Json -Depth 6 | ConvertFrom-Json
}
function Get-Stamp([double]$HoursAgo) { $start.AddHours(-$HoursAgo).ToString('yyyy-MM-ddTHH:mm:ssZ', [cultureinfo]::InvariantCulture) }
function New-Jobs([double]$HoursAgo) {
    foreach ($name in $SecurityJobs) { @{ name = $name; status = 'completed'; conclusion = 'success'; started_at = Get-Stamp $HoursAgo } }
}
# A run, and its jobs beside it, all green unless told.
function Add-Run([int]$Id, [double]$HoursAgo, [string]$Conclusion = 'success', [string]$Event = 'push', [string]$Status = 'completed', [string]$Of = $sha) {
    $script:runs.Add(@{
            id = $Id; run_attempt = 1; head_sha = $Of; event = $Event; status = $Status; run_started_at = Get-Stamp $HoursAgo
            conclusion = $(if ($Status -ceq 'completed') { $Conclusion }); html_url = "https://github.example/runs/$Id"
        })
    $script:jobs["$Id"] = @(New-Jobs $HoursAgo)
}
function Reset-GitHub {
    $script:now = $start
    $script:slept = 0
    $script:onSleep = $script:onJobs = $script:onPage = $null
    $script:unlisted = 0
    $script:runs = [Collections.Generic.List[object]]::new()
    $script:jobs = @{}
    $script:asked = [Collections.Generic.List[string]]::new()
}
function Invoke-Gate([int]$WaitMinutes = $SecurityMaxRun) { Assert-SecurityPassed -Repo quillfern/wren -Sha $sha -Ref refs/tags/v1.2.3 -WaitMinutes $WaitMinutes 6>$null }
function Assert-Refused([string]$Says, [int]$WaitMinutes = $SecurityMaxRun, [string]$Advice = 'gh workflow run security.yml -R quillfern/wren --ref v1.2.3') {
    $said = $null
    try { Invoke-Gate $WaitMinutes } catch { $said = "$_" }
    if ($null -eq $said) { throw "it let it through, not: $Says" }
    if (-not $said.Contains($Says)) { throw "it does not say '$Says': $said" }
    if (-not $said.Contains($Advice)) { throw "it does not say what to do: $said" }
}

Check 'a run that passed on the commit lets it through, whatever started it' {
    foreach ($event in 'push', 'schedule', 'workflow_dispatch') {
        Reset-GitHub
        Add-Run 1 2 -Event $event
        Invoke-Gate
        if ($slept) { throw 'it waited for a run that was over' }
    }
}

Check 'no run, and the run of a pull request or of another commit, stop it' {
    Reset-GitHub
    Assert-Refused 'have not run on 1111'
    if ($slept -ne 10) { throw "it waited $slept times for a run to appear, not five minutes" }
    foreach ($event in 'pull_request', 'pull_request_target', 'merge_group') {
        Reset-GitHub
        Add-Run 1 1 -Event $event
        Assert-Refused 'have not run on 1111'
    }
    Reset-GitHub
    Add-Run 1 1 -Of ('2' * 40)
    Assert-Refused 'have not run on 1111'
}

Check 'a run that did not succeed stops it, however it ended' {
    # GitHub's words; the third is its spelling. lang-check: allow
    foreach ($end in 'failure', 'timed_out', 'cancelled', 'neutral', 'skipped', 'action_required', 'stale', 'startup_failure') { # lang-check: allow
        Reset-GitHub
        Add-Run 1 1 -Conclusion $end
        Assert-Refused "ended as $end"
        if ($slept) { throw "it waited after $end" }
    }
}

Check 'the newest run decides, over an older green one' {
    Reset-GitHub
    Add-Run 1 5
    Add-Run 2 1 -Conclusion failure
    Assert-Refused 'ended as failure'
    Reset-GitHub
    Add-Run 1 1
    Add-Run 2 5 -Conclusion failure
    Invoke-Gate
    # Of another event, asked for by itself.
    Reset-GitHub
    Add-Run 1 5
    Add-Run 2 1 -Conclusion failure -Event schedule
    Assert-Refused 'runs/2'
    Reset-GitHub
    Add-Run 1 5 -Conclusion failure
    Add-Run 2 1 -Event workflow_dispatch
    Invoke-Gate
    # A pull request's failure after the commit's own run is not the commit's.
    Reset-GitHub
    Add-Run 1 5
    Add-Run 2 1 -Conclusion failure -Event pull_request
    Invoke-Gate
}

Check 'every page is read, and a list that stops short stops it' {
    Reset-GitHub
    foreach ($id in 1..250) { Add-Run $id 5 -Event workflow_dispatch }
    Add-Run 251 1 -Event workflow_dispatch -Conclusion failure
    Assert-Refused 'runs/251'
    Reset-GitHub
    Add-Run 1 1
    $script:unlisted = 1
    Assert-Refused 'lists 1 of the 2 runs' -Advice 'Re-run the failed jobs of this run.'
}

Check 'as many runs as GitHub lists at most stop it, and one fewer does not' {
    Reset-GitHub
    foreach ($id in 1..999) { Add-Run $id 5 }
    Invoke-Gate
    Add-Run 1000 5
    Assert-Refused 'counts 1000 runs' -Advice 'Release from a new commit.'
}

Check 'a run that starts while the pages are read is missed by no count' {
    Reset-GitHub
    foreach ($id in 1..150) { Add-Run $id 5 }
    # Newest first, as GitHub lists them: the 100th comes again on page 2.
    $script:onPage = {
        $script:onPage = $null
        Add-Run 151 1 -Conclusion failure
        $new = $script:runs[150]
        $script:runs.RemoveAt(150)
        $script:runs.Insert(0, $new)
    }
    Assert-Refused 'lists 150 of the 151 runs' -Advice 'Re-run the failed jobs of this run.'
}

Check 'a run that began while the jobs were read is the newest' {
    Reset-GitHub
    Add-Run 1 1
    $script:onJobs = { $script:onJobs = $null; Add-Run 2 0 -Status in_progress }
    $script:onSleep = { if ($slept -eq 3) { $runs[1].status = 'completed'; $runs[1].conclusion = 'failure' } }
    Assert-Refused 'runs/2'
    # Where it may not wait, as in the step with the key, that is no leave.
    Reset-GitHub
    Add-Run 1 1
    $script:onJobs = { $script:onJobs = $null; Add-Run 2 0 -Status queued }
    Assert-Refused 'still not done' 0 -Advice 'Start no other'
    # The same run, run again meanwhile.
    Reset-GitHub
    Add-Run 1 1
    $script:onJobs = { $script:onJobs = $null; $script:runs[0].run_attempt = 2; $script:runs[0].status = 'in_progress' }
    Assert-Refused 'is attempt 2'
}

Check 'a run that was run again is none, whatever its jobs say, and a new one is' {
    foreach ($status in 'completed', 'in_progress') {
        Reset-GitHub
        Add-Run 2 5
        Add-Run 1 1 -Status $status
        $script:runs[1].run_attempt = 2
        # The shapes GitHub could give a re-run of cargo-deny alone: the others
        # with their old times, with new ones, or not at all.
        foreach ($hours in 50, 1, $null) {
            $jobs['1'] = @(New-Jobs 1 | Where-Object { $_.name -ceq 'cargo-deny' -or $null -ne $hours })
            foreach ($job in $jobs['1']) { if ($job.name -cne 'cargo-deny') { $job.started_at = Get-Stamp $hours } }
            Assert-Refused 'is attempt 2 of one run again, and only a new run answers for every job'
        }
        if ($slept) { throw 'it waited for it' }
    }
    Add-Run 3 0.5 -Event workflow_dispatch
    Invoke-Gate
}

Check 'a run still going is waited for, and its end decides' {
    foreach ($status in 'queued', 'in_progress', 'waiting', 'pending', 'requested') {
        Reset-GitHub
        Add-Run 1 9
        Add-Run 2 0 -Status $status
        $script:onSleep = { if ($slept -eq 4) { $runs[1].status = 'completed'; $runs[1].conclusion = 'success' } }
        Invoke-Gate
        if ($slept -ne 4) { throw "$status`: it waited $slept times" }
    }
    Reset-GitHub
    Add-Run 1 0 -Status in_progress
    $script:onSleep = { if ($slept -eq 4) { $runs[0].status = 'completed'; $runs[0].conclusion = 'failure' } }
    Assert-Refused 'ended as failure'
    # One that is not there yet when the tag comes with its commit.
    Reset-GitHub
    $script:onSleep = { if ($slept -eq 3) { Add-Run 1 0 } }
    Invoke-Gate
}

Check 'it waits no longer than told' {
    Reset-GitHub
    Add-Run 1 0 -Status in_progress
    # Another run by hand would only be waited for in its turn.
    Assert-Refused 'still not done on 1111111111111111111111111111111111111111 after 80 minutes' -Advice 'Wait for that run to end and then re-run'
    if ($slept -ne 160) { throw "it waited $slept times" }
    Reset-GitHub
    Add-Run 1 0 -Status queued
    Assert-Refused 'after 0 minutes' 0 -Advice 'Start no other'
    Reset-GitHub
    Assert-Refused 'have not run' 0
    if ($slept) { throw 'it waited where it was told not to' }
}

Check 'an old answer is none, by the job that started first' {
    Reset-GitHub
    Add-Run 1 23.9
    Invoke-Gate
    Reset-GitHub
    Add-Run 1 24.1
    Assert-Refused 'passed 24 hours ago'
    Reset-GitHub
    Add-Run 1 1
    ($jobs['1'] | Where-Object { $_.name -ceq 'cargo-deny' }).started_at = Get-Stamp 50
    Assert-Refused 'passed 50 hours ago'
    # It aged while a newer run was waited for, which then was canceled.
    Reset-GitHub
    Add-Run 1 0 -Status in_progress
    $script:onSleep = { if ($slept -eq 2) { $runs.Clear(); Add-Run 1 24 } }
    Assert-Refused 'hours ago'
}

Check 'each of its jobs has to be there and have succeeded' {
    foreach ($name in $SecurityJobs) {
        Reset-GitHub
        Add-Run 1 1
        $script:jobs['1'] = @($jobs['1'] | Where-Object { $_.name -cne $name })
        Assert-Refused "has no job $name"
        foreach ($end in 'skipped', 'failure') {
            Reset-GitHub
            Add-Run 1 1
            ($jobs['1'] | Where-Object { $_.name -ceq $name }).conclusion = $end
            Assert-Refused "its job $name ended as $end"
        }
    }
    Reset-GitHub
    Add-Run 1 1
    $script:jobs['1'] = @()
    Assert-Refused 'has no job'
}

Check 'GitHub out of reach, and half a sha, stop it' {
    Reset-GitHub
    Add-Run 1 1
    $real = ${function:Get-SecurityApi}
    ${function:Get-SecurityApi} = { throw 'gh api failed (exit 1)' }
    try {
        $said = try { Invoke-Gate; 'through' } catch { "$_" }
        if ($said -cnotmatch 'gh api failed') { throw "it says $said" }
    } finally { ${function:Get-SecurityApi} = $real }
    $said = try { Assert-SecurityPassed -Repo quillfern/wren -Sha 1111111 -Ref refs/tags/v1; 'through' } catch { "$_" }
    if ($said -cnotmatch 'not a full commit sha') { throw "it says $said" }
}

# --- the workflows ---

function Get-Jobs([string]$Name) {
    $text = [IO.File]::ReadAllText((Join-Path $RepoRoot ".github/workflows/$Name")) -replace "`r`n", "`n"
    $found = [ordered]@{}
    foreach ($job in [regex]::Matches(($text -csplit '(?m)^jobs:\n', 2)[1], '(?ms)^  ([a-z-]+):\n(.*?)(?=^  [a-z-]+:\n|\z)')) {
        $found[$job.Groups[1].Value] = $job.Groups[2].Value
    }
    $found
}

Check 'the jobs asked for are those of security.yml, which runs on a push to master and by hand' {
    $there = foreach ($job in (Get-Jobs 'security.yml').GetEnumerator()) {
        $matrix = [regex]::Match($job.Value, '(?m)^        [a-z]+: \[(.+)\]$').Groups[1].Value
        if ($matrix) { $matrix.Split(',') | ForEach-Object { "$($job.Key) ($($_.Trim()))" } } else { $job.Key }
    }
    if ((@($there | Sort-Object) -join ',') -cne (@($SecurityJobs | Sort-Object) -join ',')) { throw "security.yml has $($there -join ', ')" }
    $text = [IO.File]::ReadAllText((Join-Path $RepoRoot '.github/workflows/security.yml')) -replace "`r`n", "`n"
    if ($text -cnotmatch '(?m)^  push:\n    branches: \[master\]$' -or $text -cnotmatch '(?m)^  workflow_dispatch:$') { throw 'it does not' }
}

Check 'the newest run alone speaks for the whole history, whatever started it' {
    $scan = [regex]::Match((Get-Jobs 'security.yml')['gitleaks'], '(?ms)^        run: \|\n(.*)\z').Groups[1].Value
    $ranges = [Collections.Generic.List[string]]::new()
    $names = 'EVENT', 'BASE', 'HEAD'
    $before = $names | ForEach-Object { [Environment]::GetEnvironmentVariable($_) }
    try {
        $env:BASE, $env:HEAD = 'base', 'head'
        $run = [scriptblock]::Create($scan.Replace('./scripts/supply-chain.ps1', 'Add-Range'))
        function Add-Range([string]$Check, [string]$Range) { $ranges.Add("$env:EVENT $Check $Range") }
        foreach ($event in @('pull_request') + $SecurityEvents) { $env:EVENT = $event; & $run }
    } finally {
        for ($i = 0; $i -lt $names.Count; $i++) { [Environment]::SetEnvironmentVariable($names[$i], $before[$i]) }
    }
    $said = $ranges -join ', '
    if ($said -cne 'pull_request secrets base..head, push secrets head, schedule secrets head, workflow_dispatch secrets head') { throw "it scans $said" }
}

Check 'it waits as long as a run may take, and each job that waits has the time' {
    $security = Get-Jobs 'security.yml'
    $minutes = { param($job) [int][regex]::Match($job, '(?m)^    timeout-minutes: (\d+)').Groups[1].Value }
    $longest = (& $minutes $security['codeql']) + (& $minutes $security['codeql-upload'])
    if ($SecurityMaxRun -le $longest) { throw "a run may take $longest minutes and it waits $SecurityMaxRun" }
    foreach ($case in @(@('release.yml', 'sign', 0), @('env-image.yml', 'sign', 0), @('env-image.yml', 'verify', 0), @('release.yml', 'verify', 45))) {
        $has = & $minutes (Get-Jobs $case[0])[$case[1]]
        if ($has -le $SecurityMaxRun + $case[2]) { throw "$($case[0]): $($case[1]) has $has minutes" }
    }
}

Check 'each job that gets a signing key asks right before it, and a job before the build asks too' {
    foreach ($case in @(
            @{ File = 'release.yml'; Key = 'secrets.TAURI_SIGNING_PRIVATE_KEY }}'; Sha = '$env:GITHUB_SHA' }
            @{ File = 'env-image.yml'; Key = 'secrets.TONARIUS_ENV_IMAGE_SIGNING_PEM }}'; Sha = '$env:COMMIT' }
        )) {
        $jobs = Get-Jobs $case.File
        $with = @($jobs.Keys | Where-Object { $jobs[$_].Contains('secrets.') })
        if (($with -join ',') -cne 'sign') { throw "$($case.File): secrets go to $($with -join ', ')" }
        $steps = @($jobs['sign'] -csplit '(?m)^      - ')
        $signs = @(0..($steps.Count - 1) | Where-Object { $steps[$_].Contains($case.Key) })
        if ($signs.Count -ne 1) { throw "$($case.File): $($signs.Count) steps get the key" }
        $gate = $steps[$signs[0] - 1]
        if (-not $gate.Contains("Assert-SecurityPassed -Repo `$env:GITHUB_REPOSITORY -Sha $($case.Sha) -Ref `$env:GITHUB_REF`n")) {
            throw "$($case.File): the step before the signing is no check of this commit: $gate"
        }
        if ($gate -cmatch 'continue-on-error|secrets\.') { throw "$($case.File): the check may fail, or holds a secret" }
        # Whatever keeps the check from running keeps the signing from it too.
        $if = { param($step) [regex]::Match($step, '(?m)^        if: (.+)$').Groups[1].Value }
        if ((& $if $gate) -cne (& $if $steps[$signs[0]])) { throw "$($case.File): the check and the signing run on different conditions" }
        foreach ($job in 'sign', 'verify') {
            if ($jobs[$job] -cnotmatch '(?m)^      actions: read') { throw "$($case.File): $job cannot read the runs" }
            if ($jobs[$job] -cmatch '(?m)^      (?!id-token)[a-z-]+: write') { throw "$($case.File): $job may write" }
        }
        foreach ($job in $jobs.Keys) {
            if ($job -cnotin 'sign', 'verify' -and $jobs[$job] -cmatch '(?m)^      actions:') { throw "$($case.File): $job reads the runs" }
        }
    }
    $verify = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'release-verify.ps1'))
    if ($verify -cnotmatch 'if \(\$plan\.Signed\) \{\s+Assert-SecurityPassed ') { throw 'release-verify.ps1 does not ask' }
    if (-not (Get-Jobs 'env-image.yml')['verify'].Contains('Assert-SecurityPassed ')) { throw 'env-image.yml''s verify does not ask' }
}

Check 'the image is signed right after the question, which comes after the provenance' {
    # The script itself, in a process of its own: what it dot-sources is made up,
    # and says in which order it was called.
    $folder = Join-Path $RepoRoot "test-build/security-gate-$([guid]::NewGuid().ToString('n'))"
    New-Item -ItemType Directory -Force $folder | Out-Null
    try {
        Copy-Item -LiteralPath "$PSScriptRoot/env-image-manifest.ps1" -Destination $folder
        Set-Content -LiteralPath "$folder/env-image-verify.ps1" -Value @'
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$EnvImageRepository, $EnvImageSource, $EnvImagePlatform = 'ghcr.example/wren', 'quillfern/wren', 'linux/amd64'
function Get-EnvImageVersion { 7 }
function Assert-EnvImageDigest { }
function Assert-EnvImageProvenance { Write-Host 'provenance' }
'@
        Set-Content -LiteralPath "$folder/security-gate.ps1" -Value @'
function Assert-SecurityPassed([string]$Repo, [string]$Sha, [string]$Ref, [int]$WaitMinutes) {
    Write-Host "asked of $Repo $Sha $Ref, $WaitMinutes, key $([bool]$env:TONARIUS_ENV_IMAGE_SIGNING_PEM)"
    if ($env:GATE_SAYS_NO) { throw 'not passed' }
}
'@
        Set-Content -LiteralPath "$folder/openssl.ps1" -Value "Write-Host `"openssl `$(`$args[1])`"; `$global:LASTEXITCODE = 1"
        $script = "`$env:TONARIUS_ENV_IMAGE_SIGNING_PEM = 'x'; `$env:TONARIUS_ENV_IMAGE_PUBLIC_KEY = [Convert]::ToBase64String([byte[]]::new(32)); " +
            "try { & '$folder/env-image-manifest.ps1' -Tag env-v7 -Digest d -MinTonarius 1.0.0 -Commit $sha -Out '$folder/out.json' -OpenSsl '$folder/openssl.ps1' } catch { Write-Host `"`$_`" }"
        $said = (pwsh -NoProfile -Command $script) -join '|'
        if ($said -cne "provenance|asked of quillfern/wren $sha refs/tags/env-v7, 0, key False|openssl -sign|Could not sign the environment image descriptor") { throw $said }
        $said = (pwsh -NoProfile -Command "`$env:GATE_SAYS_NO = 1; $script") -join '|'
        if (-not $said.EndsWith('key False|not passed')) { throw $said }
    } finally { Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue }
}

if ($failures) { Write-Host "$failures failed" -ForegroundColor Red; exit 1 }
Write-Host 'security-gate tests passed' -ForegroundColor Green
