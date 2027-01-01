#!/bin/sh
# Tests for scripts/check-address.sh and the hooks that call it, in a throwaway
# repository, with made-up people and a stand-in for gh.
# Run: sh scripts/check-address.test.sh

here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
at=@
fail=0
unset CI GITHUB_ACTIONS GIT_AUTHOR_EMAIL GIT_COMMITTER_EMAIL EMAIL
GIT_CONFIG_GLOBAL=$tmp/gitconfig
GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL GIT_CONFIG_NOSYSTEM
: >"$GIT_CONFIG_GLOBAL"

failed() { printf 'FAIL: %s\n' "$1" >&2; fail=1; }
expect() { # $1 = exit code, $2 = what is tried, $3 = text it must say, the rest are arguments
    want=$1 what=$2 says=$3
    shift 3
    out=$(sh "$tmp/check-address.sh" "$@" 2>&1)
    got=$?
    [ "$got" = "$want" ] || failed "$what: expected exit $want, got $got: $out"
    case $out in *"$says"*) ;; *) failed "$what: it does not say '$says': $out" ;; esac
}
runs() { # $1 = pass or refuse, $2 = what is tried, the rest is the command
    want=$1 what=$2
    shift 2
    if out=$("$@" 2>&1); then got=pass; else got=refuse; fi
    [ "$got" = "$want" ] || failed "$what: expected $want, got $got: $out"
}
commit() { # $1 = the author's address, $2 = the committer's
    GIT_AUTHOR_EMAIL=$1 GIT_COMMITTER_EMAIL=$2 git commit -q --allow-empty --no-verify -m 'A commit'
}

# The script, with a made-up address as the project's.
project=Wren.Public${at}quillfern.example
digest=$(printf %s "$project" | tr '[:upper:]' '[:lower:]' | (cd "$tmp" && git hash-object --stdin))
grep -Eq '^project=[0-9a-f]{40}$' "$here/check-address.sh" || failed 'the script holds no digest of the public address'
sed "s/^project=.*/project=$digest/" "$here/check-address.sh" >"$tmp/check-address.sh"
cp "$here/check-commits.sh" "$tmp/"
noreply=7+wren${at}users.noreply.github.com
private=wren${at}home.quillfern.example

cd "$tmp" || exit 2
git init -q -b master repo && cd repo || exit 2
git config user.name Wren
git config user.email "$noreply"
git config commit.gpgsign false
git commit -q --allow-empty -m Base
base=$(git rev-parse HEAD)
back() { git reset -q --hard "$base"; }

# --- which addresses may be public ---

for address in "$project" "$(printf %s "$project" | tr '[:lower:]' '[:upper:]')" "$noreply" \
    "wren${at}users.noreply.github.com" "1+app[bot]${at}users.noreply.github.com" "noreply${at}github.com"; do
    commit "$address" "$address"
    expect 0 "$address" '' --range "$base..HEAD"
    back
done
for address in "$private" "x$project" "$project.example" "wren${at}github.com" "wren${at}noreply.github.com" \
    "wren${at}users.noreply.github.com.example" "wren${at}xusers.noreply.github.com" wren; do
    commit "$address" "$noreply"
    expect 1 "$address as the author" "the author's, $address" --range "$base..HEAD"
    back
    commit "$noreply" "$address"
    expect 1 "$address as the committer" "the committer's, $address" --range "$base..HEAD"
    back
done
expect 0 'no commits' '' --range HEAD..HEAD
expect 2 'a range that does not exist' 'git rev-list failed' --range nowhere..HEAD
expect 2 'no mode' 'check-address.sh --commit'
commit "$private" "$private"
commit "$noreply" "$noreply"
expect 1 'a commit under others' "commit $(git rev-parse HEAD~1)" --range "$base..HEAD"
expect 0 'the commits after it' '' --range HEAD~1..HEAD
git config tonarius.address "$private"
expect 0 'an address its owner wants public' '' --range "$base..HEAD"
CI=true expect 1 'the same in CI, which goes by the project alone' "the author's" --range "$base..HEAD"
expect 1 'the same before a first publication' "the author's, $private" --no-local --range "$base..HEAD"
git config --unset tonarius.address

# --- identities that read in two ways ---

# Commits and tags as git would not write them, whose addresses a split line, or
# git's own reading of them, would show in part.
raw() { # $1 = type, $2 = the object's text
    printf "$2" | git hash-object -t "$1" -w --literally --stdin
}
tree=$(git rev-parse "$base^{tree}")
ok="Wren <$noreply> 1795089600 +0000"
tried=0
for who in "Wren <$noreply\\t$private> 1795089600 +0000" "Wren <$noreply $private> 1795089600 +0000" \
    "Wren <$private <$noreply> 1795089600 +0000" "Wren <$noreply> <$private> 1795089600 +0000" \
    "Wren <$noreply> $private 1795089600 +0000" "Wren <$private" "Wren $private"; do
    tried=$((tried + 1))
    odd=$(raw commit "tree $tree\\nparent $base\\nauthor $who\\ncommitter $ok\\n\\nA commit\\n")
    expect 1 "odd author $tried" "commit $odd: the author's, which is not a name, one address and a time" --range "$base..$odd"
    odd=$(raw commit "tree $tree\\nparent $base\\nauthor $ok\\ncommitter $who\\n\\nA commit\\n")
    expect 1 "odd committer $tried" "commit $odd: the committer's, which is not" --range "$base..$odd"
    odd=$(raw tag "object $base\\ntype commit\\ntag odd\\ntagger $who\\n\\nA tag\\n")
    expect 1 "odd tagger $tried" "the tagger's, which is not" --tag "$odd"
done
[ "$tried" -eq 7 ] || failed 'the odd identities were not all tried'
fine=$(raw commit "tree $tree\\nparent $base\\nauthor $ok\\ncommitter $ok\\n\\nauthor Wren <$private> 1 +0000\\nobject x\\n")
expect 0 'an identity in a message' '' --range "$base..$fine"

fine=$(raw tag "object $base\\ntype commit\\ntag fine\\ntagger $ok\\n\\nobject x\\nauthor Wren <$private> 1 +0000\\n")
expect 0 "an identity in a tag's message" '' --tag "$fine"

# --- what git does not show ---

commit "$private" "$noreply"
for encoding in UTF-16LE UTF-16 nonsense; do
    git config i18n.logOutputEncoding "$encoding"
    expect 1 "an address with messages shown in $encoding" "the author's, $private" --range "$base..HEAD"
done
git config --unset i18n.logOutputEncoding
back
odd=$(raw commit "tree $tree\\nparent $base\\nauthor $ok\\ncommitter $ok\\nnote Wren $private\\n\\nA commit\\n")
expect 1 'a header git does not write' "commit $odd: a header git does not write" --range "$base..$odd"
case $out in *"$private"* | *'not meant to be public'*) failed "the header is printed, or taken for an address: $out" ;; esac
odd=$(raw commit "tree $tree\\nparent $base\\nauthor $ok\\ncommitter $ok\\nencoding UTF-8\\n Wren\\n\\nA commit\\n")
expect 1 'a header that goes on' "commit $odd: a header that goes on" --range "$base..$odd"
odd=$(raw commit "tree $tree\\nparent $base\\nauthor $ok\\nauthor $ok\\ncommitter $ok\\n\\nA commit\\n")
expect 1 'two authors' "commit $odd: a header twice" --range "$base..$odd"
odd=$(raw commit "tree $tree\\nparent $base\\nauthor $ok\\ncommitter $ok\\n\\nA commit\\n\\000Wren\\n")
after=$(raw commit "tree $tree\\nparent $odd\\nauthor $ok\\ncommitter $ok\\n\\nA commit\\n")
expect 1 'text after a NUL' "commit $odd: a NUL" --range "$base..$after"
case $out in *"$after"*) failed "the commit after it is named too: $out" ;; esac
for who in author committer; do
    odd=$(raw commit "tree $tree\\nparent $base\\n$who $ok\\n\\nauthor $ok\\ncommitter $ok\\n")
    expect 2 "no one but the $who" 'each with its author and committer' --range "$base..$odd"
done
# Sizes are counted in bytes, whatever the message ends in.
for text in 'A commit' 'A commit\\r\\n\\r\\nwith CRLF\\r\\n' 'A \\320\\277\\n\\n\\n' ''; do
    fine=$(raw commit "tree $tree\\nparent $base\\nauthor $ok\\ncommitter $ok\\n\\n$text")
    odd=$(raw commit "tree $tree\\nparent $fine\\nauthor Wren <$private> 1 +0000\\ncommitter $ok\\n\\nA commit\\n")
    expect 0 "a message like $text" '' --range "$base..$fine"
    expect 1 "a commit after one like $text" "commit $odd: the author's" --range "$base..$odd"
done

# A git that fails at one thing, and does all else.
mkdir "$tmp/broken"
cat >"$tmp/broken/git" <<'EOF'
#!/bin/sh
case " $* " in *" $BREAKS "*) exit 128 ;; esac
PATH=$WHOLE exec git "$@"
EOF
chmod +x "$tmp/broken/git"
WHOLE=$PATH
export WHOLE BREAKS
commit "$private" "$noreply"
for BREAKS in rev-list cat-file --first-parent; do
    PATH=$tmp/broken:$PATH
    expect 2 "git $BREAKS fails" 'failed' --merged --range "$base..HEAD"
    PATH=$WHOLE
done
back

# A signed tag's identity stays in the merge that took it in.
git checkout -q -b side
git commit -q --allow-empty --no-verify -m 'On the side'
git -c "user.email=$private" tag -a side-tag -m 'A tag'
git checkout -q master
git merge -q --no-ff --no-verify -m 'Merge it' side-tag
merge=$(git cat-file commit HEAD)
held=$(printf '%s\n' "$merge" | awk -v tag="$(git cat-file tag side-tag | sed 's/$/|/' | tr -d '\n')" '
    /^committer / { print; n = split(tag, part, "|"); for (i = 1; i < n; i++) print (i == 1 ? "mergetag " : " ") part[i]; next } { print }' |
    git hash-object -t commit -w --stdin)
expect 1 "a merged tag's tagger" "commit $held: the merged tag's tagger's, $private" --range "$base..$held"
back
git branch -q -D side

# --- CI ---

commit "$private" "$private"
commit "$noreply" "$noreply"
CI=true expect 1 'in CI' "commit $(git rev-parse HEAD~1): the author's" --range "$base..HEAD"
case $out in *quillfern*) failed "CI's log gives the address: $out" ;; esac

# gh says whose a commit is: $WHOSE, or that it cannot tell.
mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'EOF'
#!/bin/sh
echo "$*" >>"$ASKED"
[ "$WHOSE" != broken ] || exit 1
echo "$WHOSE"
EOF
chmod +x "$tmp/bin/gh"
ASKED=$tmp/asked
export ASKED WHOSE
asks() { # $1 = exit code, $2 = the account, $3 = what is tried, $4 = text, the rest come before --range
    want_code=$1 WHOSE=$2 tried=$3 text=$4
    shift 4
    : >"$ASKED"
    before=$PATH
    PATH=$tmp/bin:$PATH CI=true
    export PATH CI
    expect "$want_code" "$tried" "$text" "$@" --range "$base..HEAD"
    PATH=$before
    unset CI
    case $out in *quillfern*) failed "$tried: the log gives the address: $out" ;; esac
}
asks 1 olive "the maintainer's own address" "the author's" --github olive/r
[ "$(head -n 1 "$ASKED")" = "api repos/olive/r/commits/$(git rev-parse HEAD~1) --jq .author.login // \"\"" ] ||
    failed "gh was asked: $(cat "$ASKED")"
[ "$(wc -l <"$ASKED")" -eq 2 ] || failed "gh was asked of more than the commit in doubt: $(cat "$ASKED")"
asks 1 olive "the maintainer's own address in a merge" "the author's" --github olive/r --merged
odd=$(git rev-parse HEAD)
git reset -q --hard "$(raw commit "tree $tree\\nparent $odd\\nauthor $ok\\ncommitter $ok\\nnote x\\n\\nA commit\\n")"
asks 1 sam "a contributor's, and a header git does not write" 'a header git does not write' --github olive/r --merged
case $out in *'not meant to be public'*) failed "the contributor's address is refused with it: $out" ;; esac
git reset -q --hard "$odd"
asks 0 sam "a contributor's" "not the maintainer's account" --github olive/r
asks 0 sam "a contributor's in a merge" "not the maintainer's account" --github olive/r --merged
asks 1 '' "nobody's on a branch" "the author's" --github olive/r
asks 1 '' "nobody's on the line of master itself" "the author's" --github olive/r --merged
asks 2 broken 'GitHub does not answer' 'did not say whose' --github olive/r
back
WHOSE=broken asks 0 broken 'nothing in doubt is not asked about' '' --github olive/r
[ ! -s "$ASKED" ] || failed "gh was asked though nothing was in doubt: $(cat "$ASKED")"

# What a merge brought in is told from what it made: the pull request's commit is
# a stranger's nobody knows, the merge GitHub's.
git checkout -q -b theirs
commit "$private" "$private"
git checkout -q master
GIT_AUTHOR_EMAIL=$noreply GIT_COMMITTER_EMAIL=noreply${at}github.com git merge -q --no-ff --no-verify -m 'Merge it' theirs
asks 0 '' "nobody's in a merge" 'came with a merge' --github olive/r --merged
asks 1 '' "the same on a branch" "the author's" --github olive/r
asks 1 olive "the maintainer's in a merge" "the author's" --github olive/r --merged
back
GIT_AUTHOR_EMAIL=$noreply GIT_COMMITTER_EMAIL=$private git merge -q --no-ff --no-verify -m 'Merge it' theirs
asks 1 '' 'a merge made by nobody GitHub knows' "commit $(git rev-parse HEAD): the committer's" --github olive/r --merged
back
git branch -q -D theirs
# A squash: GitHub commits it, its author is who opened the pull request.
commit "$private" "noreply${at}github.com"
asks 0 sam "a contributor's squash" "not the maintainer's account" --github olive/r --merged
asks 1 olive "the maintainer's squash with a private address" "the author's" --github olive/r --merged
asks 1 '' 'a squash by nobody GitHub knows' "the author's" --github olive/r --merged
back

# --- the hooks ---

git config core.hooksPath "$root/.githooks"
git checkout -q -b slice/wren
# The hooks take the scripts from the checkout they run in.
ln -s "$root/scripts" scripts 2>/dev/null && [ -f scripts/check-address.sh ] || { rm -rf scripts && mkdir scripts && cp "$root"/scripts/check-*.sh scripts; }
echo scripts >>.git/info/exclude

runs pass 'a commit with the noreply address' git commit -q --allow-empty -m 'Meet a friend'
git config user.email "$private"
runs refuse 'a commit with a private one' git commit -q --allow-empty -m 'Meet a friend'
case $out in *"the author's, $private"*"git config user.email"*) ;; *) failed "the hook does not say what to do: $out" ;; esac
runs refuse 'an amended one' git commit -q --amend --allow-empty -m 'Meet a friend'
runs refuse "a commit with another's address" git -c "user.email=$noreply" commit -q --allow-empty --author "Sam <$private>" -m 'Meet a friend'
git branch side "$base"
git checkout -q side
git -c "user.email=$noreply" commit -q --allow-empty -m 'On the side'
runs refuse 'a merge' git merge -q --no-ff -m 'Merge it' slice/wren
git merge --abort 2>/dev/null
git reset -q --hard
git checkout -q slice/wren

git init -q --bare "$tmp/remote.git"
git remote add origin "$tmp/remote.git"
commit "$private" "$noreply"
runs refuse 'a push of a commit no hook saw' git push -q origin HEAD:refs/heads/slice/wren
git reset -q --hard HEAD~1
runs pass 'a push without it' git push -q origin HEAD:refs/heads/slice/wren
git tag -a v1 -m 'A tag'
runs refuse 'a push of a tag with a private address' git push -q origin v1
git -c "user.email=$noreply" tag -a v2 -m 'A tag'
runs pass 'a push of a tag without one' git push -q origin v2

[ "$fail" -eq 0 ] && echo 'check-address: all cases passed'
exit "$fail"
