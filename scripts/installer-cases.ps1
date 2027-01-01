#Requires -Version 7.4
# The Windows setup and uninstaller, run for real beside other copies of Tonarius:
# what each may touch of theirs (docs/development.md, "Installer cases"). The
# setups go by Tonarius's own names and write its own registry keys, so -Run takes
# place on a GitHub-hosted runner alone, thrown away after
# (.github/workflows/installer.yml), and refuses anywhere else; so does the setup
# -Build makes, which would put a stand-in in a real Tonarius's place.
#
#   ./scripts/installer-cases.ps1 -Build    makes the setup into
#                                           test-build/installer-cases, in Docker
#   ./scripts/installer-cases.ps1 -Run -Dir <folder>
#                                           runs every case with what is there
#
# What is installed is a stand-in for Tonarius's exe, with its version resource: it
# starts nothing, and notes how it was called, by which a case sees whether a
# core would have been stopped. The setup differs from a release's in that exe,
# its version and one switch (installer.nsi, TONARIUS_CASES). A second one, of an
# earlier version, is what the cases update from.
#
# Setup refuses administrator rights, which a runner's own user has: -Run makes a
# standard user, runs the cases as that one (-AsUser), then what takes those
# rights as its own, and removes it.
[CmdletBinding()]
param(
    [switch]$Build,
    [switch]$Run,
    [string]$Dir = 'test-build/installer-cases',
    # Set by -Run, for the standard user's part.
    [switch]$AsUser
)
$ErrorActionPreference = 'Stop'

$CaseVersion = '99.0.0'
$CaseUser = 'tonarius-cases'
# The version the cases update from, its setup built here from the same
# installer script.
$EarlierVersion = '97.0.0'

$StandIn = @'
Unicode true
!include LogicLib.nsh
Name "Tonarius"
OutFile "${OUTFILE}"
RequestExecutionLevel user
SilentInstall silent
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Tonarius"
VIAddVersionKey "CompanyName" "tonarius"
VIAddVersionKey "FileDescription" "Tonarius"
VIAddVersionKey "LegalCopyright" ""
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
Section
  ReadEnvStr $1 TONARIUS_CASES_CALLS
  ${If} $1 != ""
    FileOpen $0 $1 a
    FileSeek $0 0 END
    FileWrite $0 "$CMDLINE$\r$\n"
    FileClose $0
  ${EndIf}
  ReadEnvStr $1 TONARIUS_CASES_HOOKS_LEFT
  StrCpy $2 $CMDLINE "" -12
  ${If} $1 != ""
  ${AndIf} $2 == "--hooks-left"
    SetErrorLevel 3
  ${EndIf}
SectionEnd
'@

function Assert-ThrowawayMachine {
    if (-not $IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'The cases install and remove Tonarius under its own names: they run on a GitHub-hosted Windows runner only.'
    }
}

if ($Build) {
    . "$PSScriptRoot/lib.ps1"
    $out = 'test-build/installer-cases'
    Initialize-HostDirs $out
    Set-Content -LiteralPath (Join-Path $RepoRoot "$out/stand-in.nsi") -Value $StandIn
    Set-Content -LiteralPath (Join-Path $RepoRoot "$out/notices.txt") -Value 'Made for the installer cases.'
    Use-BuildLock {
        $image = Build-Image tonarius-winbuild windows-build.Dockerfile
        Invoke-Checked 'makensis' {
            docker run --rm -v "${RepoRoot}:/app" -w /app $image bash -ec (ConvertTo-BashScript @"
for made in ${CaseVersion}:install ${EarlierVersion}:earlier; do
  version=`${made%%:*}; name=`${made##*:}
  makensis -V2 -WX -DVERSION=`$version -DOUTFILE=/app/$out/stand-in-`$name.exe $out/stand-in.nsi
  makensis -V2 -WX -DTONARIUS_CASES -DVERSION=`$version -DVIVERSION=`$version.0 -DMAINBINARYSRCPATH=/app/$out/stand-in-`$name.exe -DNOTICES=/app/$out/notices.txt -DINSTALLERICON=/app/src-tauri/icons/icon.ico -DOUTFILE=/app/$out/tonarius-cases-`$name.exe src-tauri/windows/installer.nsi
done
"@)
        }
    }
}

if ($Run) {
    Assert-ThrowawayMachine
    $work = Join-Path $env:SystemDrive 'tonarius-cases'
    New-Item -ItemType Directory $work | Out-Null
    Copy-Item (Join-Path $Dir 'tonarius-cases-install.exe'), (Join-Path $Dir 'tonarius-cases-earlier.exe'), $PSCommandPath $work

    $name = $CaseUser
    $password = ConvertTo-SecureString "Aa1!$([guid]::NewGuid())" -AsPlainText -Force
    New-LocalUser $name -Password $password | Out-Null
    try {
        Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $name -ErrorAction SilentlyContinue
        icacls $work /grant "${name}:(OI)(CI)M" /Q | Out-Null
        $started = @{
            FilePath               = (Get-Process -Id $PID).Path
            ArgumentList           = '-NoProfile', '-File', "$work\installer-cases.ps1", '-AsUser', '-Dir', $work
            Credential             = [pscredential]::new($name, $password)
            WorkingDirectory       = $work
            RedirectStandardOutput = "$work\out.txt"
            RedirectStandardError  = "$work\err.txt"
            PassThru               = $true
            UseNewEnvironment      = $true
        }
        $process = Start-Process @started
        $null = $process.Handle
        $ended = $process.WaitForExit(15 * 60 * 1000)
        Get-Content "$work/out.txt", "$work/err.txt"
        if (-not $ended) { throw 'the cases did not end in 15 minutes' }
        if ($process.ExitCode) { throw "the cases failed (exit code $($process.ExitCode))" }

        # What needs this user's administrator rights, on the install -AsUser left.
        $left = "$work\elevated"
        $files = { @(Get-ChildItem $left -Recurse -File | ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }) -join "`n" }
        $before = & $files
        $code = { param($File, $Arguments) $p = Start-Process $File $Arguments -PassThru -Wait; $p.ExitCode }
        # GitHub's runner has User Account Control off, so no second, ordinary
        # token: there the uninstall goes on, its entry in this user's registry.
        $entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\tonarius'
        $foreign = & $code "$left\uninstall.exe" "/S _?=$left"
        $untouched = $before -and (& $files) -eq $before
        New-Item $entry -Force | Out-Null
        Set-ItemProperty $entry InstallLocation "`"$left`""
        $results = [ordered]@{
            'with no ordinary token, another account''s Tonarius is refused' = $foreign -eq 2
            'and is as it was'                       = $untouched
            'elevated from an ordinary token, the uninstaller refuses' = (& $code "$left\uninstall.exe" "/S /TOKENTYPE=2 _?=$left") -eq 2
            'and removes nothing'                    = $before -and (& $files) -eq $before -and (Test-Path $entry)
            'its own, by its entry, is uninstalled'  = (& $code "$left\uninstall.exe" "/S _?=$left") -eq 0
            'and is whole, the data kept'            = -not (Test-Path "$left\tonarius.exe") -and -not (Test-Path $entry) -and (Test-Path "$left\agents.jsonl")
            'elevated, the setup refuses'            = (& $code "$work\tonarius-cases-install.exe" "/S /D=$work\never") -eq 2
            'and makes no folder'                    = -not (Test-Path "$work\never")
        }
        $env:GITHUB_ACTIONS = $null
        $results['off the runner, the cases'' setup refuses'] = (& $code "$work\tonarius-cases-install.exe" "/S /D=$work\never") -eq 3
        $env:GITHUB_ACTIONS = 'true'
        $results.GetEnumerator() | ForEach-Object { "  $($_.Value ? 'ok    ' : 'FAILED') $($_.Key)" }
        if ($results.Values -contains $false) { throw 'the elevated cases failed' }
    } finally {
        Get-Process -IncludeUserName | Where-Object UserName -Like "*\$name" | Stop-Process -Force -ErrorAction SilentlyContinue
        Remove-LocalUser $name
    }
}

if (-not $AsUser) { return }
# The runner's variables do not reach this user, whom only -Run makes.
if (-not $IsWindows -or [Environment]::UserName -ne $CaseUser) { throw '-AsUser is for the user -Run makes' }

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
"running as a standard user: $(-not ([Security.Principal.WindowsPrincipal]$identity).IsInRole('Administrators'))"

$setup = "$Dir\tonarius-cases-install.exe"
$earlierSetup = "$Dir\tonarius-cases-earlier.exe"
$installs = "$Dir\installs"
$env:TONARIUS_CASES_CALLS = "$Dir\calls.txt"
$local = [Environment]::GetFolderPath('LocalApplicationData')
$programs = [Environment]::GetFolderPath('Programs', 'Create')
$fallback = "$local\tonarius-data"
$default = "$local\Tonarius"
$entryKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\tonarius'
$recordKey = 'HKCU:\Software\tonarius'
$runOnceKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce'
$script:failed = 0

function Test-That([string]$What, [bool]$Holds) {
    if (-not $Holds) { $script:failed++ }
    "  $($Holds ? 'ok    ' : 'FAILED') $What"
}

# A program's exit code; one that hangs, on a dialog say, is ended and is -1.
function Invoke-Program([string]$File, [string]$Arguments) {
    $p = Start-Process $File $Arguments -PassThru
    $null = $p.Handle
    if (-not $p.WaitForExit(120000)) { $p.Kill($true); return -1 }
    $p.ExitCode
}

# The uninstaller runs on from a copy of itself in the temp folder (~nsu*.tmp).
function Invoke-Uninstall([string]$Folder, [string]$Arguments = '/S') {
    $null = Invoke-Program "$Folder\uninstall.exe" $Arguments
    $until = (Get-Date).AddSeconds(120)
    while (Get-Process | Where-Object Path -Like '*\~nsu*') {
        if ((Get-Date) -gt $until) { throw "the uninstaller of $Folder did not end" }
        Start-Sleep -Milliseconds 200
    }
}

# As above, waited for: what it said and its exit code.
function Invoke-Told([string]$File, [string]$Arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new($File, $Arguments)
    $start.RedirectStandardOutput = $true
    $p = [Diagnostics.Process]::Start($start)
    $said = $p.StandardOutput.ReadToEnd()
    $p.WaitForExit()
    [pscustomobject]@{ Said = $said; Code = $p.ExitCode }
}

function Get-Entry { (Get-ItemProperty $entryKey -ErrorAction SilentlyContinue).InstallLocation }
function Get-Record { (Get-ItemProperty $recordKey -ErrorAction SilentlyContinue).'(default)' }
function Get-RunOnce { (Get-ItemProperty $runOnceKey -ErrorAction SilentlyContinue).'tonarius' }
function Get-Calls { (Get-Content $env:TONARIUS_CASES_CALLS -ErrorAction SilentlyContinue) -join "`n" }

# Every file under a folder with its content's hash.
function Get-Tree([string]$Folder) {
    @(Get-ChildItem $Folder -Recurse -File -Force | Sort-Object FullName | ForEach-Object {
            "$($_.FullName.Substring($Folder.Length)) $((Get-FileHash $_.FullName).Hash)"
        }) -join "`n"
}

function Add-File([string]$Path, [string]$Text = 'kept') {
    New-Item -ItemType Directory -Force (Split-Path $Path) | Out-Null
    Set-Content -LiteralPath $Path -Value $Text
}

function Add-Data([string]$Folder) {
    'tonarius.log', 'settings.json', 'agents.jsonl', 'media\picture.png' | ForEach-Object { Add-File "$Folder\$_" "of $Folder" }
}

# What a core leaves in a data folder.
function Add-Core([string]$Folder) { Add-File "$Folder\core\copy\tonarius-core.exe" }

function Get-UsedBy { (Test-Path "$fallback\used-by.txt") ? [IO.File]::ReadAllText("$fallback\used-by.txt", [Text.Encoding]::Unicode) : '' }
# The fallback without that note, from which an uninstall takes its own line.
function Get-FallbackData { ((Get-Tree $fallback) -split "`n" | Where-Object { $_ -notlike '\used-by.txt *' }) -join "`n" }

# A file under a path longer than Windows' old limit of 260.
function Add-LongFile([string]$Folder) {
    $path = $Folder
    1..6 | ForEach-Object { $path = "$path\$("$_" * 60)" }
    [IO.Directory]::CreateDirectory($path) | Out-Null
    [IO.File]::WriteAllText("$path\file", 'kept')
    "$path\file"
}

$users = '*S-1-5-32-545'
function Open-ToUsers([string]$Path) { icacls "\\?\$Path" /grant "${users}:(R)" /Q | Out-Null }
function Test-OpenToUsers([string]$Path) { [bool](icacls "\\?\$Path" | Select-String 'BUILTIN\\Users|S-1-5-32-545') }

function Set-UsedBy([string[]]$Folders) {
    [IO.File]::WriteAllText("$fallback\used-by.txt", (($Folders | ForEach-Object { "$_`n" }) -join ''), [Text.UnicodeEncoding]::new($false, $false))
}

# A folder that takes no new file, so that its Tonarius's data is in the fallback.
function Set-Unwritable([string]$Folder) { icacls $Folder /deny "$($identity.Name):(WD)" /Q | Out-Null }

function Reset-Machine {
    $env:TONARIUS_CASES_PLACES = $null
    foreach ($key in $entryKey, $recordKey) { Remove-Item $key -Recurse -ErrorAction SilentlyContinue }
    Remove-ItemProperty $runOnceKey 'tonarius' -ErrorAction SilentlyContinue
    if (Test-Path $installs) {
        Get-ChildItem $installs -Directory | ForEach-Object { icacls $_.FullName /remove:d $identity.Name /Q | Out-Null }
    }
    foreach ($folder in $installs, $fallback, $default) {
        # A junction goes itself, never what it leads to.
        if (Test-Path $folder) { cmd /c rmdir /s /q $folder }
        if (Test-Path $folder) { throw "$folder could not be cleared" }
    }
    New-Item -ItemType Directory $installs | Out-Null
    Remove-Item $env:TONARIUS_CASES_CALLS -ErrorAction SilentlyContinue
}

function Invoke-Case([string]$Name, [scriptblock]$Body) {
    $Name
    try {
        Reset-Machine
        & $Body
    } catch {
        $script:failed++
        "  FAILED $_"
    }
}

function Install-To([string]$Folder) {
    $code = Invoke-Program $setup "/S /D=$Folder"
    if ($code) { throw "the setup for $Folder exited with $code" }
}

# --- The data fallback

# Installs a Tonarius that cannot write its folder, fills the fallback, has $Change
# change it, uninstalls with the data, and tells whether the fallback is whole.
# but for its own line in the note ($Note: what is left of it).
function Test-FallbackKept([string]$What, [string]$Note, [scriptblock]$Change) {
    Invoke-Case "fallback kept: $What" {
        $mine = "$installs\mine"
        Install-To $mine
        Add-Data $fallback
        Add-Core $fallback
        & $Change
        $before = Get-FallbackData
        Set-Unwritable $mine
        Invoke-Uninstall $mine '/S'
        Test-That 'the uninstall ran' (-not (Test-Path "$mine\tonarius.exe"))
        Test-That 'every file in the fallback is as it was' ((Get-FallbackData) -eq $before)
        Test-That 'the note names the copies that stay' ((Get-UsedBy) -eq $Note)
        Test-That 'no core was stopped and no NVIDIA profile undone' ((Get-Calls) -notmatch '--stop-core|--nvidia-undo')
    }
}
Test-FallbackKept 'another Tonarius is installed there' '' {
    Add-File "$fallback\tonarius.exe"
    Add-File "$fallback\uninstall.exe"
    Set-UsedBy "$installs\mine"
}
Test-FallbackKept 'no note of who uses it' '' {}
Test-FallbackKept 'three copies use it' "$installs\one`n$installs\other`n" { Set-UsedBy "$installs\one", "$installs\mine", "$installs\other" }
Test-FallbackKept 'another copy uses it' "$installs\other`n" { Set-UsedBy "$installs\other" }
Test-FallbackKept 'its note is cut short' "$installs\mine" {
    [IO.File]::WriteAllText("$fallback\used-by.txt", "$installs\mine", [Text.UnicodeEncoding]::new($false, $false))
}
Test-FallbackKept 'it is a junction to another folder' "$installs\mine`n" {
    Set-UsedBy "$installs\mine"
    Move-Item $fallback "$installs\elsewhere"
    New-Item -ItemType Junction $fallback -Target "$installs\elsewhere" | Out-Null
}

Invoke-Case 'fallback kept: the person is told where it is' {
    $mine = "$installs\mine"
    Install-To $mine
    Add-Data $fallback
    Set-Unwritable $mine
    $said = (Invoke-Told "$mine\uninstall.exe" "/S _?=$mine").Said
    "  it said: $said"
    Test-That 'it names the folder and the core' ($said.Contains($fallback) -and $said.Contains('keeps running'))
}

Invoke-Case 'fallback shown to be its own' {
    $mine = "$installs\mine"
    Install-To $mine
    Add-Data $fallback
    Add-Core $fallback
    Add-File "$fallback\library-hooks\hook.ps1"
    Add-File "$installs\elsewhere\core.txt"
    New-Item -ItemType Junction "$fallback\core\copy\link" -Target "$installs\elsewhere" | Out-Null
    $null = Add-LongFile "$fallback\core\copy"
    (Get-Item "$fallback\core\copy\tonarius-core.exe").IsReadOnly = $true
    Set-UsedBy $mine.ToUpperInvariant()
    Set-Unwritable $mine
    # Its accounts still have the Library's hooks: a silent run goes on.
    $env:TONARIUS_CASES_HOOKS_LEFT = '1'
    try { Invoke-Uninstall $mine '/S' } finally { $env:TONARIUS_CASES_HOOKS_LEFT = $null }
    Test-That 'asked about hooks first, then its core to stop' ((Get-Calls) -match '(?s)--hooks-left.*--stop-core')
    Test-That 'its core is gone' (-not (Test-Path "$fallback\core"))
    Test-That 'its data and hooks stay' ((Test-Path "$fallback\agents.jsonl") -and (Test-Path "$fallback\library-hooks\hook.ps1"))
    Test-That 'what a junction inside leads to stays' (Test-Path "$installs\elsewhere\core.txt")
    Test-That 'the note is gone, for the next Tonarius there' (-not (Test-Path "$fallback\used-by.txt"))
}

Invoke-Case 'fallback its own, its core a junction' {
    $mine = "$installs\mine"
    Install-To $mine
    Add-Data $fallback
    Set-UsedBy $mine
    Add-File "$installs\elsewhere\core\file"
    New-Item -ItemType Junction "$fallback\core" -Target "$installs\elsewhere\core" | Out-Null
    $before = Get-Tree "$installs\elsewhere"
    Set-Unwritable $mine
    Invoke-Uninstall $mine '/S'
    Test-That 'what it leads to is as it was' ((Get-Tree "$installs\elsewhere") -eq $before)
}

foreach ($shared in $false, $true) {
    Invoke-Case "an install in the fallback itself, $($shared ? 'shared with another copy' : 'alone there')" {
        Install-To $fallback
        Add-Data $fallback
        Add-Core $fallback
        if ($shared) { Set-UsedBy $fallback, "$installs\other" }
        Invoke-Uninstall $fallback '/S'
        Test-That 'the uninstall ran' (-not (Test-Path "$fallback\tonarius.exe"))
        Test-That "its core $($shared ? 'stays' : 'is gone')" ((Test-Path "$fallback\core") -eq $shared)
        Test-That "its core was $($shared ? 'left alone' : 'asked to stop')" (((Get-Calls) -match '--stop-core') -ne $shared)
        Test-That 'its data stays' (Test-Path "$fallback\agents.jsonl")
    }
}

foreach ($theirs in $false, $true) {
    Invoke-Case "a folder outside ASCII, the fallback $($theirs ? 'used by one whose name reads the same' : 'its own')" {
        # Two folders on disk, one name in German.
        $mine = "$installs\D$([char]0xFC)na Stra$([char]0xDF)e"
        $twin = "$installs\D$([char]0xFC)na Strasse"
        Install-To $mine
        Add-Data $fallback
        Add-Core $fallback
        Set-UsedBy ($theirs ? $twin : $mine.ToUpperInvariant())
        Set-ItemProperty $entryKey InstallLocation "`"$twin`""
        Set-Item $recordKey $twin
        Set-Unwritable $mine
        Invoke-Uninstall $mine '/S'
        Test-That 'the uninstall ran' (-not (Test-Path "$mine\tonarius.exe"))
        Test-That "the core $($theirs ? 'stays' : 'is gone')" ((Test-Path "$fallback\core") -eq $theirs)
        Test-That 'the entry and the record of the other stay' ((Get-Entry) -eq "`"$twin`"" -and (Get-Record) -eq $twin)
    }
}

Invoke-Case 'a file of its core in use' {
    $mine = "$installs\mine"
    Install-To $mine
    Add-Data $mine
    Add-Core $mine
    $held = [IO.File]::Open("$mine\core\copy\tonarius-core.exe", 'Open', 'Read', 'Read')
    try { $said = (Invoke-Told "$mine\uninstall.exe" "/S _?=$mine").Said } finally { $held.Close() }
    "  it said: $said"
    Test-That 'it is named' ($said.Contains("$mine\core\copy\tonarius-core.exe"))
}

Invoke-Case 'a link where its core was' {
    $mine = "$installs\mine"
    Install-To $mine
    Add-Data $mine
    Add-File "$installs\elsewhere\file"
    New-Item -ItemType Junction "$mine\core" -Target "$installs\elsewhere" | Out-Null
    $said = (Invoke-Told "$mine\uninstall.exe" "/S _?=$mine").Said
    "  it said: $said"
    Test-That 'it is named' ($said.Contains("$mine\core is a link"))
    Test-That 'what it leads to stays' (Test-Path "$installs\elsewhere\file")
}

foreach ($folder in "$installs\mine", $fallback) {
    Invoke-Case "an install folder that has become a junction, $($folder -eq $fallback ? 'the fallback''s' : 'one of the person''s choice')" {
        $real = "$installs\elsewhere"
        Install-To $folder
        Add-Data $folder
        Add-Core $folder
        New-Item $runOnceKey -Force -ErrorAction SilentlyContinue | Out-Null
        Set-ItemProperty $runOnceKey 'tonarius' "`"$folder\tonarius.exe`""
        $shortcut = "$programs\Tonarius.lnk"
        Move-Item $folder $real
        New-Item -ItemType Junction $folder -Target $real | Out-Null
        $before = Get-Tree $real
        $told = Invoke-Told "$folder\uninstall.exe" "/S _?=$folder"
        "  it said: $($told.Said)"
        Test-That 'it is refused, the real folder named' ($told.Code -eq 2 -and $told.Said.Contains("It is really in ${real}: run uninstall.exe there."))
        Test-That 'nothing was stopped or removed' (-not (Get-Calls) -and (Get-Tree $real) -eq $before -and (Get-Entry) -and (Get-Record) -and (Get-RunOnce) -and (Test-Path $shortcut))
        Invoke-Uninstall $real '/S'
        Test-That 'run there, it stops the core' ((Get-Calls) -match '--stop-core')
        Test-That 'Tonarius and its core are gone' (-not (Test-Path "$real\*.exe") -and -not (Test-Path "$real\core"))
        Test-That 'so are its entry, its start after a restart and its shortcut' (-not (Get-Entry) -and -not (Get-RunOnce) -and -not (Test-Path $shortcut))
        Test-That 'its data and the junction stay' ((Test-Path "$real\agents.jsonl") -and (Test-Path $folder))
    }
}

# --- A drive that does not tell where a folder is

# $From: the first of the four forms of a place that is to be had (items.nsh
# `TonariusOpenItem`), 4 for none; back to 0 with the next case (Reset-Machine).
function Set-Places([int]$From) { $env:TONARIUS_CASES_PLACES = $From }

foreach ($from in 1, 2, 3) {
    Invoke-Case "places without the drive's letter, form $from of 0 to 3" {
        $folder = "$installs\mine"
        Set-Places $from
        Install-To $folder
        Add-Data $folder
        Add-Core $folder
        Test-That 'the update went through' ((Invoke-Program $setup '/S /UPDATE') -eq 0)
        Invoke-Uninstall $folder '/S'
        Test-That 'so did the uninstall' (-not (Test-Path "$folder\*.exe") -and -not (Test-Path "$folder\core") -and -not (Get-Entry))
        Test-That 'the data stays' (Test-Path "$folder\agents.jsonl")
    }
}

Invoke-Case 'no place to be had: refused before anything, and Tonarius started again' {
    $folder = "$installs\mine"
    Install-To $folder
    Add-Data $folder
    $before = Get-Tree $folder
    Set-Places 4
    $update = Invoke-Told $setup '/S /UPDATE /R /ARGS --after 2'
    $uninstall = Invoke-Told "$folder\uninstall.exe" "/S _?=$folder"
    "  they said: $($update.Said) $($uninstall.Said)"
    Test-That 'the update is refused, and says so' ($update.Code -eq 2 -and $update.Said.Contains('does not tell where a folder on it is') -and $update.Said.Contains('Tonarius was started again.'))
    Test-That 'so is the uninstall' ($uninstall.Code -eq 2 -and $uninstall.Said.Contains('Nothing was removed'))
    Test-That 'every file and the entry are as they were' ((Get-Tree $folder) -eq $before -and (Get-Entry))
    $until = (Get-Date).AddSeconds(15)
    while ((Get-Calls) -notmatch '--after 2' -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 200 }
    Test-That 'Tonarius was started again with its arguments' ((Get-Calls) -match '--after 2')
}

Invoke-Case 'an update that cannot write all its files' {
    $folder = "$installs\mine"
    Install-To $folder
    $held = [IO.File]::Open("$folder\uninstall.exe", 'Open', 'Read', 'Read')
    try { $told = Invoke-Told $setup '/S /UPDATE /R /ARGS --after 3' } finally { $held.Close() }
    "  it said: $($told.Said)"
    Test-That 'it says so, and that Tonarius runs again' ($told.Code -eq 2 -and $told.Said.Contains('not fully installed') -and $told.Said.Contains('Tonarius was started again.'))
}

# The buttons of a program's own dialogs, pressed by message to that window.
Add-Type -Namespace TonariusCases -Name Dialogs -MemberDefinition @'
delegate bool Each(IntPtr window, IntPtr unused);
[DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr unused);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
[DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr window, int id);
[DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
[DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr id, IntPtr button);
// Presses the button `id` of a visible dialog of `process` that has it enabled,
// and one with the id `beside` (0: none, and no Retry).
public static bool Press(uint process, int id, int beside) {
    bool pressed = false;
    EnumWindows((window, unused) => {
        uint owner;
        GetWindowThreadProcessId(window, out owner);
        IntPtr button = GetDlgItem(window, id);
        bool kind = (GetDlgItem(window, beside == 0 ? 4 : beside) != IntPtr.Zero) == (beside != 0);
        if (owner == process && IsWindowVisible(window) && kind && button != IntPtr.Zero && IsWindowEnabled(button)) {
            pressed = PostMessageW(window, 0x111, (IntPtr)id, button);
        }
        return !pressed;
    }, IntPtr.Zero);
    return pressed;
}
'@

Invoke-Case 'an update with a window, answered Abort at a file it cannot write' {
    $folder = "$installs\mine"
    Install-To $folder
    $held = [IO.File]::Open("$folder\THIRD-PARTY-NOTICES.txt", 'Open', 'Read', 'Read')
    try {
        $p = Start-Process $setup '/P /UPDATE /R /ARGS --after 4' -PassThru
        $null = $p.Handle
        $until = (Get-Date).AddSeconds(60)
        $aborted = $closed = $false
        while (-not $p.HasExited -and (Get-Date) -lt $until) {
            # Abort, in the box that has Retry; then the setup's window, Close.
            if (-not $aborted) { $aborted = [TonariusCases.Dialogs]::Press($p.Id, 3, 4) }
            elseif (-not $closed) { $closed = [TonariusCases.Dialogs]::Press($p.Id, 2, 0) }
            Start-Sleep -Milliseconds 300
        }
        $ended = $p.HasExited
        if (-not $ended) { $p.Kill($true) }
    } finally { $held.Close() }
    Test-That 'NSIS asked, and its window was closed' ($aborted -and $closed -and $ended)
    $until = (Get-Date).AddSeconds(15)
    while ((Get-Calls) -notmatch '--after 4' -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 200 }
    Start-Sleep -Seconds 2
    Test-That 'Tonarius was started again with its arguments, once' (([regex]::Matches("$(Get-Calls)", '--after 4')).Count -eq 1)
}

# --- Reinstall over kept data

foreach ($where in 'the default folder', 'a folder of the person''s choice') {
    foreach ($named in $false, $true) {
        Invoke-Case "reinstall over kept data in $where$($named ? ', named again' : '')" {
            $folder = $where -eq 'the default folder' ? $default : "$installs\mine"
            Install-To $folder
            Add-Data $folder
            Invoke-Uninstall $folder
            Test-That 'the uninstall left the data alone' (-not (Test-Path "$folder\*.exe") -and (Test-Path "$folder\agents.jsonl") -and -not (Get-Entry))
            icacls $folder /inheritance:e /grant "${users}:(OI)(CI)M" /Q | Out-Null
            Open-ToUsers "$folder\media\picture.png"
            $long = Add-LongFile "$folder\media"
            Open-ToUsers $long
            $before = Get-Tree $folder
            $code = Invoke-Program $setup ($named ? "/S /D=$folder" : '/S')
            Test-That "the setup went through (exit code $code)" ($code -eq 0)
            Test-That 'Tonarius is there again, and in Installed apps' ((Test-Path "$folder\tonarius.exe") -and (Get-Entry) -eq "`"$folder`"")
            Remove-Item "$folder\*.exe", "$folder\THIRD-PARTY-NOTICES.txt"
            Test-That 'the data is as it was' ((Get-Tree $folder) -eq $before)
            Test-That 'the folder is private again' ((Get-Acl $folder).AreAccessRulesProtected -and -not (Test-OpenToUsers $folder))
            Test-That 'and so is what is in it, past 260 characters too' (-not (Test-OpenToUsers "$folder\media\picture.png") -and -not (Test-OpenToUsers $long))
        }
    }
}

foreach ($named in $false, $true) {
    Invoke-Case "junctions inside kept data$($named ? ', named again' : '')" {
        $folder = "$installs\mine"
        Install-To $folder
        Add-Data $folder
        Invoke-Uninstall $folder
        foreach ($name in 'media', 'core') {
            Add-File "$installs\elsewhere\$name\sub\file"
            Add-File "$installs\elsewhere\$name\private-verified"
            Open-ToUsers "$installs\elsewhere\$name"
            Open-ToUsers "$installs\elsewhere\$name\sub\file"
        }
        New-Item -ItemType Junction "$folder\media\link" -Target "$installs\elsewhere\media" | Out-Null
        New-Item -ItemType Junction "$folder\core" -Target "$installs\elsewhere\core" | Out-Null
        $rights = { @(Get-Item "$installs\elsewhere"; Get-ChildItem "$installs\elsewhere" -Recurse) | ForEach-Object { "$($_.FullName) $((Get-Acl $_.FullName).Sddl)" } }
        $before = (& $rights) -join "`n"
        $files = Get-Tree "$installs\elsewhere"
        $code = Invoke-Program $setup ($named ? "/S /D=$folder" : '/S')
        Test-That "the setup went through (exit code $code)" ($code -eq 0 -and (Test-Path "$folder\tonarius.exe"))
        Test-That 'permissions and owners of what they lead to are as they were' (((& $rights) -join "`n") -eq $before)
        Test-That 'and so are its files' ((Get-Tree "$installs\elsewhere") -eq $files)
        Test-That 'the one in the data stays, the one at core is gone' ((Test-Path "$folder\media\link") -and -not (Test-Path "$folder\core"))
    }
}

Invoke-Case 'kept data with a file that cannot be made private' {
    $folder = "$installs\mine"
    Install-To $folder
    Add-Data $folder
    Invoke-Uninstall $folder
    # An owner without an owner's rights.
    icacls "$folder\media\picture.png" /inheritance:r /grant:r '*S-1-3-4:(R)' /Q | Out-Null
    $before = Get-Tree $folder
    $told = Invoke-Told $setup "/S /D=$folder"
    "  it said: $($told.Said)"
    Test-That 'it is refused, the file named' ($told.Code -eq 2 -and $told.Said.Contains("$folder\media\picture.png"))
    Test-That 'nothing was installed and no file changed' ((Get-Tree $folder) -eq $before -and -not (Get-Entry))
    Remove-Item "$folder\media\picture.png"
    Test-That 'with the file out of the way it goes through' ((Invoke-Program $setup "/S /D=$folder") -eq 0)
}

foreach ($first in $setup, $earlierSetup) {
    Invoke-Case "reinstall over data kept in a folder Tonarius moved from$($first -eq $setup ? '' : ", by an earlier version")" {
        $old = "$installs\old"
        $new = "$installs\new"
        $null = Invoke-Program $first "/S /D=$old"
        Add-Data $old
        Install-To $new
        Invoke-Uninstall $old
        $before = Get-Tree $old
        $code = Invoke-Program $setup "/S /D=$old"
        Test-That "named, the setup went through (exit code $code)" ($code -eq 0 -and (Test-Path "$old\tonarius.exe"))
        Remove-Item "$old\*.exe", "$old\THIRD-PARTY-NOTICES.txt"
        Test-That 'the data is as it was' ((Get-Tree $old) -eq $before)
    }
}

Invoke-Case 'kept data in the fallback that another copy uses' {
    Install-To $fallback
    Add-Data $fallback
    Invoke-Uninstall $fallback
    Set-UsedBy "$installs\other"
    $before = Get-Tree $fallback
    $rights = (Get-Acl $fallback).Sddl
    $told = Invoke-Told $setup "/S /D=$fallback"
    Test-That 'named, it is refused, and told why' ($told.Code -eq 2 -and $told.Said.Contains('used-by.txt'))
    Test-That 'by itself, the setup goes to the default folder' ((Invoke-Program $setup '/S') -eq 0 -and (Test-Path "$default\tonarius.exe"))
    Test-That 'the data and its permissions are as they were' ((Get-Tree $fallback) -eq $before -and (Get-Acl $fallback).Sddl -eq $rights)
}

Invoke-Case 'a folder that is not Tonarius''s is still refused' {
    $folder = "$installs\mine"
    Add-File "$folder\letter.txt"
    New-Item $recordKey -Value $folder -Force | Out-Null
    $before = Get-Tree $folder
    Test-That 'named, it is refused' ((Invoke-Program $setup "/S /D=$folder") -eq 2)
    Test-That 'nothing in it changed' ((Get-Tree $folder) -eq $before)
    Test-That 'on record alone, it is passed over' ((Invoke-Program $setup '/S') -eq 0 -and (Test-Path "$default\tonarius.exe") -and (Get-Tree $folder) -eq $before)
}

Invoke-Case 'update of an install whose uninstaller and version record are off' {
    $folder = "$installs\mine"
    Install-To $folder
    Add-Data $folder
    Remove-Item "$folder\uninstall.exe"
    Set-ItemProperty $entryKey DisplayVersion '98.0.0'
    Test-That 'the update went through' ((Invoke-Program $setup '/S /UPDATE') -eq 0)
    Test-That 'the uninstaller is back and the version right' ((Test-Path "$folder\uninstall.exe") -and (Get-ItemProperty $entryKey).DisplayVersion -eq $CaseVersion)
    Test-That 'nothing went to the default folder' (-not (Test-Path $default))
}

# --- Another copy's registration

Invoke-Case 'uninstall of an old copy after Tonarius moved' {
    $old = "$installs\old"
    $new = "$installs\new"
    Install-To $old
    Install-To $new
    New-Item $runOnceKey -Force -ErrorAction SilentlyContinue | Out-Null
    Set-ItemProperty $runOnceKey 'tonarius' "`"$new\tonarius.exe`""
    $before = Get-Tree $new
    Invoke-Uninstall $old '/S'
    Test-That 'the old copy is gone' (-not (Test-Path "$old\tonarius.exe"))
    Test-That 'the new copy''s files are as they were' ((Get-Tree $new) -eq $before)
    Test-That 'Installed apps and the recorded folder name the new copy' ((Get-Entry) -eq "`"$new`"" -and (Get-Record) -eq $new)
    Test-That 'its RunOnce value stays' ([bool](Get-RunOnce))
    Invoke-Uninstall $new '/S'
    Test-That 'its own uninstall takes all of them' (-not (Get-Entry) -and -not (Test-Path $recordKey) -and -not (Get-RunOnce))
}

Invoke-Case 'a fresh setup, an update and an uninstall in the default folder' {
    $code = Invoke-Program $earlierSetup '/S'
    Test-That "the fresh setup went through, to the default folder (exit code $code)" ($code -eq 0 -and (Test-Path "$default\tonarius.exe") -and (Get-Entry) -eq "`"$default`"")
    Add-Data $default
    $code = Invoke-Program $setup '/S /UPDATE'
    Test-That "the update went through (exit code $code)" ($code -eq 0 -and (Get-Item "$default\tonarius.exe").VersionInfo.ProductVersion -eq $CaseVersion)
    Invoke-Uninstall $default
    Test-That 'the uninstall took Tonarius, its entry and its shortcut' (-not (Test-Path "$default\tonarius.exe") -and -not (Get-Entry) -and -not (Test-Path "$programs\Tonarius.lnk"))
    Test-That 'the data stays, and the record of where it is' ((Test-Path "$default\agents.jsonl") -and (Get-Record) -eq $default)
}

Invoke-Case 'an update with no Tonarius to update' {
    $told = Invoke-Told $setup '/S /UPDATE /R /ARGS --after 5'
    "  it said: $($told.Said)"
    Test-That 'it is refused, and says that no Tonarius is there' ($told.Code -eq 2 -and $told.Said.Contains('found no installed Tonarius'))
    Test-That 'it asks nobody to start one again' (-not $told.Said.Contains('again'))
    Test-That 'nothing was installed' (-not (Test-Path $default) -and -not (Get-Entry) -and -not (Test-Path $recordKey))
}

Invoke-Case 'its own registration, spelled another way' {
    $folder = "$installs\A Folder With A Long Name"
    $short = { (New-Object -ComObject Scripting.FileSystemObject).GetFolder($folder).ShortPath }
    foreach ($spelling in { $folder.ToUpperInvariant() }, { "$folder\" }, $short) {
        Install-To $folder
        $spelled = & $spelling
        Set-ItemProperty $entryKey InstallLocation "`"$spelled`""
        Set-Item $recordKey $spelled
        Invoke-Uninstall $folder '/S'
        Test-That "as $spelled" (-not (Get-Entry) -and -not (Test-Path $recordKey))
    }
}

# --- From an earlier version

Invoke-Case 'update from an earlier version, as its updater runs the setup' {
    $folder = "$installs\mine"
    Test-That 'the earlier setup installed' ((Invoke-Program $earlierSetup "/S /D=$folder") -eq 0)
    Add-Data $folder
    $before = Get-Tree "$folder\media"
    $log = Get-FileHash "$folder\agents.jsonl"
    $acl = (Get-Acl $folder).Sddl
    $code = Invoke-Program $setup '/P /UPDATE /R /ARGS --after 1'
    Test-That "the update went through (exit code $code)" ($code -eq 0)
    Test-That 'this version is there, in the same folder' ((Get-Item "$folder\tonarius.exe").VersionInfo.ProductVersion -eq $CaseVersion -and (Get-Entry) -eq "`"$folder`"" -and (Get-Record) -eq $folder)
    Test-That 'the data is as it was' ((Get-Tree "$folder\media") -eq $before -and (Get-FileHash "$folder\agents.jsonl").Hash -eq $log.Hash)
    Test-That 'the permissions are as they were' ((Get-Acl $folder).Sddl -eq $acl)
    $until = (Get-Date).AddSeconds(15)
    while ((Get-Calls) -notmatch '--after 1' -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 200 }
    Test-That 'Tonarius was started again with its arguments' ((Get-Calls) -match '--after 1')
}

Invoke-Case 'reinstall over the data an uninstalled earlier version kept' {
    $null = Invoke-Program $earlierSetup '/S'
    Add-Data $default
    Invoke-Uninstall $default
    Test-That 'the earlier uninstaller left the data alone' (-not (Test-Path "$default\tonarius.exe") -and (Test-Path "$default\agents.jsonl"))
    Test-That 'the setup went through' ((Invoke-Program $setup '/S') -eq 0 -and (Test-Path "$default\tonarius.exe") -and (Test-Path "$default\agents.jsonl"))
}

Reset-Machine
# For the refusals -Run tries with administrator rights.
Install-To "$Dir\elevated"
Add-Data "$Dir\elevated"
"$($script:failed) failed"
exit [int]($script:failed -gt 0)
