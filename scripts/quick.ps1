#Requires -Version 7.4
# One narrow run of the repo's checks on GitHub (.github/workflows/quick.yml)
# instead of on this PC: only the tests asked for, a type check, clippy, the
# window's pictures or the test build's exe. It runs HEAD, which has to be pushed (on
# a detached HEAD, by a branch origin has at its commit; or the branch -Ref names, as
# origin has it), waits, prints the end of a failed log and downloads what the run made into test-build/quick/. It is no gate:
# that is CI (ci-wait.ps1).
#
# -Push pushes HEAD itself, over what is there, to a branch no CI runs on:
# quick/ and the whole name, quick/slice/x for slice/x. quick/ is the scripts' own:
# the branch is taken away again when the run is over. The slice's own branch is pushed when the slice is
# done, and that push starts CI.
#
#   ./scripts/quick.ps1 windows-tests -Filter relay -Package tonarius -Push
#   ./scripts/quick.ps1 windows-tests -Filter a_flaky_one -Repeat 20
#   ./scripts/quick.ps1 linux-tests -Filter mcp::size
#   ./scripts/quick.ps1 windows-check -Package tonarius-window
#   ./scripts/quick.ps1 lint              clippy as CI runs it, Linux and Windows
#   ./scripts/quick.ps1 shots -Scenes core-down,settings
#   ./scripts/quick.ps1 test-build        GitHub's build of the test build's exe,
#                                         into test-build\tonarius-test.exe
#   ./scripts/quick.ps1 live-tests        GitHub's build of the live tests, into
#                                         test-build\live-tests; nothing runs there
#                                         (live-tests.ps1 -FromGitHub builds and runs)
#   ./scripts/quick.ps1 shots -Ref master -Scenes settings
#                                         another pushed branch: the pictures
#                                         of before a change
#
# -Filter and -Package are as windows-tests.ps1 and linux-check.ps1 take them.
# -Package is what makes a build short: -Filter only picks what runs. -Repeat
# (1 to 20) runs the built tests that many times over.
#
# Exit codes, as ci-wait.ps1 has them:
#   0  the run succeeded
#   1  the run did not succeed; its failed steps' logs are printed
#   2  -TimeoutMinutes passed first
#   3  it could not tell: the words, gh, git, or HEAD not pushed
# With -Push, 0 takes the check of pushed commits (pushed.yml) to have passed for
# HEAD too, and 1 is also one of the branch's that did not pass.
# The process ends with these under `pwsh -Command` too, whatever comes after
# the script there (lib.ps1 Set-HostExitCode).
#
# The branch run has to carry .github/workflows/quick.yml.
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position = 0)][string]$What,
    [string[]]$Filter = @(),
    [string[]]$Package = @(),
    [string[]]$Scenes = @(),
    [string]$Repeat = '1',
    # A branch of origin to run instead of HEAD.
    [string]$Ref,
    # Push HEAD to its quick/ branch first.
    [switch]$Push,
    # owner/name on GitHub; taken from the origin remote by default.
    [string]$Repo,
    [int]$TimeoutMinutes = 60,
    [int]$PollSeconds = 60,
    # How many lines of each failed step's log are shown (the last ones).
    [int]$LogLines = 60
)
. "$PSScriptRoot/lib.ps1"
. "$PSScriptRoot/quick-lib.ps1"

function Stop-Script([string]$Message) {
    Write-Host $Message -ForegroundColor Red
    Set-HostExitCode 3
    exit 3
}

if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { Stop-Script 'gh (the GitHub CLI) is not on PATH: https://cli.github.com, then `gh auth login`.' }
try { $words = Get-QuickWords $What $Filter $Package $Scenes $Repeat } catch { Stop-Script "$_" }
if (-not $Repo) {
    $origin = "$(git -C $RepoRoot remote get-url origin)".Trim()
    $Repo = Get-RepoFromUrl $origin
    if (-not $Repo) { Stop-Script "origin is not a GitHub URL ($origin): pass -Repo owner/name" }
}
$code = Invoke-Quick -Root $RepoRoot -Repo $Repo -Words $words -Ref $Ref -Push $Push.IsPresent -TimeoutMinutes $TimeoutMinutes -PollSeconds $PollSeconds -LogLines $LogLines
Set-HostExitCode $code
exit $code
