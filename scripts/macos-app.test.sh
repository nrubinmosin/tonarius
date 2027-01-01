#!/bin/sh
# Tests for scripts/macos-app.sh, off macOS: a dry run into a throwaway
# folder, the bundle's layout and Info.plist checked, and what it must
# refuse. Run: sh scripts/macos-app.test.sh

here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

check() { # $1 = what, then the test command
    what=$1
    shift
    if ! "$@"; then
        echo "FAIL: $what" >&2
        fail=1
    fi
}

printf 'an exe' >"$tmp/tonarius"
export TONARIUS_APP_DRY_RUN=1

if ! sh "$here/macos-app.sh" "$tmp/tonarius" 1.2.0 "$tmp/out" >/dev/null 2>"$tmp/err"; then
    echo 'FAIL: a dry run did not succeed' >&2
    cat "$tmp/err" >&2
    exit 1
fi
app="$tmp/out/Tonarius.app/Contents"
check 'the exe is in MacOS/ as tonarius' cmp -s "$tmp/tonarius" "$app/MacOS/tonarius"
check 'the exe is executable' test -x "$app/MacOS/tonarius"
check 'PkgInfo says APPL' grep -qx 'APPL????' "$app/PkgInfo"
plist="$app/Info.plist"
# Each key followed by its value, as the plist pairs them.
pair() { # $1 = key, $2 = value line
    grep -A1 "<key>$1</key>" "$plist" | tail -n 1 | grep -qF "$2"
}
check 'the identifier' pair CFBundleIdentifier '<string>tonarius</string>'
check 'the executable' pair CFBundleExecutable '<string>tonarius</string>'
check 'the name' pair CFBundleName '<string>Tonarius</string>'
check 'the version' pair CFBundleShortVersionString '<string>1.2.0</string>'
check 'the build version' pair CFBundleVersion '<string>1.2.0</string>'
check 'the icon' pair CFBundleIconFile '<string>icon</string>'
check 'Retina' pair NSHighResolutionCapable '<true/>'
check 'the plist is closed' test "$(tail -n 1 "$plist")" = '</plist>'
check 'the dry run says what it skipped' grep -q 'dry run, no iconutil' "$tmp/err"

# Run again over the first: replaced, nothing of the old left.
touch "$app/stale"
check 'a second run succeeds' sh "$here/macos-app.sh" "$tmp/tonarius" 1.2.1 "$tmp/out" >/dev/null 2>&1
check 'a second run replaces the bundle' test ! -e "$app/stale"
check 'a second run writes its version' pair CFBundleVersion '<string>1.2.1</string>'

refused() { # $@ = the script's arguments, which it must refuse
    ! sh "$here/macos-app.sh" "$@" "$tmp/refused" 2>/dev/null
}
for bad in '' 1.2 1.2.3.4 v1.2.3 1.2.x 1..2 '1.2.3 ' 1.2.3-rc.1; do
    check "the version '$bad' is refused" refused "$tmp/tonarius" "$bad"
done
check 'a missing exe is refused' refused "$tmp/missing" 1.2.0
check 'nothing was made for a refusal' test ! -e "$tmp/refused/Tonarius.app"
if ! command -v plutil >/dev/null 2>&1; then
    check 'off macOS, only a dry run goes through' env TONARIUS_APP_DRY_RUN=0 sh -c '! sh "$0" "$1" 1.2.0 "$2" 2>/dev/null' \
        "$here/macos-app.sh" "$tmp/tonarius" "$tmp/real"
fi

if [ $fail -ne 0 ]; then
    exit 1
fi
echo 'macos-app: all cases pass'
