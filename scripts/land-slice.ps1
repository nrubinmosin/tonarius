#Requires -Version 7.4
# Squashes one CI-tested slice into the current iteration branch. The slice
# holds that branch's tip, so that its CI ran on the code as it will be there;
# -AllowBehind lands one that lacks commits which cannot matter to it
# (docs/development.md, "Waves of slices").
[CmdletBinding(SupportsShouldProcess, ConfirmImpact = 'Medium')]
param(
    [Parameter(Mandatory, Position = 0)] [string]$Slice,
    [Parameter(Mandatory, Position = 1)] [string]$MessageFile,
    [switch]$AllowBehind
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
. "$PSScriptRoot/slice-branches-lib.ps1"

function Assert-CleanIteration([string]$Root, [string]$Ref, [string]$Sha) {
    if ((Invoke-SliceGit $Root @('symbolic-ref', 'HEAD')) -cne $Ref -or
        (Invoke-SliceGit $Root @('rev-parse', 'HEAD')) -cne $Sha) { throw 'HEAD changed during preflight' }
    if (Invoke-SliceGit $Root @('status', '--porcelain', '--untracked-files=all', '--ignore-submodules=none')) {
        throw 'the iteration worktree must be clean'
    }
    foreach ($state in 'MERGE_HEAD', 'CHERRY_PICK_HEAD', 'REVERT_HEAD', 'rebase-merge', 'rebase-apply', 'sequencer', 'BISECT_START') {
        $path = Invoke-SliceGit $Root @('rev-parse', '--path-format=absolute', '--git-path', $state)
        if (Test-Path -LiteralPath $path) { throw "a Git operation is in progress ($state)" }
    }
}

if ($Slice -cnotlike 'slice/*') { throw 'the slice must be named slice/*' }
$root = Invoke-SliceGit (Get-Location).Path @('rev-parse', '--show-toplevel')
$iteration = Invoke-SliceGit $root @('symbolic-ref', 'HEAD')
if ($iteration -cnotlike 'refs/heads/iteration/*') { throw 'check out an iteration/* branch first' }
$start = Invoke-SliceGit $root @('rev-parse', 'HEAD')
Assert-CleanIteration $root $iteration $start
$sliceRef = "refs/heads/$Slice"
$null = Invoke-SliceGit $root @('check-ref-format', $sliceRef)
$local = Get-LocalSlices $root | Where-Object Ref -CEQ $sliceRef
if (-not $local -or $local.Symbolic) { throw "no local branch $Slice" }
$sha = $local.Sha
$repo = Get-SliceOrigin $root
$heads = Get-RemoteHeads $root @($iteration, $sliceRef)
if ($heads[$iteration] -cne $start) { throw 'the iteration branch must equal its tip on origin' }
if ($heads[$sliceRef] -cne $sha) { throw 'the local slice must equal its tip on origin' }
$iterationName = $iteration.Substring('refs/heads/'.Length)
$lacks = @(Invoke-SliceGit $root @('log', '--format=  %h %s', "$sha..$start"))
if ($lacks -and -not $AllowBehind) {
    throw (@("$Slice lacks commits of ${iterationName}, so its CI did not run on the code as it will be there:") + $lacks +
        @("Merge $iterationName into $Slice, push it, wait for CI, then land it. Where these commits cannot matter to the slice",
            '(docs/development.md, "Waves of slices"), land it as it is with -AllowBehind.') -join "`n")
}

$message = Get-Item -LiteralPath $MessageFile
if ($message.PSIsContainer -or [string]::IsNullOrWhiteSpace((Get-Content -LiteralPath $message.FullName -Raw))) {
    throw 'supply a nonempty commit message file'
}
# A block, as `ForEach-Object Source` does nothing under -WhatIf.
$shell = Get-Command sh -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1 | ForEach-Object { $_.Source }
if (-not $shell -and $IsWindows) {
    $gitRoot = Join-Path (Invoke-SliceGit $root @('--exec-path')) '../../..' -Resolve
    $shell = Join-Path $gitRoot 'bin/sh.exe'
}
if (-not $shell -or -not (Test-Path -LiteralPath $shell -PathType Leaf)) { throw 'checking the message needs sh (included with Git for Windows)' }
& $shell "$PSScriptRoot/check-commit-msg.sh" --message $message.FullName
if ($LASTEXITCODE) { throw 'commit message check failed' }

$ci = Invoke-Gh @('run', 'list', '-R', $repo, '--branch', $Slice, '--workflow', 'ci.yml', '--limit', '50',
    '--json', 'databaseId,headSha,headBranch,status,conclusion,workflowName,url')
if ($ci.Code) { throw "could not read CI: $($ci.Out -join ' ')" }
$run = Select-CiRun @(($ci.Out -join "`n") | ConvertFrom-Json) $sha
if (-not $run -or $run.headBranch -cne $Slice -or $run.status -ne 'completed' -or $run.conclusion -ne 'success') {
    throw "CI must have succeeded on $Slice at $sha"
}
# A green run answers for the slice as it is, not for the pushes before, nor for
# those its quick runs made (quick.ps1 -Push).
foreach ($branch in $Slice, (Get-QuickBranch $Slice)) {
    $list = Invoke-Gh @('run', 'list', '-R', $repo, '--branch', $branch, '--limit', '200',
        '--json', 'databaseId,headSha,status,conclusion,workflowName,url')
    if ($list.Code) { throw "could not read the checks of pushed commits on ${branch}: $($list.Out -join ' ')" }
    $pushed = Select-PushedRuns @(($list.Out -join "`n") | ConvertFrom-Json)
    if ($pushed.Running) { throw "the check of pushed commits is not over on $branch (run $($pushed.Running[0].databaseId)): wait for it" }
    if ($pushed.Red) { throw (@(Format-PushedFinds $branch $pushed.Red) -join "`n") }
}

Write-Host "Slice $Slice at $sha (CI: $($run.url))"
if ($local.Worktree) { Write-Host "Local $Slice is checked out in $($local.Worktree)" }
if ($lacks) {
    Write-Host "-AllowBehind: $Slice lands without its CI having run on these commits of ${iterationName}:"
    $lacks | Write-Host
}
if (-not $PSCmdlet.ShouldProcess($iterationName, "Squash $Slice, push to origin, then delete the landed branch on origin and if free locally")) { return }

Assert-CleanIteration $root $iteration $start
if ((Invoke-SliceGit $root @('rev-parse', '--verify', $sliceRef)) -cne $sha) { throw 'the local slice moved during preflight' }
$commit = $null
$pushing = $false
try {
    Invoke-SliceGit $root @('merge', '--squash', '--no-overwrite-ignore', $sha) | Out-Host
    Invoke-SliceGit $root @('commit', '--cleanup=verbatim', '-F', $message.FullName) | Out-Host
    $commit = Invoke-SliceGit $root @('rev-parse', 'HEAD')
    Assert-CleanIteration $root $iteration $commit
    if ((Invoke-SliceGit $root @('show', '-s', '--format=%P', $commit)) -cne $start) { throw 'the squash did not create one commit on the starting tip' }
    Push-Location -LiteralPath $root
    try {
        & $shell "$PSScriptRoot/check-commit-msg.sh" --branch $iterationName --range "$start..$commit"
        if ($LASTEXITCODE) { throw 'the resulting commit message did not pass the check' }
    } finally { Pop-Location }
    $heads = Get-RemoteHeads $root @($sliceRef)
    if ($heads[$sliceRef] -cne $sha) { throw 'the remote slice moved before the iteration push' }
    $pushing = $true
    Invoke-SliceGit $root @('-c', 'remote.origin.mirror=false', 'push', '--no-follow-tags', '--recurse-submodules=no',
        "--force-with-lease=${iteration}:$start", 'origin', "${commit}:$iteration") | Out-Host
} catch {
    $failure = $_
    $pushUnknown = $false
    if ($pushing) {
        $published = $false
        try { $published = (Get-RemoteHeads $root @($iteration))[$iteration] -ceq $commit }
        catch { $pushUnknown = $true }
        if ($published) { throw "Push reported an error but origin has $iterationName at $commit. Its slice remains for cleanup. $failure" }
    }
    if ((Invoke-SliceGit $root @('symbolic-ref', 'HEAD')) -cne $iteration -or
        (Invoke-SliceGit $root @('rev-parse', 'HEAD')) -cnotin @($start, $commit)) {
        throw "Landing failed and HEAD moved independently. Check the worktree before resetting to $start. $failure"
    }
    Invoke-SliceGit $root @('reset', '--hard', $start) | Out-Host
    if ($pushUnknown) { throw "Push failed and origin could not confirm its tip. Check $iterationName for $commit before retrying. $failure" }
    throw $failure
}

# Once published, cleanup must not roll back the landed commit.
try { Remove-RemoteSlice $root $sliceRef $sha } catch {
    throw "Landed $Slice on $iterationName at $commit, but its remote branch was not deleted. $($_.Exception.Message)"
}
$kept = Remove-LocalSlice $root $sliceRef $sha
if ($kept) { Write-Host "Local $Slice stays: $kept" }
Write-Host "Landed $Slice on $iterationName at $commit"
