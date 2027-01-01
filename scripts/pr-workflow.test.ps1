#Requires -Version 7.4
# pr-message is a required check that a push and an edit start together: a run
# canceled for another leaves a result on the commit that holds the merge, and a
# run that checks its event's text can end after the edit's with the old one.
. "$PSScriptRoot/lib.ps1"

$text = Get-Content -LiteralPath (Join-Path $RepoRoot '.github/workflows/pr.yml') -Raw
$block = [regex]::Match($text, '(?m)^concurrency:\r?\n((?:[ \t]+.*\r?\n)+)').Groups[1].Value
# With no group at all nothing is canceled either.
if ($block -and ($block -notmatch '(?m)^\s+cancel-in-progress:\s*false\s*$' -or $block -notmatch '(?m)^\s+queue:\s*max\s*$')) {
    throw "pr.yml's concurrency group must cancel no run, running (cancel-in-progress: false) or waiting (queue: max)"
}
if ($text -match '(?m)^[ \t]+concurrency:') { throw 'pr.yml gives a job a concurrency group of its own: see its header' }
if ($text -match 'github\.event\.pull_request\.(title|body)') {
    throw 'pr.yml takes a title or a body from its event: scripts/check-pr-message.sh reads them as the job runs'
}
$permissions = [regex]::Matches($text, '(?m)^\s+([a-z-]+):\s*(write|write-all)\s*(#.*)?$')
if ($permissions.Count) { throw 'pr.yml gives a token leave to write: its jobs only read' }
Write-Output 'pull request workflow tests passed'
