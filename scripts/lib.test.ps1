#Requires -Version 7.4
# Tests for what lib.ps1 does with processes: a script's exit code under
# `pwsh -Command`, a test executable that hangs, and an app started apart from
# its caller. A pwsh of its own stands for each program.
# Run: pwsh scripts/lib.test.ps1 (the gate runs it with the scripts group)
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
    if ($Actual -cne $Expected) { throw "expected '$Expected', got '$Actual'" }
}

$pwsh = [Environment]::ProcessPath
$scratch = New-Item -ItemType Directory -Force (Join-Path $RepoRoot "test-build/lib-$([guid]::NewGuid().ToString('n'))")
Push-Location -LiteralPath $scratch.FullName
try {
    Check 'a command line is told from a script and a session' {
        foreach ($line in '-Command', '-c', '-NoProfile -NonInteractive -EncodedCommand', '-ec', '-ExecutionPolicy Bypass -c', '/c') {
            Assert-Equal (Test-CommandHost (@('pwsh') + -split $line)) $true
        }
        foreach ($line in '', '-NoProfile', '-File x.ps1 -c', 'x.ps1 -c', '-NoExit -Command', '-ex Bypass') {
            Assert-Equal (Test-CommandHost (@('pwsh') + -split $line)) $false
        }
    }

    Check 'quick.ps1 ends with its own code under pwsh -Command, a redirection or more after it' {
        $quick = Join-Path $PSScriptRoot 'quick.ps1'
        foreach ($command in "& { & '$quick' nothing } *> out.txt", "& '$quick' nothing > out.txt; Get-Content out.txt") {
            & $pwsh -NoProfile -Command $command *> $null
            Assert-Equal $LASTEXITCODE 3
        }
    }

    Check 'a script refuses a switch it does not know, before it does anything' {
        # Without [CmdletBinding()], or a [Parameter()], which does the same, it
        # would be dropped without a word, and the rest done.
        $swallows = foreach ($file in Get-ChildItem -LiteralPath $PSScriptRoot -Filter *.ps1) {
            $block = [Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$null, [ref]$null).ParamBlock
            # These two take none, and start a container.
            if (-not $block -and $file.Name -cnotin 'fmt.ps1', 'docker-proxy-build-test.ps1') { continue }
            $says = @($block.Attributes.TypeName.Name) + @($block.Parameters.Attributes.TypeName.Name)
            if (-not ($says -ceq 'CmdletBinding' -or $says -ceq 'Parameter')) { $file.Name }
        }
        Assert-Equal ($swallows -join ', ') ''

        # A copy, beside a lib.ps1 that only says it was reached: nothing here can build.
        $alone = (New-Item -ItemType Directory 'alone').FullName
        $script = Join-Path $alone 'test-build.ps1'
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'test-build.ps1') -Destination $script
        Set-Content -LiteralPath (Join-Path $alone 'lib.ps1') -Value "throw 'reached lib.ps1'"
        $said = & $pwsh -NoProfile -File $script -Run -AskForClis 2>&1 | Out-String
        if ($said -notmatch 'reached lib.ps1') { throw "a switch it has: $said" }
        $said = & $pwsh -NoProfile -File $script -Run -AskForCli5 2>&1 | Out-String
        if ($LASTEXITCODE -eq 0 -or $said -match 'reached' -or $said -notmatch 'AskForCli5') { throw "exit ${LASTEXITCODE}: $said" }
    }

    Check 'sh is found under strict mode: on PATH, else the one of the git there, else it says what is missing' {
        $was = $env:PATH
        $try = {
            param([string]$Path)
            Set-StrictMode -Version Latest
            $env:PATH = $Path
            try { Get-Sh } catch { "$_" } finally { $env:PATH = $was }
        }
        $there = New-Item -ItemType Directory 'has-sh'
        $sh = Join-Path $there.FullName ($IsWindows ? 'sh.exe' : 'sh')
        Set-Content -LiteralPath $sh -Value ''
        if (-not $IsWindows) { chmod +x $sh }
        Assert-Equal (& $try $there.FullName) $sh
        $none = (New-Item -ItemType Directory 'no-sh').FullName
        if (-not $IsWindows) {
            Assert-Equal (& $try $none) 'the shell script tests need sh, and there is none on PATH'
            return
        }
        Assert-Equal (& $try $none) 'the shell script tests need sh, which Git for Windows has: neither sh nor git is on PATH'
        # The git's own folder without its Unix tools, as its installer leaves PATH.
        $root = [IO.Path]::GetFullPath((Join-Path (git --exec-path) '../../..'))
        $found = & $try (Join-Path $root 'cmd')
        Assert-Equal $found (Join-Path $root 'bin\sh.exe')
        Assert-Equal (& $found -c 'echo it runs') 'it runs'
        Set-Content -LiteralPath (Join-Path $none 'git.cmd') -Value "@echo $none\a\b\c"
        Assert-Equal (& $try $none) "the shell script tests need sh: none is on PATH, and the git there has none at $none\bin\sh.exe (Git for Windows does)"
    }

    Check 'a test executable passes its lines and exit code on' {
        $ended = @{}
        $lines = @(Invoke-Watched $pwsh @('-NoProfile', '-Command', "'out'; [Console]::Error.WriteLine('err'); exit 7") 60 $ended)
        Assert-Equal (($lines | Sort-Object) -join ',') 'err,out'
        Assert-Equal $ended.ExitCode 7
        Assert-Equal $ended.Hung $false
    }

    Check 'a test executable that hangs is stopped, and the test that did not end is named' {
        $said = "'test a::ends has been running for over 60 seconds'; 'test a::ends ... ok'; " +
            "'test a::stuck has been running for over 60 seconds'; Start-Sleep 120"
        $ended = @{}
        $lines = @(Invoke-Watched $pwsh @('-NoProfile', '-Command', $said) 15 $ended)
        Assert-Equal $ended.Hung $true
        Assert-Equal (@(Get-HungLines 'x.exe' $lines 15) -join '|') 'HUNG: a::stuck did not end (x.exe, stopped after 15 s)'
        Assert-Equal (@(Get-HungLines 'x.exe' @('test b ... ok') 15) -join '|') 'HUNG: x.exe was stopped after 15 s, with no test named as running long (1 had reported)'
    }

    Check 'a build that GitHub did not make fails with 1, whatever quick.ps1 exited with' {
        # As quick.ps1 leaves it under `pwsh -Command`.
        $quick = Join-Path (Get-Location) 'quick.ps1'
        Set-Content -LiteralPath $quick -Value @"
param([string]`$What, [switch]`$Push)
. '$PSScriptRoot/lib.ps1'
"`$What `$Push"
Set-HostExitCode ([int]`$env:QUICK_CODE)
exit [int]`$env:QUICK_CODE
"@
        $caller = Join-Path (Get-Location) 'caller.ps1'
        Set-Content -LiteralPath $caller -Value @"
`$ErrorActionPreference = 'Stop'
. '$PSScriptRoot/lib.ps1'
Get-GitHubBuild 'live-tests' `$true '$quick'
'goes on'
"@
        try {
            foreach ($how in @('-File', $caller), @('-Command', "& '$caller'"), @('-Command', "& { & '$caller' }")) {
                $env:QUICK_CODE = 2
                $said = "$(& $pwsh -NoProfile @how 2>&1)"
                Assert-Equal $LASTEXITCODE 1
                if ($said -notlike 'live-tests True*quick.ps1 exit 2*' -or $said -like '*goes on*') { throw "$how said $said" }
                $env:QUICK_CODE = 4
                $said = "$(& $pwsh -NoProfile @how 2>&1)"
                Assert-Equal $LASTEXITCODE 1
                # A few words: a narrow console wraps the message.
                if ($said -notlike '*GitHub built HEAD*' -or $said -like '*goes on*') { throw "$how said $said" }
                $env:QUICK_CODE = 0
                $said = "$(& $pwsh -NoProfile @how 2>&1)"
                Assert-Equal $LASTEXITCODE 0
                Assert-Equal $said 'live-tests True goes on'
            }
        } finally { $env:QUICK_CODE = $null }
    }

    if ($IsWindows) {
        Check 'an app started detached holds none of the output of its caller' {
            $app = 'Start-Sleep 90'
            $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($app))
            $start = ". '$(Join-Path $PSScriptRoot 'lib.ps1')'; Start-Detached '$pwsh' '$PSScriptRoot' @('-NoProfile', '-EncodedCommand', '$encoded')"
            $timer = [Diagnostics.Stopwatch]::StartNew()
            # Reading the pipe ends only when no process holds it.
            $id = [int](& $pwsh -NoProfile -Command $start | Select-Object -Last 1)
            try {
                if ($timer.Elapsed.TotalSeconds -ge 60) { throw "the caller was held for $($timer.Elapsed.TotalSeconds) s" }
                if (-not (Get-Process -Id $id -ErrorAction SilentlyContinue)) { throw "the app $id is not running" }
            } finally {
                Stop-Process -Id $id -Force -ErrorAction SilentlyContinue
                Wait-Process -Id $id -Timeout 30 -ErrorAction SilentlyContinue
            }
        }
    }
} finally {
    Pop-Location
    Remove-Item -LiteralPath $scratch.FullName -Recurse -Force -ErrorAction SilentlyContinue
}

if ($failures) { Write-Host "$failures failed" -ForegroundColor Red; exit 1 }
Write-Host 'all passed'
