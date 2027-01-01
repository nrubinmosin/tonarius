#!/bin/sh
# Tests for gh-private.sh: hook input for commands it must refuse or let
# through, with names made up for it. No gh is run.
# Run: sh .agents/hooks/gh-private.test.sh

here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
PRIVATE_NAMES=$(printf 'quillfern\n\\bmarrow\n' | base64)
TONARIUS_HOOK_OS=Windows_NT
: >"$tmp/gitconfig"
GIT_CONFIG_GLOBAL=$tmp/gitconfig
export PRIVATE_NAMES TONARIUS_HOOK_OS GIT_CONFIG_GLOBAL
unset CI GITHUB_ACTIONS
work=$tmp/work
mkdir -p "$work/quillfern" "$work/sub"
echo 'a plain note' >"$work/plain.md"
echo 'a Quillfern note' >"$work/named.md"
cp "$work/plain.md" "$work/quillfern/plain.md"
cp "$work/plain.md" "$work/sub/named.md"
# A # in a name, where the file read depends on which names are there.
cp "$work/named.md" "$work/C#-notes.md"
cp "$work/plain.md" "$work/a"
cp "$work/named.md" "$work/a#b.md"
# As an absolute path a PowerShell on Windows would be given.
full=$work/plain.md
! command -v cygpath >/dev/null || full=$(cygpath -m "$full")

# The cases run side by side, eight at a time, each with a file for what it says.
n=0
try() { # $1 = refuse (a find)|unread|never (no advice on files)|pass, $2 = tool, $3 = what a CLI passes the hook, $4 = command
    n=$((n + 1))
    (
        command=$(printf '%s\n' "$4" | sed 's/\\/\\\\/g; s/"/\\"/g; s/	/\\t/g' | awk '{ printf "%s%s", sep, $0; sep = "\\n" }')
        out=$(printf '{"session_id":"x","cwd":"%s","tool_name":"%s","tool_input":{"command":"%s","description":"d"}}\n' "$work" "$2" "$command" |
            sh "$here/gh-private.sh" $3 2>&1)
        case $? in
            0) got=pass ;;
            2) case $out in *'cannot read'*--body-file*) got=unread ;; *'cannot read'*) got=never ;; *check-private:*) got=refuse ;; *) got='an odd refusal' ;; esac ;;
            *) got='a failure' ;;
        esac
        [ "$got" = "$1" ] || printf 'FAIL (%s %s): expected %s, got %s: %s\n%s\n' "$2" "$3" "$1" "$got" "$4" "$out" >"$tmp/fail.$n"
    ) &
    [ $((n % 8)) -ne 0 ] || wait
}
sh_() { try "$1" Bash '' "$2"; }
ps_() { try "$1" PowerShell '' "$2"; }

# --- what does not post goes through, readable or not ---

sh_ pass 'cargo test quillfern'
sh_ pass 'git commit -m "gh issue create quillfern"'
sh_ pass 'grep -rn "gh issue create" quillfern | head'
sh_ pass 'gh issue view "$n" -R "$r"; gh pr list --search quillfern; gh run view 5 --log; gh --version'
sh_ pass 'gh api "repos/$o/quillfern"; gh api -X GET search/issues -f q="$q"'
sh_ pass "gh api graphql -f query='query(\$o: String!) { x }' -f o=\"\$o\""
sh_ pass 'v=$(cat missing.txt 2>/dev/null); gh issue list'
sh_ pass 'n=$(cat named.md | wc -l); gh pr view 5'
sh_ pass 'sudo apt install gh jq'
sh_ pass 'base64 <list | gh secret set PRIVATE_NAMES'
sh_ pass 'cat >new.md <<"EOF"
gh issue create -t quillfern -b "$x"
EOF'
sh_ pass 'cat <<X Bash
gh issue comment 5 -b quillfern
X'
sh_ pass 'command -v gh jq node; which gh jq; gh issue list'
sh_ pass 'gh api repos/o/r/contents/x | sh scripts/x.sh --text -; gh pr view 5 | bash'
sh_ pass 'bash scripts/gh-x.sh quillfern && sh .agents/hooks/gh.test.sh; gh issue list'
sh_ pass 'apt install bash gh jq'
sh_ pass 'eval "$(gh completion -s bash)"'
sh_ pass 'read -r a <<< "gh issue create quillfern"
gh issue list'
sh_ pass 'grep -c x <<<"it is" || gh pr create -t "Fine" -b "All fine"'
sh_ pass "gh api -H 'GraphQL-Features: x' --paginate graphql -f query='{ x }' -f o=\"\$o\""
ps_ pass "Get-ChildItem | Where-Object { \$_.Name -match 'gh issue create' }"
ps_ pass '$a = gh pr view $n --json body | ConvertFrom-Json; Get-Content missing.txt'

# --- a post in plain words, and in files that are there ---

sh_ pass 'gh issue create --title "Fine" --body "All fine" --label area:repo'
sh_ pass "((n<<=1)); gh pr create -t 'It is \"quoted\"' -b \"costs \\\$5, in \\\`code\\\`
and a second line\""
sh_ pass 'git push && gh pr create --title Fine --body-file plain.md 2>&1 | tail -3'
sh_ pass 'gh pr merge 5 --squash --body-file plain.md >/dev/null'
sh_ pass 'gh gist create quillfern/plain.md'
sh_ pass 'gh release create v1 plain.md -d --title "V 1" -F plain.md'
sh_ pass 'gh api repos/{owner}/{repo}/issues/5/sub_issues -F sub_issue_id=7'
sh_ refuse 'gh issue create --title "For QuillFern" --body x'
sh_ refuse 'gh issue create -t x --body=quillfern'
sh_ refuse 'gh "pr" create -t quillfern'
sh_ refuse 'gh -R o/r issue comment 5 -b "quillfern"'
sh_ refuse 'gh issue -R o/r comment 5 -b quillfern'
sh_ refuse 'gh pr --repo o/r create -t quillfern -b x'
sh_ refuse 'GH_TOKEN=x timeout 60 gh.exe pr edit 5 --title quillfern'
sh_ refuse 'true && (gh pr close 5 -c "quillfern")'
sh_ refuse 'url=$(gh issue create -t x -b "quillfern"); echo $url'
sh_ refuse 'cat <<EOF
$(gh issue create -t quillfern)
EOF'
sh_ refuse 'if true; then gh issue develop 5 --name quillfern; fi'
sh_ refuse 'gh label create quillfern'
sh_ refuse 'gh workflow run x.yml -f a=quillfern'
sh_ refuse 'gh discussion create -t x -b quillfern -c General'
sh_ refuse 'gh issue comment 5 -F named.md'
sh_ refuse 'gh pr create -t x -T named.md'
sh_ refuse 'gh release create v1 -F plain.md named.md'
sh_ refuse 'gh release upload v1 "named.md#A label"'
sh_ refuse 'gh gist create plain.md named.md'
sh_ refuse 'gh gist edit 5 -a named.md'
sh_ refuse 'gh api repos/o/r/issues -f title=x -f body=quillfern'
sh_ refuse 'gh api -X PATCH repos/o/r/issues/5 -F body=@named.md'
sh_ refuse 'gh api repos/o/r/issues --input named.md'
sh_ refuse 'gh api repos/o/r/issues -f query="{" -f title=quillfern'
sh_ refuse 'gh api repos/o/r/issues -f query="{" -q graphql -f title=quillfern'
# A value written on to its flag, where the expression asks for a word's start.
sh_ refuse 'gh issue create -tmarrow -b x'
sh_ refuse 'gh pr create -dtmarrow -b x'
sh_ refuse 'gh issue comment 5 -b=marrow'
# A here-string has no lines of its own.
sh_ refuse 'grep -q y <<< abc
gh label create quillfern'
sh_ refuse 'grep -q y <<<abc
gh -R o/r issue comment 5 -b quillfern'
sh_ refuse 'grep -q y <<< abc
gh api repos/o/r/issues -f title=quillfern'
sh_ refuse 'read a <<< "$x"
gh issue comment 5 -b quillfern

echo done'
sh_ refuse 'cat <<"$x"

it is
$x
gh issue comment 5 -b quillfern'
sh_ refuse "gh api graphql -f query='mutation { add(body: \"quillfern\") }'"

# --- a post that cannot be read whole ---

sh_ unread 'gh issue comment 5 -b "$text"'
sh_ unread 'gh issue comment 5 -b "$(cat plain.md)"'
sh_ unread 'gh issue comment 5 -b "`cat plain.md`"'
sh_ unread 'gh label create "$unknown"'
sh_ unread 'gh issue comment 5 -F -'
sh_ unread 'gh issue comment 5 -F - <<EOF
fine
EOF'
sh_ unread 'gh issue comment 5 -F missing.md'
sh_ unread 'gh issue comment 5 -F ~/plain.md'
sh_ unread 'gh release upload v1 *.md'
sh_ unread 'gh api repos/o/r/issues -f body="$text"'
sh_ unread 'gh api repos/o/r/issues $fields'
sh_ unread 'args=(issue create -t quillfern); gh "${args[@]}"'
sh_ unread 'gh $args'
sh_ unread 'gh issue "$verb" 5 -b x'
sh_ never 'gh co-post quillfern'
sh_ unread 'gh gist create -d x <named.md'
sh_ unread 'gh pr create -e -t x'
sh_ unread 'gh issue create -t "x'
# Flags written together.
sh_ unread 'gh pr create -t x -dF named.md'
sh_ unread 'gh pr merge 5 -sF named.md'
sh_ unread 'gh pr merge 5 -Fnamed.md'
sh_ unread 'gh pr merge 5 -sb "$text"'
sh_ unread 'gh pr review 5 -rF - <<EOF
quillfern
EOF'
sh_ unread 'gh api -iF body=@named.md repos/o/r/issues'
# A file the line may write, or a folder it may leave.
sh_ unread 'echo quillfern >./plain.md; gh issue comment 5 -F plain.md'
sh_ unread 'echo quillfern >"$PWD/plain.md"; gh issue comment 5 -F plain.md'
sh_ unread 'cd sub && gh issue comment 5 -F ../plain.md'
sh_ unread '(cd sub && ls); gh issue comment 5 -F named.md'
sh_ unread 'pushd sub; popd; gh issue comment 5 -F plain.md'
sh_ unread 'sed -i s/a/b/ plain.md; gh issue comment 5 -F plain.md'
sh_ unread 'for i in 1 2; do gh issue comment 5 -F plain.md; echo quillfern >plain.md; done'
sh_ unread 'x=$(python write.py); gh issue comment 5 -F plain.md'
# Another program between the words and gh.
sh_ unread 'echo quillfern | xargs -I{} gh issue comment 5 -b {}'
sh_ unread 'echo quillfern | xargs gh issue comment 5 -b'
# Another shell given a gh, whatever its options and whatever the gh does.
for shell in 'bash -c' 'bash -e -c' 'bash -euo pipefail -c' 'bash -l -c' 'bash --norc -c' 'bash -x -c' 'bash -o pipefail -c' \
    'sh -c' 'dash -c' 'zsh -ic' '/bin/bash -lc' 'X=1 bash -c' 'sudo -u x bash -c' 'env bash -c' 'docker run x bash -lc' \
    'cmd /c' 'cmd /s /c' 'cmd //c' 'pwsh -NoLogo -Command' 'powershell.exe -Command' 'eval' 'command eval' 'bash <<<' \
    'if true; then bash -c'; do
    sh_ unread "$shell 'gh issue comment 5 -b quillfern'"
done
sh_ unread "bash -c 'gh issue list'"
sh_ unread "bash -c \$'gh issue comment 5 -b quillfern'"
sh_ unread 'cmd /c gh issue comment 5 -b quillfern'
sh_ unread 'bash <<EOF
gh issue comment 5 -b quillfern
EOF'
sh_ unread 'bash -s x <<"EOF"
set -e
gh issue comment 5 -b quillfern
EOF'
sh_ unread "echo 'gh issue comment 5 -b quillfern' | bash"
sh_ unread "(echo 'gh issue comment 5 -b quillfern') |& sudo bash -s"
sh_ unread "printf 'gh issue comment 5 -b quillfern' | tr a a |
  sh"
sh_ unread 'cat <<EOF | bash
gh issue comment 5 -b quillfern
EOF'

# --- families with one verb, or one flag, that publishes ---

sh_ pass 'gh skill install o/r quillfern; gh skill list; gh skill preview o/r; gh skill search quillfern; gh skill update'
sh_ pass 'gh skill add o/r; gh skill ls; gh skill show o/r; gh skill --help'
sh_ pass 'gh skill publish --dry-run'
sh_ pass 'gh skill publish sub --fix'
sh_ pass 'gh skill publish --dry-run=true --tag v1 && gh skill publish --help'
sh_ never 'gh skill publish'
sh_ never 'gh skill publish --tag v1.0.0'
sh_ never 'gh -R o/r skill publish sub --tag=v1'
sh_ never 'gh skill --tag v1 publish'
sh_ never 'gh skill publish --tag v1 --dry-run=false'
sh_ never 'gh skill publish --tag --dry-run'
sh_ never 'gh skill publish --tag v1 -- --fix'
sh_ unread 'gh skill "$verb" --tag v1'
sh_ never 'timeout 60 gh skill publish --tag v1'
sh_ unread 'echo "x; gh skill publish --tag v1'
ps_ never '$out = gh skill publish --tag v1'
sh_ pass 'gh gpg-key list; gh gpg-key delete 5 --yes; gh ssh-key list; gh ssh-key delete 5 --yes'
sh_ pass 'gh ssh-key add plain.md --title quillfern'
sh_ pass 'gh ssh-key add plain.md --type authentication; gh ssh-key add plain.md --type=authentication'
sh_ never 'gh gpg-key add plain.md'
sh_ never 'gh gpg-key add plain.md -t quillfern'
sh_ never 'gh ssh-key add plain.md --type signing'
sh_ never 'gh ssh-key add plain.md --type=signing -t quillfern'
sh_ unread 'gh ssh-key add plain.md --type "$type"'
sh_ never 'gh ssh-key --type signing add plain.md'
sh_ pass 'gh copilot --help; gh copilot --remove; gh copilot -- --help; sudo apt install gh copilot'
sh_ never 'gh copilot -p "open an issue" --allow-all-tools'
sh_ never 'gh copilot -- -p x --share-gist'
sh_ never 'echo quillfern | gh copilot'
sh_ pass 'gh codespace ssh -c my-gh-box -- ls; gh codespace list'
sh_ unread 'gh codespace ssh -- gh issue comment 5 -b quillfern'
sh_ unread "gh cs ssh 'gh issue comment 5 -b quillfern'"
# The advice on files is given where it can help.
sh_ unread 'gh skill publish; gh issue comment 5 -b "$x"'
sh_ never 'gh extension exec x'
# Settings that stay with the account or the repository.
sh_ pass 'gh secret set X --body "$x"; gh variable set Y --body quillfern; gh run rerun 5; gh ruleset view 5'

# --- files a post sends, given as words or by a flag of their own ---

sh_ pass 'gh issue artifact create 5 plain.md "plain.md#A name" https://example.com/x --type plan'
sh_ pass 'gh issue artifact new 5 --body "All fine" --name "A name"'
sh_ pass 'gh issue artifact list 5; gh issue artifact view 5 2'
sh_ refuse 'gh issue artifact create 5 named.md'
sh_ refuse 'gh issue artifact new 5 plain.md named.md'
sh_ refuse 'gh issue artifact create https://github.com/o/r/issues/5 "named.md#A name"'
sh_ refuse 'gh issue artifact create 5 --type plan --name x named.md'
sh_ refuse 'gh issue artifact create 5 https://example.com/quillfern'
sh_ unread 'gh issue artifact create 5 missing.md'
sh_ unread 'gh issue artifact create 5 -'
sh_ pass 'gh agent-task create --from-file plain.md'
sh_ refuse 'gh agent-task create --from-file named.md'
sh_ refuse 'gh agent-task create --from-file=named.md'
sh_ unread 'gh agent-task create --from-file -'
sh_ pass 'gh repo deploy-key add plain.md --title "A key" -w; gh repo deploy-key list'
sh_ refuse 'gh repo deploy-key add named.md'
sh_ refuse 'gh repo deploy-key add -t x -w named.md'
sh_ unread 'gh repo deploy-key add missing.pub'
# A label with a slash in it.
sh_ refuse 'gh issue artifact create 5 "plain.md#quillfern/notes"'
sh_ refuse 'gh release upload v1 "plain.md#quillfern/notes"'
sh_ refuse 'gh issue comment 5 -b x --attach "plain.md#quillfern/notes"'

# --- help, which runs nothing ---

sh_ pass 'gh gpg-key add --help; gh ssh-key add --type signing --help; gh gist create -h; gh --help gpg-key add'
sh_ pass 'gh ssh-key add --type=signing -h; gh copilot -p x --help; gh issue create -t "$x" -b y --help'
sh_ never 'gh gpg-key add plain.md -t --help'
sh_ never 'gh gpg-key add plain.md -- --help'
sh_ never 'gh copilot -- -p x --help'
sh_ never 'gh extension exec x --help'
sh_ never 'gh co-post add --help'
sh_ refuse 'gh issue create -t --help -b quillfern'
sh_ refuse 'gh repo edit -h quillfern.example'

# --- behind a program that runs another, what only reads, gh's own aliases ---

sh_ unread 'timeout 60 gh codespace ssh -- gh issue comment 5 -b quillfern'
sh_ unread 'env GH_TOKEN=x gh cs ssh -- gh issue comment 5 -b quillfern'
sh_ unread 'sudo -u x winpty gh codespace ssh -- gh issue comment 5 -b quillfern'
sh_ pass 'gh issue artifact list "$n"; gh issue artifact view "$n" 2; gh issue artifact download "$n" -D sub; gh issue artifact delete "$n" 2 --yes'
sh_ pass 'gh repo deploy-key list -R "$r"; gh repo deploy-key delete "$id"'
sh_ unread 'gh issue artifact download 5 -O plain.md; gh issue comment 5 --body-file plain.md'
sh_ unread 'gh issue artifact --name list create "$n" plain.md'
sh_ pass 'gh skills list; gh skills publish --dry-run; gh agents list; gh agent view 5; gh ext list; gh at verify "$x"; gh rs list; gh a11y'
sh_ refuse 'gh agents create quillfern'
sh_ refuse 'gh agent-tasks create -F named.md'
sh_ never 'gh copilot < plain.md'
sh_ never 'gh copilot 2>&1 <plain.md'
sh_ pass 'gh copilot </dev/null'

# --- where gh cuts FILE#LABEL ---

sh_ refuse 'gh issue artifact create 5 "C#-notes.md"'
sh_ refuse 'gh issue comment 5 -b x --attach "a#b.md"'
sh_ refuse 'gh issue artifact create 5 "a#b.md#A label"'
sh_ pass 'gh issue artifact create 5 "plain.md#A #5 label"'
# A release is cut at the first #, whatever else is there.
sh_ pass 'gh release upload v1 "a#b.md"'
sh_ unread 'gh release upload v1 "C-missing#-notes.md"'

# --- PowerShell, as Claude Code's own tool and as Codex runs it on Windows ---

ps_ pass 'gh issue create --title "Fine" --body "All fine"; Remove-Item quillfern'
case $full in /*) TONARIUS_HOOK_OS= ;; esac
ps_ pass "gh issue comment 5 --body-file '$full' 2>&1 | Out-Null"
TONARIUS_HOOK_OS=Windows_NT
ps_ pass "gh issue comment 5 --body @'
it's \"fine\", \$really
'@"
ps_ refuse "gh issue comment 5 --body 'it''s quillfern'"
ps_ refuse "gh issue comment 5 --body @'
a \"quote\"
quillfern
'@"
ps_ refuse '& "C:\Program Files\GitHub CLI\gh.exe" issue comment 5 --body quillfern'
ps_ refuse 'gh issue create `
  --title "a `"b`"" `
  --body "quillfern"'
ps_ refuse 'if ($true) { gh issue comment 5 --body quillfern }'
ps_ refuse 'gh issue comment 5 --body-file named.md'
ps_ unread 'gh issue comment 5 --body $body'
for shell in 'powershell -ExecutionPolicy Bypass -Command' 'pwsh -NoLogo -NoProfile -Command' 'pwsh -ExecutionPolicy Bypass -c' \
    'cmd /s /c' '& "C:\Program Files\Git\bin\bash.exe" -lc' 'iex' 'Invoke-Expression -Command'; do
    ps_ unread "$shell 'gh issue comment 5 --body quillfern'"
done
ps_ unread "'gh issue comment 5 --body quillfern' | iex"
ps_ unread "@'
gh issue comment 5 --body quillfern
'@ | pwsh -NoProfile -Command -"
ps_ unread 'gh issue comment 5 --body (Get-Content plain.md -Raw)'
ps_ unread 'gh issue comment 5 --body-file $env:TEMP\x.md'
ps_ unread 'gh issue create @arguments'
ps_ unread 'gh @a'
ps_ unread 'gh issue comment 5 --body “a; quillfern”'
ps_ unread '"quillfern" | Set-Content plain.md; gh issue comment 5 --body-file plain.md'
ps_ unread 'Set-Location sub; gh issue comment 5 --body-file named.md'
ps_ unread 'gh issue comment 5 --body-file /tmp/plain.md'
try unread Bash codex "\$b = 'quillfern'; gh issue comment 5 --body \$b"
try refuse Bash codex "gh issue comment 5 --body 'it''s a; quillfern'"
TONARIUS_HOOK_OS=
try refuse Bash codex 'gh issue comment 5 --body "a \"b; quillfern"'

# --- what is no shell command, and a list that cannot be used ---

try pass Edit '' 'gh issue comment 5 -b quillfern'
wait
printf 'gh issue create' | sh "$here/gh-private.sh" >/dev/null 2>&1 || echo 'FAIL: input that is no JSON' >"$tmp/fail.json"
PRIVATE_NAMES=quillfern
try refuse Bash '' 'gh issue comment 5 -b fine'
wait
# A clone that is to have a list and has none.
mkdir -p "$tmp/clone/.agents/hooks" "$tmp/clone/scripts"
cp "$here/gh-private.sh" "$tmp/clone/.agents/hooks/"
cp "$here/../../scripts/check-private.sh" "$tmp/clone/scripts/"
git init -q "$tmp/clone"
here=$tmp/clone/.agents/hooks
unset PRIVATE_NAMES PRIVATE_NAMES_FILE
try pass Bash '' 'gh issue comment 5 -b fine'
wait
git -C "$tmp/clone" config tonarius.private-names required
try refuse Bash '' 'gh issue comment 5 -b fine'
try pass Bash '' 'gh issue view 5'
wait

if cat "$tmp"/fail.* >&2 2>/dev/null; then exit 1; fi
echo "gh-private: all $n cases passed"
