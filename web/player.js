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

// Each file is fetched once per page; the preloader and the player share it.
// `no-cache` revalidates, so a reload picks up a new deployment.
const files = new Map();
function bytes(path) {
  let f = files.get(path);
  if (!f) {
    f = fetch(path, { cache: 'no-cache' }).then(async r => {
      if (!r.ok) throw new Error(`${path}: HTTP ${r.status}`);
      return new Uint8Array(await r.arrayBuffer());
    });
    f.catch(() => files.delete(path));
    files.set(path, f);
  }
  return f;
}

const renderOf = game => game.render.find(r => r === query.get('render')) ?? game.render[0];

// Every file `start` reads for a game.
const filesOf = game => ['contract.wasm', 'contract.wgsl', `game/${game.game[0]}.wasm`, 'process/process.wasm',
  `render/${renderOf(game)}.wasm`, ...game.assets.map(a => `asset/${a}.wasm`)].map(f => `games/${game.name}/${f}`);

// One file at a time, so the game being played keeps the bandwidth it needs.
// A failure here is left for `start` to report if that game is opened.
async function preload(games) {
  for (const path of games.flatMap(filesOf)) await bytes(path).catch(() => {});
}

let games = [], at = 0;
// `turn` goes up on every switch; a running game stops when it is not its own.
let turn = 0, running = Promise.resolve();
// The engine's own wasm, loading while the first game's files do.
let engine;

async function start(mine) {
  const game = games[at];
  const neighbours = [1, -1].map(d => games[(at + d + games.length) % games.length]).filter(g => g !== game);
  $('name').textContent = game.name;
  $('status').textContent = 'loading…';
  await Promise.all([engine, ...filesOf(game).map(bytes)]);
  if (mine !== turn) return;
  const dir = `games/${game.name}/`;
  const player = new Player(await bytes(dir + 'contract.wasm'));
  try {
    await play(mine, game, player, neighbours);
  } finally {
    if (se.player === player) se.player = null;
    player.free();
  }
}

async function play(mine, game, player, neighbours) {
  const dir = `games/${game.name}/`;
  const render = renderOf(game);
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
  status('running');
  while (mine === turn) {
    const now = await new Promise(requestAnimationFrame);
    if (mine !== turn) break;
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
    if (!se.ready) {
      se.ready = true;
      // This game is on screen: fetch the ones a swipe would open.
      preload(neighbours).then(() => { if (mine === turn) se.preloaded = neighbours.map(g => g.name); });
    }
  }
}

// Stop the running game, then start the current one: one at a time, so two
// games never hold the canvas together.
function open() {
  const mine = ++turn;
  Object.assign(se, { ready: false, error: null, stats: null, preloaded: null });
  held = tapped = 0;
  running = running.then(() => (mine === turn ? start(mine) : undefined)).catch(fail);
}

// The "swipe": a different game is a different contract, so a new Player.
function go(d) {
  at = (at + d + games.length) % games.length;
  history.pushState(null, '', '?game=' + games[at].name);
  open();
}

const pick = () => {
  const name = new URLSearchParams(location.search).get('game');
  at = Math.max(0, games.findIndex(g => g.name === name));
  open();
};

async function main() {
  games = JSON.parse(new TextDecoder().decode(await bytes('games/index.json')));
  $('prev').onclick = () => go(-1);
  $('next').onclick = () => go(1);
  addEventListener('popstate', pick);
  if (!navigator.gpu) throw new Error('this browser has no WebGPU');
  engine = init();
  pick();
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
