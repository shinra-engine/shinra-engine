#!/bin/sh
# Build the browser host and every example game into web/, then serve it with
# any static server, e.g. `python3 -m http.server -d web 8765`.
#
#   scripts/web.sh                     EXAMPLES defaults to ../shinra-examples
#
# On an Android device or emulator, `adb reverse tcp:8765 tcp:8765` makes
# http://localhost:8765/ reach this machine, and localhost counts as the secure
# context WebGPU requires. See docs/web.md for the Chrome flags an emulator needs.
set -eu
cd "$(dirname "$0")/.."
EXAMPLES=$(cd "${EXAMPLES:-../shinra-examples}" && pwd)

# The bindgen CLI must match the library's version exactly.
version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
bindgen=target/tools/wasm-bindgen-$version/wasm-bindgen
if [ ! -x "$bindgen" ]; then
    mkdir -p "$(dirname "$bindgen")"
    url=https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$version/wasm-bindgen-$version-x86_64-unknown-linux-musl.tar.gz
    curl -fsSL "$url" | tar -xz -C "$(dirname "$bindgen")" --strip-components=1
fi

cargo build -p se-web --target wasm32-unknown-unknown --release
rm -rf web/pkg web/games
"$bindgen" --target web --no-typescript --out-dir web/pkg \
    target/wasm32-unknown-unknown/release/se_web.wasm

mkdir -p web/games
index=web/games/index.json
printf '[' > "$index"
comma=
# A sorted JSON list of the module names in a category, e.g. "ghost","solid".
names() { ls "$1" 2>/dev/null | sed -n 's/\.wasm$//p' | LC_ALL=C sort | sed 's/.*/"&"/' | paste -sd, -; }
for src in "$EXAMPLES"/*/; do
    [ -f "$src/contract.wit" ] || continue
    name=$(basename "$src")
    out=web/games/$name
    cargo run -q -p se-cli -- build "$src" --out "$out" --release
    rm -rf "$out/.gen"
    printf '%s\n {"name":"%s","game":[%s],"render":[%s],"assets":[%s]}' "$comma" "$name" \
        "$(names "$out/game")" "$(names "$out/render")" "$(names "$out/asset")" >> "$index"
    comma=,
done
printf '\n]\n' >> "$index"
echo "built web/ with: $(ls web/games | grep -v index.json | tr '\n' ' ')"
