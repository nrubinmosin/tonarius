#Requires -Version 7.4
# Which tags Remove-StaleBuildImages takes, on a made-up Docker.
. "$PSScriptRoot/lib.ps1"

$now = [datetime]::UtcNow
$old = $now.AddDays(-8).ToString('o')
$tagged = [ordered]@{
    'tonarius-linuxcheck:aaaaaaaaaaaa'         = $old                              # goes
    'tonarius-winbuild:bbbbbbbbbbbb'           = $old                              # goes
    'tonarius-linuxcheck:cccccccccccc'         = $old                              # kept: the one just built
    'tonarius-linuxcheck:dddddddddddd'         = $now.AddDays(-6).ToString('o')    # used this week
    'tonarius-fuzz:eeeeeeeeeeee'               = '0001-01-01T00:00:00Z'            # never tagged here
    'tonarius-linux-core-runtime:ffffffffffff' = $old                              # held by a container
    'tonarius-linuxcheck:latest'               = $old                              # no hash tag
    'tonarius-other:aaaaaaaaaaaa'              = $old                              # not one of ours
    'example-tonarius-fuzz:aaaaaaaaaaaa'       = $old
    'ghcr.io/example/tonarius-fuzz:aaaaaaaaaaaa' = $old
}
$removed = [Collections.Generic.List[string]]::new()
function docker {
    $global:LASTEXITCODE = 0
    switch ("$($args[0]) $($args[1])") {
        'image ls' { return $tagged.Keys }
        'image inspect' { return ConvertTo-Json $tagged[$args[-1]] }
        'image rm' {
            if ($args.Count -ne 3) { throw "Expected a plain remove, no -f: $args" }
            if ($args[2] -like 'tonarius-linux-core-runtime:*') { $global:LASTEXITCODE = 1 } else { $removed.Add($args[2]) }
            return
        }
        default { throw "Unexpected docker call: $args" }
    }
}

Remove-StaleBuildImages 'tonarius-linuxcheck:cccccccccccc' 6>$null
$expected = 'tonarius-linuxcheck:aaaaaaaaaaaa tonarius-winbuild:bbbbbbbbbbbb'
if ("$removed" -cne $expected) { throw "Expected to remove $expected, removed: $removed" }

# An image Build-Image is given and the list lacks would keep every old tag.
$named = @(Select-String -Path "$PSScriptRoot/*.ps1" -Pattern 'Build-Image (tonarius-[a-z-]+) ' |
        ForEach-Object { $_.Matches[0].Groups[1].Value } | Sort-Object -Unique)
$unlisted = @($named | Where-Object { $_ -cnotin $TonariusBuildImages })
if (-not $named -or $unlisted) { throw "Not in `$TonariusBuildImages: $unlisted (of $named)" }
Write-Output 'stale build image tests passed'
