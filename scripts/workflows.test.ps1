#Requires -Version 7.4
# What the workflow files have to keep saying, where no run of theirs would
# tell that one had stopped saying it. Run: pwsh scripts/workflows.test.ps1
# (the gate runs it with the scripts group)
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/quick-lib.ps1"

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
function Get-Workflow([string]$Name) {
    (Get-Content -LiteralPath (Join-Path $RepoRoot ".github/workflows/$Name") -Raw -ErrorAction Stop) -replace "`r`n", "`n"
}
# The steps of a job, each as its own lines.
function Get-Steps([string]$Workflow, [string]$Job) {
    $body = [regex]::Match($Workflow, "(?ms)^  ${Job}:\n(.*?)(?=^  [a-z-]+:\n|\z)").Groups[1].Value
    @([regex]::Split($body, '(?m)^(?=      - )') | Select-Object -Skip 1)
}

Check 'the gate, the release workflows, the macOS app and the check of pushed commits use no cache' {
    foreach ($name in 'ci.yml', 'release.yml', 'env-image.yml', 'gpui.yml', 'pushed.yml') {
        $text = Get-Workflow $name
        if ($text -cnotmatch '(?m)^cache-mode: none$') { throw "$name does not turn caches off" }
        if ($text -cmatch '(?m)^[ \t]+cache-mode:') { throw "$name gives a job a cache-mode of its own" }
        if ($text -match 'uses:\s*["'']?actions/cache') { throw "$name uses actions/cache" }
    }
}
Check 'a quick/ branch starts no CI, and any other does' {
    foreach ($name in 'ci.yml', 'fuzz.yml') {
        if ((Get-Workflow $name) -cnotmatch "(?m)^  push:\n    branches: \['\*\*', '!quick/\*\*'\]$") { throw "$name does not run on every branch but quick/**" }
    }
    foreach ($branch in 'slice/wren', 'wren', 'iteration/wren', 'master') {
        if ((Get-QuickBranch $branch) -cne "quick/$branch") { throw "a quick run of $branch goes to $(Get-QuickBranch $branch)" }
    }
}
# The step $Id of a job says whether the branch changes $File, in any of its
# pushes: on a repository of its own.
function Assert-BranchStep([string]$Workflow, [string]$Job, [string]$Id, [string]$File) {
    $step = @(Get-Steps $Workflow $Job | Where-Object { $_ -cmatch "id: $Id\n" })
    if ($step.Count -ne 1) { throw "no one step $Id" }
    $run = [regex]::Match($step[0], '(?s)        run: \|\n(.*)$').Groups[1].Value -creplace '(?m)^          ', ''
    $sh = Get-Sh
    $dir = Join-Path $RepoRoot "test-build/workflows-test-$([guid]::NewGuid().ToString('n'))"
    New-Item -ItemType Directory -Force (Join-Path $dir (Split-Path $File)) | Out-Null
    $before = $env:GITHUB_REF, $env:GITHUB_SHA, $env:GITHUB_OUTPUT, $env:BEFORE, $env:GIT_CONFIG_GLOBAL
    Push-Location -LiteralPath $dir
    try {
        $env:GIT_CONFIG_GLOBAL = (New-Item -ItemType File (Join-Path $dir 'gitconfig')).FullName
        function G { git @args; if ($LASTEXITCODE) { throw "git $args failed" } }
        function Save([string]$File, [string]$Text) {
            Set-Content -LiteralPath $File -Value $Text
            G add $File
            G commit -qm "Change $Text"
            "$(G rev-parse HEAD)"
        }
        function Assert-Changed([string]$Expected, [string]$Ref, [string]$Sha, [string]$Old) {
            $env:GITHUB_REF = "refs/heads/$Ref"; $env:GITHUB_SHA = $Sha; $env:BEFORE = $Old; $env:GITHUB_OUTPUT = 'out.txt'
            $said = "$(& $sh -c (ConvertTo-BashScript $run))"
            if ($LASTEXITCODE -or $said -cne "changed=$Expected") { throw "$Ref at ${Sha}: expected $Expected, got '$said' ($LASTEXITCODE)" }
        }
        G init -q --template= -b master
        G config user.name Fixture
        G config user.email fixture@example.invalid
        $start = Save 'a.txt' one
        $changed = Save $File two
        $later = Save 'a.txt' three
        G update-ref refs/remotes/origin/master $start
        Assert-Changed 'true' 'slice/wren' $changed $start
        Assert-Changed 'true' 'slice/wren' $later $changed
        Assert-Changed 'true' 'iteration/wren' $later $changed
        # On master the push alone counts.
        Assert-Changed 'false' 'master' $later $changed
        Assert-Changed 'true' 'master' $later $start
        # By hand on master, or with an old tip that is gone.
        Assert-Changed 'true' 'master' $later ''
        Assert-Changed 'true' 'master' $later ('1' * 40)
        # The push that makes master has no old tip.
        Assert-Changed 'true' 'master' $later ('0' * 40)
        # What master changed since is not the branch's.
        G update-ref refs/remotes/origin/master $changed
        Assert-Changed 'false' 'slice/wren' $later $changed
        G checkout -q --detach $start
        Assert-Changed 'false' 'slice/wren' (Save 'b.txt' four) $start
    } finally {
        Pop-Location
        $env:GITHUB_REF, $env:GITHUB_SHA, $env:GITHUB_OUTPUT, $env:BEFORE, $env:GIT_CONFIG_GLOBAL = $before
        Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
# What the `if` of a job comes to, its names taken from $Values. It has only
# names, strings, == and !=, && and ||, and parentheses.
function Test-JobIf([string]$Workflow, [string]$Job, [hashtable]$Values) {
    $of = [regex]::Match($Workflow, "(?m)^  ${Job}:\n(?:    .*\n)*?    if: \`$\{\{ ([^\n]*) \}\}$").Groups[1].Value
    if (-not $of) { throw "$Job has no if" }
    $said = [regex]::Replace($of, "'[^']*'|==|!=|&&|\|\||[()]|[a-z_.]+|\s+|.", {
            param($part)
            switch -CaseSensitive -Regex ("$part") {
                '^==$' { '-eq'; break }
                '^!=$' { '-ne'; break }
                '^&&$' { '-and'; break }
                '^\|\|$' { '-or'; break }
                "^(\s+|[()]|'.*')$" { "$part"; break }
                '^[a-z]' {
                    if (-not $Values.ContainsKey("$part")) { throw "the if of $Job asks for $part" }
                    "'$($Values["$part"])'"
                    break
                }
                default { throw "the if of $Job has '$part'" }
            }
        })
    [bool](& ([scriptblock]::Create($said)))
}
Check 'the installer''s cases run once for a commit, where its branch changed them in any push' {
    $ci = Get-Workflow 'ci.yml'
    if ($ci -cnotmatch "(?m)^  installer:\n    needs: scripts\n    if: .*\n    uses: \./\.github/workflows/installer\.yml$") { throw 'ci.yml does not call installer.yml' }
    # A group shared with a push's run would let one started by hand stop it.
    if ((Get-Workflow 'installer.yml') -cmatch 'concurrency:') { throw 'installer.yml has a concurrency group' }
    Assert-BranchStep $ci 'scripts' 'installer' 'src-tauri/windows/installer.nsi'
    foreach ($case in @(
            @('push', '', $true), @('workflow_dispatch', '', $true),
            # The push to its branch has run them.
            @('pull_request', 'quillfern/wren', $false),
            @('pull_request', 'elsewhere/wren', $true),
            # A fork deleted since.
            @('pull_request', '', $true)
        )) {
        foreach ($changed in 'true', 'false') {
            $runs = Test-JobIf $ci 'installer' @{
                'github.event_name' = $case[0]; 'github.repository' = 'quillfern/wren'
                'github.event.pull_request.head.repo.full_name' = $case[1]; 'needs.scripts.outputs.installer' = $changed
            }
            if ($runs -ne ($case[2] -and $changed -eq 'true')) { throw "$($case[0]) from '$($case[1])', changed $changed`: runs is $runs" }
        }
    }
}
Check 'the fuzz targets run for a branch that changed the lockfile in any of its pushes, and always by the clock or by hand' {
    $fuzz = Get-Workflow 'fuzz.yml'
    if ($fuzz -cmatch '(?m)^    paths') { throw 'fuzz.yml has a path filter: it sees the last push alone' }
    if ($fuzz -cmatch '(?m)^concurrency:' -or $fuzz -cnotmatch '(?m)^      group: fuzz-\$\{\{ github\.ref \}\}-\$\{\{ matrix\.target \}\}$') {
        throw 'fuzz.yml: a run with nothing to fuzz, or the other target, can take the place of one waiting'
    }
    Assert-BranchStep $fuzz 'lockfile' 'lockfile' 'src-tauri/Cargo.lock'
    foreach ($case in @('push', 'true', $true), @('push', 'false', $false), @('schedule', 'false', $true), @('workflow_dispatch', 'false', $true)) {
        $runs = Test-JobIf $fuzz 'fuzz' @{ 'github.event_name' = $case[0]; 'needs.lockfile.outputs.changed' = $case[1] }
        if ($runs -ne $case[2]) { throw "$($case[0]), changed $($case[1]): runs is $runs" }
    }
}
Check 'every push to a slice branch or its quick/ one has its commits checked, and nothing cancels that' {
    $text = Get-Workflow 'pushed.yml'
    if ($text -cmatch 'concurrency:') { throw 'pushed.yml has a concurrency group: a newer push would stop or drop a check' }
    if ($text -cnotmatch "(?m)^  push:\n    branches: \['slice/\*\*', 'quick/\*\*'\]$") { throw 'pushed.yml does not run on every push to slice/** and quick/**' }
    # ci-wait.ps1 and land-slice.ps1 know its runs by this name.
    if ($text -cnotmatch "(?m)^name: $PushedWorkflow$") { throw "pushed.yml is not named '$PushedWorkflow'" }
    foreach ($call in 'sh scripts/check-commit-msg.sh --branch', 'sh scripts/check-private.sh $need --name "$GITHUB_REF_NAME" --range') {
        if (-not $text.Contains($call)) { throw "pushed.yml does not call $call" }
    }
    if (-not ($text -cmatch 'origin/master\.\.')) { throw 'pushed.yml does not check every commit master lacks' }
}
Check 'a commit message is held to the rules of this repository''s branch, not of a fork''s of the same name' {
    $step = @(Get-Steps (Get-Workflow 'ci.yml') 'scripts' | Where-Object { $_ -cmatch 'run: sh scripts/check-commit-msg\.sh' })
    if ($step.Count -ne 1) { throw 'no one step checks the messages' }
    $of = [regex]::Match($step[0], '(?m)^          BRANCH: \$\{\{ ([^\n]*) \}\}$').Groups[1].Value
    if (-not $of) { throw 'BRANCH is no expression' }
    foreach ($case in @(
            # The pull request's repository, its label, its branch, the ref's name.
            @('quillfern/wren', 'quillfern:master', 'master', '7/merge', 'master'),
            @('quillfern/wren', 'quillfern:slice/x', 'slice/x', '7/merge', 'slice/x'),
            @('elsewhere/wren', 'elsewhere:master', 'master', '7/merge', 'elsewhere:master'),
            @('elsewhere/wren', 'elsewhere:release/1', 'release/1', '7/merge', 'elsewhere:release/1'),
            # A fork deleted since, and a push.
            @('', 'elsewhere:master', 'master', '7/merge', 'elsewhere:master'),
            @('', '', '', 'master', 'master')
        )) {
        $values = @{
            'github.repository' = 'quillfern/wren'; 'github.event.pull_request.head.repo.full_name' = $case[0]
            'github.event.pull_request.head.label' = $case[1]; 'github.head_ref' = $case[2]; 'github.ref_name' = $case[3]
        }
        # As GitHub has it: && and || give the operand that decided, not true.
        $got = ''
        foreach ($any in $of -split ' \|\| ') {
            foreach ($all in $any -split ' && ') {
                $sides = @($all -split ' != ' | ForEach-Object {
                        if (-not $values.ContainsKey($_)) { throw "BRANCH asks for $_" }
                        $values[$_]
                    })
                $got = if ($sides.Count -eq 2) { $sides[0] -ne $sides[1] } else { $sides[0] }
                if (-not $got) { break }
            }
            if ($got) { break }
        }
        if ($got -cne $case[4]) { throw "$($case -join ', '): BRANCH is '$got'" }
    }
}
Check 'each run of CI takes the commits it brings, and the push that makes master all there are' {
    $step = @(Get-Steps (Get-Workflow 'ci.yml') 'scripts' | Where-Object { $_ -cmatch 'id: range\n' })
    if ($step.Count -ne 1) { throw 'no one step range' }
    $run = [regex]::Match($step[0], '(?s)        run: \|\n(.*)$').Groups[1].Value -creplace '(?m)^          ', ''
    $sh = Get-Sh
    $dir = Join-Path $RepoRoot "test-build/workflows-test-$([guid]::NewGuid().ToString('n'))"
    New-Item -ItemType Directory -Force $dir | Out-Null
    $names = 'HEAD', 'BASE', 'BEFORE', 'GITHUB_REF', 'GITHUB_OUTPUT', 'GIT_CONFIG_GLOBAL'
    $was = @{}
    foreach ($name in $names) { $was[$name] = [Environment]::GetEnvironmentVariable($name) }
    Push-Location -LiteralPath $dir
    try {
        $env:GIT_CONFIG_GLOBAL = (New-Item -ItemType File (Join-Path $dir 'gitconfig')).FullName
        function G { git @args; if ($LASTEXITCODE) { throw "git $args failed" } }
        G init -q --template= -b master
        G config user.name Fixture
        G config user.email fixture@example.invalid
        $shas = foreach ($text in 'one', 'two', 'three') { G commit -q --allow-empty -m $text; "$(G rev-parse HEAD)" }
        function Assert-Range([string]$Ref, [string]$Before, [string]$Base, [string[]]$Brings) {
            $env:HEAD = "$(G rev-parse HEAD)"; $env:GITHUB_REF = "refs/heads/$Ref"; $env:BEFORE = $Before; $env:BASE = $Base
            $env:GITHUB_OUTPUT = 'out.txt'
            Set-Content -LiteralPath 'out.txt' -Value '' -NoNewline
            & $sh -ec (ConvertTo-BashScript $run) | Out-Null
            if ($LASTEXITCODE) { throw "$Ref after '$Before' failed ($LASTEXITCODE)" }
            $revs = [regex]::Match((Get-Content 'out.txt' -Raw), '(?m)^revs=(.*)$').Groups[1].Value.Trim()
            $took = @(G rev-list --reverse @($revs.Split(' ')))
            if (($took -join ' ') -cne ($Brings -join ' ')) { throw "$Ref after '$Before' takes $($took.Count) commits by '$revs', not $($Brings.Count)" }
        }
        G update-ref refs/remotes/origin/master $shas[2]
        Assert-Range 'master' ('0' * 40) '' $shas
        Assert-Range 'master' $shas[1] '' $shas[2]
        G update-ref refs/remotes/origin/master $shas[0]
        Assert-Range 'slice/wren' ('0' * 40) '' $shas[1..2]
        Assert-Range 'iteration/wren' ('0' * 40) '' $shas[1..2]
        Assert-Range 'iteration/wren' $shas[1] '' $shas[2]
    } finally {
        Pop-Location
        foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $was[$name]) }
        Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
Check 'the addresses on the commits are checked with the private names, but not in a fork''s own CI' {
    foreach ($name in 'ci.yml', 'pushed.yml') {
        $text = Get-Workflow $name
        if ($text -cnotmatch '\[ "\$FORK" = true \] \|\| sh scripts/check-address\.sh --github "\$GITHUB_REPOSITORY" (\$merged )?--range \$?') { throw "$name does not check them" }
    }
    if (-not (Get-Workflow 'pr.yml').Contains('sh scripts/check-private-event.sh')) { throw 'pr.yml does not run check-private-event.sh' }
}
Check 'each post has its check: by its event, or once a day where it has none' {
    $text = Get-Workflow 'posts.yml'
    # GitHub takes no workflow that names an event it does not know, and
    # commit_comment is none of its list (events-that-trigger-workflows).
    if ($text -cmatch '(?m)^  commit_comment:') { throw 'commit_comment starts no workflow' }
    foreach ($event in 'issues', 'issue_comment', 'milestone', 'release') {
        if ($text -cnotmatch "(?m)^  ${event}:") { throw "$event does not start it" }
    }
    foreach ($by in 'olive', 'sam') {
        $runs = Test-JobIf $text 'posted-text' @{ 'github.event.sender.login' = $by; 'github.repository_owner' = 'olive' }
        if ($runs -ne ($by -eq 'olive')) { throw "posted-text, for what $by did" }
    }
    # GitHub switches a workflow with a schedule off in an idle repository, and
    # its other events with it.
    if ($text -cmatch '(?m)^  schedule:') { throw 'posts.yml has a schedule, and can be switched off for it' }
    $text = Get-Workflow 'commit-comments.yml'
    $starts = [regex]::Matches([regex]::Match($text, '(?ms)^on:\n(.*?)^\S').Groups[1].Value, '(?m)^  (\w+):').ForEach({ $_.Groups[1].Value })
    if ("$starts" -cne 'schedule workflow_dispatch') { throw "the comments on commits are read by: $starts" }
    $step = @(Get-Steps $text 'commit-comments' | Where-Object { $_ -cmatch '--commit-comments' })
    if ($step.Count -ne 1 -or $step[0] -cnotmatch 'PRIVATE_NAMES: \$\{\{ secrets\.PRIVATE_NAMES \}\}') { throw 'the comments on commits are not checked with the list' }
}
Check 'master fills a cache for every kind of quick run, and makes nothing to hand on' {
    $quick = Get-Workflow 'quick.yml'
    $filled = [regex]::Match($quick, "'(\[`"[^\]]*\])'").Groups[1].Value | ConvertFrom-Json
    # The live tests are built on the Windows tests' cache.
    $of = "$(@($QuickKinds.Keys | Where-Object { $_ -ne 'live-tests' } | Sort-Object) -join ', ')"
    if ("$(@($filled | Sort-Object) -join ', ')" -cne $of) { throw "master fills $($filled -join ', '), not $of" }
    $handing = @(Get-Steps $quick 'build' | Where-Object { $_ -match 'upload-artifact|quick-out/exe' })
    if ($handing.Count -lt 5) { throw "only $($handing.Count) steps found that hand files on" }
    foreach ($step in $handing) {
        if ($step -cnotmatch "outputs\.warm == 'false'") { throw "runs while filling master's caches: $step" }
    }
}
Check 'quick.yml offers every kind of run, and runs none of the live tests' {
    $quick = Get-Workflow 'quick.yml'
    $options = [regex]::Match($quick, '(?m)^        options: \[([^\]]*)\]$').Groups[1].Value
    if ($options -cne ($QuickKinds.Keys -join ', ')) { throw "it offers $options" }
    # The last `run:` at that depth is the job; `defaults` has one before it.
    if ([regex]::Match($quick, '(?s)^.*(\n  run:\n.*)$').Groups[1].Value.Contains('live-tests')) { throw 'the run job names live-tests: their accounts are on no runner' }
}
Check 'a build that failed saves no cache' {
    $trim = @(Get-Steps (Get-Workflow 'quick.yml') 'build' | Where-Object { $_ -cmatch 'id: trim' })
    if ($trim.Count -ne 1) { throw 'no one trim step' }
    if (-not $trim[0].Contains("&& steps.build.outcome == 'success' &&")) {
        throw 'the trim, which the save follows, takes a failed build''s half-built dependencies'
    }
}

if ($failures) { Write-Host "$failures failed" -ForegroundColor Red; exit 1 }
Write-Host 'all passed'
