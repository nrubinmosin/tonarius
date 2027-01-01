#Requires -Version 7.4
# Tests for quick-lib.ps1: the words of a quick run, what each job calls, and a
# whole run with gh made up and git on a repository of its own.
# Run: pwsh scripts/quick-lib.test.ps1 (the gate runs it with the scripts group)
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
function Assert-Equal($Actual, $Expected) {
    if ($Actual -cne $Expected) { throw "expected '$Expected', got '$Actual'" }
}
function Assert-Like([string]$Actual, [string]$Like) {
    if ($Actual -cnotlike $Like) { throw "expected $Like, got '$Actual'" }
}
function Assert-Throws([scriptblock]$Block, [string]$Like) {
    try { & $Block } catch {
        if ("$_" -notlike "*$Like*") { throw "threw '$_', not *$Like*" }
        return
    }
    throw 'did not throw'
}
function Format-Words($Words) { ($Words.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ' ' }
function Format-Step($Step) {
    "$($Step.Script) " + (($Step.Params.Keys | Sort-Object | ForEach-Object { "$_=$($Step.Params[$_])" }) -join ' ')
}

Check 'the words come out trimmed, each list as one string' {
    Assert-Equal (Format-Words (Get-QuickWords 'windows-tests' @('relay, mcp::size', 'x_1') 'tonarius' @() '3')) `
        'what=windows-tests filter=relay,mcp::size,x_1 package=tonarius scenes= size= repeat=3'
    Assert-Equal (Format-Words (Get-QuickWords 'shots' '' '' 'core-down,peek')) 'what=shots filter= package= scenes=core-down,peek size= repeat=1'
    Assert-Equal (Get-QuickWords 'shots' -Size '683x400, 1280x800').size '683x400,1280x800'
    Assert-Equal (Format-Words (Get-QuickWords 'test-build')) 'what=test-build filter= package= scenes= size= repeat=1'
}
Check 'a word that is more than a name is refused' {
    foreach ($bad in 'a b', '$(id)', 'x;y', "a`nb", 'a,', '"q"') {
        Assert-Throws { Get-QuickWords 'linux-tests' $bad } '-filter takes plain names'
        Assert-Throws { Get-QuickWords 'windows-check' '' $bad } '-package takes plain names'
        Assert-Throws { Get-QuickWords 'shots' '' '' $bad } '-scenes takes plain names'
    }
    Assert-Throws { Get-QuickWords 'windows-check' '' '--config' } '-package takes plain names'
    Assert-Throws { Get-QuickWords 'linux-tests' ('x' * 201) } '-filter is 201 characters, over 200'
    foreach ($bad in '683', '683x', '683X400', '0x400', '683x400;id', '10000x400', 'peek') { Assert-Throws { Get-QuickWords 'shots' -Size $bad } '-size takes window sizes in logical pixels, such as 683x400' }
    Assert-Throws { Get-QuickWords 'gate' } "not 'gate'"
    Assert-Throws { Get-QuickWords 'Shots' } "not 'Shots'"
}
Check 'a word the kind of run does not take is refused, not ignored' {
    Assert-Throws { Get-QuickWords 'shots' 'relay' } 'shots takes no -filter'
    Assert-Throws { Get-QuickWords 'windows-check' 'relay' } 'takes no -filter'
    Assert-Throws { Get-QuickWords 'linux-tests' '' '' 'peek' } 'takes no -scenes'
    Assert-Throws { Get-QuickWords 'linux-tests' -Size '683x400' } 'takes no -size'
    Assert-Throws { Get-QuickWords 'test-build' '' 'tonarius' } 'takes no -package'
    Assert-Throws { Get-QuickWords 'windows-check' '' '' '' '2' } 'takes no -Repeat'
}
Check 'a repeat is 1 to 20' {
    Assert-Equal (Get-QuickWords 'linux-tests' '' '' '' '20').repeat '20'
    Assert-Equal (Get-QuickWords 'linux-tests' '' '' '' '').repeat '1'
    foreach ($bad in '0', '21', '-1', '2.5', '1 ', 'x') { Assert-Throws { Get-QuickWords 'linux-tests' '' '' '' $bad } '1 to 20' }
}
Check 'each job calls the repo script for its words' {
    $tests = Get-QuickWords 'windows-tests' 'relay' 'tonarius' '' '2'
    Assert-Equal (Format-Step (Get-QuickStep $tests build)) 'windows-tests.ps1 Build=True Dir=test-build/windows-tests-quick Package=tonarius Quick=True'
    Assert-Equal (Format-Step (Get-QuickStep $tests run 'built')) 'windows-tests.ps1 Dir=built Filter=relay Package=tonarius Repeat=2 Run=True'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'windows-check') build)) 'windows-tests.ps1 Check=True Quick=True'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'lint') build)) 'gate.ps1 Group=lint'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'linux-tests' 'relay') build)) 'linux-check.ps1 Filter=relay Repeat=1'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'shots' '' '' 'peek') build)) 'gpui-shots.ps1 BuildOnly=True'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'shots' '' '' 'peek') run)) 'gpui-shots.ps1 NoBuild=True Scenes=peek'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'shots' -Size '683x400') run)) 'gpui-shots.ps1 NoBuild=True Size=683x400'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'test-build') build)) 'test-build.ps1 Quick=True'
    Assert-Equal (Format-Step (Get-QuickStep (Get-QuickWords 'live-tests') build)) 'windows-tests.ps1 Build=True Dir=test-build/windows-tests-quick Package=tonarius Quick=True'
    foreach ($what in 'windows-check', 'lint', 'linux-tests', 'test-build', 'live-tests') { Assert-Equal ($null -eq (Get-QuickStep (Get-QuickWords $what) run)) $true }
}
Check 'every parameter a job passes is one its script takes' {
    foreach ($what in $QuickKinds.Keys) {
        $words = Get-QuickWords $what
        foreach ($list in 'filter', 'package', 'scenes', 'size') { if ($list -in $QuickKinds[$what]) { $words[$list] = 'x' } }
        foreach ($job in 'build', 'run') {
            $step = Get-QuickStep $words $job 'built'
            if (-not $step) { continue }
            $takes = (Get-Command (Join-Path $PSScriptRoot $step.Script)).Parameters.Keys
            foreach ($name in $step.Params.Keys) { if ($name -notin $takes) { throw "$($step.Script) takes no -$name" } }
        }
    }
}

Check 'a filter that no test''s name holds is told from the sources, and one that may hold is not refused' {
    $dir = Join-Path $RepoRoot "test-build/quick-test-$([guid]::NewGuid().ToString('n'))"
    $files = @{
        'Cargo.toml' = "[package]`nname = `"tonarius`""
        'src/keys.rs' = "#[cfg(test)]`nmod tests {`n    // A comment`n    #[test]`n    #[ignore = `"slow`"]`n    fn a_key_is_kept() {}`n    fn helper_alone() {}`n}"
        'src/net/relay.rs' = "#[gpui::test(iterations = 3)]`npub async fn it_relays() {}"
        'src/endpoint/mod.rs' = "#[cfg_attr(windows, path = `"win.rs`")]`nmod imp;"
        'src/endpoint/win.rs' = "mod tests {`n#[test]`nfn a_name_is_refused() {}`n}"
        'src/plain.rs' = 'fn no_test_here() {}'
        'src/some.rs' = "#[cfg_attr(not(windows), gpui::test)]`nfn only_there() {}"
        'tests/whole.rs' = "#[test]`nfn the_whole_runs() {}"
        'crates/window/Cargo.toml' = "[package]`nname = `"tonarius-window`""
        'crates/window/src/fit.rs' = "macro_rules! fit_test { (`$name:ident) => { #[test] fn `$name() {} } }"
        'crates/window/src/more.rs' = 'fit_test!(made_by_a_macro);'
        'vendor/gpui_wren/Cargo.toml' = "[package]`nname = `"gpui_wren`""
        'vendor/gpui_wren/src/lib.rs' = "#[test]`nfn a_wren_sings() {}"
    }
    try {
        foreach ($file in $files.GetEnumerator()) {
            $at = Join-Path $dir 'src-tauri' $file.Key
            New-Item -ItemType Directory -Force (Split-Path $at) | Out-Null
            Set-Content -LiteralPath $at -Value $file.Value
        }
        $unknown = { param($What, $Filter, $Package = '') @(Get-UnknownFilters (Get-QuickWords $What $Filter $Package) $dir) -join ' ' }
        $there = 'keys::tests::a_key', 'ey_is_k', 'keys', 's::tests::', 'net::relay::it_rel', 'endpoint::imp::tests::a_name', 'made_by_a', 'some::only_there'
        foreach ($what in 'linux-tests', 'windows-tests') {
            Assert-Equal (& $unknown $what $there) ''
            Assert-Equal (& $unknown $what 'a_kex', 'keys', 'helper_alone', 'no_test_here', 'net::relay::a_key', 'Keys') 'a_kex helper_alone no_test_here net::relay::a_key Keys'
        }
        # What each kind builds: integration tests on Linux, the vendored crates on Windows.
        Assert-Equal (& $unknown 'linux-tests' 'the_whole', 'a_wren') 'a_wren'
        Assert-Equal (& $unknown 'windows-tests' 'the_whole', 'a_wren') 'the_whole'
        Assert-Equal (& $unknown 'linux-tests' 'made_by', 'a_key' 'tonarius') 'made_by'
        Assert-Throws { Assert-QuickFilter (Get-QuickWords 'linux-tests' 'made_by,a_key' 'tonarius') $dir } '-Filter made_by matches no test in the sources of tonarius: nothing was built'
        Assert-QuickFilter (Get-QuickWords 'lint') $dir
    } finally {
        Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    }
    # The names another reading of the repository's own sources finds.
    $names = @(Get-DebugOnlyTests | ForEach-Object Name | Select-Object -First 200)
    if (-not $names) { throw 'no test of the repository to try' }
    Assert-Equal (@(Get-UnknownFilters @{ what = 'linux-tests'; filter = $names -join ',' }) -join ' ') ''
}

Check 'a script that changes folder still logs where it was told' {
    $dir = Join-Path $RepoRoot "test-build/quick-test-$([guid]::NewGuid().ToString('n'))"
    New-Item -ItemType Directory -Force (Join-Path $dir 'elsewhere') | Out-Null
    Set-Content -LiteralPath (Join-Path $dir 'moves.ps1') -Value @'
param([string]$Say)
Push-Location -LiteralPath (Join-Path $PSScriptRoot 'elsewhere')
try { Write-Host $Say } finally { Pop-Location }
'@
    Push-Location -LiteralPath $dir
    try {
        $step = [pscustomobject]@{ Script = 'moves.ps1'; Params = @{ Say = 'said it' } }
        Assert-Equal (Invoke-QuickStep $step 'out/run.log' $dir) 'said it'
        Assert-Equal (Get-Content -LiteralPath (Join-Path $dir 'out/run.log')) 'said it'
    } finally {
        Pop-Location
        Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
Check 'what a cache keeps has the dependencies and none of the repo''s crates' {
    $dir = Join-Path $RepoRoot "test-build/quick-test-$([guid]::NewGuid().ToString('n'))"
    $keep = 'quick/deps/libserde-0a.rlib', 'quick/build/serde-0a/out/x', 'quick/.fingerprint/serde-0a/lib'
    $drop = 'quick/build/tonarius-0a/out/x', 'quick/build/tonarius-window-0b/x', 'quick/.fingerprint/tonarius-docker-proxy-0c/x',
    'quick/deps/libtonarius_lib-0d.rlib', 'quick/deps/tonarius_window-0e', 'quick/tonarius.exe', 'quick/incremental/x/y'
    try {
        foreach ($file in $keep + $drop) { New-Item -ItemType File -Force (Join-Path $dir $file) | Out-Null }
        Remove-OwnCrates $dir
        foreach ($file in $keep) { if (-not (Test-Path (Join-Path $dir $file))) { throw "$file is gone" } }
        foreach ($file in $drop) { if (Test-Path (Join-Path $dir $file)) { throw "$file stayed" } }
        # A crate by another name would slip into the cache.
        foreach ($manifest in Get-ChildItem "$RepoRoot/src-tauri/Cargo.toml", "$RepoRoot/src-tauri/crates/*/Cargo.toml") {
            Assert-Like ((Get-Content $manifest | Select-String '^name = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value) 'tonarius*'
        }
    } finally {
        Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# A whole run: a repository of its own with a bare one for its origin, and gh,
# the clock and sleeping made up.
$scratch = Join-Path $RepoRoot "test-build/quick-test-$([guid]::NewGuid().ToString('n'))"
$checkout = Join-Path $scratch 'checkout'
$script:clock = [DateTime]'2026-01-01T00:00:00Z'
function Get-CiNow { $script:clock }
function Start-CiSleep([int]$Seconds) { $script:clock = $script:clock.AddSeconds($Seconds) }
$script:gh = @{}
function Invoke-Gh([string[]]$GhArgs) {
    $script:gh.Calls += , $GhArgs
    $line = $GhArgs -join ' '
    $answer = { param($Text, $Code = 0) [pscustomobject]@{ Code = $Code; Out = @($Text) } }
    if ($line -like 'auth status*') { return & $answer 'ok' }
    if ($line -like 'workflow run*') {
        if ($script:gh.Taken -gt 0) {
            $script:gh.Taken--
            G push -q origin ":refs/heads/$($GhArgs[[array]::IndexOf($GhArgs, '--ref') + 1])"
            return & $answer 'No ref found' 1
        }
        $script:gh.Mark = @($GhArgs -like 'id=*')[0].Substring(3)
        return & $answer 'https://example.invalid/runs/41'
    }
    if ($line -like 'run list*--limit 200*') { return & $answer (ConvertTo-Json -AsArray $script:gh.Pushed) }
    if ($line -like 'run list*') {
        # What GitHub would have: the run just dispatched, on the branch asked about.
        $branch = $GhArgs[[array]::IndexOf($GhArgs, '--branch') + 1]
        $sha = if ($script:gh.Moved) { $script:gh.Moved } else { "$(G ls-remote --heads origin "refs/heads/$branch")".Split("`t")[0] }
        return & $answer (ConvertTo-Json -AsArray @{ databaseId = 41; headSha = $sha; headBranch = $branch; status = 'completed'; workflowName = 'Quick'; displayTitle = "quick x [$($script:gh.Mark)]" })
    }
    if ($line -like 'run view*--log-failed*') { return & $answer "build`tBuild`t2026-01-01T00:00:00Z the compiler said no" }
    if ($line -like 'run view*') {
        return & $answer (ConvertTo-Json -Depth 5 @{ databaseId = 41; attempt = 1; status = 'completed'; conclusion = $script:gh.Conclusion; url = 'u'; jobs = @(
                    @{ databaseId = 1; name = 'build (asked)'; status = 'completed'; conclusion = $script:gh.Conclusion; steps = @() }) })
    }
    if ($line -like 'run download*') {
        if ($script:gh.NoDownload) { return & $answer 'the line is down' 1 }
        $into = $GhArgs[[array]::IndexOf($GhArgs, '-D') + 1]
        foreach ($made in @{ exe = 'tonarius-test.exe'; 'built-live-tests' = 'tonarius-0a1b.exe' }.GetEnumerator() | Where-Object { $_.Key -in $GhArgs }) {
            New-Item -ItemType Directory -Force (Join-Path $into $made.Key) | Out-Null
            if (-not $script:gh.NoExe) { Set-Content -LiteralPath (Join-Path $into $made.Key $made.Value) -Value 'the exe' }
            Set-Content -LiteralPath (Join-Path $into $made.Key 'source.txt') -Value ($script:gh.Source ?? "$(G rev-parse HEAD)")
        }
        New-Item -ItemType Directory -Force (Join-Path $into 'log-run') | Out-Null
        Set-Content -LiteralPath (Join-Path $into 'log-run/run.log') -Value "a test ran`nNOT RUN: -Filter wren_only names only such tests"
        return & $answer ''
    }
    & $answer "unexpected: $line" 1
}
function G { git -C $checkout @args; if ($LASTEXITCODE) { throw "git $args failed" } }
function Invoke-Run($Words, [string]$Conclusion = 'success', [string]$Source, [string]$Ref, [string]$Moved, [switch]$Push, $Pushed, [int]$Taken, [switch]$NoExe, [switch]$NoDownload) {
    # The check of a push is there unless a test says otherwise.
    $Pushed ??= @(if ($Push) { New-PushedRun "$(G rev-parse HEAD)" })
    $script:gh = @{ Taken = $Taken; NoExe = $NoExe.IsPresent; NoDownload = $NoDownload.IsPresent; Calls = @(); Conclusion = $Conclusion; Source = if ($Source) { $Source }; Moved = $Moved; Pushed = $Pushed }
    $script:clock = [DateTime]'2026-01-01T00:00:00Z'
    $out = Invoke-Quick -Root $checkout -Repo 'quillfern/wren' -Words $Words -Ref $Ref -Push $Push.IsPresent 6>&1
    [pscustomobject]@{
        Code = [int]@($out | Where-Object { $_ -is [int] })[-1]
        Text = (@($out | Where-Object { $_ -isnot [int] }) | ForEach-Object { "$_" }) -join "`n"
    }
}
function New-PushedRun([string]$Sha, [string]$Conclusion = 'success') {
    @{ databaseId = 6; headSha = $Sha; status = 'completed'; conclusion = $Conclusion; workflowName = $PushedWorkflow; url = 'u6' }
}
function Get-Dispatch { @($script:gh.Calls | Where-Object { $_[0] -eq 'workflow' } | ForEach-Object { $_ -join ' ' }) }

$oldConfig = $env:GIT_CONFIG_GLOBAL
New-Item -ItemType Directory -Force $checkout | Out-Null
try {
    $env:GIT_CONFIG_GLOBAL = (New-Item -ItemType File (Join-Path $scratch 'gitconfig')).FullName
    G init -q --template= -b slice/demo
    git init -q --template= --bare (Join-Path $scratch 'origin.git')
    G config user.name Fixture
    G config user.email fixture@example.invalid
    G remote add origin (Join-Path $scratch 'origin.git')
    Set-Content -LiteralPath (Join-Path $checkout 'a.txt') -Value a
    G add a.txt
    G commit -qm 'Start the fixture'

    Check 'a HEAD that is not pushed starts nothing and exits 3' {
        $r = Invoke-Run (Get-QuickWords 'linux-tests')
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*push it first*'
    }
    G push -q origin slice/demo 'HEAD:refs/heads/master'

    Check 'the branch at HEAD is dispatched with the words as inputs, and its log comes back' {
        $r = Invoke-Run (Get-QuickWords 'windows-tests' 'relay' 'tonarius' '' '2')
        Assert-Equal $r.Code 0
        $calls = @(Get-Dispatch)
        Assert-Equal $calls.Count 1
        Assert-Like $calls[0] 'workflow run quick.yml -R quillfern/wren --ref slice/demo -f id=* -f what=windows-tests -f filter=relay -f package=tonarius -f repeat=2'
        $download = @($script:gh.Calls | Where-Object { $_[1] -eq 'download' })[0]
        Assert-Equal $download[2] '41'
        # A green run still says what it left out.
        Assert-Like $r.Text '*NOT RUN: -Filter wren_only*'
    }
    Check 'a branch that moved while the run was started is told at once, exit 3' {
        $r = Invoke-Run (Get-QuickWords 'linux-tests') -Moved ('f' * 40)
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*slice/demo moved while the run was started: run 41 is of ffffffff*'
        Assert-Equal ($script:clock -eq [DateTime]'2026-01-01T00:00:00Z') $true
        Assert-Equal @($script:gh.Calls | Where-Object { $_[1] -eq 'download' }).Count 0
    }
    Check 'a failed run exits 1 with the end of its log' {
        $r = Invoke-Run (Get-QuickWords 'linux-tests') 'failure'
        Assert-Equal $r.Code 1
        Assert-Like $r.Text '*the compiler said no*'
    }
    Check 'a commit not pushed starts nothing; -Ref runs a branch as origin has it' {
        Set-Content -LiteralPath (Join-Path $checkout 'a.txt') -Value b
        G commit -qam 'Change the fixture'
        $r = Invoke-Run (Get-QuickWords 'linux-tests')
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*push it first*'
        Assert-Equal @(Get-Dispatch).Count 0
        $r = Invoke-Run (Get-QuickWords 'shots') -Ref 'master'
        Assert-Equal $r.Code 0
        Assert-Like (Get-Dispatch) '*--ref master*'
        $r = Invoke-Run (Get-QuickWords 'shots') -Ref 'nowhere'
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*no branch nowhere*'
        G push -q origin slice/demo
    }
    Check '-Push runs HEAD on a quick/ branch of its own, over an amended one, and takes that away' {
        $slice = G ls-remote origin refs/heads/slice/demo
        Set-Content -LiteralPath (Join-Path $checkout 'a.txt') -Value c
        G commit -qam 'Go on'
        G push -q origin "$(G commit-tree -m Amended 'HEAD^{tree}'):refs/heads/quick/slice/demo"
        $r = Invoke-Run (Get-QuickWords 'linux-tests') -Push
        Assert-Equal $r.Code 0
        Assert-Like (Get-Dispatch) '*--ref quick/slice/demo*'
        Assert-Like $r.Text "*quick linux-tests of quick/slice/demo at $("$(G rev-parse HEAD)".Substring(0, 8)) started*"
        Assert-Equal "$(G ls-remote origin refs/heads/quick/slice/demo)" ''
        Assert-Equal "$(G ls-remote origin refs/heads/slice/demo)" "$slice"
        G push -q origin slice/demo
        $r = Invoke-Run (Get-QuickWords 'linux-tests') -Push -Ref master
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*give one of them*'
        Assert-Equal @(Get-Dispatch).Count 0
    }
    Check 'a quick/ branch that another run moved stays' {
        G push -q origin HEAD:refs/heads/quick/slice/demo
        Remove-QuickBranch $checkout 'quick/slice/demo' ('1' * 40)
        Assert-Like "$(G ls-remote origin refs/heads/quick/slice/demo)" '*quick/slice/demo'
        Assert-Throws { Remove-QuickBranch $checkout 'slice/demo' "$(G rev-parse HEAD)" } 'refusing'
        G push -q origin :refs/heads/quick/slice/demo
    }
    Check 'a run that passed beside a push that did not pass its check exits 4, with all a passed run brings' {
        $r = Invoke-Run (Get-QuickWords 'test-build') -Push -Pushed (New-PushedRun ('b' * 40) 'failure')
        Assert-Equal $r.Code 4
        Assert-Like $r.Text '*Quick itself passed*did not pass for a push to quick/slice/demo*bbbbbbbb (another push), run 6*tell the owner*tonarius-test.exe is GitHub''s build*'
        Assert-Equal "$(G ls-remote origin refs/heads/quick/slice/demo)" ''
        Remove-Item -LiteralPath (Join-Path $checkout 'test-build') -Recurse -Force
        $r = Invoke-Run (Get-QuickWords 'linux-tests') 'failure' -Push -Pushed (New-PushedRun "$(G rev-parse HEAD)" 'failure')
        Assert-Equal $r.Code 1
        Assert-Like $r.Text '*the compiler said no*Quick itself did not pass*(this commit), run 6*'
    }
    Check 'a download that fails is said, and hides no other verdict than success' {
        $red = New-PushedRun ('b' * 40) 'failure'
        foreach ($case in @('success', $null, 3), @('success', $red, 4), @('failure', $null, 1)) {
            $r = Invoke-Run (Get-QuickWords 'test-build') $case[0] -Push -Pushed $case[1] -NoDownload
            Assert-Equal $r.Code $case[2]
            Assert-Like $r.Text '*the download of what run 41 made failed: the line is down*'
        }
        Remove-Item -LiteralPath (Join-Path $checkout 'test-build') -Recurse -Force
    }
    Check 'the sources here are looked at only where they are HEAD''s' {
        $file = Join-Path $checkout 'src-tauri/src/lib.rs'
        New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
        Set-Content -LiteralPath $file -Value "#[test]`nfn a_wren_sings() {}"
        G add src-tauri
        Assert-Equal (Test-SourcesAtHead $checkout) $false
        G commit -qm 'Add a test'
        Assert-Equal (Test-SourcesAtHead $checkout) $true
        Set-Content -LiteralPath (Join-Path $checkout 'a.txt') -Value 'not a source'
        Assert-Equal (Test-SourcesAtHead $checkout) $true
        Set-Content -LiteralPath $file -Value "#[test]`nfn a_wren_is_renamed() {}"
        Assert-Equal (Test-SourcesAtHead $checkout) $false
        Assert-Equal $LASTEXITCODE 0
        G reset -q --hard
        G push -q origin slice/demo
    }
    Check 'a -Push run does not pass without a check of its commit' {
        foreach ($none in @(), @(New-PushedRun ('b' * 40))) {
            $r = Invoke-Run (Get-QuickWords 'linux-tests') -Push -Pushed $none
            Assert-Equal $r.Code 2
            Assert-Like $r.Text '*no check of pushed commits*'
        }
    }
    Check 'a quick/ branch that another run takes away before this one is started is pushed again' {
        $r = Invoke-Run (Get-QuickWords 'linux-tests') -Push -Taken 1
        Assert-Equal $r.Code 0
        Assert-Equal @(Get-Dispatch).Count 2
        Assert-Like $r.Text '*another quick run took quick/slice/demo away as it ended: pushed again*'
        $r = Invoke-Run (Get-QuickWords 'linux-tests') -Push -Taken 9
        Assert-Equal $r.Code 3
        Assert-Equal @(Get-Dispatch).Count 3
        Assert-Like $r.Text '*taken away 3 times*start this one again*'
        # Without -Push the branch is not this run's to push.
        G push -q origin HEAD:refs/heads/passing
        $r = Invoke-Run (Get-QuickWords 'linux-tests') -Ref passing -Taken 1
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*GitHub did not start the run*'
        Assert-Equal @(Get-Dispatch).Count 1
    }
    Check 'a detached HEAD runs by a branch origin has at its commit, and starts nothing without one' {
        G checkout -q --detach
        try {
            $r = Invoke-Run (Get-QuickWords 'test-build')
            Assert-Equal $r.Code 0
            Assert-Like (Get-Dispatch) '*--ref slice/demo*'
            G commit -q --allow-empty -m 'Go on without a branch'
            $r = Invoke-Run (Get-QuickWords 'test-build')
            Assert-Equal $r.Code 3
            Assert-Like $r.Text '*none on origin is at its commit*-Ref*'
            Assert-Equal @(Get-Dispatch).Count 0
        } finally {
            G checkout -q slice/demo
            Remove-Item -LiteralPath (Join-Path $checkout 'test-build') -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    Check 'the test build''s exe is taken from a build of HEAD, and from no other' {
        $exe = Join-Path $checkout 'test-build/tonarius-test.exe'
        $r = Invoke-Run (Get-QuickWords 'test-build') 'success' ('0' * 40)
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*is a build of*'
        Assert-Equal (Test-Path $exe) $false
        $r = Invoke-Run (Get-QuickWords 'test-build') 'failure'
        Assert-Equal $r.Code 1
        Assert-Equal (Test-Path $exe) $false
        $r = Invoke-Run (Get-QuickWords 'test-build')
        Assert-Equal $r.Code 0
        Assert-Equal (Get-Content -LiteralPath $exe) 'the exe'
    }
    Check 'the live tests are taken from a build of HEAD, in place of those there and of nothing else' {
        $to = Join-Path $checkout 'test-build/live-tests'
        New-Item -ItemType Directory -Force $to | Out-Null
        'old.exe', 'tonarius.log' | ForEach-Object { Set-Content -LiteralPath (Join-Path $to $_) -Value 'here before' }
        $r = Invoke-Run (Get-QuickWords 'live-tests') 'success' ('0' * 40)
        Assert-Equal $r.Code 3
        $r = Invoke-Run (Get-QuickWords 'live-tests') 'failure'
        Assert-Equal $r.Code 1
        Assert-Equal ((Get-ChildItem -LiteralPath $to).Name -join ' ') 'old.exe tonarius.log'
        $r = Invoke-Run (Get-QuickWords 'live-tests') -NoExe
        Assert-Equal $r.Code 3
        Assert-Like $r.Text '*built no test executable*'
        Assert-Equal ((Get-ChildItem -LiteralPath $to).Name -join ' ') 'old.exe tonarius.log'
        $r = Invoke-Run (Get-QuickWords 'live-tests')
        Assert-Equal $r.Code 0
        Assert-Equal ((Get-ChildItem -LiteralPath $to).Name -join ' ') 'tonarius-0a1b.exe tonarius.log'
    }
    Check 'the live tests are not put where a link leads' {
        $to = Join-Path $checkout 'test-build/live-tests'
        $elsewhere = (New-Item -ItemType Directory (Join-Path $scratch 'elsewhere')).FullName
        Set-Content -LiteralPath (Join-Path $elsewhere 'theirs.exe') -Value 'here before'
        Remove-Item -LiteralPath $to -Recurse -Force
        New-Item -ItemType ($IsWindows ? 'Junction' : 'SymbolicLink') -Path $to -Target $elsewhere | Out-Null
        try {
            $r = Invoke-Run (Get-QuickWords 'live-tests')
            Assert-Equal $r.Code 3
            Assert-Like $r.Text '*live-tests is a junction or symlink*'
            Assert-Equal ((Get-ChildItem -LiteralPath $elsewhere).Name -join ' ') 'theirs.exe'
        } finally { [IO.Directory]::Delete($to) }
    }
} finally {
    $env:GIT_CONFIG_GLOBAL = $oldConfig
    Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
}

if ($failures) { Write-Host "$failures failed" -ForegroundColor Red; exit 1 }
Write-Host 'all passed'
