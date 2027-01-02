#Requires -Version 7.4
# Keeps the threat model readable whole. Every Markdown file in docs/security
# is held to a size and a line length. Every relative link and anchor in any
# Markdown file of the repository has to lead somewhere, and a path into that
# folder that is only named, as in a comment or a skill, has to exist too. Each
# finding is printed as path:line message.
#
#   pwsh -File scripts/check-threat-model.ps1               check this repository
#   pwsh -File scripts/check-threat-model.ps1 -Root <dir>   check another tree
[CmdletBinding()]
param([string]$Root)

$ErrorActionPreference = 'Stop'

# What one or two reads of an agent's file tool take in, with room to spare.
$maxBytes = 60000
# A table row is one line. A longer one says more than a cell can hold.
$maxLine = 1500

$folder = 'docs/security/'
$utf8 = [Text.UTF8Encoding]::new($false, $true)

# The text of a line with its code spans blanked: a link in one is no link.
function Hide-Code([string]$Line) {
    [regex]::Replace($Line, '(?<!`)(`+)(?!`).*?(?<!`)\1(?!`)', { ' ' * $args[0].Length })
}

# The lines outside fenced code blocks; those inside come back empty, so that
# the numbers hold.
function Get-ProseLines([string[]]$Lines) {
    $fence = ''
    foreach ($line in $Lines) {
        if ($fence) {
            if ($line -match "^\s*$fence+\s*$") { $fence = '' }
            ''
        } elseif ($line -match '^\s*(?<open>```+|~~~+)') {
            $fence = $Matches.open
            ''
        } else { $line }
    }
}

# The anchors GitHub gives a file: one for each heading, a repeated one
# numbered, and the ids the text sets itself.
function Get-Anchors([string[]]$Lines) {
    $anchors = [Collections.Generic.HashSet[string]]::new()
    foreach ($line in Get-ProseLines $Lines) {
        foreach ($id in [regex]::Matches((Hide-Code $line), '<a\s+(?:id|name)="([^"]+)"')) {
            [void]$anchors.Add($id.Groups[1].Value)
        }
        if ($line -notmatch '^#{1,6}\s+(?<text>.+?)\s*#*\s*$') { continue }
        $text = $Matches.text -replace '<[^>]+>' -replace '\[([^\]]*)\]\([^)]*\)', '$1'
        $slug = ($text.ToLowerInvariant() -replace '[^\p{L}\p{M}\p{N}\p{Pc} -]').Replace(' ', '-')
        $name = $slug
        for ($i = 1; -not $anchors.Add($name); $i++) { $name = "$slug-$i" }
    }
    # The comma keeps an empty set a set.
    , $anchors
}

function Find-ThreatModelIssues([string]$Root) {
    # New files count before they are added.
    $names = @(git -C $Root -c core.quotePath=false ls-files --cached --others --exclude-standard -- '*.md')
    if ($LASTEXITCODE) { throw "git ls-files failed (exit $LASTEXITCODE)" }
    if (-not ($names -like "$folder*")) { "${folder}: no Markdown file there"; return }
    # Any other file that names the folder has its name in the text.
    $names += @(git -C $Root -c core.quotePath=false grep --untracked -lIF -e 'security/')
    # 1: nothing found.
    if ($LASTEXITCODE -gt 1) { throw "git grep failed (exit $LASTEXITCODE)" }
    $names = @($names | Sort-Object -Unique)

    $anchorsOf = @{}
    foreach ($name in $names) {
        $path = Join-Path $Root $name
        # The tests of this script name files they make up.
        if ($name -ceq 'scripts/check-threat-model.test.ps1') { continue }
        # Deleted but still tracked, or a link to a folder.
        if (-not [IO.File]::Exists($path)) { continue }
        $own = $name.StartsWith($folder, [StringComparison]::Ordinal) -and $name.EndsWith('.md')
        $bytes = [IO.File]::ReadAllBytes($path)
        try { $text = $utf8.GetString($bytes) } catch [Text.DecoderFallbackException] {
            # Outside the threat model, a file in another encoding names no path.
            if ($own) { "${name}:1 is not UTF-8, so its size and links cannot be checked: save it as UTF-8" }
            continue
        }
        $lines = $text -split '\r?\n'

        if ($own) {
            # As Git stores it: a Windows checkout may add a CR to each line.
            $size = $utf8.GetByteCount($text.Replace("`r`n", "`n"))
            if ($size -gt $maxBytes) {
                "${name}:1 $size bytes, over ${maxBytes}: move a subject into a file of its own in docs/security/threat-model/ and add it to the table of parts in docs/security/threat-model.md"
            }
            for ($i = 0; $i -lt $lines.Count; $i++) {
                if ($lines[$i].Length -gt $maxLine) {
                    "${name}:$($i + 1) a line of $($lines[$i].Length) characters, over ${maxLine}: keep the threat and its status in the row, and put the rest under a heading with the next free ID, which the row links to"
                }
            }
        }

        $isMarkdown = $name.EndsWith('.md')
        [string[]]$prose = if ($isMarkdown) { Get-ProseLines $lines } else { $lines }
        for ($i = 0; $i -lt $prose.Count; $i++) {
            if (-not $prose[$i].Contains('](') -and -not $prose[$i].Contains(']:') -and -not $prose[$i].Contains($folder)) { continue }
            $targets = [Collections.Generic.List[object]]::new()
            if ($isMarkdown) {
                $links = Hide-Code $prose[$i]
                foreach ($m in [regex]::Matches($links, '\]\(\s*<?([^)\s>]+)|^\s{0,3}\[[^\]]+\]:\s+<?([^\s>]+)')) {
                    $target = $m.Groups[1].Value + $m.Groups[2].Value
                    if ($target -match '^(?:[a-z][a-z0-9+.-]*:|/)') { continue }
                    $targets.Add(@($target, [IO.Path]::GetDirectoryName($name)))
                }
            }
            foreach ($m in [regex]::Matches($prose[$i], '(?<![\w./-])docs/security/[\w./-]+\.md(?:#[\w-]+)?')) {
                # A link's own text is seen above, relative to its file.
                if ($isMarkdown -and $m.Index -gt 1 -and $prose[$i].Substring($m.Index - 2, 2) -eq '](') { continue }
                $targets.Add(@($m.Value, ''))
            }
            foreach ($pair in $targets) {
                $file, $anchor = $pair[0] -split '#', 2
                $full = if ($file) { [IO.Path]::GetFullPath([Uri]::UnescapeDataString($file), (Join-Path $Root $pair[1])) } else { $path }
                $relative = [IO.Path]::GetRelativePath($Root, $full).Replace('\', '/')
                if (-not [IO.File]::Exists($full) -and -not [IO.Directory]::Exists($full)) {
                    "${name}:$($i + 1) $($pair[0]) leads to no file"
                    continue
                }
                if (-not $anchor -or -not $relative.EndsWith('.md')) { continue }
                if (-not $anchorsOf.ContainsKey($relative)) {
                    $anchorsOf[$relative] = Get-Anchors ([IO.File]::ReadAllText($full) -split '\r?\n')
                }
                if (-not $anchorsOf[$relative].Contains($anchor)) {
                    "${name}:$($i + 1) $($pair[0]) names a heading that $relative does not have"
                }
            }
        }
    }
}

if ($MyInvocation.InvocationName -ne '.') {
    if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
    $findings = @(Find-ThreatModelIssues ([IO.Path]::GetFullPath($Root, $PWD.ProviderPath)))
    $findings
    if ($findings) {
        [Console]::Error.WriteLine("$($findings.Count) finding(s) in the threat model or in the links of the docs.")
        exit 1
    }
    Write-Host 'the threat model can be read whole, and the links of the docs lead somewhere' -ForegroundColor Green
}
