#!/bin/sh
# Tests for scripts/check-pr-message.sh, with a gh made up for it: it answers
# with the text of a file, as gh prints a title and then a description.
# Run: sh scripts/check-pr-message.test.sh

here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >"$FAKE_GH/asked"
[ -r "$FAKE_GH/answer" ] || { echo 'gh: HTTP 403' >&2; exit 1; }
cat "$FAKE_GH/answer"
EOF
chmod +x "$tmp/bin/gh"
PATH=$tmp/bin:$PATH
FAKE_GH=$tmp
GITHUB_REPOSITORY=olive/r
PR_NUMBER=7
export PATH FAKE_GH GITHUB_REPOSITORY PR_NUMBER
# What the event said is not what is checked.
PR_TITLE='fix: the title of the event'
PR_BODY=$PR_TITLE
export PR_TITLE PR_BODY

run() { # $1 = exit code, $2 = what is tried, $3 = text it must say
    out=$(cd "$tmp" && sh "$here/check-pr-message.sh" 2>&1)
    got=$?
    [ "$got" = "$1" ] || { printf 'FAIL: %s: expected exit %s, got %s\n%s\n' "$2" "$1" "$got" "$out" >&2; fail=1; }
    case $out in *"$3"*) ;; *) printf 'FAIL: %s: it does not say: %s\n%s\n' "$2" "$3" "$out" >&2; fail=1 ;; esac
}
answer() { printf '%b' "$1" >"$tmp/answer"; }

answer 'The title of now\n\nWhy it is so.\n'
run 0 'a good title and description' 'Checked, as the pull request has it now: The title of now (#7)'
grep -q '^api repos/olive/r/pulls/7 ' "$tmp/asked" || { echo 'FAIL: another pull request was asked for' >&2; fail=1; }

answer 'fix: a type prefix\nWhy.\n'
run 1 'a refused title' 'type prefix'

answer 'A title\r\nA body with the line ends of the web form.\r\n\r\nAnd more of it.\r\n'
run 0 'a description with CRLF' 'A title (#7)'

answer 'A title\n\n'
run 0 'no description' 'A title (#7)'

answer 'A title\nAn overlong line of the description, which goes on well past the seventy-two characters.\n'
run 1 'an unwrapped description' 'body line longer than 72'

answer 'A title of exactly the length that the number GitHub appends takes over\n'
run 1 'a title too long with its number' 'subject longer than 72'

# Neither run nor read as the runner's commands.
answer 'Say $(touch ran) and `touch ran` ##[error]\n\n::error::from the description\n'
run 0 'a text that looks like code' 'Say $(touch ran) and `touch ran` ##[error] (#7)'
[ ! -e "$tmp/ran" ] || { echo 'FAIL: the title was run' >&2; fail=1; }
first=$(printf '%s\n' "$out" | sed -n '1s/^::stop-commands:://p')
last=$(printf '%s\n' "$out" | sed -n '$p')
{ [ -n "$first" ] && [ "$last" = "::$first::" ]; } ||
    { printf 'FAIL: the text is not quoted from the runner\n%s\n' "$out" >&2; fail=1; }

answer ''
run 2 'an empty answer' 'no title'

rm "$tmp/answer"
run 2 'a pull request that cannot be read' 'could not be read'

[ "$fail" = 0 ] || exit 1
echo 'check-pr-message tests passed'
