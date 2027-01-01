#Requires -Version 7.4
. "$PSScriptRoot/env-image-verify.ps1"

function Expect-Error([scriptblock]$Action, [string]$Message) {
    try { & $Action | Out-Null } catch {
        if ($_.Exception.Message -like "*$Message*") { return }
        throw
    }
    throw "Expected refusal: $Message"
}

if ((Get-EnvImageVersion 'env-v17') -ne 17 -or (Get-EnvImageVersion 'env-v4294967295') -ne [uint32]::MaxValue) {
    throw 'Valid image version parsed incorrectly'
}
foreach ($tag in @('env-v0', 'env-v01', 'Env-v2', 'env-v4294967296', 'env-v-3', "env-v2`n", 'xenv-v1', 'env-v1.2', 'v1')) {
    Expect-Error { Get-EnvImageVersion $tag } 'positive 32-bit'
}
$digest = 'sha256:' + 'a' * 64
$meta = @{
    'containerimage.digest' = $digest
    'containerimage.descriptor' = @{ digest = $digest; mediaType = $EnvImageMediaTypes[0] }
    'containerimage.config.digest' = 'sha256:' + 'b' * 64
}
$temp = New-TemporaryFile
try {
    $meta | ConvertTo-Json | Set-Content -LiteralPath $temp
    if ((Get-EnvImageDigest $temp) -cne $digest) { throw 'Extracted the wrong Buildx digest' }
    $meta['containerimage.descriptor'].mediaType = 'application/vnd.oci.image.index.v1+json'
    $meta | ConvertTo-Json | Set-Content -LiteralPath $temp
    Expect-Error { Get-EnvImageDigest $temp } 'single platform manifest'
    $meta['containerimage.digest'] = 'latest'
    $meta | ConvertTo-Json | Set-Content -LiteralPath $temp
    Expect-Error { Get-EnvImageDigest $temp } 'canonical SHA-256'
    $meta['containerimage.digest'] = $meta['containerimage.config.digest']
    $meta.Remove('containerimage.descriptor')
    $meta | ConvertTo-Json | Set-Content -LiteralPath $temp
    Expect-Error { Get-EnvImageDigest $temp } 'classic image store*enable the containerd image store*docs/releasing.md'
} finally { Remove-Item -LiteralPath $temp }

$statement = @{ predicateType = 'https://slsa.dev/provenance/v1'; subject = @(@{
    name = $EnvImageRepository; digest = @{ sha256 = $digest.Substring(7) }
}) }
Assert-EnvImageSubject $statement $digest
Expect-Error { Assert-EnvImageSubject $statement ('sha256:' + 'b' * 64) } 'wrong subject'
$statement.subject[0].name = 'ghcr.io/another/env-tonarius'
Expect-Error { Assert-EnvImageSubject $statement $digest } 'wrong subject'

# The attestation check, with a stand-in for gh and an invented image: what gh
# is asked to hold the proof to, and that the proof names that image.
$attested = @{ predicateType = 'https://slsa.dev/provenance/v1'; subject = @(@{
    name = 'ghcr.io/example/image'; digest = @{ sha256 = $digest.Substring(7) }
}) }
$answer = @{ code = 0; json = ConvertTo-Json -Depth 8 -InputObject @(@{ verificationResult = @{ statement = $attested } }) }
function gh {
    $answer.asked = $args -join ' '
    $global:LASTEXITCODE = $answer.code
    $answer.json
}
function Test-Attestation([string]$Repository = 'ghcr.io/example/image') {
    Assert-EnvImageAttestation $Repository 'example/image' 'example/image/.github/workflows/release.yml' `
        'refs/tags/v1.0.0' ('f' * 40) $digest
}
Test-Attestation
$held = "attestation verify oci://ghcr.io/example/image@$digest --repo example/image " +
    '--signer-workflow example/image/.github/workflows/release.yml --source-ref refs/tags/v1.0.0 ' +
    "--source-digest $('f' * 40) --deny-self-hosted-runners --format json"
if ($answer.asked -cne $held) { throw "gh was asked: $($answer.asked)" }
Expect-Error { Test-Attestation 'ghcr.io/example/other' } 'wrong subject'
$answer.json = '[]'
Expect-Error { Test-Attestation } 'No verified environment image provenance'
$answer.code = 1
Expect-Error { Test-Attestation } 'provenance verification failed'

$registryConfig = @{ os = 'linux'; architecture = 'amd64'; config = @{ Labels = @{} } }
function docker {
    $global:LASTEXITCODE = 0
    if ($args[-1] -ceq '{{json .Manifest}}') {
        return (@{ digest = $digest; mediaType = $EnvImageMediaTypes[0] } | ConvertTo-Json)
    }
    if ($args[-1] -ceq '{{json .Image}}') { return ($registryConfig | ConvertTo-Json -Depth 4) }
    throw 'Unexpected Docker operation'
}
function Assert-EnvImageAttestation { }
Expect-Error { Assert-EnvImageProvenance 'env-v1' ('f' * 40) $digest -RequireInstallerContract } 'installer contract 1'
$registryConfig.config.Labels['tonarius-installer-contract'] = '1'
foreach ($layout in $null, '2') {
    $registryConfig.config.Labels['tonarius-layout'] = $layout
    Expect-Error { Assert-EnvImageProvenance 'env-v1' ('f' * 40) $digest -RequireInstallerContract } 'layout 3'
}
$registryConfig.config.Labels['tonarius-layout'] = '3'
Assert-EnvImageProvenance 'env-v1' ('f' * 40) $digest -RequireInstallerContract

# Exercise publication itself with three out-of-order completions and the
# same compare-and-replace contract as the Contents API.
$channel = @{ Tag = 'env-v9'; Sha = 'a' * 40; Releases = @{}; History = [Collections.Generic.List[string]]::new() }
function gh {
    process {
        $global:LASTEXITCODE = 0
        if ($args[0] -ceq 'release' -and $args[1] -ceq 'create') {
            if ($channel.Releases.ContainsKey($args[2])) { throw 'A numbered release was overwritten' }
            $channel.Releases[$args[2]] = $args[3]
        } elseif ($args[0] -ceq 'api' -and $args[1] -clike '*?ref=environment-image-channel') {
            @{
                type = 'file'; size = 8; encoding = 'base64'; sha = $channel.Sha
                content = [Convert]::ToBase64String([Text.Encoding]::ASCII.GetBytes("$($channel.Tag)`n"))
            } | ConvertTo-Json
        } elseif ($args[0] -ceq 'api' -and $args[1] -ceq '--method' -and $args[2] -ceq 'PUT') {
            $update = $_ | ConvertFrom-Json
            if ($update.sha -cne $channel.Sha -or $update.branch -cne 'environment-image-channel') { throw 'Lost the channel compare-and-replace' }
            $next = [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String($update.content)).TrimEnd("`n")
            if (!$channel.Releases.ContainsKey($next)) { throw 'The pointer moved before its asset existed' }
            $channel.Tag = $next
            $channel.History.Add($next)
            $channel.Sha = ('0' * 39) + $channel.History.Count
        } else { throw 'Unexpected gh operation' }
    }
}
# The locator branch as docs/releasing.md makes it, by its own commands: one
# commit with no parent, which holds the one file with one LF.
. "$PSScriptRoot/lib.ps1"
$releasing = (Get-Content -LiteralPath "$PSScriptRoot/../docs/releasing.md" -Raw) -replace "`r`n", "`n"
$start = [regex]::Match($releasing, '(?ms)^3\. Make the locator branch.*?^   ```sh\n(.*?)^   ```$').Groups[1].Value -creplace '(?m)^   ', ''
if (!$start) { throw 'docs/releasing.md has no commands that make the locator branch' }
$work = Join-Path $RepoRoot "test-build/env-image-channel-$([guid]::NewGuid().ToString('n'))"
New-Item -ItemType Directory -Force $work | Out-Null
$gitConfig = $env:GIT_CONFIG_GLOBAL
Push-Location -LiteralPath $work
try {
    $env:GIT_CONFIG_GLOBAL = (New-Item -ItemType File 'gitconfig').FullName
    function G { git @args; if ($LASTEXITCODE) { throw "git $args failed" } }
    G init -q --template= --bare origin.git
    G init -q --template= -b master clone
    Set-Location -LiteralPath 'clone'
    G config user.name Fixture
    G config user.email fixture@example.invalid
    G remote add origin ../origin.git
    G commit -q --allow-empty -m 'Start'
    G push -q origin master
    & (Get-Sh) -ec (ConvertTo-BashScript $start) 2>&1 | Out-Null
    if ($LASTEXITCODE) { throw "the commands that make the locator branch failed ($LASTEXITCODE)" }
    G fetch -q origin
    $tip = 'refs/remotes/origin/environment-image-channel'
    if ("$(G rev-list --count $tip)" -cne '1') { throw 'the locator branch does not start with a commit of its own' }
    if ("$(G ls-tree -r --name-only $tip)" -cne 'env-image.txt') { throw 'the locator branch holds more than its file' }
    if ("$(G cat-file -s "${tip}:env-image.txt")" -cne '1' -or "$(G rev-parse "${tip}:env-image.txt")" -cne '8b137891791fe96927ad78e64b0aad7bded08bdc') {
        throw 'env-image.txt does not start as one LF'
    }
    git merge-base $tip HEAD | Out-Null
    if ($LASTEXITCODE -ne 1) { throw 'the locator branch shares history with master' }
} finally {
    Pop-Location
    $env:GIT_CONFIG_GLOBAL = $gitConfig
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
# And the first image, published from that empty pointer.
$channel.Tag = ''
& "$PSScriptRoot/env-image-publish.ps1" -Tag 'env-v1' -Asset './env-v1/environment-image.json' | Out-Null
if ($channel.Tag -cne 'env-v1') { throw 'The first image did not advance an empty channel' }
$channel.Tag = 'env-v9'
$channel.Releases.Clear()
$channel.History.Clear()

foreach ($tag in @('env-v11', 'env-v12', 'env-v10')) {
    & "$PSScriptRoot/env-image-publish.ps1" -Tag $tag -Asset "./$tag/environment-image.json" | Out-Null
}
if ($channel.Tag -cne 'env-v12' -or ($channel.History -join ',') -cne 'env-v11,env-v12' -or
    $channel.Releases.Count -ne 3 -or $channel.Releases['env-v10'] -cne './env-v10/environment-image.json') {
    throw 'Out-of-order completion lost an immutable asset or regressed the channel'
}
$workflow = Get-Content "$PSScriptRoot/../.github/workflows/env-image.yml" -Raw
if ($workflow -cnotmatch 'group: environment-image-channel\r?\n\s+queue: max') { throw 'Publisher drops pending runs' }
if ($workflow -cnotmatch '(?s)\n  sign:.*?\n\s+ref: \$\{\{ needs\.verify\.outputs\.commit \}\}\s*\n') {
    throw 'The signer does not check out the exact reviewed commit'
}
$command = Get-EnvImageReleaseArgs 'env-v11' './environment-image.json'
$updater = Get-Content "$PSScriptRoot/../src-tauri/updater.json" -Raw
if ('--latest=false' -cnotin $command -or '--prerelease' -cnotin $command -or '--latest' -cin $command -or
    $updater -cnotmatch '/releases/latest/download/latest\.json') {
    throw 'An environment image release could interfere with the app-latest channel'
}
'Environment image release script tests passed'
