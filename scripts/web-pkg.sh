#!/bin/sh
# Build the browser host (crates/se-web) into web/pkg/.
set -eu
cd "$(dirname "$0")/.."

# The bindgen CLI must match the library's version exactly.
version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
bindgen=target/tools/wasm-bindgen-$version/wasm-bindgen
if [ ! -x "$bindgen" ]; then
    mkdir -p "$(dirname "$bindgen")"
    url=https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$version/wasm-bindgen-$version-x86_64-unknown-linux-musl.tar.gz
    curl -fsSL "$url" | tar -xz -C "$(dirname "$bindgen")" --strip-components=1
fi

cargo build -p se-web --target wasm32-unknown-unknown --release
rm -rf web/pkg
"$bindgen" --target web --no-typescript --out-dir web/pkg \
    target/wasm32-unknown-unknown/release/se_web.wasm
