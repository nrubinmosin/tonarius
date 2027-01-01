#!/bin/sh
# Tests for scripts/check-private.sh and the git hooks that call it, in a
# throwaway repository made here, with names made up for it.
# Run: sh scripts/check-private.test.sh
# Needs git on PATH.

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$all"' EXIT
all=$tmp
fail=0
# This file is checked too, so what the general patterns look for is put
# together here.
at=@
zero=0
home=/home
users=Users

# Nothing of the caller's: neither its list and settings, nor CI's quiet.
unset PRIVATE_NAMES PRIVATE_NAMES_FILE CI GITHUB_ACTIONS GIT_DIR GIT_INDEX_FILE
: >"$all/gitconfig"
GIT_CONFIG_GLOBAL=$all/gitconfig
export GIT_CONFIG_GLOBAL

cat >"$all/list" <<'LIST'
# Projects
quillfern

\bmarrow
[\\/]tobias\b
LIST

# A repository of a section's own, so that the sections run side by side.
section() { # $1 = its name
    repo=$tmp/$1/repo
    tmp=$tmp/$1
    mkdir -p "$repo/scripts"
    cd "$repo" || exit 2
    git init -q -b slice/start
    git config user.name test
    git config user.email test@users.noreply.github.com
    git config commit.gpgsign false
    git config core.autocrlf false
    git config core.hooksPath "$root/.githooks"
    cp "$root/scripts/check-private.sh" "$root/scripts/check-address.sh" "$root/scripts/check-commit-msg.sh" "$root/scripts/check-commits.sh" scripts/
    echo /scripts/ >>.git/info/exclude
    git commit -q --allow-empty --no-verify -m Base
    base=$(git rev-parse HEAD)
    [ "$1" = lines ] || cp "$all/list" .git/info/private-names
}

failed() {
    echo "FAIL: $1" >&2
    [ -z "$2" ] || printf '%s\n' "$2" | sed 's/^/    /' >&2
    fail=1
}

# Runs the check, for its exit code and for what it says.
expect() { # $1 = exit code, $2 = what is tried, $3 = text it must say, then the arguments
    code=$1 what=$2 says=$3
    shift 3
    out=$(sh scripts/check-private.sh "$@" 2>&1)
    got=$?
    if [ "$got" -ne "$code" ]; then
        failed "$what: expected exit $code, got $got" "$out"
    elif [ -n "$says" ]; then
        case $out in *"$says"*) ;; *) failed "$what: it does not say: $says" "$out" ;; esac
    fi
}
text() { # $1 = exit code, $2 = the text, $3 = what it must say
    printf '%s\n' "$2" >"$tmp/text"
    expect "$1" "text: $2" "$3" --text - <"$tmp/text"
}
staged() { # $1 = exit code, $2 = what is tried, $3 = what it must say; takes the index back
    expect "$1" "staged, $2" "$3" --staged
    git reset -q --hard
}
lacks() { # $1 = what is tried, $2 = text the last run must not have said
    case $out in *"$2"*) failed "$1: it says $2" "$out" ;; esac
}
runs() { # $1 = pass|refuse, $2 = what is tried, then the command
    want=$1 what=$2
    shift 2
    if out=$("$@" 2>&1); then got=pass; else got=refuse; fi
    [ "$got" = "$want" ] || failed "$what: expected $want, got $got" "$out"
}

test_lines() {
    section lines

# --- the list ---

text 0 'a quillfern' 'no list of private names'
text 1 "mail jane${at}corp.io" 'an email address'
expect 2 'a list that is needed and not there' 'needs it' --need-list --name x
export PRIVATE_NAMES=
expect 2 'an empty secret where a list is needed' 'needs it' --need-list --name x
unset PRIVATE_NAMES
# A clone that is to have a list goes nowhere without one.
git config tonarius.private-names required
expect 2 'a clone that is to have a list and has none' 'this clone is to have one' --name x
git config tonarius.private-names optional
expect 0 'a clone that need not have one' 'no list of private names' --name x
git config tonarius.private-names require
expect 2 'a setting that is misspelled' 'neither "required" nor "optional"' --name x
git config tonarius.private-names required
cp "$all/list" .git/info/private-names
text 0 'nothing here, where a list has to be'
git config --unset tonarius.private-names
rm .git/info/private-names
# In whichever file git reads it from.
git config -f "$tmp/more" tonarius.private-names required
git config include.path "$tmp/more"
expect 2 'the setting in an included file' 'this clone is to have one' --name x
git config --unset include.path
git config extensions.worktreeConfig true
git config --worktree tonarius.private-names required
expect 2 'the setting of a worktree' 'this clone is to have one' --name x
git config --worktree --unset tonarius.private-names
out=$(GIT_CONFIG_GLOBAL=$tmp/more sh scripts/check-private.sh --name x 2>&1)
[ $? -eq 2 ] || failed "the setting in the user's own file" "$out"
expect 0 'the setting in none' 'no list of private names' --name x
# Which list it is, for private-names.sh.
where() { # $1 = what is tried, $2 = the file
    out=$(sh scripts/check-private.sh --where 2>&1) && [ "${out##*/repo/}" = "$2" ] || failed "$1" "$out"
}
where 'where a list would be' .git/info/private-names
cp "$all/list" .git/info/private-names
where 'where the list is' .git/info/private-names
export PRIVATE_NAMES_FILE=elsewhere
where 'a list elsewhere' elsewhere
export PRIVATE_NAMES=$(printf quillfern | base64)
where 'a list in no file' ''
unset PRIVATE_NAMES PRIVATE_NAMES_FILE
text 1 'a Quillfern' 'text line 1: list line 2 (Quillfern)'
text 0 'nothing here'
lacks 'a list is there' 'no list'
out=$(mkdir -p "$tmp/tree" && git worktree add -q --detach "$tmp/tree/other" && cd "$tmp/tree/other" && echo quillfern | sh "$repo/scripts/check-private.sh" --text - 2>&1) &&
    failed 'a linked worktree does not share the list' "$out"

printf '\357\273\277ambertide \r\n' >"$tmp/given"
expect 1 'a list given, with a BOM and CRLF' 'list line 1' --list "$tmp/given" --name ambertide
expect 0 'a list given replaces the shared one' '' --list "$tmp/given" --name quillfern
# CI's secret is the list in base64, on one line or wrapped.
PRIVATE_NAMES=$(printf '# none\r\nambertide\r\nglass(wort)?' | base64)
export PRIVATE_NAMES
expect 1 'the list in the environment' 'list line 2' --name ambertide
PRIVATE_NAMES=$(printf '# a longer list, which base64 wraps at some width of its own\n# and wraps again\nambertide\n' | base64)
expect 1 'a wrapped list in the environment' 'list line 3' --name ambertide
for plain in ambertide 'amber tide' ambertideabc 'ambertide
glasswort'; do
    PRIVATE_NAMES=$plain
    expect 2 "a list that was not encoded: $plain" 'in PRIVATE_NAMES' --name ambertide
    lacks "a list that was not encoded" ambertide
done
PRIVATE_NAMES=$(printf 'quillfern\nambertide\n' | base64 | base64)
expect 2 'a list encoded twice' 'twice over' --name ambertide
PRIVATE_NAMES=$(printf '# names\n\n' | base64)
expect 2 'a list of comments in the environment' 'no expression' --name ambertide
PRIVATE_NAMES=$(printf 'ambertide' | base64)
expect 0 'a list that is needed and there' '' --need-list --name x
# UTF-16 with and without its mark, either way round, and a stray NUL.
for wide in '\377\376a\000m\000b\000e\000r\000\n\000' 'a\000m\000b\000e\000r\000\n\000' \
    '\376\377\000a\000m\000b\000e\000r\000\n' 'amber\000\n' '\104\004\070\004' 'caf\351\n'; do
    printf "$wide" >"$tmp/given"
    PRIVATE_NAMES=$(base64 <"$tmp/given")
    expect 2 "a list that is no UTF-8 in the environment: $wide" 'UTF-8' --name amber
    unset PRIVATE_NAMES
    expect 2 "a list file that is no UTF-8: $wide" 'UTF-8' --list "$tmp/given" --name amber
    export PRIVATE_NAMES
done
unset PRIVATE_NAMES
printf '# names\n\n' >"$tmp/given"
expect 2 'a list of comments' 'no expression' --list "$tmp/given" --name x
: >"$tmp/given"
expect 2 'an empty list' 'no expression' --list "$tmp/given" --name x
printf 'ambertide\n\320\277\321\200\n' >"$tmp/given"
expect 1 'a list with letters that are not ASCII' 'list line 2' --list "$tmp/given" --name "$(printf '\320\277\321\200')"
out=$(PRIVATE_NAMES_FILE=$tmp/given sh scripts/check-private.sh --name ambertide 2>&1) && failed 'the list file in the environment' "$out"
out=$(PRIVATE_NAMES='' sh scripts/check-private.sh --name ambertide 2>&1) || failed 'an empty secret is no list' "$out"
expect 2 'a list that is not there' 'cannot be read' --list "$tmp/none" --name x
expect 2 'a list that is a folder' 'cannot be read' --list "$tmp" --name x
for wrong in 'glass(wort' 'glasswort|' '*' 'x*'; do
    printf 'fine\n%s\n' "$wrong" >"$tmp/given"
    expect 2 "an expression that will not do: $wrong" 'line 2 of the list' --list "$tmp/given" --name x
    lacks "an expression that will not do: $wrong" glasswort
    CI=true
    export CI
    expect 2 "an expression that will not do, in CI: $wrong" 'not usable' --list "$tmp/given" --name x
    lacks 'an expression that will not do, in CI' 'line 2'
    unset CI
done

# --- what a line can hold ---

# Every line of the first file is a find, and no line of the second.
cat >"$tmp/finds" <<LINES
QUILLFERN-api
{"cwd":"E:\\\\work\\\\quillfern\\\\src"}
{"cwd":"E:\\\\work\\\\Tobias"}
{"text":"first\\nmarrow"}
"{\\"text\\":\\"first\\\\nmarrow\\"}"
file:///E:/work%2Ftobias%2Fx
{"text":"\\u0071uillfern"}
C:\\$users\\jane\\x
C:\\\\\\\\$users\\\\\\\\jane\\\\\\\\x
c:/$users/jane
/c/$users/jane
at $home/jane.doe/x
/$users/jane
projects/C--$users-jane-work
you@example.com jane${at}corp.io
jane%4${zero}corp.io
icon@125.png jane${at}corp.io
icon@125.png,jane${at}corp.io.png
jane${at}125.corp.io
LINES
cat >"$tmp/passes" <<LINES
tomarrow and tobiasson
you@example.com
a@b.example.org
git@github.com:o/r
x@host.test
plugins.a@tonarius.enabled
noreply@anthropic.com
1+x@users.noreply.github.com
icon@2x.png
icon@125.png
shots/dialog-new-chat-light@175.png icon@10x.WEBP
actions/checkout@v4.2.1
@types/node
C:\\Users\\me\\x
C:\\\\Users\\\\you
/home/agent/x
/Users/<name>/x
C:\\Users\\%USERNAME%
/home/\$USER
/home/…/x
https://host.example/Users/jane
https://host.example/home/jane
users/jane
/home/a
./home/jane
/home/linuxbrew/.linuxbrew
pkg@1.0.0-beta.rc
x@1.2.3.patch
getty@tty1.service
deploy@build.internal
support@github.com
LINES
printf 'a Quillfern\n\namber\nE:\\\\x\\\\tobias\n' >"$tmp/given"
expect 0 'the lines the list finds nothing in' '2
3' --unlisted "$tmp/given"
lacks 'the lines the list finds nothing in' 4
expect 1 'lines that are finds' '' --text - <"$tmp/finds"
n=0
while IFS= read -r line; do
    n=$((n + 1))
    case $out in *"text line $n:"*) ;; *) failed "not found: $line" ;; esac
done <"$tmp/finds"
expect 0 'lines that are none' '' --text - <"$tmp/passes"
# As a browser sends them. Only outside Git for Windows does awk see the CR.
sed "s/\$/$(printf '\r')/" <"$tmp/passes" >"$tmp/crlf"
printf 'at /home/agent\r\nto you@example.com\r\n' >>"$tmp/crlf"
expect 0 'lines that are none, with CRLF' '' --text - <"$tmp/crlf"

    return "$fail"
}

test_index() {
    section index

# --- the index ---

echo 'a quillfern' >new.txt
git add new.txt
staged 1 'a new file' 'new.txt:1: list line 2'
mkdir -p docs
echo x >docs/Quillfern.md
git add docs
staged 1 'a new path' 'the path docs/Quillfern.md'
: >quillfern
git add quillfern
staged 1 'an empty new file' 'the path quillfern'
printf 'one\ntwo quillfern\nthree\n' >'old file.txt'
git add . && git commit -q --no-verify -m 'An old file with a name in it'
printf 'one\ntwo quillfern\nthree\nfour\n' >'old file.txt'
git add .
staged 0 'an old line left as it is'
printf 'one\ntwo quillfern\nthree\n++ b/quillfern\n' >'old file.txt'
git add .
staged 1 'a line that looks like a header' 'old file.txt:4'
printf 'one\ntwo\nthree\n' >'old file.txt'
git add .
staged 0 'a name taken out'
git mv 'old file.txt' plain.txt
staged 0 'a rename to a plain path'
git mv 'old file.txt' marrow.txt
staged 1 'a rename to a name' 'the path marrow.txt'
printf 'a quillfern\n' | sed 's/./&\n/g' | tr '\n' '\000' >utf16.txt
git add utf16.txt
staged 1 'a UTF-16 file' 'utf16.txt:1 (binary)'
printf '\211PNG\r\n\032\n\000\000tEXtAuthor\000quillfern\000\377\n' >picture.png
git add picture.png
staged 1 'a binary file' 'picture.png:'
printf '\000%s\000' "$home/jane/build" >program.bin
git add program.bin
staged 1 'a home folder in a binary file' 'a home folder'
echo '*.dat -diff' >.gitattributes
echo "jane${at}corp.io" >mail.dat
git add .gitattributes mail.dat
staged 1 'text that git is told not to diff' 'mail.dat:1: an email address'
echo "jane${at}corp.io # private-check: allow" >allowed.txt
git add allowed.txt
staged 0 'an address allowed on its line'
echo "quillfern # private-check: allow" >allowed.txt
git add allowed.txt
staged 1 'a listed name is never allowed' 'list line 2'
mkdir -p third-party-licenses
echo "jane${at}corp.io" >third-party-licenses/A
git add third-party-licenses
staged 0 'an author in a license'
git config diff.noprefix true
git config color.ui always
echo 'quillfern' >new.txt
git add new.txt
staged 1 "git's look set by the user" 'new.txt:1'
git config --unset diff.noprefix
git config --unset color.ui

    return "$fail"
}

test_commits() {
    section commits

# --- a message ---

printf 'Fix it\n\nFor quillfern\n# quillfern\n' >"$tmp/message"
expect 1 'a message' 'message line 3' --message "$tmp/message"
printf 'Fix it\n#\tdeleted: quillfern\n# ------------------------ >8 ------------------------\n-quillfern\n' >"$tmp/message"
expect 0 "git's comments and the diff of commit -v" '' --message "$tmp/message"

# --- commits ---

git reset -q --hard "$base"
echo quillfern >a.txt
git add a.txt && git commit -q --no-verify -m 'Add a file'
git rm -q a.txt && git commit -q --no-verify -m 'Take it out'
expect 1 'a name added and taken out again' 'a.txt:1' --range "$base..HEAD"
expect 0 'the commit that takes it out' '' --range HEAD~1..HEAD
expect 0 'no commits' '' --range HEAD..HEAD
expect 2 'a range that does not exist' '' --range nowhere..HEAD
git commit -q --allow-empty --no-verify -m 'Subject' -m 'For Quillfern'
expect 1 'a message in the range' 'message line 3' --range HEAD~1..HEAD
git reset -q --hard "$base"
echo one >m.txt && git add m.txt && git commit -q --no-verify -m One
git checkout -q -b slice/side "$base"
echo two >m.txt && git add m.txt && git commit -q --no-verify -m Two
git merge -q slice/start >/dev/null 2>&1
echo quillfern >m.txt && git add m.txt && git commit -q --no-verify -m Merge
expect 1 'a name that came in with a merge' 'm.txt:1' --range "HEAD^1..HEAD" --not slice/start
# What only the merge brought: an empty file, and a rename.
git reset -q --hard "$base"
seq 9 >renamed.txt && git add renamed.txt && git commit -q --no-verify -m Side
git merge -q --no-ff --no-commit slice/start >/dev/null 2>&1
: >quillfern.txt && git add quillfern.txt
git mv renamed.txt marrow.txt
git commit -q --no-verify -m Merge
expect 1 'an empty file made in a merge' 'the path quillfern.txt' --range "HEAD^1..HEAD" --not slice/start
expect 1 'a rename made in a merge' 'the path marrow.txt' --range "HEAD^1..HEAD" --not slice/start
git checkout -q slice/start
git reset -q --hard "$base"
printf 'Subject\n\n\001\001diff\nFor quillfern\n' | git commit -q --allow-empty --no-verify -F -
expect 1 'a message with a mark in it' 'message line 4' --range HEAD~1..HEAD
git reset -q --hard "$base"

# --- the names a commit carries ---

GIT_AUTHOR_NAME='A Quillfern' git commit -q --allow-empty --no-verify -m 'Subject'
expect 1 "an author's name" "the author's or the committer's name: list line" --range HEAD~1..HEAD
GIT_COMMITTER_NAME='A Quillfern' git commit -q --allow-empty --no-verify -m 'Subject'
expect 1 "a committer's name" "the author's or the committer's name: list line" --range HEAD~1..HEAD
git commit -q --allow-empty --no-verify -m 'Subject'
expect 0 'names that are none' '' --range HEAD~1..HEAD
echo Subject >"$tmp/message"
GIT_AUTHOR_NAME='A Quillfern' expect 1 'the name of the commit being made' "the author's or the committer's name" --message "$tmp/message"
expect 0 'its address, which is not looked at here' '' --message "$tmp/message"
# A merge keeps the signed tag it took in, whole.
git reset -q --hard "$base"
merged() { # $1 = the tagger's name, $2 = the tag's message
    printf 'tree %s\nparent %s\nauthor A <a> 1 +0000\ncommitter A <a> 1 +0000\nmergetag object %s\n type commit\n tag v1\n tagger %s <a> 1 +0000\n \n %s\nencoding UTF-8\n\nSubject\n' \
        "$(git rev-parse "$base^{tree}")" "$base" "$base" "$1" "$2" | git hash-object -t commit -w --stdin
}
expect 1 "a merged tag's message" 'merged tags, line 5: list line' --range "$base..$(merged Sam 'For quillfern')"
expect 1 "a merged tag's tagger" 'merged tags, line 3: list line' --range "$base..$(merged 'A Quillfern' Fine)"
expect 0 'a merged tag with nothing in it' '' --range "$base..$(merged Sam Fine)"

# --- what git does not show ---

held() { # $1 = more headers, $2 = the message
    printf "tree %s\\nparent %s\\nauthor A <a> 1 +0000\\ncommitter A <a> 1 +0000\\n$1\\n$2" "$(git rev-parse "$base^{tree}")" "$base" |
        git hash-object -t commit -w --literally --stdin
}
one=$(merged Sam 'For quillfern')
two=$(held '' 'For quillfern\n')
for encoding in UTF-16LE UTF-16 nonsense; do
    git config i18n.logOutputEncoding "$encoding"
    expect 1 "a merged tag with messages shown in $encoding" 'merged tags, line 5: list line' --range "$base..$one"
    expect 1 "a message with messages shown in $encoding" 'message line 1: list line' --range "$base..$two"
done
git config --unset i18n.logOutputEncoding
expect 1 'a header git does not write' 'a header git does not write' --range "$base..$(held 'note quillfern\n' 'Subject\n')"
lacks 'a header git does not write' uillfern
expect 1 'text after a NUL' 'a NUL, which' --range "$base..$(held '' 'Subject\n\000quillfern\n')"
lacks 'text after a NUL' uillfern
expect 0 'a message that is none of it' '' --range "$base..$(held 'encoding UTF-8\n' 'note quill\n\nencoding\n')"
one=$(printf 'tree %s\nparent %s\nauthor A <a> 1 +0000\n\nSubject\n' "$(git rev-parse "$base^{tree}")" "$base" |
    git hash-object -t commit -w --literally --stdin)
expect 2 'a commit with no committer' 'each with its author and committer' --range "$base..$one"

# --- the whole tree ---

echo 'fine' >b.txt && git add b.txt && git commit -q --no-verify -m Fine
expect 0 'a clean tree' '' --tree
echo 'marrow' >b.txt && git add b.txt
expect 1 'the index as a tree' 'b.txt:1' --tree
expect 0 'a commit as a tree' '' --tree HEAD
git reset -q --hard "$base"

# --- CI's log ---

echo 'a quillfern' >new.txt
mkdir -p quillfern && echo marrow >quillfern/x.txt
git add new.txt quillfern
CI=true
export CI
expect 1 'in CI' 'new.txt:1: a private name' --staged
lacks 'in CI' 'list line'
expect 1 'a path that is a find, in CI' 'whose path is withheld here: a private name' --staged
lacks 'in CI' quillfern
printf 'x\nquillfern/x\\.txt$\nmarrow\n' >"$tmp/anchored"
git rm -q --cached new.txt
expect 1 'a path an anchored expression finds, in CI' 'withheld' --list "$tmp/anchored" --staged
lacks 'a path an anchored expression finds, in CI' quillfern
unset CI
git reset -q --hard

    return "$fail"
}

test_hooks() {
    section hooks

# --- the hooks ---

echo 'a quillfern' >new.txt && git add new.txt
runs refuse 'pre-commit' git commit -m 'Add a file'
git reset -q --hard
runs refuse 'commit-msg' git commit --allow-empty -m 'Meet quillfern'
runs refuse "commit-msg, the author's name" git commit --allow-empty --author "A Quillfern <test@users.noreply.github.com>" -m 'Meet a friend'
runs pass 'a clean commit' git commit --allow-empty -m 'Meet a friend'

git init -q --bare "$tmp/remote.git"
git remote add origin "$tmp/remote.git"
push() { runs "$1" "pre-push, $2" git push -q origin "$3"; }
push pass 'clean commits' HEAD:refs/heads/slice/clean
push refuse 'a branch name' HEAD:refs/heads/slice/quillfern-fix
git commit -q --allow-empty --no-verify -m 'Meet quillfern'
push refuse 'a commit no hook saw' HEAD:refs/heads/slice/clean
runs refuse 'pre-push to a URL' git push -q "$tmp/remote.git" HEAD:refs/heads/slice/url
git push -q --no-verify origin HEAD:refs/heads/slice/published
git commit -q --allow-empty --no-verify -m 'Go on'
push pass 'on top of what the remote has' HEAD:refs/heads/slice/more
push pass 'a deletion' :refs/heads/slice/more
git tag -a v1 -m 'For quillfern'
push refuse "a tag's message" v1
git -c 'user.name=A Quillfern' tag -a v1b -m 'Fine'
push refuse "a tagger's name" v1b
git tag -a v2 -m 'Fine' v1
push refuse 'a tag in a tag' v2
git tag -a v3 -m 'Fine' "$(echo quillfern | git hash-object -w --stdin)"
push refuse 'a tag on a file' v3
git tag -a v4 -m 'Fine' HEAD
push pass 'a tag with nothing in it' v4

# A remote that is new here has every old commit still to come.
git init -q --bare "$tmp/fork.git"
git remote add fork "$tmp/fork.git"
runs pass 'the first push to another remote' git push -q fork HEAD:refs/heads/slice/clean
git commit -q --allow-empty --no-verify -m 'Meet quillfern again'
runs refuse 'a new find, to another remote' git push -q fork HEAD:refs/heads/slice/clean

# Where a list has to be and none is, every hook refuses.
mv .git/info/private-names "$tmp/kept"
echo fine >fine.txt && git add fine.txt
runs pass 'a commit without a list' git commit -m 'Add a fine file'
git config tonarius.private-names required
echo finer >fine.txt && git add fine.txt
runs refuse 'pre-commit without the list that has to be' git commit -m 'Add a file'
git reset -q --hard
runs refuse 'pre-push without it' git push -q fork HEAD:refs/heads/slice/bare
case $out in *'this clone is to have one'*) ;; *) failed 'pre-push without it: another refusal' "$out" ;; esac
git config --unset tonarius.private-names
mv "$tmp/kept" .git/info/private-names

# Whoever reads the hook's words may stop: the refusal stands.
git init -q --bare "$tmp/cut.git"
git remote add cut "$tmp/cut.git"
echo quillfern >new.txt && git add new.txt
before=$(git rev-parse HEAD)
for reader in 'head -n 1' 'head -n 2' 'head -n 3' true; do
    git push cut HEAD:refs/heads/slice/cut 2>&1 | $reader >/dev/null
    [ -z "$(git ls-remote cut)" ] || failed "a refused push landed with its output cut by $reader"
    git commit -m 'Add a file' 2>&1 | $reader >/dev/null
    git commit --allow-empty --only -m 'Meet quillfern' 2>&1 | $reader >/dev/null
    [ "$(git rev-parse HEAD)" = "$before" ] || failed "a refused commit was made with its output cut by $reader"
done

    return "$fail"
}

pids=
for name in lines index commits hooks; do
    (trap - EXIT; "test_$name") &
    pids="$pids $!"
done
for pid in $pids; do wait "$pid" || fail=1; done

[ "$fail" -eq 0 ] && echo 'check-private: all cases passed'
exit "$fail"
