#Requires -Version 7.4
# Run the check against small Git histories of its own.
. "$PSScriptRoot/lib.ps1"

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

function Set-FixtureFile([string]$Path, [string]$Text) {
    $file = Join-Path $root $Path
    New-Item -ItemType Directory -Path (Split-Path -Parent $file) -Force | Out-Null
    Set-Content -LiteralPath $file $Text
}

function Invoke-FixtureGit {
    $gitArgs = $args
    Invoke-Checked "fixture git $($gitArgs[0])" {
        git -C $root -c user.name=Tonarius -c user.email=tonarius@example.invalid -c commit.gpgSign=false -c core.autocrlf=false @gitArgs
    }
}

function Initialize-Fixture {
    Invoke-FixtureGit init --quiet --initial-branch=master
    Set-FixtureFile 'CHANGELOG.md' "# Changelog`n`n## [Unreleased]`n`n## [1.0.0] - 2026-11-08"
    Set-FixtureFile 'changes/README.md' '# Instructions'
    Set-FixtureFile 'changes/existing.md' "### Fixed`n- An earlier fix."
    Set-FixtureFile 'src-tauri/src/main.rs' 'fn main() {}'
    Set-FixtureFile 'src-tauri/Cargo.toml' "[package]`nversion = '1.0.0'`n`n[dependencies]`na = '1.0'"
    Set-FixtureFile 'src-tauri/Cargo.lock' 'version = 4'
    Invoke-FixtureGit add --all
    Invoke-FixtureGit commit --quiet -m 'Create fixture'
    Invoke-FixtureGit update-ref refs/remotes/origin/master HEAD
    Invoke-FixtureGit switch --quiet --create slice/example
}

function Assert-Check([string]$Branch, [string]$Message = '', [string]$PullRequestBase) {
    $savedBase = $env:GITHUB_BASE_REF
    try {
        $env:GITHUB_BASE_REF = $PullRequestBase
        $output = pwsh -NoProfile -File "$PSScriptRoot/check-changes.ps1" -Root $root -Branch $Branch 2>&1
        $code = $LASTEXITCODE
    } finally {
        $env:GITHUB_BASE_REF = $savedBase
    }
    if ($Message) {
        # PowerShell colors an error and wraps it behind a bar, anywhere.
        $said = ($output -join ' ') -replace '\x1b\[[0-9;]*m' -replace '[\s|]+', ' '
        if ($code -ne 1 -or -not $said.Contains($Message)) {
            throw "expected exit 1 and '$Message', got exit $code with $output"
        }
    } elseif ($code -ne 0) {
        throw "expected exit 0, got exit $code with $output"
    }
}

# As CI runs it for a pull request: with no -Branch, from GitHub's event.
function Assert-PullRequest([string]$Branch, $HeadRepository, [string]$Message = '') {
    $event = Join-Path $root '.git/event.json'
    $repo = if ($HeadRepository) { @{ full_name = $HeadRepository } }
    @{ pull_request = @{ head = @{ ref = $Branch; repo = $repo } } } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $event
    $set = @{
        GITHUB_ACTIONS = 'true'; GITHUB_HEAD_REF = $Branch; GITHUB_REF_NAME = '7/merge'
        GITHUB_EVENT_PATH = $event; GITHUB_REPOSITORY = 'quillfern/wren'
    }
    $was = @{}
    foreach ($name in $set.Keys) { $was[$name] = [Environment]::GetEnvironmentVariable($name) }
    try {
        foreach ($name in $set.Keys) { [Environment]::SetEnvironmentVariable($name, $set[$name]) }
        Assert-Check '' $Message -PullRequestBase 'master'
    } finally {
        foreach ($name in $was.Keys) { [Environment]::SetEnvironmentVariable($name, $was[$name]) }
    }
}

$work = Join-Path $RepoRoot "test-build/check-changes-tests/$([guid]::NewGuid().ToString('n'))"
try {
    $root = (New-Item -ItemType Directory -Path $work -Force).FullName
    Initialize-Fixture

    Check 'docs, scripts, fixtures and dedicated tests need no fragment' {
        Set-FixtureFile 'docs/guide.md' 'Guide.'
        Set-FixtureFile 'scripts/check.ps1' 'exit 0'
        Set-FixtureFile '.github/workflows/ci.yml' 'name: CI'
        Set-FixtureFile '.agents/skills/example/SKILL.md' 'Example.'
        Set-FixtureFile 'src-tauri/src/cli/testdata/example.txt' 'Example.'
        Set-FixtureFile 'src-tauri/crates/window/src/term/tests.rs' '// Test.'
        Set-FixtureFile 'src-tauri/crates/window/src/board_tests.rs' '// Test.'
        Set-FixtureFile 'src-tauri/crates/window/src/term/bench/mod.rs' '// Benchmark.'
        Assert-Check 'slice/example'
    }

    Check 'production dependency, feature and release profile tables count in a modified manifest' {
        $manifest = 'src-tauri/Cargo.toml'
        $metadata = @"
[package]
version = '1.0.1'

[dependencies]
# Comment.
a = '1.0'

[dev-dependencies]
b = '2.0'

[profile.dev]
debug = true

[profile.test]
debug = true

[profile.quick]
inherits = "release"
"@
        Set-FixtureFile $manifest $metadata
        Assert-Check 'slice/example'
        foreach ($table in @(
            "[target.'cfg(windows)'.dependencies]`nb = '2.0'"
            '[features]' + "`nnew = []"
            "[profile.release]`nlto = true"
            "[profile.release.package.a]`nopt-level = 2"
        )) {
            Set-FixtureFile $manifest "$metadata`n`n$table"
            Assert-Check 'slice/example' $manifest
        }
        Invoke-FixtureGit restore -- $manifest
    }

    Check 'vendored source needs a fragment' {
        $path = 'src-tauri/vendor/gpui_platform_windows/src/lib.rs'
        Set-FixtureFile $path 'Changed.'
        try { Assert-Check 'slice/example' $path }
        finally { Remove-Item -LiteralPath (Join-Path $root $path) }
    }

    Check 'an existing lockfile changed on its own needs a fragment' {
        $path = 'src-tauri/Cargo.lock'
        Set-FixtureFile $path "version = 4`n`n[[package]]`nname = 'a'`nversion = '1.1.0'"
        try { Assert-Check 'slice/example' $path }
        finally { Invoke-FixtureGit restore -- $path }
    }

    Check 'the window and installer need a fragment and a new exemption satisfies it' {
        $window = 'src-tauri/crates/window/src/view.rs'
        $installer = 'src-tauri/windows/installer.nsi'
        Set-FixtureFile $window '// Window.'
        Assert-Check 'slice/example' $window
        Remove-Item -LiteralPath (Join-Path $root $window)
        Set-FixtureFile $installer '; Installer.'
        Assert-Check 'slice/example' $installer
        Set-FixtureFile 'changes/example.md' "### None`n`nInternal installer cleanup."
        Assert-Check 'slice/example'
        Remove-Item -LiteralPath (Join-Path $root $installer), (Join-Path $root 'changes/example.md')
    }

    Check 'a working tree and committed product change need a new fragment' {
        Set-FixtureFile 'src-tauri/src/main.rs' 'fn main() { println!("hello"); }'
        Set-FixtureFile 'changes/existing.md' "### Fixed`n- An edited entry."
        Assert-Check 'slice/example' '### None'
        Invoke-FixtureGit add src-tauri/src/main.rs changes/existing.md
        Invoke-FixtureGit commit --quiet -m 'Change the product'
        Assert-Check 'slice/example' 'require a new changes/<slug>.md'
        Set-FixtureFile 'changes/example.md' "### Changed`n- Tonarius greets you."
        Invoke-FixtureGit add changes/example.md
        Invoke-FixtureGit commit --quiet -m 'Record the change'
        Assert-Check 'slice/example'
    }

    Check 'a fork''s master and release branches are held to the rule, this repository''s are not' {
        Remove-Item -LiteralPath (Join-Path $root 'changes/example.md')
        foreach ($branch in 'master', 'release/v1.1.0') {
            Assert-PullRequest $branch 'quillfern/wren'
            Assert-PullRequest $branch 'Quillfern/Wren'
            Assert-PullRequest $branch 'sam/wren' 'require a new changes/<slug>.md'
            Assert-PullRequest $branch $null 'require a new changes/<slug>.md'
        }
        Set-FixtureFile 'changes/example.md' "### Changed`n- Tonarius greets you."
        Assert-PullRequest 'master' 'sam/wren'
        Assert-PullRequest 'example' 'sam/wren'
    }

    Check 'master and release branches still validate content' {
        Remove-Item -LiteralPath (Join-Path $root 'changes/example.md')
        Assert-Check 'master'
        Assert-Check 'release/v1.1.0'
        Assert-Check 'release-1.1.0-rc.1'
        Assert-Check 'release-tooling' 'require a new changes/<slug>.md'
        Assert-Check 'release/v1.1' 'require a new changes/<slug>.md'
        Assert-Check 'release/v01.1.0' 'require a new changes/<slug>.md'
        Set-FixtureFile 'changes/example.md' "### Added`nMissing bullet."
        Assert-Check 'release/v1.1.0' 'changes/example.md'
        Remove-Item -LiteralPath (Join-Path $root 'changes/example.md')
        Set-FixtureFile 'CHANGELOG.md' "# Changelog`n`n## [Unreleased]`n`n### Added`n`n- Misplaced entry."
        Assert-Check 'master' 'keep ## [Unreleased] empty'
    }

    Check 'a bullet is one short line, a fragment has four at most, and the error names file and line' {
        Set-FixtureFile 'CHANGELOG.md' "# Changelog`n`n## [Unreleased]`n`n## [1.0.0] - 2026-11-08"
        $longest = '- ' + ('a' * 158)
        Set-FixtureFile 'changes/example.md' "### Added`n`n$longest`n- B.`n`n### Fixed`n- C.`n- D."
        Assert-Check 'master'
        foreach ($case in @(
            @("### Added`n`n$($longest)a", 'changes/example.md:3: a bullet is at most 160 characters; this one has 161')
            @("### Added`n- A view that`n  wraps.", 'changes/example.md:3: expected a bullet')
            @("### Added`n- A.`n  - Nested.", 'changes/example.md:3: expected a bullet')
            @("### Added`n- A.`n- B.`n### Fixed`n- C.`n- D.`n- E.", 'changes/example.md:7: a fragment has at most 4 bullets')
            @("### None`n`nOne reason`nover two lines.", 'changes/example.md:4: ### None is followed by one line that says why')
        )) {
            Set-FixtureFile 'changes/example.md' $case[0]
            Assert-Check 'master' $case[1]
        }
        # All of them at once, in every fragment.
        Set-FixtureFile 'changes/example.md' "### Added`n$($longest)a`n$($longest)bc`n- C.`n- D.`n- E.`n- F."
        Set-FixtureFile 'changes/other.md' "### Added`n$($longest)a"
        foreach ($due in 'changes/example.md:2: a bullet is at most 160 characters; this one has 161',
            'changes/example.md:3: a bullet is at most 160 characters; this one has 162',
            'changes/example.md:6: a fragment has at most 4 bullets', 'changes/other.md:2: a bullet is at most 160') {
            Assert-Check 'master' $due
        }
        Remove-Item -LiteralPath (Join-Path $root 'changes/example.md'), (Join-Path $root 'changes/other.md')
    }

    $root = (New-Item -ItemType Directory -Path (Join-Path $work 'bases')).FullName
    Initialize-Fixture
    Check 'pushes use the nearest integration merge base and exclude their own remote ref' {
        Set-FixtureFile 'src-tauri/src/main.rs' 'fn main() { println!("integration"); }'
        Invoke-FixtureGit add src-tauri/src/main.rs
        Invoke-FixtureGit commit --quiet -m 'Change the integration branch'
        Invoke-FixtureGit update-ref refs/remotes/origin/iteration/train HEAD
        Invoke-FixtureGit update-ref refs/remotes/origin/iteration/older HEAD^
        Set-FixtureFile 'docs/guide.md' 'A guide from the feature branch.'
        Invoke-FixtureGit add docs/guide.md
        Invoke-FixtureGit commit --quiet -m 'Add a guide'
        Assert-Check 'slice/example'
        Assert-Check 'slice/example' 'src-tauri/src/main.rs' -PullRequestBase 'master'
        Assert-Check 'slice/example' -PullRequestBase 'iteration/train'

        Set-FixtureFile 'src-tauri/src/main.rs' 'fn main() { println!("feature"); }'
        Invoke-FixtureGit add src-tauri/src/main.rs
        Invoke-FixtureGit commit --quiet -m 'Change the feature branch'
        Invoke-FixtureGit update-ref refs/remotes/origin/iteration/example HEAD
        Assert-Check 'iteration/example' 'src-tauri/src/main.rs'
    }

    $root = (New-Item -ItemType Directory -Path (Join-Path $work 'follow-up')).FullName
    Initialize-Fixture
    Check 'follow-up pushes can use their own fragment inherited from an integration branch' {
        Set-FixtureFile 'changes/example.md' "### Fixed`n- A fix from this slice."
        Invoke-FixtureGit add changes/example.md
        Invoke-FixtureGit commit --quiet -m 'Record the slice'
        Invoke-FixtureGit update-ref refs/remotes/origin/iteration/train HEAD
        Set-FixtureFile 'src-tauri/src/main.rs' 'fn main() { println!("follow-up"); }'
        Invoke-FixtureGit add src-tauri/src/main.rs
        Invoke-FixtureGit commit --quiet -m 'Follow up after integration'
        Assert-Check 'slice/example'
        Assert-Check 'slice/other' 'require a new changes/<slug>.md'
    }
} finally {
    $resolved = (Resolve-Path -LiteralPath $work -ErrorAction SilentlyContinue).ProviderPath
    if ($resolved -and $resolved -eq $work) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}

if ($failures) { exit 1 }
Write-Host 'check-changes tests passed' -ForegroundColor Green
