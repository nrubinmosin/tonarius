#!/bin/sh
# Tests for scripts/private-names.sh, in a throwaway repository and on folders
# made here, with names made up for them.
# Run: sh scripts/private-names.test.sh
# Needs git on PATH.

here=$(cd "$(dirname "$0")" && pwd)
all=$(mktemp -d)
trap 'rm -rf "$all"' EXIT
fail=0
unset PRIVATE_NAMES PRIVATE_NAMES_FILE CI GITHUB_ACTIONS GIT_DIR GIT_INDEX_FILE
: >"$all/gitconfig"
GIT_CONFIG_GLOBAL=$all/gitconfig
export GIT_CONFIG_GLOBAL

# Stands in for Git Bash's: a folder named q is the drive Q:, on any system.
mkdir "$all/bin"
cat >"$all/bin/cygpath" <<'SH'
#!/bin/sh
case $2 in */q | */q/*) echo "Q:/$(printf '%s' "$2" | sed 's|^.*/q/*||')" ;; *) exit 1 ;; esac
SH
chmod +x "$all/bin/cygpath"
PATH=$all/bin:$PATH
export PATH

# A repository and a drive of a section's own, so that the sections run side by side.
section() { # $1 = its name
    tmp=$all/$1
    list=.git/info/private-names
    clients=$tmp/q/Glasswort/clients
    mkdir -p "$tmp/repo/scripts" "$clients/Quillfern" "$clients/amber-tide" "$clients/tools" "$clients/.git" \
        "$tmp/q/Windows" "$tmp/q/Users" "$tmp/q/Old stuff" "$tmp/empty"
    : >"$clients/marrow.txt"
    cd "$tmp/repo" || exit 2
    git init -q -b slice/start
    git config user.name test
    git config user.email test@users.noreply.github.com
    git config core.hooksPath /dev/null
    git config core.autocrlf false
    cp "$here/private-names.sh" "$here/check-private.sh" scripts/
    echo 'my tools and your tools' >a.txt
    echo 'more tools' >b.txt
    git add a.txt b.txt && git commit -q -m Base
}
settings() {
    git config --local --add tonarius.private-names-in "$tmp/empty"
    git config --local --add tonarius.private-names-in "$clients"
    git config --local --add tonarius.private-paths-in "$tmp/q"
}

expect() { # $1 = exit code, $2 = what is tried, $3 = text it must say, then the arguments
    code=$1 what=$2 says=$3
    shift 3
    out=$(sh scripts/private-names.sh "$@" 2>&1)
    got=$?
    [ "$got" = "$code" ] || { printf 'FAIL: %s: expected exit %s, got %s\n%s\n' "$what" "$code" "$got" "$out" >&2; fail=1; }
    says "$what" "$says"
}
says() { # $1 = what is tried, $2 = text the last run must have said
    case $out in *"$2"*) ;; *) printf 'FAIL: %s: it does not say: %s\n%s\n' "$1" "$2" "$out" >&2; fail=1 ;; esac
}
lacks() { # $1 = what is tried, $2 = text the last run must not have said
    case $out in *"$2"*) printf 'FAIL: %s: it says %s\n%s\n' "$1" "$2" "$out" >&2; fail=1 ;; esac
}
caught() { # $1 = yes|no, $2 = the text, against the list
    printf '%s\n' "$2" | sh scripts/check-private.sh --text - >/dev/null 2>&1
    case $?$1 in 1yes | 0no) ;; *) printf 'FAIL: caught, %s: %s\n' "$1" "$2" >&2; fail=1 ;; esac
}

# --- what it lacks ---

lacking() (
section lacking

expect 1 'no list' '  Quillfern' --names "$clients"
says 'another name' '  amber-tide'
says 'a folder of a dot' '  .git'
says 'the first folder of the path' '  Q:\Glasswort'
says 'an ordinary word' 'would refuse 2 tracked files'
says 'a name of no file' 'would refuse 0 tracked files'
lacks 'a file' marrow
lacks 'folders below and above' clients
[ ! -e "$list" ] && [ ! -e "$list-ok" ] || { echo 'FAIL: it wrote without being asked' >&2; fail=1; }

expect 1 'folders by a relative path' '  Quillfern' --names ../empty --names ../q/Glasswort/clients

echo quillfern >"$list"
expect 1 'a name the list has' '  amber-tide' --names "$clients"
lacks 'a name the list has' Quillfern
# Found in one way it is written and not in another.
for half in '[\\/]quillfern' ' quillfern ' '(^|[ /])quillfern' '[ /\\]quillfern' '(^|[^-])quillfern' '--quillfern|[ /\\]quillfern'; do
    echo "$half" >"$list"
    expect 1 "a name the list half has: $half" '  Quillfern' --names "$clients"
done
printf 'quillfern|\n' >"$list"
expect 2 'a list that will not do' 'line 1 of the list' --names "$clients"
before=$(cat "$list")
expect 2 'adding to a list that will not do' '' --names "$clients" --add
[ "$(cat "$list")" = "$before" ] || { echo 'FAIL: it changed a list that will not do' >&2; fail=1; }
exit "$fail"
)

# --- paths, what is not private, and adding ---

adding() (
section adding
printf '# names\nquillfern' >"$list"
expect 1 'the folders of a drive' '  Q:\Old stuff' --paths "$tmp/q"
says 'another folder of it' '  Q:\Glasswort'
lacks "Windows' own" Windows
lacks "the users' folder" Users
expect 1 'a folder deeper' '  Q:\Glasswort\clients' --paths "$tmp/q/Glasswort"
expect 2 'a folder on no drive' 'on a drive' --paths "$tmp/empty"
expect 2 'a folder that is not there' 'cannot be read' --names "$tmp/none"
expect 2 'a folder with none in it' 'no name was read' --names "$tmp/empty"
says 'which folder has none' "no folder in $tmp/empty"

# --- what is not private ---

expect 0 'saying so' '' --ok tools .GIT 'q:/old stuff'
expect 1 'after saying so' '  amber-tide' --names "$clients" --paths "$tmp/q"
for no in tools .git Old; do lacks 'what is not private' "$no"; done
[ "$(git status --short)" = '?? scripts/' ] || { echo 'FAIL: it wrote into the tree' >&2; fail=1; }

# --- adding ---

settings
expect 1 "the clone's settings" '  amber-tide'
before=$(cat "$list")
expect 2 'adding a name it does not lack' 'not among what the list lacks: glassworts' --add glassworts
[ "$(cat "$list")" = "$before" ] || { echo 'FAIL: it added something though a name was wrong' >&2; fail=1; }
expect 0 'adding' 'Set the secret again' --add
expect 0 'after adding' 'each of the 3 names and paths'
[ "$(sed -n 1,2p "$list")" = "$(printf '# names\nquillfern')" ] || { echo 'FAIL: adding changed what the list had' >&2; fail=1; }
for text in 'for Amber Tide' 'ambertide_api' '{"cwd":"Q:\\\\Glasswort\\\\x"}' 'at q:/glasswort' '/q/Glasswort/x' \
    '/mnt/q/glasswort' 'projects/Q--Glasswort-clients' 'file:///Q:/Glasswort%2Fx'; do
    caught yes "$text"
done
for text in 'chamber tides' 'AmberTides' 'a glasswort' 'D:\Glasswort\x' 'Q:\Glassworts' 'Q:\Old stuff\x'; do caught no "$text"; done

exit "$fail"
)

# --- a name files have, and what is passed over ---

passing() (
section passing
echo glasswort >"$list"
mkdir -p "$tmp/q/Glasswort/words/your" "$tmp/q/Glasswort/words/Sandreed"
expect 1 'adding a name files have' 'left out' --names "$tmp/q/Glasswort/words" --add
says 'it goes on with the others' '1 of these are in'
caught yes 'at sandreed'
caught no 'your tools'
expect 1 'it is still lacking' '  your' --names "$tmp/q/Glasswort/words"
lacks 'what was added' Sandreed
expect 0 'adding it by its name' 'Set the secret' --names "$tmp/q/Glasswort/words" --add YOUR
caught yes 'your tools'
expect 2 'adding a name to a list that has all' 'nothing to add' --names "$tmp/q/Glasswort/words" --add your
mkdir -p "$tmp/q/Glasswort/files/marl"
echo x >marl.txt && git add marl.txt
expect 1 'a name only the name of a file has' 'would refuse 1 tracked files' --names "$tmp/q/Glasswort/files"
git rm -q -f marl.txt

# What the hooks find with the escapes of a line undone, and in a binary file.
mkdir -p "$tmp/q/Glasswort/hidden/Sorrel" "$tmp/q/Glasswort/hidden/Teasel" "$tmp/q/Glasswort/hidden/Yarrow"
echo 'see a/Sor%72el/b' >c.txt
echo 'and x=%53orrel' >d.txt
printf 'x\0y teasel z' >e.bin
git add c.txt d.txt e.bin
expect 1 'a name that files have behind escapes' 'left out' --names "$tmp/q/Glasswort/hidden" --add
says 'the others are added' '1 of these are in'
caught yes 'at yarrow'
caught no 'at sorrel'
caught no 'at teasel'
says 'how many files' 'would refuse 2 tracked files'
expect 0 'adding those by name' 'Set the secret' --names "$tmp/q/Glasswort/hidden" --add Sorrel Teasel
says 'how many, added all the same' 'would refuse 1 tracked files'
git rm -q -f c.txt d.txt e.bin
echo "mail wren@""glasswort.dev" >f.txt && git add f.txt
mkdir -p "$tmp/q/Glasswort/later/Bryony"
expect 2 'a tree with another find' 'for something else' --names "$tmp/q/Glasswort/later" --add
caught no 'at bryony'
git rm -q -f f.txt

mkdir -p "$tmp/q/Glasswort/odd/..Fenwick" "$tmp/q/Glasswort/odd/C#" "$tmp/q/Glasswort/odd/c++" "$tmp/q/Glasswort/odd/Q"
expect 1 'a folder of two dots' '  ..Fenwick' --names "$tmp/q/Glasswort/odd"
says 'names of one letter and signs' 'signs: C#, Q, c++'
echo fenwick >>"$list"
expect 0 'the rest in the list' 'each of the 2 names and paths looked for' --names "$tmp/q/Glasswort/odd"
says 'what was passed over, beside the success' 'signs: C#, Q, c++'
mkdir -p "$tmp/q/Windows/signs/c++"
expect 2 'nothing that can be looked for' 'can be looked for' --names "$tmp/q/Windows/signs"
expect 0 'saying so of a sign' '' --ok C++
expect 0 'all it read is not private' 'that it is not private' --names "$tmp/q/Windows/signs"

exit "$fail"
)

# --- letters beyond ASCII ---

letters() (
section letters
echo glasswort >"$list"
owl=$(printf '\320\241\320\276\320\262\320\260')
mkdir -p "$tmp/q/Glasswort/more/Équipe Bleue" "$tmp/q/Glasswort/more/$owl" "$tmp/q/Glasswort/more/x" "$tmp/q/Glasswort/more/--"
expect 1 'letters beyond ASCII' '  Équipe Bleue' --names "$tmp/q/Glasswort/more"
says 'another alphabet' "  $owl"
says 'a letter alone, and signs' 'signs: --, x'
expect 0 'adding them' '' --names "$tmp/q/Glasswort/more" --add
caught yes 'chez Équipe-bleue'
small=$(printf '\321\201\320\276\320\262\320\260')
capital=$(printf '\320\241\320\236\320\222\320\220')
quoted=$(printf '\302\253%s\302\273' "$small")
dashed=$(printf '\342\200\224%s\342\200\246' "$capital")
for text in "the $owl." "$small" "($capital)" "Q:\\$small\\x" "${capital}_x" "$quoted" "$dashed" 'chez ÉQUIPE BLEUE'; do caught yes "$text"; done
# In a longer word: a letter before it, after it, of either alphabet.
letter=$(printf '\320\274')
for text in "$owl$letter" "$letter$small" "a$owl" "${small}1" 'les Équipe-bleues'; do caught no "$text"; done
# A list that has it as it is written misses it in the other case.
printf 'quillfern\nglasswort\nquipe\n%s\n' "$owl" >"$tmp/written"
PRIVATE_NAMES_FILE=$tmp/written
export PRIVATE_NAMES_FILE
expect 1 'another alphabet in one case' "  $owl" --names "$tmp/q/Glasswort/more"
unset PRIVATE_NAMES_FILE

exit "$fail"
)

# --- a list elsewhere, and CI ---

elsewhere() (
section elsewhere
settings
sh scripts/private-names.sh --ok tools
PRIVATE_NAMES_FILE=$tmp/other
export PRIVATE_NAMES_FILE
expect 0 'a list elsewhere' "$tmp/other" --add tools
[ -s "$tmp/other" ] || { echo 'FAIL: the list elsewhere was not written' >&2; fail=1; }
cd "$tmp/q" || exit 2
PRIVATE_NAMES_FILE=nearby
out=$(sh "$tmp/repo/scripts/private-names.sh" --add tools 2>&1) || { printf 'FAIL: a relative list elsewhere\n%s\n' "$out" >&2; fail=1; }
cd "$tmp/repo" || exit 2
[ -s "$tmp/q/nearby" ] && [ ! -e nearby ] || { echo 'FAIL: a relative list is not beside where it was called' >&2; fail=1; }
# Where a commit could take it, in this repository and in another.
git init -q "$tmp/another"
mkdir "$tmp/another/below"
for inside in "$tmp/repo/names" "$tmp/another/below/names" scripts/names; do
    PRIVATE_NAMES_FILE=$inside
    expect 2 "adding inside a worktree: $inside" 'inside a worktree' --add
    expect 2 "--ok inside a worktree: $inside" 'inside a worktree' --ok tools
    [ ! -e "$inside" ] && [ ! -e "$inside-ok" ] || { echo "FAIL: it wrote $inside" >&2; fail=1; }
done
PRIVATE_NAMES_FILE=$tmp/another/.git/info/names
expect 0 "in another repository's git folder" '' --add tools
unset PRIVATE_NAMES_FILE
# The one in the environment goes before the file, as for the hooks.
PRIVATE_NAMES=$(printf quillfern | base64)
export PRIVATE_NAMES
echo ambertide >"$list"
expect 1 'the list in the environment' '  amber-tide'
lacks 'the list in the environment' Quillfern
before=$(cat "$list")
expect 2 'adding to the list in the environment' 'cannot write to' --add
[ "$(cat "$list")" = "$before" ] || { echo 'FAIL: it wrote to the file, which is not the list in use' >&2; fail=1; }
unset PRIVATE_NAMES
CI=true
export CI
expect 2 'in CI' 'does not run in CI'
lacks 'in CI' uillfern
unset CI
expect 2 'an argument it does not know' 'private-names.sh --ok' --all

exit "$fail"
)

# Each section's words come whole, in this order.
for part in lacking adding passing letters elsewhere; do
    "$part" >"$all/$part.out" 2>&1 &
    echo "$!" >"$all/$part.pid"
done
for part in lacking adding passing letters elsewhere; do
    wait "$(cat "$all/$part.pid")" || fail=1
    cat "$all/$part.out" >&2
done

[ "$fail" -eq 0 ] && echo 'private-names: all cases passed'
exit "$fail"
