# The parts of ci-wait.ps1 that decide rather than talk to GitHub, so that
# scripts/ci-wait-lib.test.ps1 can run them on sample JSON from `gh`.

# "owner/name" from a remote URL (https or ssh form, with or without .git), or
# $null when it is not a GitHub one.
function Get-RepoFromUrl([string]$Url) {
    if ($Url -match '^(?:https?://(?:[^/@]+@)?github\.com/|(?:ssh://)?git@github\.com[:/])(?<repo>[^/\s]+/[^/\s]+?)(?:\.git)?/?$') {
        return $Matches.repo
    }
    $null
}

# The full sha of a commit given by a prefix, from the checkout at $Root; a full
# one is taken as it is, there or not. $null when the prefix fits no commit there,
# or several.
function Resolve-CiSha([string]$Sha, [string]$Root) {
    if ($Sha.Length -eq 40) { return $Sha.ToLowerInvariant() }
    $full = git -C $Root rev-parse --verify --quiet "$Sha^{commit}" 2>$null
    if ($LASTEXITCODE) { return $null }
    "$full".Trim()
}

# The ci.yml run for a commit to look at next, among what `gh run list` returned
# for a branch, or for the commit: one whose head is $Sha (a full sha, or a
# prefix of at least 7 characters). Several runs can share a commit (a push and a
# pull request), and every one of them counts: first one that ended in a failure,
# then one still going (the other way round with $WaitAll), each the newest by
# id; $Passed holds, by id, the last attempt seen to succeed, so that a run run
# again is waited for anew. With none of those left, the
# newest that was not stopped, else the newest. $null when there is none yet. A
# prefix that fits runs of different commits is refused, naming them. $Title
# narrows them to the runs whose title holds it (quick.ps1's runs, each with its
# mark).
function Select-CiRun($Runs, [string]$Sha, [string]$Workflow = 'CI', [string]$Title, $Passed = @{}, [bool]$WaitAll = $false) {
    if ($Sha.Length -lt 7) { throw "a sha of at least 7 characters is needed, not '$Sha'" }
    $found = @($Runs |
        Where-Object { $_.workflowName -eq $Workflow -and $_.headSha -and $_.headSha.StartsWith($Sha, [StringComparison]::OrdinalIgnoreCase) } |
        Where-Object { -not $Title -or "$($_.displayTitle)".Contains($Title) })
    $heads = @($found | ForEach-Object { $_.headSha.ToLowerInvariant() } | Select-Object -Unique)
    if ($heads.Count -gt 1) { throw "the sha prefix '$Sha' fits runs of several commits ($($heads -join ', ')): pass more of it" }
    $newest = @($found | Sort-Object { [long]$_.databaseId } -Descending)
    $stopped = Get-StoppedConclusion
    $failed = @($newest | Where-Object { $_.status -eq 'completed' -and $_.conclusion -ne $stopped -and (Test-BadConclusion $_.conclusion) })
    $going = @($newest | Where-Object { $_.status -ne 'completed' -and -not ($Passed.ContainsKey("$($_.databaseId)") -and $Passed["$($_.databaseId)"] -ge [int]$_.attempt) })
    $order = @(if ($WaitAll) { $going; $failed } else { $failed; $going })
    @($order + @($newest | Where-Object { $_.conclusion -ne $stopped }) + $newest) | Select-Object -First 1
}

# One line per job of a run (`gh run view --json jobs`): its name and what it
# ended in, or where it still is.
function Format-CiJobs($Jobs) {
    foreach ($job in $Jobs) {
        $state = if ($job.conclusion) { $job.conclusion } else { $job.status }
        '  {0,-14} {1}' -f $state, $job.name
    }
}

# True for a job or step conclusion that counts as a failure. Skipped and
# neutral are not; an empty one is a job or step that has not finished.
function Test-BadConclusion($Conclusion) {
    $Conclusion -and $Conclusion -notin @('success', 'skipped', 'neutral')
}

# The jobs of a run that have ended in a failure so far; unfinished ones are
# never in it, so it can be asked of a run that is still going.
function Get-FailedJobs($Jobs) {
    @($Jobs | Where-Object { Test-BadConclusion $_.conclusion })
}

# What failed in a run: each job that did not succeed with the steps that did
# not, as lines. Skipped jobs and steps are not failures; a job that failed
# without a failing step (a runner lost, a timeout) is listed as it is.
function Format-FailedJobs($Jobs) {
    foreach ($job in Get-FailedJobs $Jobs) {
        "  $($job.name): $($job.conclusion)"
        foreach ($step in $job.steps | Where-Object { Test-BadConclusion $_.conclusion }) {
            "    step $($step.number): $($step.name) ($($step.conclusion))"
        }
    }
}

# The jobs of a run that have not completed yet, as lines (name and status).
function Format-RunningJobs($Jobs) {
    foreach ($job in $Jobs | Where-Object { $_.status -ne 'completed' }) {
        '  {0,-14} {1}' -f $job.status, $job.name
    }
}

# True when the text of a failed gh call is GitHub's rate limit (HTTP 403 or 429,
# primary or secondary): a reason to wait, not a failure of the call.
function Test-GhRateLimit([string]$Text) {
    $Text -match '(?i)rate limit' -and $Text -match '(?i)\b(403|429)\b|API rate limit exceeded|secondary rate limit'
}

# True when gh refused to print a response because it holds terminal escape
# sequences and asks for --allow-escape-sequences.
function Test-GhEscapeRefusal([string]$Text) {
    $Text -match 'allow-escape-sequences'
}

# Seconds to wait after the Nth rate-limit answer in a row (1-based): 2, 4, 8
# minutes, then 10 at the most.
function Get-RateLimitWaitSeconds([int]$Attempt) {
    [int][Math]::Min(600, 120 * [Math]::Pow(2, [Math]::Max(0, $Attempt - 1)))
}

# Text without terminal color codes, whether a real ESC or the literal "^["
# that gh may print in its place.
function Remove-AnsiCodes([string]$Text) {
    $Text -replace "$([char]27)\[[0-9;]*[A-Za-z]", '' -replace '\^\[\[[0-9;]*[A-Za-z]', ''
}

# What says why a job failed, wherever in its log it stands: rustc's and
# clippy's error blocks (their warnings too in a log where cargo says that it
# denied them), a failed test's name and panic, a script test's FAIL
# and a hung test's HUNG line. Of those that start before line $Before, each said
# once, at most $Max lines in all and 20 to a block.
function Get-ErrorLines([string[]]$Lines, [int]$Before, [int]$Max = 60) {
    $seen = [System.Collections.Generic.HashSet[string]]::new()
    $out = [System.Collections.Generic.List[string]]::new()
    $left = 0
    $kinds = if ($Lines -cmatch '^error: warnings are denied by ') { 'error|warning' } else { 'error' }
    for ($i = 0; $i -lt $Before; $i++) {
        $block = $Lines[$i] -cmatch "^(($kinds)(\[\w+\])?: |thread '.*'.* panicked at )"
        if (-not $block -and $Lines[$i] -cnotmatch '^(test .+ \.\.\. FAILED$|FAIL |FAILED: |HUNG: )') { continue }
        $end = $i
        while ($block -and $end + 1 -lt $Lines.Count -and $end - $i -lt 19 -and $Lines[$end + 1] -and
            $Lines[$end + 1] -cnotmatch "^(error|warning|note: run with|thread '|test |----|failures:|##\[)") { $end++ }
        $text = @($Lines[$i..$end])
        $i = $end
        if (-not $seen.Add($text -join "`n")) { continue }
        if ($out.Count + $text.Count -gt $Max) { $left++ } else { $out.AddRange([string[]]$text) }
    }
    $out
    if ($left) { "($left more errors left out)" }
}

# A job's log under its heading: the errors its last $Lines do not reach, then
# those lines.
function Format-LogTail([string]$Heading, [string[]]$All, [int]$Lines) {
    "--- $Heading"
    if ($All.Count -gt $Lines) {
        $errors = @(Get-ErrorLines $All ($All.Count - $Lines))
        if ($errors) { '    (errors above the tail:)'; $errors; '    (the tail:)' }
        "    ($($All.Count - $Lines) earlier lines left out)"
    }
    $All | Select-Object -Last $Lines
}

# A job's log up to its last ##[error] line, where the failure is, without the
# post-job cleanup after it; the whole of one that has none.
function Select-ToLastError([string[]]$Lines) {
    for ($i = $Lines.Count - 1; $i -ge 0; $i--) { if ($Lines[$i] -match '##\[error\]') { return $Lines[0..$i] } }
    $Lines
}

# `gh run view --log-failed`'s lines ("job<TAB>step<TAB>timestamp text") cut to
# the last $Lines of each job, which is where a failure is reported, under a
# heading of the job and step; the timestamp and any color codes are dropped.
# Where GitHub's log does not tell its steps apart (gh then says UNKNOWN STEP), a
# job's lines are its whole log, and end in its cleanup.
function Format-FailedLog([string]$Log, [int]$Lines = 40) {
    $groups = [ordered]@{}
    foreach ($line in $Log -split "\r?\n") {
        $parts = $line -split "`t", 3
        if ($parts.Count -lt 3) { continue }
        $key = "$($parts[0]) / $($parts[1])"
        if (-not $groups.Contains($key)) { $groups[$key] = [System.Collections.Generic.List[string]]::new() }
        $text = Remove-AnsiCodes ($parts[2] -replace '^\S+Z ?', '')
        $groups[$key].Add($text)
    }
    foreach ($key in $groups.Keys) { Format-LogTail $key @(Select-ToLastError $groups[$key]) $Lines }
}

# Cut from a job's whole log (the REST endpoint's text, "timestamp text" lines) to
# its last $Lines up to the failure, under a heading with the job's name; stamps
# and color codes are dropped.
function Format-JobLogTail([string]$Name, [string]$Log, [int]$Lines = 40) {
    $all = @($Log -split "\r?\n" | Where-Object { $_ } | ForEach-Object { Remove-AnsiCodes ($_ -replace '^\S+Z ?', '') })
    if (-not $all) { return }
    Format-LogTail $Name @(Select-ToLastError $all) $Lines
}

# What a run's own conclusion says when it was stopped; GitHub's spelling.
function Get-StoppedConclusion { 'cancelled' } # lang-check: allow

# --- The wait itself. Everything that talks to gh, the clock or sleeping goes
# through Invoke-Gh, Get-CiNow and Start-CiSleep, which the tests replace.

function Get-CiNow { [DateTime]::UtcNow }
function Start-CiSleep([int]$Seconds) { Start-Sleep -Seconds $Seconds }

# Ends the wait with an exit code and a message; Wait-Ci turns it into its result.
function Stop-Ci([int]$Code, [string]$Message) {
    $e = [System.Exception]::new($Message)
    $e.Data['ExitCode'] = $Code
    throw $e
}

# Whether this gh's subcommand takes --allow-escape-sequences (gh 2.108 does not
# know it on `run view`); asked once per subcommand.
$script:CiEscapeFlag = @{}
function Test-GhEscapeFlag([string[]]$GhArgs) {
    [string[]]$words = if ($GhArgs[0] -eq 'run') { $GhArgs[0], $GhArgs[1] } else { $GhArgs[0] }
    $key = $words -join ' '
    if (-not $script:CiEscapeFlag.ContainsKey($key)) {
        $help = gh @words --help 2>&1
        $script:CiEscapeFlag[$key] = ($help -join "`n") -match 'allow-escape-sequences'
    }
    $script:CiEscapeFlag[$key]
}

# Runs gh; when it refuses a response for its terminal escape sequences, once
# more with the flag it names, if this gh has it. Out is what a successful call
# printed, without what it said on stderr beside it (a hint to try another
# command, on a branch with an open pull request), which would leave its JSON
# unreadable; a failed call's Out has both, for its message.
function Invoke-Gh([string[]]$GhArgs) {
    $out = gh @GhArgs 2>&1
    $code = $LASTEXITCODE
    if ($code -and (Test-GhEscapeRefusal ($out -join "`n")) -and (Test-GhEscapeFlag $GhArgs)) {
        $out = gh @GhArgs --allow-escape-sequences 2>&1
        $code = $LASTEXITCODE
    }
    if (-not $code) { $out = @($out | Where-Object { $_ -isnot [System.Management.Automation.ErrorRecord] }) }
    [pscustomobject]@{ Code = $code; Out = $out }
}

# Invoke-Gh, but a rate limit is waited out (and the call made again) rather
# than returned; the deadline bounds the waiting.
function Invoke-GhPatient($Ctx, [string[]]$GhArgs) {
    while ($true) {
        $r = Invoke-Gh $GhArgs
        if (-not $r.Code) { $Ctx.RateHits = 0; return $r }
        $text = ($r.Out -join "`n").Trim()
        if (-not (Test-GhRateLimit $text)) { return $r }
        $Ctx.RateHits++
        $wait = Get-RateLimitWaitSeconds $Ctx.RateHits
        $remaining = ($Ctx.Deadline - (Get-CiNow)).TotalSeconds
        if ($remaining -le 0) {
            Stop-Ci 2 "Timed out after $($Ctx.TimeoutMinutes) min, waiting out GitHub's rate limit. Last seen: $($Ctx.Last). Nothing was rerun or canceled."
        }
        # A pause that would cross the deadline is cut to what is left, for one more try.
        $wait = [int][Math]::Ceiling([Math]::Min($wait, $remaining))
        Write-Host "GitHub's rate limit is hit; waiting $([Math]::Round($wait / 60, 1)) min: $($text -replace '\s+', ' ')" -ForegroundColor DarkYellow
        Start-CiSleep $wait
    }
}

# gh's JSON, parsed and held in a .Json property (an empty list is nothing to
# return otherwise), or $null for a failed call, which is tried again at the
# next poll. Failures are counted per kind of call, so that successful calls of
# another kind do not hide a kind that keeps failing; five in a row end the wait.
function Get-CiJson($Ctx, [string]$Kind, [string[]]$GhArgs) {
    $r = Invoke-GhPatient $Ctx $GhArgs
    $text = ($r.Out -join "`n").Trim()
    if (-not $r.Code) {
        try {
            $json = $text | ConvertFrom-Json
            $Ctx.Failures[$Kind] = 0
            return [pscustomobject]@{ Json = $json }
        } catch {
            $text = "unreadable answer: $text"
        }
    }
    $Ctx.Failures[$Kind] = 1 + [int]$Ctx.Failures[$Kind]
    if ($Ctx.Failures[$Kind] -ge 5) { Stop-Ci 3 "gh failed five times in a row ($Kind), last: gh $($GhArgs -join ' ')`n$text" }
    Write-Host "gh failed (will retry): $($text -replace '\s+', ' ')" -ForegroundColor DarkYellow
    $null
}

# Prints the end of each of these jobs' logs, from the job log
# endpoint; $Else says what there is to do for one that GitHub does not give.
function Write-JobLogs($Ctx, $Run, $Jobs, [string]$Else) {
    foreach ($job in $Jobs) {
        $r = Invoke-Gh @('api', "repos/$($Ctx.Repo)/actions/jobs/$($job.databaseId)/logs")
        Write-Host ''
        if ($r.Code -or -not $r.Out) {
            Write-Host "($($job.name): ${Else}: $(($r.Out -join ' ').Trim()); see $($Run.url))"
        } else {
            Format-JobLogTail $job.name ($r.Out -join "`n") $Ctx.LogLines | Write-Host
        }
    }
}

# Prints a run that did not succeed: its jobs, what failed, what still runs and
# the failed logs. $Running says the run has not ended: its logs then come from
# the job log endpoint, which GitHub answers while the run goes on. Of a run that
# has just ended gh may have none yet: it reads one archive of the whole run,
# which GitHub makes at the end, and the jobs' own logs are there before it. It
# may also have only some of the failed jobs': the others' are then read so.
function Write-RunFailure($Ctx, $Run, $Jobs, [bool]$Running) {
    Write-Host ''
    Write-Host "Run $($Run.databaseId): $(if ($Running) { 'a job has failed, the run is still going' } else { $Run.conclusion })"
    Write-Host $Run.url
    Format-CiJobs $Jobs | Write-Host
    Write-Host ''
    Write-Host 'Failed:' -ForegroundColor Red
    Format-FailedJobs $Jobs | Write-Host
    if (-not $Running) {
        $r = Invoke-Gh @('run', 'view', "$($Run.databaseId)", '-R', $Ctx.Repo, '--log-failed')
        $lines = @(if (-not $r.Code) { ($r.Out -join "`n") -split "\r?\n" | Where-Object { $_.Split("`t").Count -ge 3 } })
        if ($lines) {
            Write-Host ''
            Format-FailedLog ($lines -join "`n") $Ctx.LogLines | Write-Host
        }
        $logged = @($lines | ForEach-Object { $_.Split("`t")[0] } | Select-Object -Unique)
        $others = @(Get-FailedJobs $Jobs | Where-Object { $_.name -cnotin $logged })
        if ($others) {
            Write-Host "(gh gave no log of the failed steps of $($others.name -join ', ')$(if ($r.Code) { ": $(($r.Out -join ' ').Trim())" }); from the jobs' own:)"
            Write-JobLogs $Ctx $Run $others 'its log could not be read either'
        }
        return
    }
    $unfinished = @(Format-RunningJobs $Jobs)
    if ($unfinished) {
        Write-Host ''
        Write-Host 'Still running (not waited for):'
        $unfinished | Write-Host
    }
    Write-JobLogs $Ctx $Run @(Get-FailedJobs $Jobs | Select-Object -First 3) 'log available when the run ends'
    Write-Host ''
    Write-Host 'The run was left going; nothing was rerun or canceled. -WaitAll waits for all of it.'
}

# pushed.yml checks the commits of every push to a slice branch, or to the
# quick/ one beside it (quick.ps1 -Push), and nothing cancels it, so what a push
# found is there alone once a newer one replaced it.
$PushedWorkflow = 'Pushed commits'

# The branch whose pushes start no CI (ci.yml leaves quick/** out) for the runs of
# a branch still being worked on. The whole name is kept, so that no two share one.
function Get-QuickBranch([string]$Branch) { "quick/$Branch" }

# Its runs among what `gh run list` returned for a branch: those that did not
# pass, those not over yet, and those that passed.
function Select-PushedRuns($Runs) {
    $of = @($Runs | Where-Object { $_.workflowName -eq $PushedWorkflow })
    [pscustomobject]@{
        Red     = @($of | Where-Object { $_.status -eq 'completed' -and (Test-BadConclusion $_.conclusion) })
        Running = @($of | Where-Object { $_.status -ne 'completed' })
        Passed  = @($of | Where-Object { $_.status -eq 'completed' -and $_.conclusion -eq 'success' })
    }
}

# What to say of the runs of pushed.yml that did not pass for a branch; with $Sha
# of each whether it is that commit's.
function Format-PushedFinds([string]$Branch, $Red, [string]$Sha) {
    "The check of pushed commits (pushed.yml) did not pass for a push to ${Branch}:"
    foreach ($run in $Red) {
        $of = if ($Sha) { if ($run.headSha.StartsWith($Sha, [StringComparison]::OrdinalIgnoreCase)) { ' (this commit)' } else { ' (another push)' } }
        "  $($run.headSha.Substring(0, 8))$of, run $($run.databaseId), $($run.url)"
    }
    'What it found stays readable on GitHub by that sha, though a newer push may have replaced it: read the run,'
    'and if it is a private name, tell the owner at once (AGENTS.md, "Nothing private"). No later push mends it;'
    'once it is dealt with, the slice goes on under a new branch name.'
}

# Select-PushedRuns for a slice branch CI ran on, or the quick/ branch of a quick
# run; empty for another; $null when the list could not be read.
function Get-PushedRuns($Ctx, [string]$Branch) {
    if ($Branch -cnotlike $(if ($Ctx.Name -ceq 'CI') { 'slice/*' } else { 'quick/*' })) { return Select-PushedRuns @() }
    # Every workflow's runs: gh cannot list by one the repository has not run.
    $runs = Get-CiJson $Ctx 'pushed' @('run', 'list', '-R', $Ctx.Repo, '--branch', $Branch, '--limit', '200',
        '--json', 'databaseId,headSha,status,conclusion,workflowName,url')
    if ($null -eq $runs) { return $null }
    Select-PushedRuns @($runs.Json)
}

# `gh run list` for the runs of a branch, or of a commit ($By), of $Ctx's
# workflow; $null when the list could not be read.
function Get-CiRuns($Ctx, [string[]]$By) {
    $of = if ($Ctx.Workflow) { '--workflow', $Ctx.Workflow }
    $runs = Get-CiJson $Ctx 'list' (@('run', 'list', '-R', $Ctx.Repo) + $By + @($of) + @('--limit', '50',
            '--json', 'databaseId,attempt,headSha,headBranch,status,conclusion,workflowName,url,displayTitle'))
    if ($null -eq $runs) { return $null }
    , @($runs.Json)
}

# The run of the commit to follow (Select-CiRun) when it is not $RunId (or when
# there is no $RunId yet), else $null; also $null when the list could not be
# read, which $Ctx.Unread then says.
# When no run exists yet it sets what was last seen.
function Get-OtherCiRun($Ctx, [string]$Branch, [string]$Sha, [string]$Short, $RunId) {
    # Without a branch GitHub is asked for the commit, by its full sha.
    $by = if ($Branch) { '--branch', $Branch } else { '--commit', $Sha }
    $runs = Get-CiRuns $Ctx $by
    $Ctx.Unread = $null -eq $runs
    if ($Ctx.Unread) { return $null }
    if ($Ctx.Title) {
        # The mark is this wait's own, so a marked run of another commit is the
        # run it started: the branch moved before GitHub took it.
        $moved = @($runs | Where-Object {
                $_.workflowName -eq $Ctx.Name -and "$($_.displayTitle)".Contains($Ctx.Title) -and
                -not "$($_.headSha)".StartsWith($Sha, [StringComparison]::OrdinalIgnoreCase)
            })
        if ($moved) {
            Stop-Ci 3 ("$Branch moved while the run was started: run $($moved[0].databaseId) is of $($moved[0].headSha.Substring(0, 8)), " +
                "not of $Short. It goes on by itself; start again for the branch as it is now.")
        }
    }
    try { $run = Select-CiRun $runs $Sha $Ctx.Name $Ctx.Title $Ctx.Passed $Ctx.WaitAll } catch { Stop-Ci 3 $_.Exception.Message }
    if ($run) {
        if (-not $RunId -or [long]$run.databaseId -ne [long]$RunId) { return $run }
        return $null
    }
    if (-not $RunId) {
        $of = $Ctx.Name
        $newest = @($runs | Sort-Object { [long]$_.databaseId } -Descending | Select-Object -First 1)
        $Ctx.Last = if (-not $Branch) { "no $of run for $Short on any branch yet (is it the tip of a push?)" } elseif ($newest) { "no $of run for $Short on $Branch ($(@($runs).Count) runs there, the newest for $($newest[0].headSha.Substring(0, 8)))" } else { "no $of run on $Branch at all" }
    }
    $null
}

# What is said when the run being followed changes.
function Format-CiSwitch($To, $From) {
    if ([long]$To -gt [long]$From) { "a newer run for this commit, ${To}: following it instead of $From" }
    else { "run $To of this commit counts too: following it after $From" }
}

# ci.yml cancels a slice branch's run when a newer push comes to it: the
# commit asked for then has no verdict, and the newer push's run decides. Ends
# the wait saying so, when the run stopped on $Branch has such a successor.
function Stop-CiIfReplaced($Ctx, [string]$Branch, [string]$Sha, $RunId) {
    if ($Ctx.Name -cne 'CI' -or $Branch -cnotlike 'slice/*') { return }
    $newer = @(Get-CiRuns $Ctx @('--branch', $Branch) | ForEach-Object { $_ } | Where-Object {
            $_.workflowName -eq 'CI' -and [long]$_.databaseId -gt [long]$RunId -and
            -not $_.headSha.StartsWith($Sha, [StringComparison]::OrdinalIgnoreCase)
        } | Sort-Object { [long]$_.databaseId } -Descending | Select-Object -First 1)
    if (-not $newer) { return }
    Stop-Ci 3 ("Run $RunId was stopped: a newer push to $Branch ($($newer[0].headSha.Substring(0, 8)), run $($newer[0].databaseId)) replaced it, " +
        "and that run decides. This commit has no verdict of its own; wait for the newer one: " +
        "./scripts/ci-wait.ps1 -Branch $Branch -Sha $($newer[0].headSha)")
}

function Wait-CiRun($Ctx, [string]$Branch, [string]$Sha, [int]$PollSeconds, [bool]$WaitAll) {
    $Repo = $Ctx.Repo
    # gh's own message says which account or host is the problem.
    $auth = Invoke-GhPatient $Ctx @('auth', 'status')
    if ($auth.Code) { Stop-Ci 3 "gh is not logged in (run 'gh auth login'):`n$($auth.Out -join "`n")" }

    $short = $Sha.Substring(0, [Math]::Min(8, $Sha.Length))
    Write-Host "Waiting for CI on $Repo, $(if ($Branch) { "branch $Branch" } else { 'any branch' }), commit $short (up to $($Ctx.TimeoutMinutes) min)"
    $runId = $null
    $runBranch = $Branch
    $attempt = $null
    $lastPrinted = $null
    $stoppedPolls = 0
    while ($true) {
        # The commit can have several runs (a push and a pull request), all of
        # which count, so each poll looks again, not only until one is found.
        $found = Get-OtherCiRun $Ctx $Branch $Sha $short $runId
        if ($found) {
            if ($runId) { Write-Host (Format-CiSwitch $found.databaseId $runId) }
            elseif (-not $Branch) { Write-Host "run $($found.databaseId) is on branch $($found.headBranch)" }
            $runId = $found.databaseId
            if (-not $Branch) { $runBranch = $found.headBranch }
            $attempt = $null
            $stoppedPolls = 0
        }
        if ($runId) {
            if ($null -ne $Ctx.Seen) { $Ctx.Seen.RunId = $runId }
            # One call answers for status, conclusion, attempt and jobs, so they
            # always belong together: a rerun between two calls cannot pair the
            # old attempt's conclusion with the new one's jobs.
            $view = Get-CiJson $Ctx 'view' @('run', 'view', "$runId", '-R', $Repo, '--json', 'databaseId,attempt,status,conclusion,url,jobs')
            if ($null -ne $view) {
                $view = $view.Json
                if ($null -ne $attempt -and $view.attempt -ne $attempt) {
                    Write-Host "run $runId was run again: following attempt $($view.attempt)"
                    $stoppedPolls = 0
                }
                $attempt = $view.attempt
                $Ctx.Last = "run $runId (attempt $attempt): $($view.status)"
                if ($view.status -eq 'completed') {
                    Write-Host "$((Get-Date).ToString('HH:mm:ss'))  $($Ctx.Last)"
                    # A run started since the last look counts too, as does one
                    # of the commit that failed or is still going.
                    if ($view.conclusion -eq 'success') { $Ctx.Passed["$runId"] = [int]$view.attempt }
                    $found = Get-OtherCiRun $Ctx $Branch $Sha $short $runId
                    if ($found) {
                        Write-Host (Format-CiSwitch $found.databaseId $runId)
                        $runId = $found.databaseId
                        $attempt = $null
                        $stoppedPolls = 0
                        continue
                    }
                    if ($view.conclusion -ne 'success') {
                        if ($view.conclusion -eq (Get-StoppedConclusion)) { Stop-CiIfReplaced $Ctx $runBranch $Sha $runId }
                        Write-RunFailure $Ctx $view $view.jobs $false
                        $pushed = Get-PushedRuns $Ctx $runBranch
                        if ($pushed.Red) {
                            Write-Host ''
                            Write-Host "Two things are wrong. $($Ctx.Name) itself did not pass: its failures are above. And:" -ForegroundColor Red
                            Format-PushedFinds $runBranch $pushed.Red $Sha | Write-Host -ForegroundColor Red
                        }
                        return 1
                    }
                    # Without the list another run of the commit may be going:
                    # no success until it is read. A green run does not answer
                    # for the pushes before it either.
                    $pushed = if ($Ctx.Unread) { $null } else { Get-PushedRuns $Ctx $runBranch }
                    if ($Ctx.Unread) { $Ctx.Last = "run $runId passed; the commit's other runs could not be listed yet" }
                    # A quick run can be over before GitHub has made the check.
                    $unchecked = $pushed -and $Ctx.NeedPushed -and -not $pushed.Red -and -not $pushed.Running -and
                        -not ($pushed.Passed | Where-Object { $_.headSha -eq $Sha })
                    if ($unchecked) {
                        $Ctx.Last = "run $runId passed; no check of pushed commits (pushed.yml) for $short yet, and [skip ci] in its message would start none"
                    } elseif ($pushed -and -not $pushed.Running) {
                        Write-Host ''
                        Write-Host "Run $($view.databaseId): $($view.conclusion)"
                        Write-Host $view.url
                        Format-CiJobs $view.jobs | Write-Host
                        if (-not $pushed.Red) { return 0 }
                        Write-Host ''
                        Write-Host "$($Ctx.Name) itself passed. What did not is apart from it:" -ForegroundColor Red
                        Format-PushedFinds $runBranch $pushed.Red $Sha | Write-Host -ForegroundColor Red
                        return 4
                    }
                    if ($pushed.Running) { $Ctx.Last = "run $runId passed; waiting for the check of pushed commits, run $($pushed.Running[0].databaseId)" }
                }
                if (-not $WaitAll) {
                    $failed = @(Get-FailedJobs $view.jobs)
                    if ($failed) {
                        # A job stopped while the run goes on may be a newer push
                        # taking the run down, which the run's own conclusion
                        # settles at the next poll; stopped jobs alone are given
                        # that one poll, any other failure ends the wait now.
                        $onlyStopped = -not ($failed | Where-Object { $_.conclusion -ne (Get-StoppedConclusion) })
                        if ($onlyStopped -and $stoppedPolls -lt 1) {
                            $stoppedPolls++
                        } else {
                            if ($onlyStopped) { Stop-CiIfReplaced $Ctx $runBranch $Sha $runId }
                            Write-RunFailure $Ctx $view $view.jobs $true
                            return 1
                        }
                    } else {
                        $stoppedPolls = 0
                    }
                }
            }
        }
        if ($Ctx.Last -ne $lastPrinted) {
            Write-Host "$((Get-Date).ToString('HH:mm:ss'))  $($Ctx.Last)"
            $lastPrinted = $Ctx.Last
        }
        $remaining = ($Ctx.Deadline - (Get-CiNow)).TotalSeconds
        if ($remaining -le 0) {
            Stop-Ci 2 "Timed out after $($Ctx.TimeoutMinutes) min. Last seen: $($Ctx.Last). Nothing was rerun or canceled."
        }
        # The last pause is cut to what is left, so that the deadline gets a final poll.
        Start-CiSleep ([int][Math]::Ceiling([Math]::Min($PollSeconds, $remaining)))
    }
}

# Waits for the CI run of a commit and prints how it ended; returns the exit code
# of ci-wait.ps1 (0 success, 1 failed, 2 timeout, 3 gh, the arguments, or a run
# that a newer push replaced, 4 success, but not of a check of pushed commits). quick.ps1 waits for its own workflow by the
# same rules: $Name its name, $Title the mark in its run's title, $Workflow ''
# as GitHub cannot list by a file the default branch lacks; $Seen takes RunId.
# With $NeedPushed success takes a check of this commit by pushed.yml that passed.
function Wait-Ci([string]$Repo, [string]$Branch, [string]$Sha, [int]$TimeoutMinutes = 120, [int]$PollSeconds = 60, [bool]$WaitAll = $false, [int]$LogLines = 40,
    [string]$Workflow = 'ci.yml', [string]$Name = 'CI', [string]$Title, [hashtable]$Seen, [bool]$NeedPushed = $false) {
    $ctx = @{
        Repo = $Repo; TimeoutMinutes = $TimeoutMinutes; LogLines = $LogLines
        Workflow = $Workflow; Name = $Name; Title = $Title; Seen = $Seen; NeedPushed = $NeedPushed
        Deadline = (Get-CiNow).AddMinutes($TimeoutMinutes)
        Last = 'nothing yet'; RateHits = 0; Failures = @{}; Passed = @{}; Unread = $false; WaitAll = $WaitAll
    }
    try {
        return (Wait-CiRun $ctx $Branch $Sha $PollSeconds $WaitAll)
    } catch {
        if (-not $_.Exception.Data.Contains('ExitCode')) { throw }
        $code = [int]$_.Exception.Data['ExitCode']
        Write-Host $_.Exception.Message -ForegroundColor $(if ($code -eq 3) { 'Red' } else { 'Yellow' })
        return $code
    }
}
