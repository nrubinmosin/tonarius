#!/bin/sh
# The pr-message check of pr.yml: a pull request's title, with the " (#N)"
# GitHub appends, and its description, checked as one commit message. Both are
# read from GitHub as the check runs, not taken from the event that started it:
# a push and a new title made together start two runs, in no sure order, and the
# newest result has to be about the text the pull request has now.
#
# Needs GITHUB_REPOSITORY, PR_NUMBER and, for gh, GH_TOKEN with
# pull-requests: read, which a fork's run gets too. The text is data: it goes
# from gh into a file and never into a script's source. Exits as
# check-commit-msg.sh does, and 2 when the pull request cannot be read.

LC_ALL=C
export LC_ALL

die() {
    echo "check-pr-message: $1" >&2
    exit 2
}

check=$(cd "$(dirname "$0")" && pwd)/check-commit-msg.sh
work=$(mktemp -d) || die 'no temporary folder'
trap 'rm -rf "$work"' EXIT

# One read, so that the title and the description are of one moment. The title
# is one line, and the description follows it.
gh api "repos/$GITHUB_REPOSITORY/pulls/$PR_NUMBER" --jq '.title, (.body // "")' >"$work/read" ||
    die 'the pull request could not be read'
sed 's/\r$//' "$work/read" >"$work/text" || die 'the pull request could not be read'
title=$(sed -n 1p "$work/text")
[ -n "$title" ] || die 'the pull request came with no title'
{
    printf '%s (#%s)\n\n' "$title" "$PR_NUMBER"
    sed 1d "$work/text"
} >"$work/message"

# The log repeats the text, and anyone may have written it: the runner takes no
# line of it for a command of its own until the token comes back.
token=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
[ -n "$token" ] || die 'no token to quote the text with'
echo "::stop-commands::$token"
printf 'Checked, as the pull request has it now: %s (#%s)\n' "$title" "$PR_NUMBER"
sh "$check" --message "$work/message" 2>&1
code=$?
echo "::$token::"
exit "$code"
