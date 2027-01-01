# What a quick run takes and does, shared by scripts/quick.ps1, which starts
# one, and .github/workflows/quick.yml, which is one. scripts/quick-lib.test.ps1
# runs all of it on made-up input. Waiting for the run is ci-wait-lib.ps1's.
. "$PSScriptRoot/ci-wait-lib.ps1"

# Which words each kind of run takes beside its name.
$QuickKinds = [ordered]@{
    'windows-tests' = 'filter', 'package', 'repeat'
    'linux-tests'   = 'filter', 'package', 'repeat'
    'windows-check' = @('package')
    'lint'          = @()
    'shots'         = @('scenes')
    'test-build'    = @()
    'live-tests'    = @()
}

# The words checked, as quick.yml's inputs carry them: each list as one string
# split at commas. They end up as arguments of scripts and, for some, inside a
# build's shell script, so each has to be a plain name. Throws on what a run of
# this kind does not take.
function Get-QuickWords(
    [string]$What, [string[]]$Filter = @(), [string[]]$Package = @(), [string[]]$Scenes = @(), [string]$Repeat = '1'
) {
    if ($What -cnotin @($QuickKinds.Keys)) { throw "what to run is one of $($QuickKinds.Keys -join ', '), not '$What'" }
    $words = [ordered]@{ what = $What }
    $lists = @(
        @{ Name = 'filter'; Given = $Filter; Item = '^[A-Za-z0-9_:]+$' }
        @{ Name = 'package'; Given = $Package; Item = '^[A-Za-z0-9_][A-Za-z0-9_-]*$' }
        @{ Name = 'scenes'; Given = $Scenes; Item = '^[A-Za-z0-9_][A-Za-z0-9_-]*$' }
    )
    foreach ($list in $lists) {
        $items = @()
        if (($list.Given -join '') -ne '') {
            $items = @($list.Given -split ',' | ForEach-Object { $_.Trim() })
            if (@($items -cnotmatch $list.Item).Count) { throw "-$($list.Name) takes plain names, comma-separated, not '$($list.Given -join ',')'" }
            if ($list.Name -notin $QuickKinds[$What]) { throw "$What takes no -$($list.Name)" }
        }
        $value = $items -join ','
        if ($value.Length -gt 200) { throw "-$($list.Name) is over 200 characters" }
        $words[$list.Name] = $value
    }
    if (-not $Repeat) { $Repeat = '1' }
    if ($Repeat -cnotmatch '^([1-9]|1[0-9]|20)$') { throw "-Repeat is 1 to 20, not '$Repeat'" }
    if ($Repeat -ne '1' -and 'repeat' -notin $QuickKinds[$What]) { throw "$What takes no -Repeat" }
    $words.repeat = $Repeat
    $words
}

# The repo's script a job calls for these words, and its parameters: the
# `build` job's on Linux, or the `run` job's on Windows, where $Dir holds what
# the build made. $null where a kind of run has no such job.
function Get-QuickStep($Words, [ValidateSet('build', 'run')][string]$Job, [string]$Dir) {
    $of = @{}
    if ($Words.package) { $of.Package = $Words.package }
    $step = { param($Script, $Params) [pscustomobject]@{ Script = $Script; Params = $Params } }
    switch ("$($Words.what) $Job") {
        'windows-tests build' { & $step 'windows-tests.ps1' ($of + @{ Build = $true; Quick = $true; Dir = 'test-build/windows-tests-quick' }) }
        'windows-tests run' {
            if ($Words.filter) { $of.Filter = $Words.filter }
            & $step 'windows-tests.ps1' ($of + @{ Run = $true; Dir = $Dir; Repeat = [int]$Words.repeat })
        }
        'windows-check build' { & $step 'windows-tests.ps1' ($of + @{ Check = $true; Quick = $true }) }
        'linux-tests build' {
            if ($Words.filter) { $of.Filter = $Words.filter }
            & $step 'linux-check.ps1' ($of + @{ Repeat = [int]$Words.repeat })
        }
        'lint build' { & $step 'gate.ps1' @{ Group = 'lint' } }
        'shots build' { & $step 'gpui-shots.ps1' @{ BuildOnly = $true } }
        'shots run' {
            $params = @{ NoBuild = $true }
            if ($Words.scenes) { $params.Scenes = $Words.scenes }
            & $step 'gpui-shots.ps1' $params
        }
        'test-build build' { & $step 'test-build.ps1' @{ Quick = $true } }
        # Built alone: they run on the PC whose accounts they take (live-tests.ps1).
        # Every live test is the app's crate's.
        'live-tests build' { & $step 'windows-tests.ps1' @{ Build = $true; Quick = $true; Package = 'tonarius'; Dir = 'test-build/windows-tests-quick' } }
    }
}

# Runs a job's script and keeps what it said in $Log. The log's path is made
# whole first: a script may change the folder while it runs (windows-tests.ps1
# -Run), and Tee-Object opens its file only at the first line.
function Invoke-QuickStep($Step, [string]$Log, [string]$Scripts = $PSScriptRoot) {
    $Log = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Log)
    New-Item -ItemType Directory -Force (Split-Path $Log) | Out-Null
    $params = $Step.Params
    & (Join-Path $Scripts $Step.Script) @params *>&1 | ForEach-Object { "$_" } | Tee-Object -FilePath $Log
}

# Takes the repo's own crates out of build folders before a cache keeps them:
# they are built anew by every run. Cargo names what it makes of a crate tonarius*
# or libtonarius* (build folders, fingerprints, libraries, executables).
function Remove-OwnCrates([string[]]$Dirs) {
    Get-ChildItem -LiteralPath $Dirs -Recurse -Force |
        Where-Object { $_.Name -like 'tonarius*' -or $_.Name -like 'libtonarius*' -or ($_.PSIsContainer -and $_.Name -eq 'incremental') } |
        Sort-Object { $_.FullName.Length } -Descending |
        Where-Object { Test-Path -LiteralPath $_.FullName } |
        Remove-Item -Recurse -Force
}

# git in the checkout at $Root: what it printed, or a failure of the run.
function Invoke-QuickGit([string]$Root, [string[]]$GitArgs) {
    $out = git -C $Root @GitArgs
    if ($LASTEXITCODE) { Stop-Ci 3 "git $($GitArgs -join ' ') failed (exit $LASTEXITCODE)" }
    $out
}

# A branch that is at HEAD's commit on origin, for a checkout that is on none.
function Get-BranchAtHead([string]$Root) {
    $head = "$(Invoke-QuickGit $Root @('rev-parse', 'HEAD'))".Trim()
    $there = Invoke-QuickGit $Root @('ls-remote', '--heads', 'origin') | Where-Object { $_.Split("`t")[0] -ceq $head } | Select-Object -First 1
    if (-not $there) { Stop-Ci 3 'no current branch (a detached HEAD), and none on origin is at its commit: push one there, or name another with quick.ps1 -Ref' }
    $there.Split("`t")[1] -creplace '^refs/heads/'
}

# Pushes HEAD to its quick/ branch and returns that. Over what is there: the
# branch holds nothing of its own, and HEAD may have been amended since.
function Push-QuickBranch([string]$Root) {
    $of = "$(Invoke-QuickGit $Root @('rev-parse', '--abbrev-ref', 'HEAD'))".Trim()
    if ($of -ceq 'HEAD') { Stop-Ci 3 'no current branch (a detached HEAD) to name the quick/ branch after' }
    $branch = Get-QuickBranch $of
    $null = Invoke-QuickGit $Root @('push', '-q', '--force', 'origin', "HEAD:refs/heads/$branch")
    $branch
}

# Takes a quick/ branch away once its run is over. The jobs of another run of it
# go on: they check out their commit, not the branch. One that has moved on, or
# is gone, is another run's to take away; one taken from under a run not started
# yet is pushed again by that one (Start-QuickRun).
function Remove-QuickBranch([string]$Root, [string]$Branch, [string]$Head) {
    if ($Branch -cnotlike 'quick/*') { throw "refusing to delete $Branch" }
    git -C $Root push -q "--force-with-lease=refs/heads/${Branch}:$Head" origin ":refs/heads/$Branch" 2>$null
    $global:LASTEXITCODE = 0
}

# Starts the run of a branch as it is on origin: the checkout's own, which has
# to be at HEAD there (on a detached HEAD, one that is), its quick/ branch, which
# $Push brings there, or $Ref. Returns the branch and its commit.
function Start-QuickRun([string]$Root, [string]$Repo, $Words, [string]$Id, [string]$Ref, [bool]$Push) {
    if ($Push -and $Ref) { Stop-Ci 3 '-Push runs HEAD, and -Ref a branch as origin has it: give one of them' }
    $branch = $Ref
    if (-not $branch -and -not $Push) {
        $branch = "$(Invoke-QuickGit $Root @('rev-parse', '--abbrev-ref', 'HEAD'))".Trim()
        if ($branch -ceq 'HEAD') { $branch = Get-BranchAtHead $Root }
    }
    # Another run of the same commit that ends meanwhile takes the quick/ branch
    # away, before GitHub took this one: it is pushed again.
    for ($try = 1; ; $try++) {
        if ($Push) { $branch = Push-QuickBranch $Root }
        $head = Get-OriginHead $Root $branch
        if ($head -or -not $Push) {
            $r = Start-QuickRunOf $Root $Repo $Words $Id $branch $head $Ref
            if (-not $r.Code) { return [pscustomobject]@{ Branch = $branch; Head = $head } }
            if (-not $Push -or (Get-OriginHead $Root $branch)) {
                Stop-Ci 3 "GitHub did not start the run (does $branch carry .github/workflows/quick.yml?): $($r.Out -join ' ')"
            }
        }
        if ($try -ge 3) { Stop-Ci 3 "$branch was taken away $try times before GitHub started the run, each time by another quick run of it that ended: start this one again" }
        Write-Host "another quick run took $branch away as it ended: pushed again" -ForegroundColor DarkYellow
    }
}

# The commit of a branch on origin, '' where there is none.
function Get-OriginHead([string]$Root, [string]$Branch) {
    "$(Invoke-QuickGit $Root @('ls-remote', '--heads', 'origin', "refs/heads/$Branch"))".Split("`t")[0]
}

# One ask for the run of $branch, which is at $head on origin: gh's answer.
function Start-QuickRunOf([string]$Root, [string]$Repo, $Words, [string]$Id, [string]$branch, [string]$head, [string]$Ref) {
    if (-not $Ref) {
        if ($head -cne "$(Invoke-QuickGit $Root @('rev-parse', 'HEAD'))".Trim()) { Stop-Ci 3 "origin's $branch is not at HEAD: push it first: quick.ps1 -Push does, to a branch no CI runs on" }
        if (Invoke-QuickGit $Root @('status', '--porcelain')) { Write-Host 'the run is of HEAD: the uncommitted changes are not in it' -ForegroundColor DarkYellow }
    } elseif (-not $head) {
        Stop-Ci 3 "origin has no branch $branch"
    }
    $call = @('workflow', 'run', 'quick.yml', '-R', $Repo, '--ref', $branch, '-f', "id=$Id")
    foreach ($word in $Words.GetEnumerator() | Where-Object Value -NE '') { $call += '-f', "$($word.Key)=$($word.Value)" }
    Invoke-Gh $call
}

# Brings a finished run's artifacts into a new folder under test-build/quick/,
# the test build's exe to where test-build.ps1 starts it from, and the live
# tests' executables, in place of those there, to where live-tests.ps1 runs them.
# $Head is the commit asked for: they are taken only from a build that names it.
function Save-QuickArtifacts([string]$Root, [string]$Repo, [string]$RunId, $Words, [string]$Head, [bool]$Passed) {
    $dir = Join-Path $Root "test-build/quick/$($Words.what)-$RunId"
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
    New-Item -ItemType Directory -Force $dir | Out-Null
    # The logs, and the pictures; the executables the jobs pass on stay there.
    $patterns = @('--pattern', 'log-*', '--pattern', 'pictures')
    $made = @{ 'test-build' = 'exe'; 'live-tests' = 'built-live-tests' }[$Words.what]
    if ($made) { $patterns += '--pattern', $made }
    $r = Invoke-Gh (@('run', 'download', $RunId, '-R', $Repo, '-D', $dir) + $patterns)
    if ($r.Code) {
        if ($Passed) { Stop-Ci 3 "the artifacts of run $RunId could not be downloaded: $($r.Out -join ' ')" }
        Write-Host "(no artifacts: $($r.Out -join ' '))"
        return
    }
    Get-ChildItem -LiteralPath $dir -Recurse -File | ForEach-Object { Write-Host "  $([IO.Path]::GetRelativePath($Root, $_.FullName))" }
    # What a run left out shows nowhere else when it passes.
    Get-ChildItem -LiteralPath $dir -Recurse -File -Filter *.log | Select-String -CaseSensitive -Pattern '^NOT RUN:' |
        ForEach-Object { Write-Host $_.Line -ForegroundColor DarkYellow }
    if (-not $made -or -not $Passed) { return }
    $source = "$(Get-Content -LiteralPath (Join-Path $dir $made 'source.txt') -Raw -ErrorAction SilentlyContinue)".Trim()
    if ($source -cne $Head) { Stop-Ci 3 "what run $RunId built is a build of '$source', not of $Head" }
    if ($Words.what -eq 'live-tests') {
        # The folder is the tests' data folder too: their log and settings stay.
        $to = Join-Path $Root 'test-build/live-tests'
        foreach ($at in (Split-Path $to), $to) {
            if (Test-Link $at) { Stop-Ci 3 "$at is a junction or symlink: nothing in it was replaced" }
        }
        $new = @(Get-ChildItem -LiteralPath (Join-Path $dir $made) -Filter *.exe -File)
        if (-not $new) { Stop-Ci 3 "run $RunId built no test executable: those in $to stay as they were" }
        New-Item -ItemType Directory -Force $to | Out-Null
        Get-ChildItem -LiteralPath $to -Filter *.exe -File | Remove-Item -Force
        $new | Move-Item -Destination $to
        Write-Host "test-build/live-tests has GitHub's build of $($Head.Substring(0, 8)): ./scripts/live-tests.ps1 -NoBuild runs it"
        return
    }
    Copy-Item -LiteralPath (Join-Path $dir 'exe/tonarius-test.exe') -Destination (Join-Path $Root 'test-build/tonarius-test.exe') -Force
    Write-Host "test-build/tonarius-test.exe is GitHub's build of $($Head.Substring(0, 8)): ./scripts/test-build.ps1 -Run -NoBuild starts it"
}

# The whole of scripts/quick.ps1; returns its exit code, ci-wait.ps1's.
function Invoke-Quick(
    [string]$Root, [string]$Repo, $Words, [string]$Ref, [int]$TimeoutMinutes = 60, [int]$PollSeconds = 60, [int]$LogLines = 60, [bool]$Push
) {
    $id = [guid]::NewGuid().ToString('n').Substring(0, 12)
    try {
        $started = Start-QuickRun $Root $Repo $Words $id $Ref $Push
        Write-Host "quick $($Words.what) of $($started.Branch) at $($started.Head.Substring(0, 8)) started"
        $seen = @{}
        $code = Wait-Ci -Repo $Repo -Branch $started.Branch -Sha $started.Head -TimeoutMinutes $TimeoutMinutes -PollSeconds $PollSeconds `
            -WaitAll $true -LogLines $LogLines -Workflow 'quick.yml' -Name 'Quick' -Title "[$id]" -Seen $seen -NeedPushed $Push
        if ($Push -and $code -in 0, 1) { Remove-QuickBranch $Root $started.Branch $started.Head }
        if ($code -in 0, 1) { Save-QuickArtifacts $Root $Repo "$($seen.RunId)" $Words $started.Head ($code -eq 0) }
        $code
    } catch {
        if (-not $_.Exception.Data.Contains('ExitCode')) { throw }
        Write-Host $_.Exception.Message -ForegroundColor Red
        [int]$_.Exception.Data['ExitCode']
    }
}
