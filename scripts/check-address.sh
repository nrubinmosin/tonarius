#!/bin/sh
# Keeps an email address nobody meant to publish out of the history: a commit
# names its author's and its committer's, an annotated tag its tagger's, and
# what is pushed once is public for good (CONTRIBUTING.md, "Your address on a
# commit"). Shared by the git hooks and CI.
#
#   check-address.sh --commit          what the commit being made will carry
#   check-address.sh --tag OBJECT      an annotated tag's
#   check-address.sh --range REVS...   the commits rev-list REVS selects
# Before the mode:
#   --no-local            pass over `git config tonarius.address`, as CI does: for
#                         a look before something is published for the first time
#   --github OWNER/NAME   ask GitHub (gh, GH_TOKEN) whose a refused commit is:
#                         one by another account than the repository's owner
#                         passes, as a contributor's own address is theirs
#   --merged              for master: a commit a merge brought in also passes
#                         when no account goes by its address, as its pull
#                         request was checked before. Not one on the first-parent
#                         line of REVS, which the merges themselves made
#
# GitHub makes the commits of that line. The author of a merge commit is the one
# who merged, and of a squash the one who opened the pull request: to them alone
# GitHub shows the choice of the address, one of their account
# (https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/incorporating-changes-from-a-pull-request/merging-a-pull-request).
# The committer of both is GitHub <noreply@github.com>; its pages do not say so,
# the commits it makes do. So GitHub names the account of an outside
# contributor's squash, which passes, and one it names nobody for is a fault.
#
# What passes is the project's public address, whose digest is below and nowhere
# else, and GitHub's noreply ones. On a person's own machine `git config
# tonarius.address` adds an address they want public; it may be given more than
# once. An identity that can be read in two ways, with a tab, a space or a second
# "<" in its address, passes nowhere, whosever it is.
#
# A refusal shows the address on a person's own machine only, never in CI, whose
# logs are public.
#
# Exits 0 when every address may be public, 1 when one may not, 2 when it could
# not check.
#
# Plain sh, git and awk, so it runs the same from Git for Windows' sh.

LC_ALL=C
export LC_ALL
# A reader that is gone (| head) must not end the check before its verdict: git
# for Windows takes a hook killed that way for one that passed.
trap '' PIPE
# An address is no pattern of file names.
set -f

# Its digest (printf %s ADDRESS | git hash-object --stdin, in lower case): the
# check for private names lets the address itself into no file.
project=5ec884990ecbcf8898700f8dc4ca3ad7247c015c

die() {
    echo "check-address: $1" >&2
    exit 2
}

usage() {
    sed -n '/^#   check-address/,/^#$/s/^# \{0,1\}//p' "$0" >&2
    exit 2
}

github=
merged=
no_local=
while :; do
    case $1 in
        --github) [ "$#" -ge 2 ] || usage; github=$2; shift 2 ;;
        --merged) merged=yes; shift ;;
        --no-local) no_local=yes; shift ;;
        *) break ;;
    esac
done
mode=$1
[ "$#" -eq 0 ] || shift

public=
[ -z "$CI$GITHUB_ACTIONS" ] || public=yes
allowed=
[ -n "$public$no_local" ] || allowed=$(git config --get-all tonarius.address)

# Reads headers as git stores them, each after a line "object NAME", and writes
# for each identity its object, whose it is and its address, by tabs. Only what
# git itself writes is taken for one: a name, one address, the time. For anything
# else the address is "?", which nothing allows.
identities() {
    awk '
        /^object / && !inside { object = substr($0, 8); inside = 1; tag = 0; next }
        !inside { next }
        $0 == "" { inside = 0; next }
        /^mergetag / { tag = 1; next }
        # The tag a merge took in, whole, each line after a space.
        tag && /^ / {
            if ($0 == " ") tag = 2
            if (tag == 1 && /^ tagger /) tell("merged tag\047s tagger", substr($0, 9))
            next
        }
        { tag = 0 }
        /^(author|committer|tagger) / { tell($1, substr($0, length($1) + 2)) }
        function tell(who, identity,    address) {
            address = "?"
            if (identity ~ /^[^<>]*<[^<> \t]*> [0-9-]+ [+-][0-9]+$/) {
                address = identity
                sub(/^[^<]*</, "", address)
                sub(/>.*$/, "", address)
            }
            print object "\t" who "\t" address
        }'
}

# Of those, the ones whose address may not be public.
refused() {
    found=$(identities) || return 1
    for address in $(printf '%s\n' "$found" | cut -f 3 | tr '[:upper:]' '[:lower:]' | sort -u); do
        [ "$(printf %s "$address" | git hash-object --stdin)" != "$project" ] || allowed="$allowed
$address"
    done
    printf '%s\n' "$found" | CHECK_ALLOWED=$allowed awk -F '\t' '
        BEGIN {
            count = split(tolower(ENVIRON["CHECK_ALLOWED"]), list, "\n")
            for (i = 1; i <= count; i++) if (list[i] != "") ok[list[i]] = 1
        }
        {
            if ($0 == "") next
            address = tolower($3)
            if (address in ok || address == "noreply@github.com") next
            if (address ~ /^[^@]+@users[.]noreply[.]github[.]com$/) next
            print
        }'
}

odd=
tab=$(printf '\t')
newline='
'
case $mode in
    --commit)
        [ "$#" -eq 0 ] || usage
        author=$(git var GIT_AUTHOR_IDENT) && committer=$(git var GIT_COMMITTER_IDENT) || die 'git has no name and address for the commit'
        found=$(printf 'object this commit\nauthor %s\ncommitter %s\n' "$author" "$committer" | refused) || die 'awk failed'
        ;;
    --tag)
        [ "$#" -eq 1 ] || usage
        tag=$(git cat-file tag "$1") || die 'the tag cannot be read'
        # Its headers alone: a line of the message can look like one. The first
        # names what it tags, as "object" too.
        tag=$(printf '%s\n' "$tag" | sed '/^$/q') || die 'sed failed'
        found=$(printf 'object this tag\n%s\n' "$tag" | refused) || die 'awk failed'
        ;;
    --range)
        [ "$#" -gt 0 ] || usage
        . "$(dirname "$0")/check-commits.sh" || exit 2
        work=$(mktemp -d) || die 'no temporary folder'
        trap 'rm -rf "$work"' EXIT
        read_commits "$work" "$@" || die "$read_error"
        awk '/^commit / { print ""; print "object " $2; next } sub(/^header /, "")' "$work/commits" >"$work/headers" || die 'awk failed'
        found=$(refused <"$work/headers") || die 'awk failed'
        odd=$(cat "$work/odd") || die 'the commits could not be read'
        line=
        [ -z "$merged" ] || line=$newline$(git rev-list --first-parent "$@" --)$newline || die 'git rev-list failed'
        ;;
    *) usage ;;
esac
[ -n "$found$odd" ] || exit 0

# GitHub knows an account's every address, a private one too, and so whose a
# commit is.
if [ -n "$github" ]; then
    owner=${github%%/*}
    left=
    while IFS=$tab read -r commit who address; do
        [ -n "$commit" ] || continue
        case $who in
            author | committer)
                login=$(gh api "repos/$github/commits/$commit" --jq ".$who.login // \"\"") ||
                    die "GitHub did not say whose commit $commit is"
                ;;
            # GitHub does not say whose a tag in a merge is.
            *) login= ;;
        esac
        brought=$merged
        case $line in *"$newline$commit$newline"*) brought= ;; esac
        if [ "$address" = '?' ]; then
            left="$left$commit$tab$who$tab$address$newline"
        elif [ -n "$login" ] && [ "$login" != "$owner" ]; then
            echo "check-address: commit $commit has the $who's own address, and that is not the maintainer's account" >&2
        elif [ -z "$login" ] && [ -n "$brought" ]; then
            echo "check-address: commit $commit came with a merge, and no account goes by its $who's address" >&2
        else
            left="$left$commit$tab$who$tab$address$newline"
        fi
    done <<EOF
$found
EOF
    [ -n "$left$odd" ] || exit 0
    found=$left
fi

[ -z "$odd" ] || {
    echo 'check-address: a commit git would not have made, with text it does not show:'
    printf '%s\n' "$odd" | sort -u | sed "s/^/  commit /; s/$tab/: /"
    echo 'Make the commit anew with git commit.'
} >&2
[ -n "$found" ] || exit 1
{
    echo 'check-address: an address that is not meant to be public:'
    printf '%s\n' "$found" | while IFS=$tab read -r object who address; do
        [ -n "$object" ] || continue
        case $object in this\ *) ;; *) object="commit $object" ;; esac
        if [ "$address" = '?' ]; then echo "  $object: the $who's, which is not a name, one address and a time"
        elif [ -n "$public" ]; then echo "  $object: the $who's"
        else echo "  $object: the $who's, $address"; fi
    done
    echo "Use the address GitHub gives you (Settings > Emails, ...@users.noreply.github.com):"
    echo '  git config user.email ADDRESS, then make the commit or the tag anew'
    echo 'or, to have an address of your own public: git config --add tonarius.address ADDRESS'
    echo '(CONTRIBUTING.md, "Your address on a commit").'
} >&2
exit 1
