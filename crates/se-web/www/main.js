// se-web harness (story-305 T4). Nothing here builds a game: it fetches
// already-compiled bytes from ./build (see README.md) and hands them to
// se-web, the same division epic-228's doc draws between the toolchain and
// the host.
import init, { Game } from './se_web.js';

const statusEl = document.getElementById('status');
function log(msg) {
  statusEl.textContent += msg + '\n';
  console.log(msg);
}

async function fetchBytes(path) {
  const res = await fetch(path);
  if (!res.ok) throw new Error(`fetching ${path}: ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

// game7 (no mesh/texture assets, so Game::create needs no asset-loading
// path yet) is this task's first proof target, placed by shinra build's
// own default output layout. T5 is responsible for building it and
// deciding how the Playwright container parameterizes/serves it.
const BASE = './build';
const GAME = { game: 'game7', process: 'process', render: 'mirror' };

async function main() {
  log('loading se-web...');
  await init();

  log(`fetching ${GAME.game} build output...`);
  const [contractWasm, gameWasm, processWasm, renderWasm, contractWgsl] = await Promise.all([
    fetchBytes(`${BASE}/contract.wasm`),
    fetchBytes(`${BASE}/game/${GAME.game}.wasm`),
    fetchBytes(`${BASE}/process/${GAME.process}.wasm`),
    fetchBytes(`${BASE}/render/${GAME.render}.wasm`),
    fetch(`${BASE}/contract.wgsl`).then((r) => r.text()),
  ]);

  // The render module carries its own se.wgsl section -- discovered the
  // same way the native host discovers it (se_contract::wasm::section),
  // through the Web API's own custom-section reflection instead of a Rust
  // wasm-parsing crate.
  const renderModule = await WebAssembly.compile(renderWasm);
  const sections = WebAssembly.Module.customSections(renderModule, 'se.wgsl');
  if (sections.length !== 1) {
    throw new Error(`render/${GAME.render}.wasm carries ${sections.length} se.wgsl sections, want 1`);
  }
  const seWgsl = new TextDecoder().decode(sections[0]);
  const wgsl = `${contractWgsl}\n${seWgsl}`;

  const canvas = document.getElementById('canvas');
  log('creating Game...');
  const game = await Game.create(canvas, contractWasm, gameWasm, processWasm, renderWasm, wgsl);
  log('running.');

  let frame = 0;
  function loop() {
    game.tick(frame++);
    requestAnimationFrame(loop);
  }
  requestAnimationFrame(loop);
}

main().catch((e) => {
  const msg = `error: ${e}`;
  console.error(msg);
  statusEl.textContent += msg + '\n';
});
