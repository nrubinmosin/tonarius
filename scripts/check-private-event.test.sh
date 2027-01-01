#!/bin/sh
# Tests for scripts/check-private-event.sh: events as GitHub sends them, cut to
# what is read, with names made up for it.
# Run: sh scripts/check-private-event.test.sh
# Needs git, and jq as the script does: without jq it is passed over on a
# person's machine, which the gate shows as SKIPPED, and fails in CI.

if ! command -v jq >/dev/null; then
    echo 'SKIPPED: there is no jq here' >&2
    [ -z "$CI" ] || exit 1
    exit 0
fi
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0
forked=
CI=true
PRIVATE_NAMES=$(printf quillfern | base64)
GITHUB_EVENT_PATH=$tmp/event.json
GITHUB_REPOSITORY=olive/r
export CI PRIVATE_NAMES GITHUB_EVENT_PATH GITHUB_REPOSITORY
at=@
: >"$tmp/gitconfig"
GIT_CONFIG_GLOBAL=$tmp/gitconfig
export GIT_CONFIG_GLOBAL

cd "$tmp" || exit 2
git init -q -b master repo && cd repo || exit 2
git config user.name test
git config user.email "test${at}users.noreply.github.com"
git config core.hooksPath /dev/null
git commit -q --allow-empty -m Base
base=$(git rev-parse HEAD)
git update-ref refs/remotes/origin/master HEAD
git commit -q --allow-empty -m 'Meet a friend'
clean=$(git rev-parse HEAD)
git commit -q --allow-empty -m 'Meet quillfern'
named=$(git rev-parse HEAD)

event() { # $1 = exit code, $2 = what is tried, $3 = text it must say, $4 = the event without its repository
    printf '{"repository":{"owner":{"login":"olive"}%s},"sender":{"login":"olive"},%s}\n' "$forked" "$4" >"$GITHUB_EVENT_PATH"
    out=$(sh "$here/check-private-event.sh" 2>&1)
    got=$?
    [ "$got" = "$1" ] || { printf 'FAIL: %s: expected exit %s, got %s\n%s\n' "$2" "$1" "$got" "$out" >&2; fail=1; }
    case $out in *"$3"*) ;; *) printf 'FAIL: %s: it does not say: %s\n%s\n' "$2" "$3" "$out" >&2; fail=1 ;; esac
    case $out in *uillfern* | *'list line'*) printf 'FAIL: %s: the log gives the name or its line\n%s\n' "$2" "$out" >&2; fail=1 ;; esac
}
owner='"user":{"login":"olive"}'
stranger='"user":{"login":"sam"}'

event 1 "the owner's title" 'title:1: a private name' "\"issue\":{$owner,\"title\":\"For Quillfern\",\"body\":null}"
event 1 "the owner's body" 'body:3: a private name' "\"issue\":{$owner,\"title\":\"x\",\"body\":\"a\\r\\n\\r\\nquillfern\\r\\n\"}"
event 0 'a clean issue' '' "\"issue\":{$owner,\"title\":\"x\",\"body\":\"at /home/agent\\r\\nfine \$(false) \`false\`\\r\\n\"}"
event 0 "a stranger's issue, edited by the owner" 'not checked' "\"issue\":{$stranger,\"title\":\"Crash with quillfern\",\"body\":\"quillfern\"}"
event 0 "the owner's comment under a stranger's guess" '' "\"issue\":{$stranger,\"title\":\"Crash with quillfern\",\"body\":\"quillfern\"},\"comment\":{$owner,\"body\":\"Thanks\"}"
event 1 "the owner's comment" 'body:1: a private name' "\"issue\":{$stranger,\"title\":\"x\",\"body\":\"x\"},\"comment\":{$owner,\"body\":\"quillfern\"}"
event 0 "a stranger's comment on the owner's issue" 'not checked' "\"issue\":{$owner,\"title\":\"x\",\"body\":\"x\"},\"comment\":{$stranger,\"body\":\"quillfern\"}"
event 1 "the owner's review" 'body:1: a private name' "\"pull_request\":{$stranger,\"title\":\"quillfern\"},\"review\":{$owner,\"body\":\"quillfern\"}"
event 0 "a stranger's discussion" 'not checked' "\"discussion\":{$stranger,\"title\":\"quillfern\",\"body\":\"x\"}"
release() { # $1 = its author, $2 = tag, $3 = body
    printf '"release":{"author":{"login":"%s"},"name":"x","tag_name":"%s","body":"%s","url":"https://api.github.com/repos/olive/r/releases/7","html_url":"https://github.com/olive/r/releases/tag/%s"}' "$1" "$2" "$3" "$2"
}
event 1 "the owner's release" 'body:1: a private name' "$(release olive v1 quillfern)"
event 1 'a release drafted by the bot' 'body:1: a private name' "$(release 'github-actions[bot]' v1 quillfern)"
event 1 "a release's tag, and what to run" 'gh api repos/olive/r/releases/7 --jq' "$(release 'github-actions[bot]' quillfern x)"
event 1 "a release's place" 'Where it is: https://github.com/olive/r/releases' "$(release 'github-actions[bot]' quillfern x)"
event 0 'a clean release' '' "$(release 'github-actions[bot]' v1 x)"
# Where the post is, and how the owner sees the name.
comment="\"issue\":{$owner,\"title\":\"x\"},\"comment\":{$owner,\"body\":\"quillfern\",\"html_url\":\"https://github.com/olive/r/issues/5#issuecomment-9\",\"url\":\"https://api.github.com/repos/olive/r/issues/comments/9\"}"
event 1 "a comment's address" 'Where it is: https://github.com/olive/r/issues/5#issuecomment-9' "$comment"
event 1 "a comment's command" "gh api repos/olive/r/issues/comments/9 --jq '.title, .name, .tag_name, .body, .description' | sh scripts/check-private.sh --text -" "$comment"
event 1 "a review's command" 'gh api repos/olive/r/pulls/5/reviews/9 --jq' "\"pull_request\":{$owner},\"review\":{$owner,\"id\":9,\"body\":\"quillfern\",\"pull_request_url\":\"https://api.github.com/repos/olive/r/pulls/5\"}"
event 1 "a discussion's command" '--text FILE' "\"discussion\":{$owner,\"title\":\"quillfern\",\"body\":\"x\"}"
milestone() { # $1 = title, $2 = description
    printf '"action":"created","milestone":{"creator":{"login":"olive"},"title":"%s","description":%s,"html_url":"https://github.com/olive/r/milestone/3","url":"https://api.github.com/repos/olive/r/milestones/3"}' "$1" "$2"
}
event 1 "a milestone's title" 'title:1: a private name' "$(milestone quillfern null)"
event 1 "a milestone's description" 'gh api repos/olive/r/milestones/3 --jq' "$(milestone x '"for quillfern"')"
event 0 'a clean milestone' '' "$(milestone x null)"
event 0 'a deleted account' 'not checked' '"issue":{"user":null,"title":"quillfern","body":"x"}'
event 2 'an event of another kind' 'cannot be read' '"x":1'

pull() { # $1 = who, $2 = title, $3 = branch, $4 = head, $5 = the repository it comes from
    printf '"pull_request":{%s,"title":"%s","body":null,"head":{"ref":"%s","sha":"%s","repo":{"full_name":"%s"}},"base":{"sha":"%s","repo":{"full_name":"olive/r"}}}' "$1" "$2" "$3" "$4" "${5:-olive/r}" "$base"
}
event 0 'a clean pull request' '' "$(pull "$owner" x slice/x "$clean")"
event 1 "a pull request's title" 'title:1: a private name' "$(pull "$owner" quillfern slice/x "$clean")"
event 1 "a pull request's branch" 'branch or tag name 1: a private name' "$(pull "$owner" x slice/quillfern "$clean")"
event 1 "a pull request's commits" 'message line 1: a private name' "$(pull "$owner" x slice/x "$named")"
event 1 "a pull request's range" "--range $base..$named ^origin/master" "$(pull "$owner" x slice/x "$named")"
event 0 "a stranger's pull request" 'only the general patterns' "$(pull "$stranger" quillfern quillfern "$named")"
event 1 "an address in a stranger's pull request" 'an email address' "$(pull "$stranger" "jane${at}corp.io" x "$clean")"
# The address a commit carries, and whose GitHub says the commit is: $WHOSE.
mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'SH'
#!/bin/sh
case $*$PAGES in
    "api repos/olive/r --jq .fork"*) echo "$IS_FORK" ;;
    *"/comments?per_page=100&page="*"$PAGES")
        page=$PAGES/${2##*=}
        if [ -e "$page" ]; then cat "$page"; else echo '[]'; fi
        ! grep -q '^<' "$page" 2>/dev/null ;;
    *) echo "$WHOSE" ;;
esac
SH
chmod +x "$tmp/bin/gh"
before=$PATH
PATH=$tmp/bin:$PATH
WHOSE=olive
export PATH WHOSE
git checkout -q --detach "$clean"
git -c "user.email=olive${at}corp.example" commit -q --allow-empty -m 'Meet a friend again'
addressed=$(git rev-parse HEAD)
event 1 "the owner's own address on a commit" "commit $addressed: the author's" "$(pull "$owner" x slice/x "$addressed")"
case $out in *corp.example* | *'Where it is'*) printf 'FAIL: the address, or a find that is none, is in the log\n%s\n' "$out" >&2; fail=1 ;; esac
event 0 "an address in a pull request from a fork" '' "$(pull "$stranger" x x "$addressed" sam/r)"
WHOSE=sam
event 0 "another account's address on a commit" "not the maintainer's account" "$(pull "$owner" x slice/x "$addressed")"
# Comments on commits, which no event brings: every page of them.
PAGES=$tmp/pages
IS_FORK=false
export PAGES IS_FORK
comments() { # $1 = exit code, $2 = what is tried, $3 = text it must say, then the pages
    code=$1 what=$2 says=$3
    shift 3
    rm -rf "$PAGES" && mkdir "$PAGES"
    page=0
    for text; do page=$((page + 1)); printf '%s\n' "$text" >"$PAGES/$page"; done
    out=$(GITHUB_EVENT_PATH= sh "$here/check-private-event.sh" --commit-comments 2>&1)
    got=$?
    [ "$got" = "$code" ] || { printf 'FAIL: %s: expected exit %s, got %s\n%s\n' "$what" "$code" "$got" "$out" >&2; fail=1; }
    case $out in *"$says"*) ;; *) printf 'FAIL: %s: it does not say: %s\n%s\n' "$what" "$says" "$out" >&2; fail=1 ;; esac
    case $out in *uillfern*) printf 'FAIL: %s: the log gives the name\n%s\n' "$what" "$out" >&2; fail=1 ;; esac
}
said() { # $1 = who, $2 = the comment's number, $3 = its text
    printf '{"user":%s,"body":"%s","html_url":"https://github.com/olive/r/commit/abc#commitcomment-%s","url":"https://api.github.com/repos/olive/r/comments/%s"}' "$1" "$3" "$2" "$2"
}
olive='{"login":"olive"}'
comments 0 'no comments' 'owner: 0, all checked.' '[]'
comments 0 "a stranger's comment and a deleted account's" 'owner: 1, all checked.' "[$(said '{"login":"sam"}' 1 quillfern),$(said null 2 quillfern),$(said "$olive" 3 'a\n\nfine')]"
comments 1 "the owner's comment on a commit" '#commitcomment-4' "[$(said "$olive" 4 'a\nquillfern'),$(said "$olive" 5 fine)]"
comments 1 'one on a later page' 'gh api repos/olive/r/comments/7 --jq' "[$(said "$olive" 6 fine)]" "[$(said "$olive" 7 quillfern)]"
comments 1 'a page with none of the owner' 'owner: 1, all checked.' "[$(said null 2 x)]" "[$(said "$olive" 7 quillfern)]"
comments 2 'a page GitHub does not give' 'did not finish: page 2 cannot be read. Comments on commits by the repository'"'"'s owner checked before that: 1.' \
    "[$(said "$olive" 6 quillfern)]" '<html>' "[$(said "$olive" 7 fine)]"
comments 2 'an answer of another kind' 'did not finish: page 1 is no list' '{"message":"Not Found"}'
comments 2 'an empty answer' 'did not finish: page 1 is no list' ''
IS_FORK=
comments 2 'no word on whether it is a fork' 'did not finish' "[$(said "$olive" 6 fine)]"
# A fork has no secret, and its scan goes by the general patterns.
secret=$PRIVATE_NAMES
PRIVATE_NAMES=
IS_FORK=false
comments 2 'no secret' 'needs it' "[$(said "$olive" 6 fine)]"
IS_FORK=true
comments 0 'no secret in a fork' 'owner: 1, all checked.' "[$(said "$olive" 6 fine)]"
comments 1 'an address in a fork' 'an email address' "[$(said "$olive" 6 "jane${at}corp.io")]"
PRIVATE_NAMES=$secret
unset PAGES
PATH=$before
# Without the secret the owner's text fails, and a fork goes by the patterns.
for none in '' missing; do
    PRIVATE_NAMES=
    [ -z "$none" ] || unset PRIVATE_NAMES
    event 2 "the owner's pull request without the secret" 'needs it' "$(pull "$owner" x slice/x "$clean")"
    event 2 "the owner's issue without the secret" 'needs it' "\"issue\":{$owner,\"title\":\"x\",\"body\":\"x\"}"
    event 2 'a release without the secret' 'needs it' "$(release 'github-actions[bot]' v1 x)"
    event 0 "a stranger's issue without the secret" 'not checked' "\"issue\":{$stranger,\"title\":\"x\",\"body\":\"x\"}"
    event 0 "a stranger's pull request without the secret" 'no list of private names' "$(pull "$stranger" x x "$clean" sam/r)"
    event 0 'a pull request from a fork' 'no list of private names' "$(pull "$owner" x x "$clean" sam/r)"
    for kind in review comment; do
        said="\"$kind\":{$owner,\"id\":9,\"body\":\"x\"}"
        event 0 "the owner's $kind on a fork's pull request" 'no list of private names' "$(pull "$stranger" x x "$clean" sam/r),$said"
        event 2 "the owner's $kind without the secret" 'needs it' "$(pull "$owner" x x "$clean"),$said"
    done
    event 2 "the owner's comment in the conversation" 'needs it' "\"issue\":{$stranger,\"title\":\"x\",\"pull_request\":{}},\"comment\":{$owner,\"body\":\"x\"}"
    forked=,\"fork\":true
    event 0 "a fork's own pull request" 'no list of private names' "$(pull "$owner" x x "$clean")"
    forked=
done

[ "$fail" -eq 0 ] && echo 'check-private-event: all cases passed'
exit "$fail"
