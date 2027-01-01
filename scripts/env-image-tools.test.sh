#!/bin/sh
set -eu
export MISE_OFFLINE=true

check_path() {
    test "$(id -u)" = 1000
    test "$HOME" = /home/agent
    test "$PWD" = "${1:-$HOME/projects}"
    system_path=/usr/local/bin:/usr/bin:/bin
    case "$PATH" in "$system_path":*) ;; *) echo "System commands must be first on PATH" >&2; exit 1 ;; esac
    for tool in node npm npx pnpm python python3 pip pip3 uv uvx go rustc cargo rustfmt cargo-clippy; do
        if PATH=$system_path command -v "$tool"; then
            echo "$tool in the system PATH would hide the project version" >&2
            exit 1
        fi
    done
    for dir in "$HOME/.local/bin" "$HOME/.local/share/mise/shims" \
        "$NPM_CONFIG_PREFIX/bin" "$PNPM_HOME/bin" "$HOME/.cargo/bin" "$HOME/go/bin"; do
        case ":$PATH:" in *":$dir:"*) ;; *) echo "PATH omits $dir" >&2; exit 1 ;; esac
    done
    for tool in git curl docker; do
        test "$(command -v "$tool")" = "/usr/bin/$tool"
        "$tool" --version >/dev/null
    done
    for tool in node npm pnpm python python3 pip uv go rustc cargo rustfmt cargo-clippy \
        gcc g++ make unzip xz ssh gh mise rg ps tini nano; do
        command -v "$tool"
    done
}

check_versions() {
    bundled=$(/opt/node/bin/node --version)
    selected=$("$HOME/extra-node/bin/node" --version)
    test "$bundled" != "$selected"
    test "$(node --version)" = "$bundled"
    (
        cd "$HOME/projects/tonarius-tools-node"
        test "$(node --version)" = "$selected"
    )
}

setup_path() {
    # Plant the same names in every home bin that the guest core inherits.
    for dir in "$HOME/.local/bin" "$HOME/.local/share/mise/shims" \
        "$NPM_CONFIG_PREFIX/bin" "$PNPM_HOME/bin" "$HOME/.cargo/bin" "$HOME/go/bin"; do
        mkdir -p "$dir"
        for tool in curl git docker; do
            printf '#!/bin/sh\nexit 99\n' > "$dir/$tool"
            chmod +x "$dir/$tool"
        done
    done
    mkdir -p "$HOME/extra-node" "$HOME/projects/tonarius-tools-node"
    tar -xJf "$1" --strip-components=1 -C "$HOME/extra-node"
    version=$("$HOME/extra-node/bin/node" --version)
    mise link "node@${version#v}" "$HOME/extra-node"
    (
        cd "$HOME/projects/tonarius-tools-node"
        mise use --pin "node@${version#v}"
    )
    check_path
    check_versions
}

check_installs() {
    test "$(command -v tonarius-npm-smoke)" = "$NPM_CONFIG_PREFIX/bin/tonarius-npm-smoke"
    test "$(command -v tonarius-pnpm-smoke)" = "$PNPM_HOME/bin/tonarius-pnpm-smoke"
    test "$(command -v tonarius-pip-smoke)" = "$HOME/.local/bin/tonarius-pip-smoke"
    test "$(command -v tonarius-uv-smoke)" = "$HOME/.local/bin/tonarius-uv-smoke"
    test "$(command -v tonarius-rust-smoke)" = "$HOME/.cargo/bin/tonarius-rust-smoke"
    test "$(command -v tonarius-go-smoke)" = "$HOME/go/bin/tonarius-go-smoke"
    for tool in tonarius-npm-smoke tonarius-pnpm-smoke tonarius-pip-smoke tonarius-uv-smoke tonarius-rust-smoke tonarius-go-smoke; do
        test "$("$tool")" = ok
    done
}

case "$1" in
    path) check_path "${2:-}"; check_versions; exit ;;
    setup-path) setup_path "$2"; exit ;;
    persisted) check_path; check_versions; check_installs; exit ;;
    install) ;;
    *) exit 2 ;;
esac

check_path
test "$(awk '/^NoNewPrivs:/ { print $2 }' /proc/self/status)" = 1
awk '/^Cap/ { if ($2 != "0000000000000000") exit 1 }' /proc/self/status
test -z "$(command -v sudo || :)"
test -z "$(find /usr /opt -type f -perm /6000 -print -quit)"
test "$(readlink -f /var/run)" = /run
for script in entrypoint.sh init-volume.sh install-core.sh; do
    test -x "/usr/local/bin/$script"
done
for tool in git gh node npm pnpm python3 pip uv rustc cargo rustfmt gcc g++ make xz mise docker; do
    "$tool" --version
done
ssh -V
# Tonarius gives a chat this one path (src-tauri/src/editor.rs); without UTF-8 it
# garbles every letter but ASCII.
/usr/bin/nano --version
test "$(locale charmap)" = UTF-8
unzip -v
go version
cargo clippy --version
docker buildx version
docker compose version
git lfs version
test "$(git config --system filter.lfs.required)" = true
test "$(git config --system filter.lfs.process)" = "git-lfs filter-process"
test "$(git config --system init.defaultBranch)" = master
for host in github.com gist.github.com; do
    test "$(git config --get-urlmatch credential.helper "https://$host")" = "!/usr/local/bin/gh auth git-credential"
done

work=$(mktemp -d "$PWD/tools.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cd "$work"

printf '#include <stdio.h>\nint main(void) { puts("ok"); }\n' > hello.c
gcc -Wall -Werror hello.c -o hello
test "$(./hello)" = ok
g++ -Wall -Werror hello.c -o hello-cpp
test "$(./hello-cpp)" = ok

mkdir tonarius-go-smoke
(
    cd tonarius-go-smoke
    go mod init example.test/tonarius-go-smoke
    printf 'package main\nimport "fmt"\nfunc main() { fmt.Println("ok") }\n' > main.go
    printf 'package main\nimport "testing"\nfunc TestSmoke(t *testing.T) { main() }\n' > main_test.go
    go test ./...
    go doc fmt.Println >/dev/null
    test "$(go run .)" = ok
    go install .
)
cargo new --quiet --bin --vcs none tonarius-rust-smoke
printf 'fn main() {\n    println!("ok");\n}\n' > tonarius-rust-smoke/src/main.rs
(
    cd tonarius-rust-smoke
    cargo fmt --check
    cargo clippy --offline -- -D warnings
    test "$(cargo run --offline --quiet)" = ok
)
cargo install --offline --path tonarius-rust-smoke

mkdir addon consumer cli
cat > addon/package.json <<'EOF'
{"name":"tonarius-addon","version":"1.0.0","main":"build/Release/addon.node","gypfile":true}
EOF
cat > addon/binding.gyp <<'EOF'
{"targets":[{"target_name":"addon","sources":["addon.c"]}]}
EOF
cat > addon/addon.c <<'EOF'
#include <node_api.h>
NAPI_MODULE_INIT() {
    napi_set_named_property(env, exports, "ok", exports);
    return exports;
}
EOF
(cd addon && npm pack --quiet)
cat > cli/package.json <<'EOF'
{"name":"tonarius-tools-cli","version":"1.0.0","bin":{"tonarius-npm-smoke":"hello.js"}}
EOF
printf '#!/usr/bin/env node\nconsole.log("ok")\n' > cli/hello.js
chmod +x cli/hello.js
(cd cli && npm pack --quiet)
(
    cd consumer
    printf '{"name":"consumer","version":"1.0.0"}\n' > package.json
    # Use the image's Node headers and no registry for this native build.
    npm_config_nodedir=/opt/node npm install --offline --no-audit --foreground-scripts ../addon/tonarius-addon-1.0.0.tgz
    node -e 'const addon = require("tonarius-addon"); if (addon.ok !== addon) process.exit(1)'
)
npm install --offline --no-audit -g "$work/cli/tonarius-tools-cli-1.0.0.tgz"
# Give pnpm its own bin name so the npm prefix does not mask it.
sed -i 's/tonarius-npm-smoke/tonarius-pnpm-smoke/' cli/package.json
(cd cli && npm pack --quiet)
mkdir pnpm-consumer
(
    cd pnpm-consumer
    printf '{"name":"consumer","version":"1.0.0","dependencies":{"tonarius-tools-cli":"file:../cli/tonarius-tools-cli-1.0.0.tgz"}}\n' > package.json
    pnpm install --offline --no-frozen-lockfile
    test "$(./node_modules/.bin/tonarius-pnpm-smoke)" = ok
)
pnpm add --offline -g "$work/cli/tonarius-tools-cli-1.0.0.tgz"

# A wheel built from stdlib alone keeps pip and uv tests offline.
python3 - <<'PY'
from zipfile import ZipFile

for name in ("tonarius_pip_smoke", "tonarius_uv_smoke"):
    info = f"{name}-1.0.dist-info"
    with ZipFile(f"{name}-1.0-py3-none-any.whl", "w") as wheel:
        wheel.writestr(f"{name}.py", "def main():\n    print('ok')\n")
        wheel.writestr(f"{info}/METADATA", f"Metadata-Version: 2.1\nName: {name}\nVersion: 1.0\n")
        wheel.writestr(f"{info}/WHEEL", "Wheel-Version: 1.0\nRoot-Is-Purelib: true\nTag: py3-none-any\n")
        wheel.writestr(f"{info}/entry_points.txt", f"[console_scripts]\n{name.replace('_', '-')}={name}:main\n")
        wheel.writestr(f"{info}/RECORD", "")
PY
python3 -m venv .venv
.venv/bin/pip install --no-index tonarius_pip_smoke-1.0-py3-none-any.whl
test "$(.venv/bin/tonarius-pip-smoke)" = ok
pip install --user --no-index tonarius_pip_smoke-1.0-py3-none-any.whl
uv tool install --offline --no-index tonarius_uv_smoke-1.0-py3-none-any.whl

cd "$HOME/projects"
setup_path "$2"
check_installs

# Test the shim from a fresh clone whose configuration sets the environment.
git init -q "$work/mise-source"
cat > "$work/mise-source/mise.toml" <<EOF
[tools]
node = "${version#v}"
[env]
TONARIUS_MISE_SMOKE = "trusted"
EOF
git -C "$work/mise-source" add mise.toml
git -C "$work/mise-source" -c user.name=Fixture -c user.email=fixture@example.invalid commit -qm fixture
git clone -q "$work/mise-source" "$work/mise-clone"
(
    cd "$work/mise-clone"
    if node --version </dev/null > "$work/mise-untrusted.log" 2>&1; then
        echo "mise ran Node with an untrusted config" >&2
        exit 1
    fi
    grep -F 'not trusted' "$work/mise-untrusted.log"
    mise trust mise.toml
    test "$(node --version)" = "$version"
    test "$(node -p 'process.env.TONARIUS_MISE_SMOKE')" = trusted
)
