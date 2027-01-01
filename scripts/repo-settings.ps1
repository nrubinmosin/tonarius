#Requires -Version 7.4
# The settings of the repository on GitHub, kept here so that they cannot drift:
# who may change master, the release tags and the image channel; what Actions may
# run; the two environments that hold the signing keys; merging, security and how
# the repository is described.
#
#   ./scripts/repo-settings.ps1 -Repo owner/name -Check   name each difference, change nothing
#   ./scripts/repo-settings.ps1 -Repo owner/name          print each difference and set it right
#
# Exits 0 when everything is as it should be, 1 when something is not (after
# setting it: what GitHub did not take, or what only a person can change), 2 when
# it could not tell.
#
# A setting is compared by what this file says of it: what GitHub adds to its
# answer is passed over, but for a ruleset nobody here knows, which is named.
# The master ruleset waits until the repository has a master, as it would refuse
# the push that makes one: run this before the first push and after it.
#
# Secrets and variables are not set here: the run ends by naming those that are
# missing, which is no difference, and it never reads a variable's value out.
#
# Needs gh, logged in as the repository's owner (the repo scope). The calls are
# those of https://docs.github.com/en/rest, each named where it is used.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('\A[A-Za-z0-9-]+/[A-Za-z0-9._-]+\z')][string]$Repo,
    [switch]$Check
)
. "$PSScriptRoot/lib.ps1"
$base = "repos/$Repo"

# --- What the repository is to have ---

$Description = 'Desktop app that runs Claude Code and Codex CLI sessions side by side, with an MCP server agents use to drive each other'
$Topics = 'claude-code', 'codex', 'desktop-app', 'llm-agents', 'mcp', 'rust'

# The checks a pull request into master has to pass, by the names of the jobs of
# ci.yml, pr.yml and security.yml. Not asked for:
#   installer      a called workflow: run, it reports `installer / build` and
#                  `installer / cases`, and skipped, `installer`. None of the
#                  three is there every time, and a name that never comes holds
#                  the merge for good.
#   windows-lint, fake-cli-build     windows-tests fails where one of them did
#   codeql-upload                    a fork's token may not upload
$RequiredChecks = @(
    'scripts', 'rust-linux', 'windows-build', 'windows-tests'
    'pr-message', 'private-names'
    'supply-chain-tests', 'cargo-deny', 'gitleaks', 'codeql (actions)', 'codeql (rust)'
)
# The app every one of them has to come from: GitHub Actions
# (`gh api apps/github-actions --jq .id`).
$ActionsApp = 15368

# https://docs.github.com/en/rest/repos/rules#create-a-repository-ruleset
function Get-WantedRulesets([long]$Maintainer) {
    @{
        name          = 'master'
        target        = 'branch'
        enforcement   = 'active'
        bypass_actors = @()
        conditions    = @{ ref_name = @{ include = @('refs/heads/master'); exclude = @() } }
        rules         = @(
            @{ type = 'deletion' }
            @{ type = 'non_fast_forward' }
            @{
                type       = 'pull_request'
                parameters = @{
                    allowed_merge_methods             = @('merge', 'squash')
                    required_approving_review_count   = 0
                    dismiss_stale_reviews_on_push     = $false
                    require_code_owner_review         = $false
                    require_last_push_approval        = $false
                    required_review_thread_resolution = $false
                }
            }
            @{
                type       = 'required_status_checks'
                parameters = @{
                    required_status_checks               = @($RequiredChecks | ForEach-Object { @{ context = $_; integration_id = $ActionsApp } })
                    strict_required_status_checks_policy = $false
                    do_not_enforce_on_create             = $false
                }
            }
        )
    }
    @{
        name          = 'release tags'
        target        = 'tag'
        enforcement   = 'active'
        bypass_actors = @(@{ actor_type = 'User'; actor_id = $Maintainer; bypass_mode = 'always' })
        conditions    = @{ ref_name = @{ include = @('refs/tags/v*', 'refs/tags/env-v*'); exclude = @() } }
        rules         = @(@{ type = 'creation' }, @{ type = 'update' }, @{ type = 'deletion' })
    }
    # No rule on who updates it: env-image.yml's publish job does, with its own token.
    @{
        name          = 'image channel'
        target        = 'branch'
        enforcement   = 'active'
        bypass_actors = @()
        conditions    = @{ ref_name = @{ include = @('refs/heads/environment-image-channel'); exclude = @() } }
        rules         = @(@{ type = 'deletion' }, @{ type = 'non_fast_forward' })
    }
}

# The environments with a signing key, and the tags that may use them.
$Environments = [ordered]@{ 'release' = 'v*'; 'env-release' = 'env-v*' }

# What a person sets, each in the one place where it may be.
$Secrets = @(
    @{ Kind = 'secret'; Name = 'PRIVATE_NAMES'; Why = 'the list of private names: without it CI fails (docs/development.md, "CI")' }
    @{ Environment = 'release'; Kind = 'secret'; Name = 'TAURI_SIGNING_PRIVATE_KEY'; Why = 'no release can be signed (docs/releasing.md, "One-time setup")' }
    @{ Environment = 'release'; Kind = 'secret'; Name = 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD'; Why = 'right for a key without a password alone' }
    @{ Environment = 'release'; Kind = 'variable'; Name = 'UPDATER_TRUSTED_PUBKEY'; Why = 'the signing stops (docs/releasing.md, "One-time setup")' }
    @{ Environment = 'env-release'; Kind = 'secret'; Name = 'TONARIUS_ENV_IMAGE_SIGNING_PEM'; Why = 'no environment image can be signed (docs/releasing.md, "Bootstrap once")' }
    @{ Environment = 'env-release'; Kind = 'variable'; Name = 'TONARIUS_ENV_IMAGE_PUBLIC_KEY'; Why = 'no environment image can be signed (docs/releasing.md, "Bootstrap once")' }
)

# The owners of the actions the workflows use, but for GitHub's own two.
function Get-ActionOwners([string]$Root = $RepoRoot) {
    Get-ChildItem -LiteralPath (Join-Path $Root '.github/workflows') -Filter *.yml |
        Select-String -Pattern '^\s*(?:- )?uses:\s*([A-Za-z0-9-]+)/' |
        ForEach-Object { $_.Matches[0].Groups[1].Value } |
        Where-Object { $_ -notin 'actions', 'github' } | Sort-Object -Unique
}

# --- GitHub ---

# One call through gh: { Found, Data }, Found false for a 404. gh prints an
# error's JSON where it prints an answer's, and its own words on stderr.
function Invoke-Api([string]$Path, [string]$Method = 'GET', $Body) {
    $arguments = @('api', '--method', $Method, $Path)
    $said = if ($null -ne $Body) { ConvertTo-Json $Body -Depth 12 -Compress | gh @arguments --input - 2>&1 } else { gh @arguments 2>&1 }
    $code = $LASTEXITCODE
    $errors = @($said | Where-Object { $_ -is [Management.Automation.ErrorRecord] })
    $text = @($said | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] }) -join "`n"
    if (-not $code) {
        return [pscustomobject]@{ Found = $true; Data = if ($text.Trim()) { ConvertFrom-Json $text } }
    }
    $answer = try { ConvertFrom-Json $text } catch { $null }
    if ($Method -eq 'GET' -and "$($answer.status)" -eq '404') { return [pscustomobject]@{ Found = $false; Data = $null } }
    throw "gh api --method $Method $Path failed (exit $code): $(@($answer.message; $errors | ForEach-Object { "$_" }) -join ' ')"
}
function Get-Api([string]$Path) { (Invoke-Api $Path).Data }

# --- A setting as facts ---
#
# Each setting is told as an ordered table of its facts, a name to one line of
# text, both as it is wanted and as GitHub answers, and the two are compared.

function ConvertTo-Fact($Value) {
    if ($null -eq $Value) { return 'none' }
    if ($Value -is [bool]) { return "$Value".ToLowerInvariant() }
    if ($Value -is [Collections.IEnumerable] -and $Value -isnot [string]) {
        $items = @($Value | ForEach-Object { "$_" } | Sort-Object)
        return $(if ($items) { $items -join ', ' } else { 'none' })
    }
    "$Value"
}

# The named properties of one of GitHub's objects, or of a table of ours.
function Get-Facts($From, [string[]]$Names) {
    $facts = [ordered]@{}
    foreach ($name in $Names) { $facts[$name] = ConvertTo-Fact $From.$name }
    $facts
}

function Get-RulesetFacts($Ruleset) {
    $facts = [ordered]@{
        'target'        = $Ruleset.target
        'enforcement'   = $Ruleset.enforcement
        'refs'          = ConvertTo-Fact $Ruleset.conditions.ref_name.include
        'refs left out' = ConvertTo-Fact $Ruleset.conditions.ref_name.exclude
        'bypass'        = ConvertTo-Fact @($Ruleset.bypass_actors | Where-Object { $_ } | ForEach-Object { "$($_.actor_type) $($_.actor_id) $($_.bypass_mode)" })
        'rules'         = ConvertTo-Fact @($Ruleset.rules | ForEach-Object { $_.type })
    }
    foreach ($rule in $Ruleset.rules | Where-Object { $_.type -in 'pull_request', 'required_status_checks' }) {
        $parameters = $rule.parameters
        $names = if ($parameters -is [Collections.IDictionary]) { $parameters.Keys } else { $parameters.PSObject.Properties.Name }
        foreach ($name in $names | Sort-Object) {
            $value = $parameters.$name
            if ($name -ceq 'required_status_checks') {
                $value = @($value | ForEach-Object { if ($_.integration_id) { "$($_.context) (app $($_.integration_id))" } else { "$($_.context) (any app)" } })
            }
            $facts["$($rule.type).$name"] = ConvertTo-Fact $value
        }
    }
    $facts
}

function Get-EnvironmentFacts([string]$Path) {
    $read = Invoke-Api $Path
    if (-not $read.Found) { return $null }
    $environment = $read.Data
    $review = $environment.protection_rules | Where-Object { $_.type -eq 'required_reviewers' } | Select-Object -First 1
    $wait = $environment.protection_rules | Where-Object { $_.type -eq 'wait_timer' } | Select-Object -First 1
    $refs = if ($environment.deployment_branch_policy.custom_branch_policies) {
        # https://docs.github.com/en/rest/deployments/branch-policies#list-deployment-branch-policies
        @((Get-Api "$Path/deployment-branch-policies?per_page=100").branch_policies |
                Where-Object { $_ } | ForEach-Object { "$($_.type ?? 'branch') $($_.name)" })
    } elseif ($environment.deployment_branch_policy) { 'protected branches' } else { 'any' }
    [ordered]@{
        'reviewers'            = ConvertTo-Fact @($review.reviewers | Where-Object { $_ } | ForEach-Object { "$($_.type) $($_.reviewer.id)" })
        'self-review'          = if ($review.prevent_self_review) { 'refused' } else { 'allowed' }
        'administrator bypass' = switch ($environment.can_admins_bypass) { $true { 'on' } $false { 'off' } default { 'not told: look at it by hand' } }
        'minutes to wait'      = "$([int]$wait.wait_timer)"
        'used from'            = ConvertTo-Fact $refs
    }
}

# --- The settings ---

# What is wanted of $Repo, one table a setting: Name; Want, its facts; Have, a
# block that reads them ($null where there is no such thing yet); Set, a block
# that writes them, or none where only a person can; Wait, why not yet. Both
# blocks are given the table as $s: what else they need is in it.
function Get-Settings {
    $owner = $Repo.Split('/')[0]
    $maintainer = Get-Api "users/$owner"
    if ($maintainer.type -cne 'User') { throw "$owner is no person's account: the maintainer is the one who owns the repository" }
    $id = [long]$maintainer.id
    $repository = Invoke-Api $base
    if (-not $repository.Found) { throw "there is no repository $Repo, or gh's account does not see it" }
    if (-not $repository.Data.permissions.admin) { throw "gh's account is no administrator of $Repo" }
    # https://docs.github.com/en/rest/branches/branches#get-a-branch
    $hasMaster = (Invoke-Api "$base/branches/master").Found

    # Most of what follows is a public repository's alone.
    @{
        Name = 'visibility'
        Want = [ordered]@{ 'visibility' = 'public' }
        Have = { Get-Facts (Get-Api $base) 'visibility' }
    }

    # https://docs.github.com/en/rest/repos/repos#update-a-repository
    $general = [ordered]@{
        description                 = $Description
        has_issues                  = $true
        has_wiki                    = $false
        allow_merge_commit          = $true
        allow_squash_merge          = $true
        allow_rebase_merge          = $false
        allow_auto_merge            = $true
        delete_branch_on_merge      = $true
        squash_merge_commit_title   = 'PR_TITLE'
        squash_merge_commit_message = 'PR_BODY'
        merge_commit_title          = 'PR_TITLE'
        merge_commit_message        = 'PR_BODY'
    }
    if ($hasMaster) { $general.default_branch = 'master' }
    New-BodySetting 'repository' $base PATCH $general
    # Its page does not say how to open Discussions; gh's does:
    # https://cli.github.com/manual/gh_repo_edit
    @{
        Name = 'discussions'
        Want = [ordered]@{ 'has_discussions' = 'true' }
        Have = { Get-Facts (Get-Api $base) 'has_discussions' }
        Set  = {
            gh repo edit $Repo --enable-discussions | Out-Null
            if ($LASTEXITCODE) { throw "gh repo edit failed (exit $LASTEXITCODE)" }
        }
    }
    # https://docs.github.com/en/rest/repos/repos#replace-all-repository-topics
    New-BodySetting 'topics' "$base/topics" PUT ([ordered]@{ names = $Topics })

    # https://docs.github.com/en/rest/repos/repos#update-a-repository (security_and_analysis)
    @{
        Name = 'secret scanning'
        Want = [ordered]@{ 'secret_scanning' = 'enabled'; 'secret_scanning_push_protection' = 'enabled' }
        Have = {
            param($s)
            $has = (Get-Api $base).security_and_analysis
            $facts = [ordered]@{}
            foreach ($scan in $s.Want.Keys) { $facts[$scan] = ConvertTo-Fact $has.$scan.status }
            $facts
        }
        Set  = {
            param($s)
            $on = @{}
            foreach ($scan in $s.Want.Keys) { $on[$scan] = @{ status = 'enabled' } }
            $null = Invoke-Api $base PATCH @{ security_and_analysis = $on }
        }
    }
    # Each of these is there or not, and some answer with a body that says so:
    # https://docs.github.com/en/rest/repos/repos#enable-private-vulnerability-reporting-for-a-repository
    # https://docs.github.com/en/rest/repos/repos#enable-vulnerability-alerts
    # https://docs.github.com/en/rest/repos/repos#enable-immutable-releases
    foreach ($switch in @(
            @('private vulnerability reporting', 'private-vulnerability-reporting'),
            @('Dependabot alerts', 'vulnerability-alerts'),
            @('immutable releases', 'immutable-releases')
        )) {
        @{
            Name = $switch[0]
            Path = "$base/$($switch[1])"
            Want = [ordered]@{ 'enabled' = 'true' }
            Have = {
                param($s)
                $read = Invoke-Api $s.Path
                @{ 'enabled' = ConvertTo-Fact ($read.Found -and $read.Data.enabled -ne $false) }
            }
            Set  = { param($s) $null = Invoke-Api $s.Path PUT }
        }
    }

    # https://docs.github.com/en/rest/actions/permissions, one call each.
    $actions = "$base/actions/permissions"
    New-BodySetting 'Actions, what may run' $actions PUT ([ordered]@{
            enabled = $true; allowed_actions = 'selected'; sha_pinning_required = $true
        })
    $selected = New-BodySetting 'Actions, whose actions' "$actions/selected-actions" PUT ([ordered]@{
            github_owned_allowed = $true
            verified_allowed     = $false
            patterns_allowed     = @(Get-ActionOwners | ForEach-Object { "$_/*" })
        })
    # There is no such list while every action may run.
    $selected.Have = {
        param($s)
        if ((Get-Api "$base/actions/permissions").allowed_actions -ceq 'selected') { Get-Facts (Get-Api $s.Path) @($s.Body.Keys) }
    }
    $selected
    New-BodySetting "Actions, the workflows' token" "$actions/workflow" PUT ([ordered]@{
            default_workflow_permissions = 'read'; can_approve_pull_request_reviews = $false
        })
    New-BodySetting 'Actions, whose runs from a fork wait for approval' "$actions/fork-pr-contributor-approval" PUT ([ordered]@{
            approval_policy = 'all_external_contributors'
        })

    # https://docs.github.com/en/rest/deployments/environments#create-or-update-an-environment
    foreach ($name in $Environments.Keys) {
        @{
            Name       = "environment $name"
            Path       = "$base/environments/$name"
            Tags       = $Environments[$name]
            Maintainer = $id
            Want       = [ordered]@{
                'reviewers'            = "User $id"
                'self-review'          = 'allowed'
                'administrator bypass' = 'off'
                'minutes to wait'      = '0'
                'used from'            = "tag $($Environments[$name])"
            }
            Have       = { param($s) Get-EnvironmentFacts $s.Path }
            Set        = { param($s) Set-Environment $s }
            Hand       = 'administrator bypass: Settings > Environments, "Allow administrators to bypass configured protection rules"'
        }
    }

    # https://docs.github.com/en/rest/repos/rules
    $wanted = @(Get-WantedRulesets $id)
    foreach ($ruleset in $wanted) {
        $setting = @{
            Name    = "ruleset $($ruleset.name)"
            Ruleset = $ruleset
            Want    = Get-RulesetFacts $ruleset
            Have    = {
                param($s)
                $found = Find-Ruleset $s.Ruleset.name
                if ($found) { Get-RulesetFacts (Get-Api "$base/rulesets/$found") }
            }
            Set     = {
                param($s)
                $found = Find-Ruleset $s.Ruleset.name
                if ($found) { $null = Invoke-Api "$base/rulesets/$found" PUT $s.Ruleset }
                else { $null = Invoke-Api "$base/rulesets" POST $s.Ruleset }
            }
        }
        if ($ruleset.name -ceq 'master' -and -not $hasMaster) {
            $setting.Wait = 'there is no master yet, and this would refuse the push that makes it: run this again after that push'
        }
        $setting
    }
    @{
        Name  = 'other rulesets'
        Known = @($wanted.name)
        Want  = [ordered]@{ 'names' = 'none' }
        Have  = { param($s) @{ 'names' = ConvertTo-Fact @(Get-Rulesets | Where-Object { $_.name -cnotin $s.Known } | ForEach-Object name) } }
    }
}

# A setting whose body reads back from where it is written.
function New-BodySetting([string]$Name, [string]$Path, [string]$Method, $Body) {
    @{
        Name   = $Name
        Path   = $Path
        Method = $Method
        Body   = $Body
        Want   = Get-Facts $Body @($Body.Keys)
        Have   = { param($s) Get-Facts (Get-Api $s.Path) @($s.Body.Keys) }
        Set    = { param($s) $null = Invoke-Api $s.Path $s.Method $s.Body }
    }
}

function Set-Environment($Setting) {
    # Its page has no can_admins_bypass, though GitHub answers with it: where it
    # does not take, the comparison after this says so, and a person turns it off.
    $null = Invoke-Api $Setting.Path PUT @{
        wait_timer               = 0
        prevent_self_review      = $false
        reviewers                = @(@{ type = 'User'; id = $Setting.Maintainer })
        deployment_branch_policy = @{ protected_branches = $false; custom_branch_policies = $true }
        can_admins_bypass        = $false
    }
    $policies = "$($Setting.Path)/deployment-branch-policies"
    $there = @((Get-Api "${policies}?per_page=100").branch_policies | Where-Object { $_ })
    # What may not use the key goes before anything is added.
    foreach ($old in $there | Where-Object { $_.type -cne 'tag' -or $_.name -cne $Setting.Tags }) {
        $null = Invoke-Api "$policies/$($old.id)" DELETE
    }
    if (-not ($there | Where-Object { $_.type -ceq 'tag' -and $_.name -ceq $Setting.Tags })) {
        $null = Invoke-Api $policies POST @{ name = $Setting.Tags; type = 'tag' }
    }
}

function Get-Rulesets { Get-Api "$base/rulesets?per_page=100&includes_parents=false" | Where-Object { $_ } }

# The id of the ruleset named $Name, nothing where there is none.
function Find-Ruleset([string]$Name) {
    $found = @(Get-Rulesets | Where-Object { $_.name -ceq $Name })
    if ($found.Count -gt 1) { throw "there are $($found.Count) rulesets named ${Name}: remove all but one" }
    $found.id
}

# The lines that say how $Setting differs, none where it does not.
function Compare-Setting($Setting) {
    $have = & $Setting.Have $Setting
    if ($null -eq $have) { return "$($Setting.Name): not there" }
    foreach ($fact in $Setting.Want.Keys) {
        $is = $have[$fact] ?? 'none'
        if ($is -cne $Setting.Want[$fact]) { "$($Setting.Name), ${fact}: $is, not $($Setting.Want[$fact])" }
    }
}

# Which of $Secrets are missing, and which are where every job could read them.
function Get-SecretNotes {
    $names = @{}
    foreach ($place in @('') + @($Environments.Keys)) {
        $path = if ($place) { "$base/environments/$place" } else { "$base/actions" }
        $names["$place secret"] = @((Invoke-Api "$path/secrets?per_page=100").Data.secrets | Where-Object { $_ } | ForEach-Object name)
        $names["$place variable"] = @((Invoke-Api "$path/variables?per_page=30").Data.variables | Where-Object { $_ } | ForEach-Object name)
    }
    foreach ($one in $Secrets) {
        $where = if ($one.Environment) { "the environment $($one.Environment)" } else { 'the repository' }
        if ($one.Name -cnotin $names["$($one.Environment) $($one.Kind)"]) { "missing in ${where}: the $($one.Kind) $($one.Name): $($one.Why)" }
        if ($one.Environment -and $one.Name -cin $names[" $($one.Kind)"]) {
            "the $($one.Kind) $($one.Name) is the repository's too: keep it in $where alone"
        }
    }
}

# The whole run: what it prints, and as its last output the exit code.
function Invoke-RepoSettings {
    $settings = @(Get-Settings)
    $left = [Collections.Generic.List[string]]::new()
    $waiting = [Collections.Generic.List[string]]::new()
    $changed = 0
    if (-not $Check) {
        $visibility = Compare-Setting $settings[0]
        if ($visibility) { throw "${visibility}: most of the settings are a public repository's alone" }
    }
    foreach ($setting in $settings) {
        if ($setting.Wait) {
            $waiting.Add("$($setting.Name): $($setting.Wait)")
            continue
        }
        $lines = @(Compare-Setting $setting)
        if (-not $lines) { continue }
        if ($Check -or -not $setting.Set) { $left.AddRange([string[]]$lines); continue }
        foreach ($line in $lines) { Write-Host "changing $line" -ForegroundColor Yellow }
        & $setting.Set $setting
        $changed++
        # As GitHub has it now, not as it was asked for.
        $lines = @(Compare-Setting $setting)
        if ($lines) {
            $left.AddRange([string[]]$lines)
            if ($setting.Hand) { $left.Add("  by hand, $($setting.Hand)") }
        }
    }
    foreach ($line in $left) { Write-Host $line -ForegroundColor Red }
    foreach ($line in $waiting) { Write-Host $line -ForegroundColor Yellow }
    foreach ($line in Get-SecretNotes) { Write-Host $line }
    if ($left.Count -or ($Check -and $waiting.Count)) {
        Write-Host "$Repo is not as scripts/repo-settings.ps1 has it" -ForegroundColor Red
        return 1
    }
    $rest = if ($waiting.Count) { ', but for what waits' } else { '' }
    Write-Host "$Repo is as scripts/repo-settings.ps1 has it$rest ($changed changed)" -ForegroundColor Green
    0
}

try { $code = Invoke-RepoSettings } catch {
    Write-Host "repo-settings: $_" -ForegroundColor Red
    $code = 2
}
exit $code
