#Requires -Version 7.4
# Run: pwsh -NoProfile -File scripts/check-threat-model.test.ps1
# Checks made-up trees, then this repository.
. "$PSScriptRoot/check-threat-model.ps1"

$failures = 0
function Check([string]$Name, [scriptblock]$Test) {
    try {
        & $Test
        Write-Host "ok   $Name"
    } catch {
        $script:failures++
        Write-Host "FAIL $Name - $_" -ForegroundColor Red
    }
}

$index = "# Model`n`n## Assets`n`n[part](threat-model/part.md#b2-s1-a-subject)`n"
$part = "# Part`n`n### B2-S1. A subject`n`n[index](../threat-model.md#assets)`n"

# The findings in a tree of these files, over an index and one part that hold.
function Find-In([hashtable]$Files) {
    $tree = Join-Path $work ([guid]::NewGuid().ToString('n'))
    $all = @{ 'docs/security/threat-model.md' = $index; 'docs/security/threat-model/part.md' = $part } + @{}
    foreach ($name in $Files.Keys) { $all[$name] = $Files[$name] }
    foreach ($name in $all.Keys) {
        $path = Join-Path $tree $name
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
        if ($all[$name] -is [byte[]]) { [IO.File]::WriteAllBytes($path, $all[$name]) } else { [IO.File]::WriteAllText($path, $all[$name]) }
    }
    git -C $tree init -q
    if ($LASTEXITCODE) { throw 'git init failed' }
    @(Find-ThreatModelIssues $tree)
}

function Assert-One([string[]]$Found, [string]$Pattern) {
    if ($Found.Count -ne 1 -or $Found[0] -notmatch $Pattern) {
        throw "Expected one finding like '$Pattern', got [$($Found -join '; ')]"
    }
}

function Assert-None([string[]]$Found) {
    if ($Found.Count) { throw "Expected nothing, got [$($Found -join '; ')]" }
}

$work = Join-Path (Split-Path -Parent $PSScriptRoot) "test-build/check-threat-model-$([guid]::NewGuid().ToString('n'))"
[void][IO.Directory]::CreateDirectory($work)
try {
    Check 'a tree within the limits passes' { Assert-None (Find-In @{}) }

    Check 'a file at the limit passes and one byte more fails, saying what to do' {
        $line = ('x' * 99) + "`n"
        $full = $line * ($maxBytes / 100)
        Assert-None (Find-In @{ 'docs/security/threat-model/full.md' = $full })
        Assert-One (Find-In @{ 'docs/security/threat-model/full.md' = "${full}x" }) `
            "^docs/security/threat-model/full\.md:1 $($maxBytes + 1) bytes, over ${maxBytes}: move a subject into a file of its own"
    }

    Check 'the size is in bytes, not characters' {
        $text = ([string][char]0xe9 * 99 + "`n") * 400
        Assert-One (Find-In @{ 'docs/security/threat-model/wide.md' = $text }) 'wide\.md:1 79600 bytes'
    }

    Check 'the line endings of a Windows checkout do not count' {
        Assert-None (Find-In @{ 'docs/security/threat-model/full.md' = (('x' * 99) + "`r`n") * ($maxBytes / 100) })
    }

    Check 'a line at the limit passes and a longer one fails where it stands' {
        Assert-None (Find-In @{ 'docs/security/threat-model/row.md' = "# Row`n" + ('x' * $maxLine) })
        Assert-One (Find-In @{ 'docs/security/threat-model/row.md' = "# Row`n" + ('x' * ($maxLine + 1)) }) `
            "row\.md:2 a line of $($maxLine + 1) characters, over ${maxLine}: keep the threat and its status in the row"
    }

    Check 'files elsewhere have no limit' {
        Assert-None (Find-In @{ 'docs/long.md' = 'security/ ' + ('x' * ($maxBytes + 1)) })
    }

    Check 'a file of the threat model that is not UTF-8 fails, and one elsewhere does not' {
        # A Latin-1 e with an acute accent, after a path into the folder.
        [byte[]]$latin = [Text.Encoding]::ASCII.GetBytes("security/ [gone](gone.md)`n") + 0xe9
        Assert-One (Find-In @{ 'docs/security/threat-model/old.md' = $latin }) '^docs/security/threat-model/old\.md:1 is not UTF-8'
        Assert-None (Find-In @{ 'docs/old.md' = $latin })
    }

    Check 'a link in the threat model to a file that is not there fails' {
        Assert-One (Find-In @{ 'docs/security/threat-model/a.md' = "# A`n[gone](../../adr/0001.md)" }) `
            'a\.md:2 \.\./\.\./adr/0001\.md leads to no file'
    }

    Check 'a link to a heading that is not there fails, within a file too' {
        Assert-One (Find-In @{ 'docs/security/threat-model/a.md' = '[gone](part.md#b2-s2-gone)' }) 'names a heading that docs/security/threat-model/part\.md does not have'
        Assert-One (Find-In @{ 'docs/security/threat-model/a.md' = '[gone](#gone)' }) 'names a heading that docs/security/threat-model/a\.md does not have'
    }

    Check 'a link in any other document is checked too, wherever it leads' {
        Assert-One (Find-In @{ 'docs/adr/1.md' = '[one](../security/threat-model.md#gone)' }) 'docs/adr/1\.md:1 .+#gone names a heading'
        Assert-One (Find-In @{ 'docs/adr/1.md' = '[two](nowhere.md)' }) 'docs/adr/1\.md:1 nowhere\.md leads to no file'
        Assert-One (Find-In @{ 'docs/a.md' = '[b](b.md#sections)'; 'docs/b.md' = '## The pages' }) 'docs/a\.md:1 b\.md#sections names a heading that docs/b\.md does not have'
        Assert-None (Find-In @{ 'README.md' = '[one](docs/security/threat-model.md#assets) [two](https://example.com/x.md#y)' })
    }

    Check 'a path named in code or a skill has to exist' {
        Assert-One (Find-In @{ 'src/a.rs' = "//! docs/security/threat-model/gone.md`n" }) 'src/a\.rs:1 docs/security/threat-model/gone\.md leads to no file'
        Assert-One (Find-In @{ 'skill/SKILL.md' = 'see `docs/security/gone.md`' }) 'skill/SKILL\.md:1'
        Assert-None (Find-In @{ 'src/a.rs' = "//! docs/security/threat-model/part.md, B2`n" })
    }

    Check 'an id set in the text is an anchor, and code is neither link nor heading' {
        Assert-None (Find-In @{ 'docs/security/threat-model/a.md' = "<a id=`"r1`"></a>R1`n[r](#r1) ``[x](gone.md)```n``````text`n[y](gone.md)`n``````" })
        Assert-One (Find-In @{ 'docs/security/threat-model/a.md' = "``````text`n# Gone`n```````n[x](#gone)" }) 'a\.md:4 #gone names a heading'
    }

    Check 'a heading has the anchor GitHub gives it' {
        $anchors = Get-Anchors @("## 6. Limits of Tonarius's own admission", '### 7.1 Installer (`src-tauri/windows/hooks.nsh`)', '## Twice', '## Twice', '### A [link](x.md) in_it')
        $expected = '6-limits-of-tonariuss-own-admission', '71-installer-src-tauriwindowshooksnsh', 'twice', 'twice-1', 'a-link-in_it'
        $missing = @($expected | Where-Object { -not $anchors.Contains($_) })
        if ($missing -or $anchors.Count -ne $expected.Count) { throw "Expected [$($expected -join '; ')], got [$($anchors -join '; ')]" }
    }

    Check 'a tree without a threat model fails' {
        $tree = Join-Path $work 'empty'
        [void][IO.Directory]::CreateDirectory($tree)
        git -C $tree init -q
        Assert-One @(Find-ThreatModelIssues $tree) 'no Markdown file there'
    }

    Check 'the script exits 1 on a finding' {
        $output = pwsh -NoProfile -File "$PSScriptRoot/check-threat-model.ps1" -Root (Join-Path $work 'empty') 2>&1
        if ($LASTEXITCODE -ne 1) { throw "Exited $LASTEXITCODE with [$($output -join '; ')]" }
    }

    Check 'this repository has zero findings' {
        Assert-None @(Find-ThreatModelIssues (Split-Path -Parent $PSScriptRoot))
    }
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}

if ($failures) { exit 1 }
Write-Host 'check-threat-model tests passed' -ForegroundColor Green
