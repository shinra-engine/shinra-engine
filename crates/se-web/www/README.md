# se-web harness (story-305 T4)

Not served or built automatically yet — that wiring is story-305's T5.
To try it by hand:

```bash
# 1. se-web's own wasm-bindgen glue, next to this file.
cargo build -p se-web --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir crates/se-web/www \
  target/wasm32-unknown-unknown/debug/se_web.wasm

# 2. game7's compiled modules, at crates/se-web/www/build/ (main.js's
#    hardcoded first proof target -- no mesh/texture assets, so Game::create
#    needs no asset-loading path yet).
cargo run -p se-cli --bin shinra -- build "$SHINRA_EXAMPLES/game7" \
  -o crates/se-web/www/build

# 3. serve this directory (fetch() needs http(s), not file://) and open it.
python3 -m http.server --directory crates/se-web/www 8000
```

Untested against a real browser as of this task (no Playwright/Chromium
container exists yet) — `se_web.wasm` and `build/` are both `.gitignore`d
build output, not checked in.
