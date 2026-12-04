// Fetch a game's files, hand them to the engine, collect input, drive frames.
// Everything about the game itself happens in Rust (crates/se-web).
//
//   ?game=game3        which game (default: the first)
//   ?render=ghost      which render module (default: the first)
//   ?frames=30         run exactly that many frames and stop, as `shinra shot -n`
import init, { Player } from './pkg/se_web.js';

const $ = id => document.getElementById(id);
const query = new URLSearchParams(location.search);

// Key bits, as crates/se-vm/src/input.rs lays them out.
const letter = c => 1 << (c.charCodeAt(0) - 97);
const KEYS = { ' ': 1 << 26, Enter: 1 << 27, ArrowLeft: 1 << 28, ArrowRight: 1 << 29, ArrowUp: 1 << 30, ArrowDown: 1 << 31 };
const PAD = [['←', KEYS.ArrowLeft], ['↑', KEYS.ArrowUp], ['↓', KEYS.ArrowDown], ['→', KEYS.ArrowRight],
  ['space', KEYS[' ']], ['enter', KEYS.Enter], ...['a', 'd', 'w', 'm', 'g'].map(c => [c, letter(c)])];

// `held` is down now; `tapped` remembers a press shorter than a step.
let held = 0, tapped = 0;
const press = bit => { held |= bit; tapped |= bit; };
const release = bit => { held &= ~bit; };
const bitOf = e => KEYS[e.key] ?? (/^[a-z]$/i.test(e.key) ? letter(e.key.toLowerCase()) : 0);
addEventListener('keydown', e => { const b = bitOf(e); if (b) { press(b); e.preventDefault(); } });
addEventListener('keyup', e => release(bitOf(e)));
for (const [label, bit] of PAD) {
  const b = document.createElement('button');
  b.textContent = label;
  b.onpointerdown = e => { b.setPointerCapture(e.pointerId); b.classList.add('on'); press(bit); };
  b.onpointerup = b.onpointercancel = () => { b.classList.remove('on'); release(bit); };
  $('pad').append(b);
}

const canvas = $('screen');
const mouse = { x: 0, y: 0, down: false, tapped: false };
const move = e => {
  const r = canvas.getBoundingClientRect();
  mouse.x = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  mouse.y = Math.min(1, Math.max(0, (e.clientY - r.top) / r.height));
};
canvas.onpointerdown = e => { canvas.setPointerCapture(e.pointerId); move(e); mouse.down = mouse.tapped = true; };
canvas.onpointermove = move;
canvas.onpointerup = canvas.onpointercancel = () => { mouse.down = false; };

// What an automated check reads.
const se = window.se = { ready: false, error: null };

async function bytes(path) {
  const r = await fetch(path, { cache: 'no-store' });
  if (!r.ok) throw new Error(`${path}: HTTP ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
}

async function main() {
  const games = JSON.parse(new TextDecoder().decode(await bytes('games/index.json')));
  const at = Math.max(0, games.findIndex(g => g.name === query.get('game')));
  const game = games[at];
  $('name').textContent = game.name;
  // The "swipe": a different game is a different contract, so start over.
  const go = d => { location.search = '?game=' + games[(at + d + games.length) % games.length].name; };
  $('prev').onclick = () => go(-1);
  $('next').onclick = () => go(1);

  if (!navigator.gpu) throw new Error('this browser has no WebGPU');
  await init();
  const dir = `games/${game.name}/`;
  const player = new Player(await bytes(dir + 'contract.wasm'));
  const render = game.render.find(r => r === query.get('render')) ?? game.render[0];
  player.load('game', game.game[0], await bytes(`${dir}game/${game.game[0]}.wasm`));
  player.load('process', 'process', await bytes(dir + 'process/process.wasm'));
  player.load('render', render, await bytes(`${dir}render/${render}.wasm`));
  await player.start(canvas, new TextDecoder().decode(await bytes(dir + 'contract.wgsl')));
  for (const [id, name] of game.assets.entries()) {
    player.asset(id, name, await bytes(`${dir}asset/${name}.wasm`));
  }
  se.player = player;
  se.backend = player.backend();
  const status = extra => {
    $('status').textContent = `wgpu backend: ${se.backend}\nrender: ${render}  gpu errors: ${player.gpu_errors()}\n${extra}`;
  };

  if (query.has('frames')) {
    player.run_frames(Number(query.get('frames')));
    se.pixels = await player.pixels();
    status(`stopped after ${player.frames()} frames`);
    se.ready = true;
    return;
  }

  let last = performance.now(), shown = 0, cpu = 0, total = 0, since = last;
  const tick = async now => {
    try {
      const dt = Math.max(0, now - last) / 1000;
      last = now;
      const t0 = performance.now();
      const steps = player.frame(dt, held | tapped, mouse.x, mouse.y, mouse.down || mouse.tapped);
      const t1 = performance.now();
      if (steps) { tapped = 0; mouse.tapped = false; }
      await player.done();
      cpu += t1 - t0;
      total += performance.now() - t0;
      shown++;
      if (now - since >= 1000) {
        se.stats = { fps: shown * 1000 / (now - since), cpuMs: cpu / shown, frameMs: total / shown,
          frames: player.frames(), gpuErrors: player.gpu_errors() };
        status(`${se.stats.fps.toFixed(1)} fps  cpu ${se.stats.cpuMs.toFixed(1)} ms  with gpu ${se.stats.frameMs.toFixed(1)} ms  step ${se.stats.frames}`);
        shown = cpu = total = 0;
        since = now;
      }
      se.ready = true;
      requestAnimationFrame(tick);
    } catch (e) {
      fail(e);
    }
  };
  status('running');
  requestAnimationFrame(tick);
}

function fail(e) {
  se.error = String(e?.message ?? e);
  console.error(se.error);
  $('status').innerHTML = '';
  const s = document.createElement('span');
  s.className = 'err';
  s.textContent = se.error;
  $('status').append(s);
}

main().catch(fail);
