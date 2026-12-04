#!/bin/sh
# Build a static site that plays a directory of games.
#
#   site.sh <games-dir> <out-dir>
#
# Runs from a source checkout (after web-pkg.sh) or from an unpacked release,
# which carries a prebuilt `shinra` and web/pkg. Either way rustc with the
# wasm32-unknown-unknown target is needed to build the game modules.
set -eu
engine=$(cd "$(dirname "$0")/.." && pwd)
games=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)

shinra() {
    if [ -x "$engine/shinra" ]; then
        SHINRA_ENGINE="$engine" "$engine/shinra" "$@"
    else
        cargo run -q --manifest-path "$engine/Cargo.toml" -p se-cli -- "$@"
    fi
}

if [ "$out" != "$engine/web" ]; then
    cp -r "$engine/web/index.html" "$engine/web/player.js" "$engine/web/pkg" "$out/"
fi

rm -rf "$out/games"
mkdir -p "$out/games"
index=$out/games/index.json
printf '[' > "$index"
comma=
# A sorted JSON list of the module names in a category, e.g. "ghost","solid".
names() { ls "$1" 2>/dev/null | sed -n 's/\.wasm$//p' | LC_ALL=C sort | sed 's/.*/"&"/' | paste -sd, -; }
for src in "$games"/*/; do
    [ -f "$src/contract.wit" ] || continue
    name=$(basename "$src")
    dir=$out/games/$name
    shinra build "$src" --out "$dir" --release
    rm -rf "$dir/.gen"
    printf '%s\n {"name":"%s","game":[%s],"render":[%s],"assets":[%s]}' "$comma" "$name" \
        "$(names "$dir/game")" "$(names "$dir/render")" "$(names "$dir/asset")" >> "$index"
    comma=,
done
printf '\n]\n' >> "$index"
[ -n "$comma" ] || { echo "site.sh: no games in $games" >&2; exit 1; }
echo "built $out"
