#Requires -Version 7.4
# Tests for repo-settings.ps1, run whole against a stand-in for gh that keeps a
# made-up repository's settings and answers as GitHub's documentation says.
# Run: pwsh scripts/repo-settings.test.ps1 (the gate runs it with the scripts group)
. "$PSScriptRoot/lib.ps1"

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
    if ("$Actual" -cne "$Expected") { throw "expected '$Expected', got '$Actual'" }
}

# A repository as GitHub makes one. What is kept under a path is what a GET of
# it answers; a path that is not there is a 404.
function New-FakeGitHub([switch]$Master, [switch]$Private) {
    $repo = 'repos/quillfern/wren'
    $script:gitHub = @{
        Calls     = [Collections.Generic.List[string]]::new()
        Written   = [Collections.Generic.List[string]]::new()
        NextId    = 100
        # What GitHub answers but does not take: as if it had no such setting.
        Ignores   = @()
        FailOn    = ''
        # What its answers leave out.
        Silent    = @()
        Rulesets  = [ordered]@{}
        Policies  = @{}
        At        = @{
            'users/quillfern'                                     = @{ login = 'quillfern'; id = 4217; type = 'User' }
            $repo                                                 = @{
                visibility = $Private ? 'private' : 'public'; default_branch = 'master'; permissions = @{ admin = $true }
                description = $null; has_issues = $true; has_wiki = $true; has_discussions = $false
                allow_merge_commit = $true; allow_squash_merge = $true; allow_rebase_merge = $true; allow_auto_merge = $false
                delete_branch_on_merge = $false; squash_merge_commit_title = 'COMMIT_OR_PR_TITLE'
                squash_merge_commit_message = 'COMMIT_MESSAGES'; merge_commit_title = 'MERGE_MESSAGE'; merge_commit_message = 'PR_TITLE'
                security_and_analysis = @{ secret_scanning = @{ status = 'disabled' }; secret_scanning_push_protection = @{ status = 'disabled' } }
            }
            "$repo/topics"                                        = @{ names = @() }
            "$repo/private-vulnerability-reporting"               = @{ enabled = $false }
            "$repo/actions/permissions"                           = @{ enabled = $true; allowed_actions = 'all'; sha_pinning_required = $false }
            "$repo/actions/permissions/workflow"                  = @{ default_workflow_permissions = 'write'; can_approve_pull_request_reviews = $true }
            "$repo/actions/permissions/fork-pr-contributor-approval" = @{ approval_policy = 'first_time_contributors' }
            "$repo/actions/secrets"                               = @{ total_count = 0; secrets = @() }
            "$repo/actions/variables"                             = @{ total_count = 0; variables = @() }
        }
    }
    if ($Master) { $gitHub.At["$repo/branches/master"] = @{ name = 'master' } }
}

function gh {
    $piped = @($input) -join "`n"
    $global:LASTEXITCODE = 0
    if ($args[0] -ceq 'repo') {
        $gitHub.Written.Add("$args")
        if ("$args" -cne 'repo edit quillfern/wren --enable-discussions') { throw "gh was asked: $args" }
        $gitHub.At['repos/quillfern/wren'].has_discussions = $true
        return
    }
    if ("$($args[0..1])" -cne 'api --method') { throw "gh was asked: $args" }
    $method, $whole = $args[2, 3]
    $path = $whole.Split('?')[0]
    $gitHub.Calls.Add("$method $path")
    if ($gitHub.FailOn -and "$method $path" -clike $gitHub.FailOn) {
        $global:LASTEXITCODE = 1
        '{"message":"Validation Failed","status":"422"}'
        Write-Error 'gh: Validation Failed (HTTP 422)' -ErrorAction Continue
        return
    }
    $body = if ($piped) { ConvertFrom-Json $piped -AsHashtable }
    if (($args -ccontains '--input') -ne [bool]$piped) { throw "$method $path lost its body" }
    $repo = 'repos/quillfern/wren'
    $answer = $null
    if ($method -cne 'GET') {
        $gitHub.Written.Add("$method $path")
        foreach ($name in $gitHub.Ignores) { if ($body) { $body.Remove($name) } }
    }
    switch -Regex -CaseSensitive ("$method $path") {
        "^PATCH $repo$" {
            foreach ($key in $body.Keys) {
                if ($key -ceq 'security_and_analysis') { foreach ($scan in $body[$key].Keys) { $gitHub.At[$repo][$key][$scan] = $body[$key][$scan] } }
                elseif (-not $gitHub.At[$repo].ContainsKey($key)) { throw "no such setting: $key" }
                else { $gitHub.At[$repo][$key] = $body[$key] }
            }
            break
        }
        "^PUT $repo/(private-vulnerability-reporting|immutable-releases)$" { $gitHub.At[$path] = @{ enabled = $true }; break }
        "^PUT $repo/vulnerability-alerts$" { $gitHub.At[$path] = $null; break }
        "^PUT $repo/actions/permissions/selected-actions$" {
            if ($gitHub.At["$repo/actions/permissions"].allowed_actions -cne 'selected') { throw 'a list of actions while all may run: 409' }
            $gitHub.At[$path] = $body
            break
        }
        "^PUT $repo/(topics|actions/permissions.*)$" { $gitHub.At[$path] = $body; break }
        "^PUT $repo/environments/([a-z-]+)$" {
            $was = $gitHub.At[$path]
            $gitHub.At[$path] = @{
                name                     = $Matches[1]
                can_admins_bypass        = $body.can_admins_bypass ?? $was.can_admins_bypass ?? $true
                deployment_branch_policy = $body.deployment_branch_policy
                protection_rules         = @(
                    @{ type = 'required_reviewers'; prevent_self_review = $body.prevent_self_review; reviewers = @($body.reviewers | ForEach-Object { @{ type = $_.type; reviewer = @{ id = $_.id } } }) }
                    @{ type = 'branch_policy' }
                    if ($body.wait_timer) { @{ type = 'wait_timer'; wait_timer = $body.wait_timer } }
                )
            }
            $gitHub.Policies[$path] ??= @()
            break
        }
        "^GET ($repo/environments/[a-z-]+)/deployment-branch-policies$" {
            $answer = @{ total_count = 0; branch_policies = @($gitHub.Policies[$Matches[1]]) }
            break
        }
        "^POST ($repo/environments/[a-z-]+)/deployment-branch-policies$" {
            $gitHub.Policies[$Matches[1]] += @{ id = ($gitHub.NextId++); name = $body.name; type = $body.type }
            break
        }
        "^DELETE ($repo/environments/[a-z-]+)/deployment-branch-policies/(\d+)$" {
            $environment, $gone = $Matches[1, 2]
            $gitHub.Policies[$environment] = @($gitHub.Policies[$environment] | Where-Object { "$($_.id)" -cne $gone })
            break
        }
        "^GET $repo/rulesets$" {
            # The list has no rules in it, as GitHub's has none.
            $answer = @($gitHub.Rulesets.Keys | ForEach-Object { @{ id = [int]$_; name = $gitHub.Rulesets[$_].name } })
            return ConvertTo-Json $answer -Depth 12 -AsArray
        }
        "^POST $repo/rulesets$" { $gitHub.Rulesets["$(($gitHub.NextId++))"] = $body; break }
        "^(GET|PUT) $repo/rulesets/(\d+)$" {
            if (-not $gitHub.Rulesets.Contains($Matches[2])) { throw "no ruleset $($Matches[2])" }
            if ($method -ceq 'PUT') { $gitHub.Rulesets[$Matches[2]] = $body }
            $answer = $gitHub.Rulesets[$Matches[2]]
            # GitHub's own additions to what was sent.
            $answer = (ConvertTo-Json $answer -Depth 12 | ConvertFrom-Json -AsHashtable) + @{ node_id = 'RRS_wren'; source = 'quillfern/wren' }
            foreach ($rule in $answer.rules) { if ($rule.type -ceq 'pull_request') { $rule.parameters.required_reviewers = @() } }
            break
        }
        '^GET ' {
            if (-not $gitHub.At.ContainsKey($path)) {
                $global:LASTEXITCODE = 1
                '{"message":"Not Found","documentation_url":"https://docs.github.com/rest","status":"404"}'
                Write-Error 'gh: Not Found (HTTP 404)' -ErrorAction Continue
                return
            }
            $answer = $gitHub.At[$path]
            if ($gitHub.Silent -and $answer -is [hashtable]) {
                $answer = $answer.Clone()
                foreach ($name in $gitHub.Silent) { $answer.Remove($name) }
            }
            break
        }
        default { throw "gh was asked: $method $path" }
    }
    if ($null -ne $answer) { ConvertTo-Json $answer -Depth 12 }
}

# One run of the script: { Code, Text }, Text all it printed.
function Invoke-Settings([switch]$Check) {
    $gitHub.Calls.Clear()
    $gitHub.Written.Clear()
    $said = & "$PSScriptRoot/repo-settings.ps1" -Repo quillfern/wren -Check:$Check 6>&1 2>&1
    @{ Code = $LASTEXITCODE; Text = @($said | ForEach-Object { "$_" }) -join "`n" }
}
function Assert-Run($Run, [int]$Code, [string[]]$Says = @(), [string[]]$Not = @()) {
    if ($Run.Code -ne $Code) { throw "exit $($Run.Code), not ${Code}:`n$($Run.Text)" }
    foreach ($line in $Says) { if (-not $Run.Text.Contains($line)) { throw "did not say '$line':`n$($Run.Text)" } }
    foreach ($line in $Not) { if ($Run.Text.Contains($line)) { throw "said '$line':`n$($Run.Text)" } }
}

Check 'a check names each difference and writes nothing' {
    New-FakeGitHub -Master
    Assert-Run (Invoke-Settings -Check) 1 @(
        'repository, has_wiki: true, not false', 'repository, description: none, not Desktop app'
        'topics, names: none, not claude-code, codex'
        'discussions, has_discussions: false, not true'
        'secret scanning, secret_scanning_push_protection: disabled, not enabled'
        'private vulnerability reporting, enabled: false, not true', 'immutable releases, enabled: false, not true'
        'Actions, what may run, sha_pinning_required: false, not true', 'Actions, whose actions: not there'
        "Actions, the workflows' token, can_approve_pull_request_reviews: true, not false"
        'wait for approval, approval_policy: first_time_contributors, not all_external_contributors'
        'environment release: not there', 'environment env-release: not there'
        'ruleset master: not there', 'ruleset release tags: not there', 'ruleset image channel: not there'
    )
    Assert-Equal $gitHub.Written.Count 0
}

Check 'a run sets all of it, saying each change first, and the next one finds nothing to do' {
    New-FakeGitHub -Master
    $first = Invoke-Settings
    Assert-Run $first 0 @(
        'changing repository, has_wiki: true, not false', 'changing ruleset master: not there', 'changing environment release: not there'
    )
    Assert-Run (Invoke-Settings -Check) 0 @('is as scripts/repo-settings.ps1 has it')
    Assert-Equal $gitHub.Written.Count 0
    Assert-Run (Invoke-Settings) 0 @('(0 changed)') 'changing'
    Assert-Equal $gitHub.Written.Count 0
}

Check 'master, the tags and the channel are held to what each needs' {
    New-FakeGitHub -Master
    $null = Invoke-Settings
    $set = @{}
    foreach ($ruleset in $gitHub.Rulesets.Values) { $set[$ruleset.name] = $ruleset }
    Assert-Equal (($set.Keys | Sort-Object) -join ', ') 'image channel, master, release tags'
    foreach ($ruleset in $set.Values) { Assert-Equal $ruleset.enforcement 'active' }

    $master = $set['master']
    Assert-Equal $master.conditions.ref_name.include 'refs/heads/master'
    Assert-Equal $master.bypass_actors.Count 0
    Assert-Equal (($master.rules.type | Sort-Object) -join ', ') 'deletion, non_fast_forward, pull_request, required_status_checks'
    $pull = ($master.rules | Where-Object type -CEQ 'pull_request').parameters
    Assert-Equal ($pull.allowed_merge_methods -join ', ') 'merge, squash'
    Assert-Equal $pull.required_approving_review_count 0

    $tags = $set['release tags']
    Assert-Equal $tags.target 'tag'
    Assert-Equal ($tags.conditions.ref_name.include -join ', ') 'refs/tags/v*, refs/tags/env-v*'
    Assert-Equal (($tags.rules.type | Sort-Object) -join ', ') 'creation, deletion, update'
    Assert-Equal (@($tags.bypass_actors | ForEach-Object { "$($_.actor_type) $($_.actor_id)" }) -join ', ') 'User 4217'

    # env-image.yml writes it with its own token: no rule on updates.
    Assert-Equal (($set['image channel'].rules.type | Sort-Object) -join ', ') 'deletion, non_fast_forward'
    Assert-Equal $set['image channel'].bypass_actors.Count 0
}

Check 'each environment asks the maintainer, lets its own tags in alone, and has no way around' {
    New-FakeGitHub -Master
    $path = 'repos/quillfern/wren/environments/release'
    $gitHub.At[$path] = @{ can_admins_bypass = $true; protection_rules = @(); deployment_branch_policy = @{ protected_branches = $false; custom_branch_policies = $true } }
    $gitHub.Policies[$path] = @(@{ id = 7; name = 'v*'; type = 'branch' }, @{ id = 8; name = 'v*'; type = 'tag' }, @{ id = 9; name = 'env-v*'; type = 'tag' })
    Assert-Run (Invoke-Settings -Check) 1 @(
        'environment release, reviewers: none, not User 4217', 'environment release, administrator bypass: on, not off'
        'environment release, used from: branch v*, tag env-v*, tag v*, not tag v*'
    )
    Assert-Run (Invoke-Settings) 0
    foreach ($case in @('release', 'v*'), @('env-release', 'env-v*')) {
        $environment = $gitHub.At["repos/quillfern/wren/environments/$($case[0])"]
        Assert-Equal $environment.can_admins_bypass $false
        Assert-Equal $environment.protection_rules[0].prevent_self_review $false
        Assert-Equal (@($gitHub.Policies["repos/quillfern/wren/environments/$($case[0])"] | ForEach-Object { "$($_.type) $($_.name)" }) -join ', ') "tag $($case[1])"
    }
    # The policy that was right already is the one that was there.
    Assert-Equal $gitHub.Policies[$path][0].id 8
}

Check 'what GitHub does not take is said after the run, with where a person sets it' {
    New-FakeGitHub -Master
    $gitHub.Ignores = @('can_admins_bypass')
    Assert-Run (Invoke-Settings) 1 @('environment release, administrator bypass: on, not off', 'by hand, administrator bypass: Settings > Environments')
    foreach ($name in 'release', 'env-release') { $gitHub.At["repos/quillfern/wren/environments/$name"].can_admins_bypass = $false }
    Assert-Run (Invoke-Settings -Check) 0
}

Check 'an answer that says nothing of the administrators is no yes and no no' {
    New-FakeGitHub -Master
    $null = Invoke-Settings
    $gitHub.Silent = @('can_admins_bypass')
    Assert-Run (Invoke-Settings -Check) 1 'environment release, administrator bypass: not told: look at it by hand, not off' 'bypass: on'
    Assert-Run (Invoke-Settings) 1 @('not told: look at it by hand', 'by hand, administrator bypass: Settings > Environments')
}

Check 'with no master yet the rest is set, and its rules wait for the first push' {
    New-FakeGitHub
    Assert-Run (Invoke-Settings) 0 @('ruleset master: there is no master yet', 'but for what waits')
    Assert-Equal (@($gitHub.Rulesets.Values | ForEach-Object name) -join ', ') 'release tags, image channel'
    Assert-Run (Invoke-Settings -Check) 1 'ruleset master: there is no master yet'
    $gitHub.At['repos/quillfern/wren/branches/master'] = @{ name = 'master' }
    Assert-Run (Invoke-Settings) 0 @('changing ruleset master: not there', '(1 changed)')
    Assert-Run (Invoke-Settings -Check) 0
}

Check 'one thing changed by hand is found and put back, and nothing else is written' {
    New-FakeGitHub -Master
    $null = Invoke-Settings
    $master = $gitHub.Rulesets.Values | Where-Object name -CEQ 'master'
    $checks = $master.rules | Where-Object type -CEQ 'required_status_checks'
    $checks.parameters.required_status_checks = @($checks.parameters.required_status_checks | Where-Object context -CNE 'private-names')
    $master.bypass_actors = @(@{ actor_type = 'RepositoryRole'; actor_id = 5; bypass_mode = 'always' })
    Assert-Run (Invoke-Settings -Check) 1 @('ruleset master, bypass: RepositoryRole 5 always, not none', 'ruleset master, required_status_checks.required_status_checks: ')
    Assert-Run (Invoke-Settings) 0 '(1 changed)'
    Assert-Equal ($gitHub.Written -join '; ') "PUT repos/quillfern/wren/rulesets/$(@($gitHub.Rulesets.Keys)[0])"
}

Check 'a ruleset the script does not know is named and left' {
    New-FakeGitHub -Master
    $null = Invoke-Settings
    $gitHub.Rulesets['900'] = @{ name = 'by hand'; target = 'branch'; enforcement = 'active'; rules = @() }
    Assert-Run (Invoke-Settings) 1 'other rulesets, names: by hand, not none'
    Assert-Equal $gitHub.Written.Count 0
}

Check 'missing secrets and variables are named, and are no difference' {
    New-FakeGitHub -Master
    $null = Invoke-Settings
    $repo = 'repos/quillfern/wren'
    $gitHub.At["$repo/environments/release/secrets"] = @{ secrets = @(@{ name = 'TAURI_SIGNING_PRIVATE_KEY' }) }
    $gitHub.At["$repo/environments/release/variables"] = @{ variables = @(@{ name = 'UPDATER_TRUSTED_PUBKEY'; value = 'the-value-itself' }) }
    $gitHub.At["$repo/actions/secrets"] = @{ secrets = @(@{ name = 'TONARIUS_ENV_IMAGE_SIGNING_PEM' }) }
    Assert-Run (Invoke-Settings -Check) 0 @(
        'missing in the repository: the secret PRIVATE_NAMES', 'missing in the environment release: the secret TAURI_SIGNING_PRIVATE_KEY_PASSWORD'
        'missing in the environment env-release: the secret TONARIUS_ENV_IMAGE_SIGNING_PEM'
        'missing in the environment env-release: the variable TONARIUS_ENV_IMAGE_PUBLIC_KEY'
        "the secret TONARIUS_ENV_IMAGE_SIGNING_PEM is the repository's too"
    ) @('the secret TAURI_SIGNING_PRIVATE_KEY:', 'UPDATER_TRUSTED_PUBKEY', 'the-value-itself')
}

Check 'it stops where it cannot tell, and changes nothing of a private repository or another''s' {
    New-FakeGitHub -Master -Private
    Assert-Run (Invoke-Settings) 2 'visibility, visibility: private, not public'
    Assert-Equal $gitHub.Written.Count 0
    New-FakeGitHub -Master
    $gitHub.At['repos/quillfern/wren'].permissions.admin = $false
    Assert-Run (Invoke-Settings) 2 'no administrator'
    New-FakeGitHub -Master
    $gitHub.At.Remove('repos/quillfern/wren')
    Assert-Run (Invoke-Settings -Check) 2 'there is no repository quillfern/wren'
    New-FakeGitHub -Master
    $gitHub.FailOn = 'PUT */topics'
    Assert-Run (Invoke-Settings) 2 'PUT repos/quillfern/wren/topics failed (exit 1): Validation Failed'
    New-FakeGitHub -Master
    $gitHub.FailOn = 'GET */rulesets'
    Assert-Run (Invoke-Settings -Check) 2 'GET repos/quillfern/wren/rulesets'
}

# The required checks, as the jobs of the workflows report them: a name no job
# reports would hold every merge.
Check 'every required check is a job that reports on a pull request, under one workflow alone' {
    New-FakeGitHub -Master
    $null = Invoke-Settings
    $master = $gitHub.Rulesets.Values | Where-Object name -CEQ 'master'
    $required = @(($master.rules | Where-Object type -CEQ 'required_status_checks').parameters.required_status_checks)
    foreach ($check in $required) { Assert-Equal $check.integration_id 15368 }
    $reported = @(foreach ($file in Get-ChildItem -LiteralPath (Join-Path $RepoRoot '.github/workflows') -Filter *.yml) {
            $text = (Get-Content -LiteralPath $file.FullName -Raw) -replace "`r`n", "`n"
            $on = [regex]::Match($text, '(?ms)^on:\n(.*?)^\S').Groups[1].Value
            if ($on -cnotmatch '(?m)^  pull_request(_target|_review)?:') { continue }
            $jobs = [regex]::Match($text, '(?ms)^jobs:\n(.*)\z').Groups[1].Value
            foreach ($job in [regex]::Matches($jobs, '(?ms)^  ([a-z-]+):\n(.*?)(?=^  [a-z-]+:\n|\z)')) {
                $body = $job.Groups[2].Value
                $name = [regex]::Match($body, '(?m)^    name: (.+)$').Groups[1].Value
                if (-not $name) { $name = $job.Groups[1].Value }
                $matrix = [regex]::Match($name, '\$\{\{ matrix\.([a-z]+) \}\}')
                $values = [regex]::Match($body, "(?m)^        $($matrix.Groups[1].Value): \[(.+)\]$").Groups[1].Value
                if ($matrix.Success) { $values.Split(',') | ForEach-Object { $name.Replace($matrix.Value, $_.Trim()) } }
                elseif ($body -cmatch '(?m)^      matrix:') {
                    $one = [regex]::Match($body, '(?m)^        [a-z]+: \[(.+)\]$').Groups[1].Value
                    $one.Split(',') | ForEach-Object { "$name ($($_.Trim()))" }
                } else { $name }
            }
        })
    foreach ($check in $required) {
        $times = @($reported | Where-Object { $_ -ceq $check.context }).Count
        if ($times -ne 1) { throw "$($check.context) is reported by $times jobs; there are: $($reported -join ', ')" }
    }
}

Check 'every action comes from an owner who may run, pinned to a full commit' {
    New-FakeGitHub -Master
    $null = Invoke-Settings
    $may = @($gitHub.At['repos/quillfern/wren/actions/permissions/selected-actions'].patterns_allowed)
    $used = @(Get-ChildItem -LiteralPath (Join-Path $RepoRoot '.github/workflows') -Filter *.yml | Select-String -Pattern '^\s*(?:- )?uses:\s*(\S+)')
    if ($used.Count -lt 20) { throw "found $($used.Count) actions alone" }
    foreach ($one in $used) {
        $action = $one.Matches[0].Groups[1].Value
        if ($action.StartsWith('./')) { continue }
        if ($action -cnotmatch '\A([A-Za-z0-9-]+)/[^@]+@[0-9a-f]{40}\z') { throw "$($one.Filename): $action" }
        if ($Matches[1] -cnotin 'actions', 'github' -and "$($Matches[1])/*" -cnotin $may) { throw "$action may not run" }
    }
}

if ($failures) { Write-Host "$failures failed" -ForegroundColor Red; exit 1 }
Write-Host 'all passed' -ForegroundColor Green
