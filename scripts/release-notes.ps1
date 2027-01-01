#Requires -Version 7.4
# The release's text on GitHub for the version in the version files, made from
# CHANGELOG.md (New-ReleaseNotes in release-lib.ps1) and written to a file for
# `gh release create --notes-file`: the intro of the version's section; the
# intros of every CHANGELOG version newer than the latest published release,
# so a version tagged but never published has its changes told here; the
# compare link, the CHANGELOG's, and one to docs/releasing.md for verifying the
# files. An intro that is missing or over its limits is refused, naming them.
#
#   ./scripts/release-notes.ps1 -Previous v1.2.2 -Out <file>
#       as the release workflow runs it, with the latest published release its
#       verify job found ('' for none); also how to render against an older
#       baseline on purpose, which New-ReleaseNotes otherwise refuses
#   ./scripts/release-notes.ps1 -Repo owner/name -Out <file>
#       the latest published release asked of GitHub through gh (GH_TOKEN, or
#       gh's own login)
param(
    [Parameter(Mandatory)][string]$Out,
    [string]$Repo,
    [AllowEmptyString()][string]$Previous
)
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/release-lib.ps1"

if ($PSBoundParameters.ContainsKey('Repo') -eq $PSBoundParameters.ContainsKey('Previous')) {
    throw 'name the previous release one way: -Repo owner/name (asked of GitHub) or -Previous <tag>'
}
$version = Get-ReleaseVersion
if ($Repo) { $Previous = Get-LatestReleaseTag $Repo }

$notes = New-ReleaseNotes -Version $version -Previous $Previous
$Out = [IO.Path]::GetFullPath($Out, (Get-Location).Path)
[IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Out)) | Out-Null
[IO.File]::WriteAllText($Out, $notes, [Text.UTF8Encoding]::new($false))
Write-Host "release notes for v$version, since $(if ($Previous) { $Previous } else { 'no published release' }) -> $Out"
