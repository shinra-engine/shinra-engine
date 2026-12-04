#!/bin/sh
# Package a release into dist/shinra-linux-x86_64.tar.gz.
#
# `shinra build` compiles game modules against the engine's `se` crate, so the
# package carries the crate sources beside the binary, plus the prebuilt web
# host so that a games repository can build a site without building the engine.
#
#   release.sh <version>
set -eu
cd "$(dirname "$0")/.."
version=$1
name=shinra-linux-x86_64
dir=dist/$name

sh scripts/web-pkg.sh
cargo build --release -p se-cli

rm -rf "$dir"
mkdir -p "$dir/web" "$dir/scripts"
cp target/release/shinra Cargo.toml Cargo.lock LICENSE "$dir/"
cp -r crates "$dir/"
cp -r web/index.html web/player.js web/pkg "$dir/web/"
cp scripts/site.sh "$dir/scripts/"
echo "$version" > "$dir/VERSION"
tar -czf "dist/$name.tar.gz" -C dist "$name"
