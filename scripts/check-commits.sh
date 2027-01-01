# Reads commits as git stores them, for check-address.sh and check-private.sh,
# which source it.
#
# What git log and rev-list show of a commit is made for reading: a message is
# converted to the user's i18n.logOutputEncoding, ends at a NUL, and a header git
# does not know is not shown. A check of that alone would pass what it never saw.

# Writes to the folder $1, which is for this alone, of the commits rev-list selects by the other arguments:
#   names    their names, a line each
#   commits  for each a line "commit NAME", then its own, each after "header " or
#            "message "
#   odd      "NAME <tab> what" for what no git command would show
# Returns 1 when git or a tool failed, or a commit has no author or committer that
# can be read; $read_error then says which.
read_commits() {
    read_to=$1
    shift
    read_error='git rev-list failed'
    git rev-list "$@" -- >"$read_to/names" || return 1
    read_error='git cat-file failed'
    git cat-file --batch <"$read_to/names" >"$read_to/raw" || return 1
    read_error='the commits could not be read, each with its author and committer'
    : >"$read_to/odd" || return 1
    # As spaces, so that each commit keeps its size.
    tr '\000' ' ' <"$read_to/raw" >"$read_to/text" || return 1
    tr -d '\000' <"$read_to/raw" >"$read_to/less" || return 1
    if [ "$(wc -c <"$read_to/less")" -ne "$(wc -c <"$read_to/raw")" ]; then
        while read -r read_name; do
            git cat-file commit "$read_name" >"$read_to/raw" || return 1
            tr -d '\000' <"$read_to/raw" >"$read_to/less" || return 1
            [ "$(wc -c <"$read_to/less")" -eq "$(wc -c <"$read_to/raw")" ] ||
                printf '%s\ta NUL, which ends the message for who reads it\n' "$read_name" >>"$read_to/odd"
        done <"$read_to/names"
    fi
    LC_ALL=C awk -v odd="$read_to/odd" -v names="$(wc -l <"$read_to/names")" '
        BEGIN { left = -1; commits = 0; names += 0 }
        # "NAME commit SIZE", so many bytes, and a line end of its own.
        left < 0 {
            if (NF != 3 || $2 != "commit" || $3 !~ /^[0-9]+$/) { bad = 1; exit }
            name = $1; left = $3; inside = 1; folds = 0
            split("", seen)
            print "commit " name
            commits++
            next
        }
        {
            left -= length($0) + 1
            if (inside && $0 == "") inside = 0
            else if (inside) header()
            else print "message " $0
            if (left >= 0) next
            if (left != -1 || !seen["author"] || !seen["committer"]) { bad = 1; exit }
        }
        function header(    word) {
            print "header " $0
            if (/^ /) {
                if (!folds) print name "\ta header that goes on where git has none that does" >> odd
                return
            }
            word = $0
            sub(/ .*$/, "", word)
            folds = word ~ /^(gpgsig|gpgsig-sha256|mergetag)$/
            if (word !~ /^(tree|parent|author|committer|encoding)$/ && !folds) print name "\ta header git does not write" >> odd
            else if (seen[word]++ && word !~ /^(parent|mergetag)$/) print name "\ta header twice" >> odd
        }
        END {
            # A commit short is one nobody looked at.
            exit bad || left >= 0 || commits != names
        }' "$read_to/text" >"$read_to/commits" || return 1
}
