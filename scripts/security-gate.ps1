# Whether the security checks (.github/workflows/security.yml: cargo-deny,
# gitleaks, their own tests, CodeQL) passed on a commit, for the workflows that
# sign what was built from it (release.yml, env-image.yml). Dot-sourced: each
# asks once before it builds and once more right before it signs, since the
# approval in between can come days later.
#
#   . ./scripts/security-gate.ps1
#   Assert-SecurityPassed -Repo owner/name -Sha <commit> -Ref refs/tags/v1.2.3
#
# It returns when they did and throws when not, saying what to do. What counts is
# the newest run on that very commit, by when its newest attempt began: a green
# one before it does not make up for it. A pull request's run is none, whatever
# its commit: it checked the merge GitHub made for it. Nor is a run that was run
# again, in part or whole: for the jobs a re-run leaves out GitHub's pages do not
# say which answer and time it lists, so that takes a run of its own.
#
# A green run says that CodeQL's analysis ran and its results went up, not that it
# found nothing: alerts turn no job red, and a person looks at those
# (docs/releasing.md, "The security checks").
#
# The checks' answer changes with no change to the commit, as an advisory or a
# query is published, so one older than $SecurityMaxAge is none. They are not run
# here instead: the job that signs runs no tool that is not the signing's.
#
# Reads only, through gh (GH_TOKEN; the job's token needs actions: read).

$SecurityWorkflow = 'security.yml'

# Its jobs, as GitHub names them, each of which has to be there and have
# succeeded: security-gate.test.ps1 holds them to the workflow.
$SecurityJobs = @(
    'supply-chain-tests', 'cargo-deny', 'gitleaks', 'codeql (actions)', 'codeql (rust)'
    'codeql-upload (actions)', 'codeql-upload (rust)'
)

# RustSec publishes advisories on most working days, so a day. The run master's
# push starts is young enough for a tag made with it, and a later one starts a run
# by hand, which takes minutes.
$SecurityMaxAge = [timespan]::FromHours(24)

# The events whose run checks the commit itself.
$SecurityEvents = 'push', 'schedule', 'workflow_dispatch'

# How long a run may take: CodeQL's analysis an hour and its upload ten minutes
# after it (the workflow's timeout-minutes), and ten for a runner to be free.
$SecurityMaxRun = 80

# --- what the tests replace ---

function Get-SecurityNow { [DateTimeOffset]::UtcNow }
function Start-SecuritySleep([int]$Seconds) { Start-Sleep -Seconds $Seconds }
function Get-SecurityApi([string]$Path) {
    $out = gh api -H 'Accept: application/vnd.github+json' $Path
    if ($LASTEXITCODE) { throw "gh api $Path failed (exit $LASTEXITCODE)" }
    $out | ConvertFrom-Json
}

# --- what decides ---

function ConvertTo-SecurityTime($Value) {
    if ($Value -is [datetime]) { return [DateTimeOffset]$Value.ToUniversalTime() }
    [DateTimeOffset]::Parse("$Value", [cultureinfo]::InvariantCulture, 'AssumeUniversal')
}

# The run that decides among what GitHub lists for the commit, or $null.
function Select-SecurityRun($Runs, [string]$Sha) {
    @($Runs) | Where-Object { $_ -and $_.head_sha -ceq $Sha -and $_.event -cin $SecurityEvents } |
        Sort-Object { ConvertTo-SecurityTime $_.run_started_at }, { [long]$_.id } -Descending | Select-Object -First 1
}

# The newest run on the commit, or $null. Each event is asked for by itself, as
# pull requests' runs could fill the pages, and its pages are read to the end: one
# run left out could be the newest. GitHub gives at most 1,000 runs for such a
# search, so at that many some may be left out. A run that starts while the pages
# are read moves the others on by one, and the last of a page comes again on the
# next: each counts once, or the new one would be missed with the sum right.
# https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow
function Get-SecurityRun([string]$Repo, [string]$Sha) {
    $all = foreach ($event in $SecurityEvents) {
        $page = 0
        $read = [Collections.Generic.HashSet[long]]::new()
        do {
            $page++
            $answer = Get-SecurityApi "repos/$Repo/actions/workflows/$SecurityWorkflow/runs?head_sha=$Sha&event=$event&per_page=100&page=$page"
            if ($answer.total_count -ge 1000) {
                throw "GitHub counts $($answer.total_count) runs of $SecurityWorkflow by $event on $Sha and lists no more than 1,000, so which is the newest cannot be told. Release from a new commit."
            }
            $runs = @($answer.workflow_runs | Where-Object { $_ })
            foreach ($run in $runs) { [void]$read.Add($run.id) }
            $runs
        } while ($runs -and $read.Count -lt $answer.total_count)
        if ($read.Count -ne $answer.total_count) {
            throw "GitHub lists $($read.Count) of the $($answer.total_count) runs of $SecurityWorkflow by $event on $Sha, so which is the newest cannot be told. Re-run the failed jobs of this run."
        }
    }
    Select-SecurityRun $all $Sha
}

# Whether two looks found the same attempt of the same run, still over.
function Test-SameRun($One, $Other) {
    $Other -and $One.id -eq $Other.id -and $One.run_attempt -eq $Other.run_attempt -and $One.status -ceq $Other.status
}

# Why a completed run is no leave to sign, or nothing. Its age is that of the job
# that started first.
function Get-SecurityRefusal($Run, $Jobs, [DateTimeOffset]$Now) {
    if ($Run.conclusion -cne 'success') { return "ended as $($Run.conclusion)" }
    $ended = @($Jobs | Where-Object { $_ })
    foreach ($name in $SecurityJobs) {
        $job = @($ended | Where-Object { $_.name -ceq $name })
        if (-not $job) { return "has no job $name" }
        foreach ($one in $job) { if ($one.conclusion -cne 'success') { return "passed, and its job $name ended as $($one.conclusion)" } }
    }
    $oldest = $ended | ForEach-Object { ConvertTo-SecurityTime $_.started_at } | Sort-Object | Select-Object -First 1
    $age = $Now - $oldest
    if ($age -gt $SecurityMaxAge) {
        return "passed $([math]::Floor($age.TotalHours)) hours ago, and an answer older than $($SecurityMaxAge.TotalHours) hours may miss a new advisory"
    }
}

# What a person does about it. A run by hand takes a branch or a tag, not a
# commit: the tag that is being released is one on the commit.
function Get-SecurityAdvice([string]$Repo, [string]$Ref) {
    $name = $Ref -creplace '\Arefs/(tags|heads)/', ''
    "Run the checks on this commit (gh workflow run $SecurityWorkflow -R $Repo --ref $name), all of them in a new run, and once " +
    'they passed re-run the failed jobs of this run. Where GitHub says the workflow is disabled, as it does to one with a ' +
    "schedule after 60 idle days, gh workflow enable $SecurityWorkflow -R $Repo comes first. " +
    'What they find is mended in a new commit, under a new tag (docs/releasing.md, "The security checks").'
}

# A run not there yet counts as one still going for the first minutes: the tag
# and the commit may have been pushed together.
function Assert-SecurityPassed([string]$Repo, [string]$Sha, [string]$Ref, [int]$WaitMinutes = $SecurityMaxRun) {
    if ($Sha -cnotmatch '\A[0-9a-f]{40}\z') { throw "'$Sha' is not a full commit sha to ask about" }
    $what = "The security checks ($SecurityWorkflow)"
    $advice = Get-SecurityAdvice $Repo $Ref
    $began = Get-SecurityNow
    while ($true) {
        $run = Get-SecurityRun $Repo $Sha
        if ($run -and $run.run_attempt -ne 1) {
            throw "$what may not be signed on: their newest run on $Sha is attempt $($run.run_attempt) of one run again, and only a new run answers for every job. $($run.html_url)`n$advice"
        }
        if ($run -and $run.status -ceq 'completed') {
            $jobs = (Get-SecurityApi "repos/$Repo/actions/runs/$($run.id)/jobs?filter=latest&per_page=100").jobs
            # Another may have begun while this one was read.
            $newest = Get-SecurityRun $Repo $Sha
            if (-not (Test-SameRun $run $newest)) {
                $run = $newest
            } else {
                $why = Get-SecurityRefusal $run $jobs (Get-SecurityNow)
                if ($why) { throw "$what may not be signed on: their newest run on $Sha $why. $($run.html_url)`n$advice" }
                Write-Host "$what passed on $Sha`: $($run.html_url)"
                return
            }
        }
        $waited = ((Get-SecurityNow) - $began).TotalMinutes
        if (-not $run -and $waited -ge [math]::Min(5, $WaitMinutes)) {
            throw "$what have not run on $Sha; a pull request's run is none on the commit.`n$advice"
        }
        if ($waited -ge $WaitMinutes) {
            throw "$what are still not done on $Sha after $WaitMinutes minutes: $($run.html_url)`n" +
                'Wait for that run to end and then re-run the failed jobs of this one. Start no other: it would be the newest, and waited for in its turn.'
        }
        Write-Host "$what on $Sha`: $(if ($run) { $run.status } else { 'no run yet' }); checking again in 30 s"
        Start-SecuritySleep 30
    }
}
