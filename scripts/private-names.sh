#!/bin/sh
# Says which names on this machine the list of private names (check-private.sh)
# does not catch, for whoever keeps one: the list finds only what is in it, and
# a project made yesterday is not.
#
#   private-names.sh [--names FOLDER]... [--paths FOLDER]... [--add [TEXT...]]
#   private-names.sh --ok TEXT...
#
#   --names FOLDER  each folder in it is named after something private (accounts,
#                   projects): its name is, wherever it stands. The first folder
#                   of FOLDER's own path counts as with --paths.
#   --paths FOLDER  a folder in it is private by its whole path alone, its name
#                   being an ordinary word: --paths D:/ for the top folders of a
#                   drive. Windows' own there are left out.
#   --add TEXT...   write the expressions it suggests into the list. One that
#                   would refuse a tracked file as it is goes in only if its name
#                   or path is given here, as printed.
#   --ok TEXT       not private, as printed here; not asked about again
#
# Without folders it takes those of this clone's settings, each of which may
# stand more than once:
#   git config --local --add tonarius.private-names-in FOLDER
#   git config --local --add tonarius.private-paths-in FOLDER
# Only the folders right inside FOLDER count: name each level that has names.
#
# A name counts as caught when check-private.sh's list finds it in a sentence and
# in a path, a path when it finds that, each as Windows, Git Bash and a CLI's
# folder for a project write it. Beside each that is not stands an expression that
# would catch it, and how many tracked files that one would refuse: a word many
# use is none to list. A name of one letter or of signs (C#) is said to be passed
# over, as no expression tells it from other text.
#
# The list is the one the hooks would use, $PRIVATE_NAMES in the environment
# included, which --add cannot write to. What is not private is kept beside the
# list's file, in one of the same name with -ok after it: a name or a path a line,
# "#" for a comment. Neither is written inside a worktree of a repository, where a
# commit could take it. Without --add and --ok nothing is written. What it prints
# is private, so it does not run in CI.
#
# Exits 0 when the list has everything, 1 when it lacks something, 2 when it could
# not tell, as when it read no name.

LC_ALL=C
export LC_ALL

die() {
    echo "private-names: $1" >&2
    exit 2
}
usage() {
    sed -n '/^#   private-names/,/^#   --ok/s/^# \{0,1\}//p' "$0" >&2
    exit 2
}

[ -z "$CI$GITHUB_ACTIONS" ] || die 'it prints private names, so it does not run in CI'
here=$(cd "$(dirname "$0")" && pwd) || exit 2
start=$PWD
newline='
'
tab=$(printf '\t')

# check-private.sh says which list it is; the rest here is run from the root.
case $PRIVATE_NAMES_FILE in
    '' | /* | \\* | [A-Za-z]:*) ;;
    *) PRIVATE_NAMES_FILE=$start/$PRIVATE_NAMES_FILE ;;
esac
cd "$here/.." || exit 2
# Empty for the one in $PRIVATE_NAMES, which is in no file.
in_use=$(sh "$here/check-private.sh" --where) || exit 2
list=${in_use:-$(PRIVATE_NAMES='' sh "$here/check-private.sh" --where)}
[ -n "$list" ] || die 'the git folder cannot be found'
ok=$list-ok

# Where a commit could take it, a file of private names is not written.
writable() { # $1 = the file
    target=$1
    [ ! -L "$target" ] || target=$(readlink -f "$target") || die "$1 leads nowhere"
    folder=$(dirname "$target")
    [ -d "$folder" ] || die "there is no folder $folder"
    inside=$(unset GIT_DIR GIT_WORK_TREE; git -C "$folder" rev-parse --is-inside-work-tree 2>&1)
    case $inside in
        false | *'not a git repository'*) ;;
        true) die "$target is inside a worktree of a repository, where a commit could take it: keep it elsewhere" ;;
        *) die "whether $target is inside a repository cannot be told: $inside" ;;
    esac
}

if [ "$1" = --ok ]; then
    shift
    [ "$#" -gt 0 ] || usage
    writable "$ok"
    for text; do
        case $text in '' | '#'* | *"$newline"*) die "no name: $text" ;; esac
        printf '%s\n' "$text" >>"$ok" || die "$ok cannot be written"
    done
    exit 0
fi

work=$(mktemp -d) || die 'no temporary folder'
trap 'rm -rf "$work"' EXIT
trap 'exit 2' HUP INT TERM

add=
: >"$work/folders"
: >"$work/given"
while [ "$#" -gt 0 ]; do
    case $1 in
        --names | --paths)
            [ "$#" -ge 2 ] || usage
            printf '%s\t%s\n' "${1#--}" "$2" >>"$work/folders"
            shift 2
            ;;
        --add)
            add=yes
            shift
            while [ "$#" -gt 0 ]; do
                case $1 in --*) break ;; esac
                printf '%s\n' "$1" >>"$work/given"
                shift
            done
            ;;
        *) usage ;;
    esac
done
if [ ! -s "$work/folders" ]; then
    for kind in names paths; do
        git config --local --get-all "tonarius.private-$kind-in" | sed "s/^/$kind$tab/"
    done >"$work/folders"
    [ -s "$work/folders" ] || usage
fi
if [ -n "$add" ]; then
    [ -n "$in_use" ] || die 'the list is the one in $PRIVATE_NAMES, which --add cannot write to: unset it to work on the file'
    writable "$list"
fi

# --- what is private here ---

# A name or a path a line, a path by its drive.
windows='|$recycle.bin|$windows.~bt|$windows.~ws|config.msi|documents and settings|msocache|perflogs|program files|program files (x86)|programdata|recovery|system volume information|users|windows|windows.old|'
is_windows() { # $1 = the first folder on a drive
    case $windows in *"|$(printf '%s' "$1" | tr 'A-Z' 'a-z')|"*) return 0 ;; esac
    return 1
}
while IFS=$tab read -r kind folder; do
    cd "$start" && cd "$folder" 2>/dev/null || die "a folder cannot be read: $folder"
    # As Windows has it, D:/folder; elsewhere there is no drive.
    full=$(cygpath -m "$PWD" 2>/dev/null) || full=$PWD
    full=${full%/}
    drive=
    case $full in [A-Za-z]:*) drive=yes ;; esac
    if [ "$kind" = names ]; then
        first=${full#?:}
        first=${first#/}
        first=${first%%/*}
        if [ -n "$drive" ] && [ -n "$first" ] && ! is_windows "$first"; then printf '%s\n' "${full%%:*}:/$first"; fi
    elif [ -z "$drive" ]; then
        die "--paths is for folders on a drive of Windows: $folder"
    fi
    any=
    for entry in ./* ./.[!.]* ./..?*; do
        [ -d "$entry" ] || continue
        any=yes
        entry=${entry#./}
        case $entry in *"$newline"*) die "a folder's name has a line break in it, in $folder" ;; esac
        if [ "$kind" = names ]; then printf '%s\n' "$entry"; continue; fi
        case $full in ?:) ! is_windows "$entry" || continue ;; esac
        printf '%s\n' "$full/$entry"
    done
    [ -n "$any" ] || echo "private-names: no folder in $folder" >&2
done <"$work/folders" >"$work/found" || exit 2
cd "$here/.." || exit 2
[ -s "$work/found" ] || die 'no name was read, so nothing is known of the list'

# awk's own case is ASCII's. Here the letters of the Latin, Greek and Cyrillic
# alphabets beyond it have theirs, as the bytes of UTF-8.
letters='
    function char(n) {
        if (n < 2048) return sprintf("%c%c", 192 + int(n / 64), 128 + n % 64)
        return sprintf("%c%c%c", 224 + int(n / 4096), 128 + int(n / 64) % 64, 128 + n % 64)
    }
    # Capitals from first to last, each with its small letter so far behind it.
    function pairs(first, last, step, behind,    n) {
        for (n = first; n <= last; n += step) { small[char(n)] = char(n + behind); capital[char(n + behind)] = char(n) }
    }
    function alphabets() {
        pairs(192, 214, 1, 32); pairs(216, 222, 1, 32); pairs(376, 376, 1, -121)
        pairs(256, 302, 2, 1); pairs(306, 310, 2, 1); pairs(313, 327, 2, 1); pairs(330, 374, 2, 1); pairs(377, 381, 2, 1)
        pairs(416, 416, 1, 1); pairs(431, 431, 1, 1); pairs(7680, 7828, 2, 1); pairs(7840, 7934, 2, 1)
        pairs(902, 902, 1, 38); pairs(904, 906, 1, 37); pairs(908, 908, 1, 64); pairs(910, 911, 1, 63)
        pairs(913, 929, 1, 32); pairs(931, 939, 1, 32); capital[char(962)] = char(931)
        pairs(1024, 1039, 1, 80); pairs(1040, 1071, 1, 32); pairs(1120, 1152, 2, 1); pairs(1162, 1214, 2, 1)
        pairs(1216, 1216, 1, 15); pairs(1217, 1229, 2, 1); pairs(1232, 1326, 2, 1)
    }
    # As to: "small" or "capital" letters throughout, or "either" in an expression.
    # Whether it met a letter of those alphabets is left in lettered.
    function cased(text, to,    out, one, other) {
        out = ""; lettered = 0
        if (to == "small") text = tolower(text)
        if (to == "capital") text = toupper(text)
        while (match(text, /[\302-\364][\200-\277]+/)) {
            one = substr(text, RSTART, RLENGTH)
            other = (one in small) ? small[one] : (one in capital) ? capital[one] : ""
            if (other != "") lettered = 1
            if (to == "small" && one in small || to == "capital" && one in capital) one = other
            if (to == "either" && other != "") one = "(" one "|" other ")"
            out = out substr(text, 1, RSTART - 1) one
            text = substr(text, RSTART + RLENGTH)
        }
        return out text
    }
    # A path is printed with the separators of Windows and known by either.
    function known(line) { gsub(/\\/, "/", line); sub(/[ \t\r]+$/, "", line); return cased(line, "small") }
'

[ ! -e "$ok" ] || [ -r "$ok" ] || die "$ok cannot be read"
[ ! -e "$ok" ] || cp "$ok" "$work/ok" || die "$ok cannot be read"
: >"$work/passed"
awk -v ok="$work/ok" -v passed="$work/passed" "$letters"'
    BEGIN { alphabets(); while ((getline line < ok) > 0) if (line !~ /^[ \t]*(#|$)/) is_ok[known(line)] = 1 }
    { key = known($0) }
    (key in is_ok) || (key in seen) { next }
    {
        seen[key] = 1
        bare = $0; gsub(/[^A-Za-z0-9\200-\377]|[\200-\277]/, "", bare)
        if (length(bare) < 2) { print > passed; next }
        if (/^[A-Za-z]:\//) gsub(/\//, "\\")
        print
    }
' "$work/found" >"$work/names" || die 'awk failed'
if [ -s "$work/passed" ]; then
    echo "private-names: not looked for, being one letter or signs: $(awk '{ printf "%s%s", (NR > 1 ? ", " : ""), $0 }' "$work/passed")"
fi
if [ ! -s "$work/names" ]; then
    [ ! -s "$work/passed" ] || die 'no name was read that can be looked for'
    echo "private-names: $ok says of all that was read that it is not private"
    exit 0
fi

# --- what the list catches of it ---

# Each in every way it is written, as "number of the name <tab> text".
awk "$letters"'
    BEGIN { alphabets() }
    function form(text) {
        print NR "\t" text
        if (text ~ /[\200-\377]/) print NR "\t" cased(text, "small") "\n" NR "\t" cased(text, "capital")
    }
    # A CLI puts a hyphen for what is no letter or digit, and for which letters
    # beyond ASCII is not the same everywhere.
    function project(before, text, after) {
        if (text ~ /[\200-\377]/) return
        gsub(/[^A-Za-z0-9]/, "-", text)
        form(before text after)
    }
    { form("see " $0 " here") }
    !/^[A-Za-z]:\\/ {
        form("/" $0 "/"); form("X:\\" $0 "\\x"); form("X:/" $0 "/x"); form("/x/" $0 "/x")
        project("X--", $0, "-x"); project("X--a-", $0, "-b")
        next
    }
    {
        drive = tolower(substr($0, 1, 1)); rest = substr($0, 4); unix = rest
        gsub(/\\/, "/", unix)
        form($0 "\\x"); form(drive ":/" unix "/x"); form("/" drive "/" unix "/x"); form("/mnt/" drive "/" unix "/x")
        project(toupper(drive) "--", rest, "-x")
    }
' "$work/names" >"$work/forms" || die 'awk failed'

missing() { # $1 = a list to try in place of the one in use; writes the names it lacks to $work/missing
    cut -f 2- "$work/forms" >"$work/text"
    if [ -n "$1" ]; then
        sh "$here/check-private.sh" --list "$1" --unlisted "$work/text" >"$work/lines" || exit 2
    elif [ -z "$in_use" ] || [ -e "$in_use" ]; then
        sh "$here/check-private.sh" --unlisted "$work/text" >"$work/lines" || exit 2
    else
        awk '{ print NR }' "$work/text" >"$work/lines"
    fi
    awk -v lines="$work/lines" -v forms="$work/forms" '
        BEGIN {
            while ((getline line < lines) > 0) wanted[line] = 1
            while ((getline line < forms) > 0) if (++n in wanted) { sub(/\t.*/, "", line); lacks[line] = 1 }
        }
        NR in lacks' "$work/names" >"$work/missing" || die 'awk failed'
}
missing ''
if [ ! -s "$work/missing" ]; then
    [ ! -s "$work/given" ] || die "the list lacks nothing, so there is nothing to add: $(tr '\n' ' ' <"$work/given")"
    echo "private-names: the list has each of the $(awk 'END { print NR }' "$work/names") names and paths looked for"
    exit 0
fi

# What is no letter or digit may be another sign, or in a name none at all:
# "amber-tide" is "Amber Tide" and "ambertide" too.
awk "$letters"'
    BEGIN {
        alphabets()
        # grep knows no letter beyond ASCII, so beside a name with one of those the
        # signs that end a word are named: a letter of two bytes is none.
        signs = "[[:punct:][:space:]]"
        n = split("160 171 183 187 8211 8212 8216 8217 8218 8220 8221 8222 8226 8230 8239 8249 8250 8470 8594", code, " ")
        for (i = 1; i <= n; i++) signs = signs "|" char(code[i])
    }
    function escaped(text, least,    out, run) {
        out = ""
        while (match(text, /[^A-Za-z0-9\200-\377]+/)) {
            run = RLENGTH
            out = out substr(text, 1, RSTART - 1) "[^A-Za-z0-9]{" (least ? run : 0) "," run "}"
            text = substr(text, RSTART + run)
        }
        return out text
    }
    {
        path = /^[A-Za-z]:\\/
        name = path ? substr($0, 4) : $0
        # At its ends a name has the signs around it anyway.
        if (!path) { sub(/^[^A-Za-z0-9\200-\377]+/, "", name); sub(/[^A-Za-z0-9\200-\377]+$/, "", name) }
        middle = cased(escaped(name, path), "either")
        edge = lettered ? signs : "[^A-Za-z0-9]"
        if (path) print "(^|[^A-Za-z0-9])" tolower(substr($0, 1, 1)) "(:[\\/]+|/+|--)" middle "(" edge "|$)"
        else print "(^|" edge ")" middle "(" edge "|$)"
    }
' "$work/missing" >"$work/expressions" || die 'awk failed'

# Whether each was given with --add.
awk -v given="$work/given" -v unknown="$work/unknown" "$letters"'
    BEGIN { alphabets(); while ((getline line < given) > 0) asked[known(line)] = line }
    { key = known($0); print (key in asked) ? "yes" : "no"; delete asked[key] }
    END { for (key in asked) print asked[key] > unknown }
' "$work/missing" >"$work/asked" || die 'awk failed'
[ ! -s "$work/unknown" ] || die "not among what the list lacks: $(tr '\n' ' ' <"$work/unknown")"

# How many tracked files each would refuse, in their text or by their path.
git -c core.quotePath=false ls-files >"$work/tracked" || die 'git ls-files failed'
while IFS= read -r expression <&3; do
    git -c core.quotePath=false grep -I -l -i -E -e "$expression" >"$work/files" 2>/dev/null
    [ $? -le 1 ] || die "git grep failed on $expression"
    grep -i -E -e "$expression" "$work/tracked" >>"$work/files"
    sort -u "$work/files" | awk 'END { print NR }'
done 3<"$work/expressions" >"$work/counts" || exit 2
# The hooks undo the escapes of a line too ("%66" is an f) and read binary files:
# what that count has at none check-private.sh looks for itself. In rounds, as it
# shows no more than its first finds.
while :; do
    awk -v counts="$work/counts" '{ getline count < counts } count == 0' "$work/expressions" >"$work/none" || die 'awk failed'
    [ -s "$work/none" ] || break
    sh "$here/check-private.sh" --list "$work/none" --tree >"$work/finds" 2>&1
    case $? in
        0) break ;;
        1) ;;
        *) die "check-private.sh could not look over the tracked files: $(cat "$work/finds")" ;;
    esac
    awk -v finds="$work/finds" '
        BEGIN {
            while ((getline line < finds) > 0) {
                if (!match(line, /: list line [0-9]+ \(/)) continue
                place = substr(line, 1, RSTART - 1); sub(/:[0-9]+$/, "", place)
                number = substr(line, RSTART + 12) + 0
                if (!((number, place) in seen)) { seen[number, place] = 1; files[number]++; any = 1 }
            }
            if (!any) exit 1
        }
        { if ($0 == 0 && ++none in files) $0 = files[none]; print }
    ' "$work/counts" >"$work/recounted" || die 'check-private.sh --tree refuses a tracked file for something else: mend that first'
    mv "$work/recounted" "$work/counts"
done
: >"$work/new"
: >"$work/left"
[ -n "$add" ] || echo 'private-names: the list does not catch'
while IFS= read -r name <&3 && IFS= read -r expression <&4 && IFS= read -r asked <&5 && read -r files <&6; do
    printf '  %s\n      %s\n      would refuse %s tracked files as they are\n' "$name" "$expression" "$files"
    if [ "$files" -eq 0 ] || [ "$asked" = yes ]; then
        printf '%s\n' "$expression" >>"$work/new"
        printf '%s\n' "$name" >>"$work/added"
    else
        printf '%s\n' "$name" >>"$work/left"
    fi
done 3<"$work/missing" 4<"$work/expressions" 5<"$work/asked" 6<"$work/counts" || exit 2
if [ -z "$add" ]; then
    echo 'Add those expressions with --add, or say with --ok NAME... what is not private.'
    exit 1
fi

if [ -s "$work/new" ]; then
    # Tried before the list is touched.
    : >"$work/whole"
    [ ! -e "$list" ] || cat "$list" >"$work/whole" || die 'the list cannot be read'
    [ -z "$(tail -c 1 "$work/whole")" ] || echo >>"$work/whole"
    cat "$work/new" >>"$work/whole"
    missing "$work/whole"
    grep -F -x -f "$work/added" "$work/missing" >"$work/uncaught" && die "the expressions do not catch: $(tr '\n' ' ' <"$work/uncaught")"
    cat "$work/whole" >"$list" || die 'the list cannot be written'
    echo "private-names: $(awk 'END { print NR }' "$work/added") of these are in $list now. Set the secret again too (docs/development.md, \"CI\")."
fi
[ -s "$work/left" ] || exit 0
echo 'private-names: left out, since files that are there have them:'
sed 's/^/  /' "$work/left"
echo 'Say with --add NAME... which to add all the same, or with --ok NAME... what is not private.'
exit 1
