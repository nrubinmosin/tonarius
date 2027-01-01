#Requires -Version 7.4
# Prepares a release; GitHub Actions builds, signs and drafts it from the tag
# (.github/workflows/release.yml, docs/releasing.md). The version is written in
# src-tauri/Cargo.toml and Cargo.lock (release-lib.ps1 $ReleaseVersionFiles).
#
#   ./scripts/release.ps1 -Bump 1.2.3       bump the version and collect changelog fragments
#   ./scripts/release.ps1                   check the pushed HEAD and tag it v<version>
#   ./scripts/release.ps1 -DryRun           check everything, tag nothing
#
# The release's text is the intro of the version's section of CHANGELOG.md
# (release-lib.ps1 New-ReleaseNotes), so the tag is refused while that intro is
# missing or over its limits (Assert-ReleaseIntro), and so is a -Bump that
# collects late fragments under one over them. The tag is made here and pushed
# by hand, with the command the script prints: the push is what starts the
# workflow.
#
# -Local builds, signs and publishes from this machine instead, for when the
# workflow cannot (without its signing secrets, say): it builds the installer
# here, signs it apart from the build as the workflow does
# (release-sign.ps1), writes latest.json and uploads a published release with
# gh, its text from CHANGELOG.md too. It has no SBOMs and no attestations: its
# licenses zip holds the Linux core's notices alone.
#
#   ./scripts/release.ps1 -Local                release the current version
#   ./scripts/release.ps1 -Local -DryRun        build, sign and compose, upload nothing
#   ./scripts/release.ps1 -Local -SkipBuild     sign and upload what the last build of this
#                                               commit left behind, e.g. after a failed upload
#
# -Local signs with the updater's private key: -UpdaterKey, or TONARIUS_UPDATER_KEY,
# names it. The build never sees it, nor this checkout: it builds an export of
# the commit, and nothing it made is run here. Only release-sign.ps1 reads the
# key, signing here with the OpenSSL Git for Windows carries and the release
# scripts, nothing else, and checking what it signed with OpenSSL. A -Local
# build starts from a cold target folder.
# -TrustedPubkey (or TONARIUS_UPDATER_TRUSTED_PUBKEY) is for a key rotation's
# bridge release: the old public key the signature is checked against
# (release-sign.ps1, docs/releasing.md).
[CmdletBinding(DefaultParameterSetName = 'Tag')]
param(
    [Parameter(ParameterSetName = 'Bump', Mandatory)][string]$Bump,
    [Parameter(ParameterSetName = 'Local', Mandatory)][switch]$Local,
    [Parameter(ParameterSetName = 'Tag')][Parameter(ParameterSetName = 'Local')][switch]$DryRun,
    [Parameter(ParameterSetName = 'Local')][string]$UpdaterKey = $env:TONARIUS_UPDATER_KEY,
    [Parameter(ParameterSetName = 'Local')][string]$LinuxCoreKey,
    [Parameter(ParameterSetName = 'Local')][string]$TrustedPubkey = $env:TONARIUS_UPDATER_TRUSTED_PUBKEY,
    [Parameter(ParameterSetName = 'Local')][switch]$SkipBuild
)
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/release-lib.ps1"

# A release has to be reproducible from a commit, and the build stamp baked into
# the binary is only meaningful if the tree it was built from is the tree that
# was pushed; the workflow, besides, only releases a commit master has and CI
# has passed. Each answer is read only once its command has succeeded: a git
# that fails prints nothing on stdout, which would read as all clear.
# origin/master is fetched first, so HEAD is held to what origin has now.
# Returns the commit checked: what is built, and what the tag names, is that
# one, wherever HEAD or master go meanwhile.
function Assert-Pushed {
    $changes = git status --porcelain
    if ($LASTEXITCODE) { throw "git status failed (exit $LASTEXITCODE)" }
    if ($changes) { throw 'Working tree is dirty — commit before releasing.' }
    Invoke-Checked 'git fetch origin master' { git fetch --quiet --no-tags origin '+refs/heads/master:refs/remotes/origin/master' } | Out-Null
    $commit = git rev-parse --verify HEAD
    if ($LASTEXITCODE) { throw "git rev-parse failed (exit $LASTEXITCODE)" }
    $ahead = git rev-list --count "origin/master..$commit"
    if ($LASTEXITCODE) { throw "comparing HEAD with origin/master failed (exit $LASTEXITCODE)" }
    if ([int]$ahead) { throw 'HEAD is ahead of origin/master — merge it through a pull request, then release from master as merged.' }
    $behind = git rev-list --count "$commit..origin/master"
    if ($LASTEXITCODE) { throw "comparing HEAD with origin/master failed (exit $LASTEXITCODE)" }
    if ([int]$behind) { Write-Warning "HEAD is $behind commit(s) behind origin/master; the release is of HEAD, $commit." }
    $commit
}

# The object the tag names on origin, or nothing where origin has no such tag.
# ls-remote prints nothing for a missing one, so its exit code is read first.
function Get-OriginTag([string]$Tag) {
    $remote = git ls-remote --tags origin "refs/tags/$Tag"
    if ($LASTEXITCODE) { throw "git ls-remote origin failed (exit $LASTEXITCODE)" }
    if ($remote) { ("$(@($remote)[0])" -split '\s')[0] }
}

# Throws unless the tag is free, here and on origin: a release takes a tag
# that is there as it is, whatever commit it names.
function Assert-TagFree([string]$Tag) {
    git rev-parse --quiet --verify "refs/tags/$Tag" | Out-Null
    if (-not $LASTEXITCODE) { throw "$Tag already exists here — bump the version, or delete the stale tag." }
    if (Get-OriginTag $Tag) { throw "$Tag already exists on origin — bump the version, or delete the stale tag." }
}

# GitHub makes a release's tag on a commit whose workflow files the default
# branch does not have, or has otherwise, only for a token that may change
# workflows, and answers 404 to any other ("Create a release" in its REST
# docs): asked here, before the build. A classic or OAuth token's scopes come
# with every answer; a fine-grained one's permissions do not, so that is said.
function Assert-MayTag([string]$Commit) {
    $differ = git diff --no-renames --name-only --diff-filter=AMT origin/master $Commit -- .github/workflows
    if ($LASTEXITCODE) { throw "comparing the workflow files with origin/master failed (exit $LASTEXITCODE)" }
    if (-not $differ) { return }
    $why = "HEAD's workflow files are not origin/master's ($($differ -join ', ')), and GitHub makes a tag there only for a token that may change workflows"
    $answer = gh api --include rate_limit
    if ($LASTEXITCODE) { throw "asking GitHub for the token's scopes failed (exit $LASTEXITCODE)" }
    $scopes = $answer | Where-Object { $_ -match '^x-oauth-scopes:' } | Select-Object -First 1
    if (-not $scopes) {
        Write-Warning "$why. This one does not say; a fine-grained token needs the Workflows permission (write)."
    } elseif (($scopes -replace '^[^:]*:').Split(',').Trim() -cnotcontains 'workflow') {
        throw "$why. Run 'gh auth refresh --scopes workflow', or release from master as it is now."
    }
}

# Every path below, and the repo gh and git work on, is the checkout's.
Push-Location $RepoRoot
try {
    if ($PSCmdlet.ParameterSetName -eq 'Bump') {
        $fragments = @(Get-ChangeFragments)
        $changelog = New-ReleaseChangelog $Bump $fragments
        Set-ReleaseVersion $Bump
        [IO.File]::WriteAllText((Join-Path $RepoRoot 'CHANGELOG.md'), $changelog)
        foreach ($fragment in $fragments) { Remove-Item -LiteralPath $fragment.Path }
        Write-Host "Bumped to $Bump and collected $($fragments.Count) changelog fragment(s)." -ForegroundColor Green
        Write-Host "Next: write or update the version's intro in CHANGELOG.md by hand, before its first ### heading: one short line for each change a user notices, and an `"After updating`" line where something is to be done."
        Write-Host "It is the release's whole text: at most $ReleaseIntroLines lines, $ReleaseIntroLineLength characters a line, $ReleaseIntroLength in all. ./scripts/release-notes.ps1 checks and renders it."
        Write-Host "Commit as `"Tonarius $Bump`" on a versioned release branch and merge it into master through a pull request."
        Write-Host 'Once it is merged, release from master as merged:'
        Write-Host '  git switch master; git pull --ff-only; ./scripts/release.ps1'
        return
    }

    $version = Get-ReleaseVersion
    if (Get-ChangeFragmentFiles) {
        throw "Uncollected changelog fragments remain in changes/. Run ./scripts/release.ps1 -Bump $version to collect them into this release, then merge the update into master before releasing."
    }
    $tag = "v$version"
    $commit = Assert-Pushed
    # The notes as the release will carry them, rendered now so an intro that
    # is missing or too long, this version's or one of an unpublished version
    # before it, stops the release before anything is built or tagged.
    $changelog = Get-ChangelogSection $version
    $notes = New-ReleaseNotes -Version $version -Previous (Get-LatestReleaseTag)

    if ($Local) {
        # gh has one exit code for every failure; only its "release not found"
        # means the tag is free. Anything else (auth, network) stops the release here.
        $view = gh release view $tag 2>&1 | ForEach-Object { "$_" }
        if (-not $LASTEXITCODE) { throw "$tag already exists — bump the version." }
        if (-not ($view -match 'release not found')) {
            throw "gh release view $tag failed (exit $LASTEXITCODE): $($view -join ' ')"
        }
        Assert-TagFree $tag
        Assert-MayTag $commit

        # Before the build, which takes a while, rather than after it.
        if (-not $UpdaterKey -or -not (Test-Path -LiteralPath $UpdaterKey -PathType Leaf)) {
            throw "-Local signs with the updater's private key: pass -UpdaterKey <path> or set TONARIUS_UPDATER_KEY (now '$UpdaterKey')"
        }

        Write-Host "Releasing $tag from this machine" -ForegroundColor Cyan
        # The build runs every dependency's build code, as root, in a tree it
        # can write; so it builds an export of the commit, never this checkout,
        # whose scripts sign with the key afterwards. Which commit an export
        # holds is written beside it, from here, for -SkipBuild to check.
        $source = Join-Path $RepoRoot 'src-tauri/target/release-source'
        $linuxCoreDir = Get-LocalLinuxCoreStage $source
        # Host-only output, never a build mount. A builder can leave anything
        # at the notices name under $linuxCoreDir, so do not write there.
        $linuxNoticesDir = Join-Path $RepoRoot 'src-tauri/target/release-linux-notices'
        Assert-PlainReleasePath $source -AllowMissing
        Assert-PlainReleasePath $linuxCoreDir -AllowMissing
        Assert-PlainReleasePath $linuxNoticesDir -AllowMissing
        $sourceCommit = "$source.commit"
        if ($SkipBuild) {
            $built = if (Test-Path -LiteralPath $sourceCommit) { (Get-Content -LiteralPath $sourceCommit -Raw).Trim() }
            if ($built -cne $commit) { throw "the last -Local build is of '$built', not of HEAD $commit; build it again" }
        } else {
            Remove-Item -LiteralPath $sourceCommit -ErrorAction SilentlyContinue
            Remove-BuiltTree $source
            Remove-BuiltTree $linuxCoreDir
            New-Item -ItemType Directory $linuxCoreDir | Out-Null
            Export-ReleaseSource $commit $source
            # The Linux build and notices read the clean export. Its output
            # is outside that tree and is never mounted into the Windows build.
            & "$PSScriptRoot/build-linux-core.ps1" -Source $source -Out $linuxCoreDir
            & "$PSScriptRoot/third-party-notices.ps1" -LinuxCore -Source $source -Out (Join-Path $linuxNoticesDir (Get-LinuxCoreNoticesName $version))
            # build-windows.ps1 checks its own native commands: a failed build would
            # otherwise go on to upload whatever the previous build left behind.
            & "$PSScriptRoot/build-windows.ps1" -Installer -Source $source
            Set-Content -LiteralPath $sourceCommit $commit -NoNewline
        }
        # Windows still updates only through setup.exe. The bare Linux exe
        # belongs in the Docker environment and is signed for that purpose.
        $bundle = Join-Path $RepoRoot 'src-tauri/target/release-bundle'
        Assert-PlainReleasePath $bundle -AllowMissing
        Remove-Item -LiteralPath $bundle -Recurse -Force -ErrorAction SilentlyContinue
        & "$PSScriptRoot/release-bundle.ps1" -Out $bundle -Notes $changelog.Intro -Source $source -LinuxCoreDir $linuxCoreDir
        & "$PSScriptRoot/release-sign.ps1" -Dir $bundle -Version $version -UpdaterKey $UpdaterKey -TrustedPubkey $TrustedPubkey -LinuxCoreKey $LinuxCoreKey
        # The updaters take the installer's signature from latest.json.
        Assert-ManifestSignature $bundle $version
        Remove-Item -LiteralPath (Join-Path $bundle "$(Get-SetupName $version).sig")
        Add-LocalLicenses $linuxNoticesDir $bundle $version
        $odd = Compare-Object @((Get-BundleState $bundle).Keys) @(Get-ReleaseAssetNames $version) -CaseSensitive
        if ($odd) { throw "the bundle does not hold exactly what a release publishes: $($odd.InputObject -join ', ')" }
        # Beside the bundle, not in it: everything in the bundle is uploaded.
        $notesFile = Join-Path $RepoRoot 'src-tauri/target/release-notes.md'
        [IO.File]::WriteAllText($notesFile, $notes, [Text.UTF8Encoding]::new($false))

        if ($DryRun) {
            Write-Host "Dry run: nothing uploaded; the notes are in $notesFile." -ForegroundColor Yellow
            return
        }

        $assets = (Get-ChildItem -LiteralPath $bundle -File).FullName
        # GitHub makes the tag, at the commit built. Free is asked again, as
        # the build took a while and a tag there by now would be taken as is.
        Assert-TagFree $tag
        gh release create $tag @assets --title "Tonarius $version" --notes-file $notesFile --target $commit
        # gh can time out on the TLS handshake and create nothing, which is not
        # to be said to be released.
        if ($LASTEXITCODE) {
            throw "gh release create failed (exit $LASTEXITCODE). If 'gh release view $tag' finds nothing, rerun with -SkipBuild; if the release is there with assets missing, finish it with 'gh release upload $tag'."
        }
        $unread = 'origin has no such tag'
        $tagged = try { Get-OriginTag $tag } catch { $unread = "$_" }
        if (-not $tagged) {
            throw "$tag is released, with every asset, but its tag could not be read back ($unread). Do not release again: see that 'git ls-remote origin refs/tags/$tag' names $commit, which was built."
        }
        if ($tagged -cne $commit) {
            throw "$tag is released, but the tag on origin names $tagged, not $commit, which was built. Take the release down with its tag ('gh release delete $tag --cleanup-tag') and find out why before releasing again."
        }
        Write-Host "Released $tag" -ForegroundColor Green
        return
    }

    Assert-TagFree $tag

    # Annotated for its tagger and date; the notes are the CHANGELOG's.
    $message = "Tonarius $version"
    $head = git rev-parse --short $commit
    if ($LASTEXITCODE) { throw "git rev-parse failed (exit $LASTEXITCODE)" }
    if ($DryRun) {
        Write-Host "Dry run: $tag would tag $head; the release notes open with: $($changelog.Intro)" -ForegroundColor Yellow
        return
    }
    Invoke-Checked 'git tag' { git tag --annotate $tag --message $message $commit }
    Write-Host "Tagged $head as $tag. Push the tag to start the release workflow:" -ForegroundColor Green
    Write-Host "  git push origin $tag"
} finally {
    Pop-Location
}
