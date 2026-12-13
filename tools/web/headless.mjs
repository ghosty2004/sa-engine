#!/usr/bin/env node
// Headless evidence run of the web build (WEB-1): starts Chromium offscreen (its own profile under target/), opens the
// page served by tools/web/serve.sh, and drives it over the DevTools protocol (no puppeteer): screenshots, status
// polling, and real keyboard events (Input.dispatchKeyEvent reaches the page's keydown listener, the same path as a
// physical key).
//
//   node tools/web/headless.mjs --url 'http://localhost:8642/?autostart=1' --out target/web1-evidence/run1 \
//        [--seconds 240] [--every 10] [--walk-after 8 --walk-for 12] [--enter-every 0] [--chrome chromium]
//        [--frames N]
//
// --walk-after S: S seconds after gGameState first reaches IDLE (in game), W goes down for --walk-for seconds; or
// --walk 'w:20,wa:6,w:10,wd:6,w:20': held key sets and seconds, in order (real key events): W/A/S/D, j or h = left
// Shift (jump; SA:MP class selection's spawn), p = Space (sprint), n / b = right / left arrow (SA:MP class selection),
// y = Y (the game's "allow" answer when a mod asks to reach a server).
// --enter-every S: presses Enter every S seconds until the game is in IDLE (menus) with real key events.
// --walk letters l / r: mouse-look left / right while that segment lasts (a real click on the canvas first locks the
// pointer, then real mouse moves; the page does not pass that click to the game).
// --pointer 'S:X:Y[:click],...': S seconds after gGameState first reaches IDLE, real mouse moves to the game client
// position (X, Y) (scaled to the canvas on the page); with `click` a real left click there (press, 80 ms, release).
// The page passes them to the game while the SA:MP UI shows its cursor (dialogs, class-selection panel) or in menus.
// --teleport 'S:X:Y:Z[:HEADING],...': S seconds after gGameState first reaches IDLE, the player is moved to (X, Y, Z)
// (window.saGame.teleport: SA_GAME_TELEPORT a few iterations later), to force streaming in new areas (RENDER-2 R2a
// measurements).
// --mod-storage 'MOD/KEY=VALUE;...': the mods' stored settings before the page opens (e.g. the graphics mod's
// 'graphics/msaa=4;graphics/anisotropy=16;graphics/frame_limit=30'; the page needs ?mods=graphics).
// --screencast: records the page (status line included) with Page.startScreencast into OUT/cast/ (JPEG frames +
// frames.jsonl with their times, events.jsonl with the status timeline); tools/web/make_video.py assembles an MP4.
// --audio: Chromium may start audio without a gesture (--autoplay-policy=no-user-gesture-required); the page's audio
// output is tapped (open the page with ?audiotap=1) every 2 s into OUT/audio.wav (44.1 kHz stereo 16-bit; derived from
// the user's game files: never commit it) and each chunk's RMS / peak (dBFS) goes to OUT/audio-rms.tsv with the game
// state and phase.
import { spawn } from 'node:child_process';
import { mkdirSync, writeFileSync, appendFileSync, readFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';

const arg = (k, d) => {
  const i = process.argv.indexOf(`--${k}`);
  return i > 0 ? process.argv[i + 1] : d;
};
const url = arg('url', 'http://localhost:8642/?autostart=1');
const out = arg('out', 'target/web1-evidence/run');
const seconds = Number(arg('seconds', '240'));
const every = Number(arg('every', '10'));
const walkAfter = arg('walk-after') !== undefined ? Number(arg('walk-after')) : null;
const walkFor = Number(arg('walk-for', '10'));
const walkPlan = (arg('walk', '') || `w:${walkFor}`).split(',').map((x) => {
  const [k, d] = x.split(':');
  return { keys: [...k.toLowerCase()], secs: Number(d) };
});
const walkTotal = walkPlan.reduce((a, p) => a + p.secs, 0);
const lookPx = Number(arg('look-px', '40'));
// w a s d; j / h = left Shift (jump, SA:MP spawn), p = Space (sprint), n / b = right / left arrow
const KEYS = { w: ['KeyW', 'w', 87], a: ['KeyA', 'a', 65], s: ['KeyS', 's', 83], d: ['KeyD', 'd', 68], j: ['ShiftLeft', 'Shift', 16], h: ['ShiftLeft', 'Shift', 16], p: ['Space', ' ', 32], n: ['ArrowRight', 'ArrowRight', 39], b: ['ArrowLeft', 'ArrowLeft', 37], y: ['KeyY', 'y', 89] };
const pointerPlan = (arg('pointer', '') || '').split(',').filter(Boolean).map((x) => {
  const [secs, px, py, click] = x.split(':');
  return { secs: Number(secs), x: Number(px), y: Number(py), click: click === 'click', done: false };
});
const teleportPlan = (arg('teleport', '') || '').split(',').filter(Boolean).map((x) => {
  const [secs, tx, ty, tz, th] = x.split(':').map(Number);
  return { secs, x: tx, y: ty, z: tz, h: th || 0, done: false };
});
// --resize 'S:W:H,...': S seconds after gGameState first reaches IDLE, the page's viewport becomes W x H (the window
// resized; with ?full=1 the canvas follows it, and the resolution mod asks for that size)
const resizePlan = (arg('resize', '') || '').split(',').filter(Boolean).map((x) => {
  const [secs, w, h] = x.split(':').map(Number);
  return { secs, w, h, done: false };
});
let held = new Set();
let locked = false, mx = 0, my = 0;
const enterEvery = Number(arg('enter-every', '0'));
// --frames N: the run ends once the iteration-keyed SA_GAME_* scripts' clock (the iterations that were not the frame
// limiter's waits) reaches N
const frameLimit = Number(arg('frames', '0'));
const menuMouse = arg('menu-mouse') !== undefined ? Number(arg('menu-mouse')) : null;
let menuMoused = false;
const chrome = arg('chrome', 'chromium');
const port = Number(arg('port', '9333'));
const audioOn = process.argv.includes('--audio');
const extraFlags = [...(arg('flags', '') || '').split(' ').filter(Boolean), ...(audioOn ? ['--autoplay-policy=no-user-gesture-required'] : [])];
mkdirSync(out, { recursive: true });
const logFile = `${out}/log.txt`;
writeFileSync(logFile, '');
const note = (s) => {
  console.log(s);
  appendFileSync(logFile, s + '\n');
};

// --gpu swiftshader (default: CPU WebGL2 / WebGPU), vulkan (WebGL2 through ANGLE on the machine's GPU; no WebGPU
// adapter), native (WebGL2 through ANGLE/Vulkan and WebGPU on the machine's GPU through Dawn/Vulkan). All offscreen.
function gpuFlags(g) {
  if (g === 'swiftshader') return ['--use-angle=swiftshader', '--use-webgpu-adapter=swiftshader'];
  if (g === 'native') return ['--use-gl=angle', '--use-angle=vulkan'];
  return ['--use-angle=vulkan', '--enable-features=Vulkan,VulkanFromANGLE'];
}
const flags = [
  '--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${process.cwd()}/target/web1-chrome-${port}`,
  '--no-first-run', '--no-default-browser-check', '--enable-unsafe-webgpu', '--enable-features=Vulkan',
  '--ignore-gpu-blocklist', ...gpuFlags(arg('gpu', 'swiftshader')), `--window-size=${arg('window', '820,700')}`, ...extraFlags, 'about:blank',
];
const proc = spawn(chrome, flags, { stdio: ['ignore', 'ignore', 'pipe'] });
proc.stderr.on('data', (d) => appendFileSync(`${out}/chrome-stderr.txt`, d));
const kill = () => { try { proc.kill('SIGTERM'); } catch {} };
process.on('exit', kill);

let ver;
for (let i = 0; i < 50 && !ver; i++) {
  await sleep(200);
  try { ver = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); } catch {}
}
if (!ver) { note('chromium did not start'); process.exit(1); }
const ws = new WebSocket(ver.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r, { once: true }));
let nextId = 1;
const waiting = new Map();
const handlers = [];
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m);
    waiting.delete(m.id);
  } else for (const h of handlers) h(m);
});
const send = (method, params = {}, sessionId) => new Promise((res) => {
  const id = nextId++;
  waiting.set(id, res);
  ws.send(JSON.stringify({ id, method, params, sessionId }));
});

const { result: { targetId } } = await send('Target.createTarget', { url: 'about:blank' });
const { result: { sessionId } } = await send('Target.attachToTarget', { targetId, flatten: true });
const s = (m, p) => send(m, p, sessionId);
await s('Page.enable');
await s('Runtime.enable');
handlers.push((m) => {
  if (m.method === 'Runtime.exceptionThrown') note(`page exception: ${JSON.stringify(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text)}`);
});
{
  // --window W,H (the page's viewport too), --dpr N (the device pixel ratio)
  const [vw, vh] = arg('window', '820,700').split(',').map(Number);
  await s('Emulation.setDeviceMetricsOverride', { width: vw, height: vh, deviceScaleFactor: Number(arg('dpr', '1')), mobile: false });
}
const cast = process.argv.includes('--screencast');
const castDir = `${out}/cast`;
let castN = 0;
if (cast) {
  mkdirSync(castDir, { recursive: true });
  writeFileSync(`${castDir}/frames.jsonl`, '');
  writeFileSync(`${castDir}/events.jsonl`, '');
  handlers.push((m) => {
    if (m.method !== 'Page.screencastFrame' || m.sessionId !== sessionId) return;
    const file = `f${String(castN++).padStart(6, '0')}.jpg`;
    writeFileSync(`${castDir}/${file}`, Buffer.from(m.params.data, 'base64'));
    appendFileSync(`${castDir}/frames.jsonl`, JSON.stringify({ file, ts: m.params.metadata.timestamp ?? Date.now() / 1000 }) + '\n');
    send('Page.screencastFrameAck', { sessionId: m.params.sessionId }, sessionId);
  });
  await s('Page.startScreencast', { format: 'jpeg', quality: 85, maxWidth: 820, maxHeight: 700, everyNthFrame: 1 });
}
const castEvent = (e) => { if (cast) appendFileSync(`${castDir}/events.jsonl`, JSON.stringify({ ts: Date.now() / 1000, ...e }) + '\n'); };
{
  // --mod-storage 'MOD/KEY=VALUE;...': written into the mods' storage (web/mods.js: IndexedDB `sa-mod-storage`) from a
  // page of the same origin before the game's page opens, e.g. 'graphics/msaa=4;graphics/anisotropy=16'
  const seed = arg('mod-storage', '');
  if (seed) {
    await s('Page.navigate', { url: `${new URL(url).origin}/README.md` });
    await sleep(1000);
    const entries = seed.split(';').filter(Boolean).map((e) => { const i = e.indexOf('='); return [e.slice(0, i), e.slice(i + 1)]; });
    const r = await s('Runtime.evaluate', { awaitPromise: true, returnByValue: true, expression: `new Promise((res, rej) => {
      const open = indexedDB.open('sa-mod-storage', 1);
      open.onupgradeneeded = () => open.result.createObjectStore('kv');
      open.onerror = () => rej(String(open.error));
      open.onsuccess = () => {
        const tx = open.result.transaction('kv', 'readwrite');
        for (const [k, v] of ${JSON.stringify(entries)}) tx.objectStore('kv').put(new TextEncoder().encode(v), k);
        tx.oncomplete = () => { open.result.close(); res('ok'); };
        tx.onerror = () => rej(String(tx.error));
      };
    })` });
    note(`mod storage: ${entries.map(([k, v]) => `${k}=${v}`).join(', ')}: ${r.result?.result?.value ?? JSON.stringify(r.result?.exceptionDetails?.exception?.description)}`);
  }
}
await s('Page.navigate', { url });
castEvent({ event: 'navigate' });

const evalJs = async (expr) => (await s('Runtime.evaluate', { expression: expr, returnByValue: true })).result?.result?.value;
const shot = async (name) => {
  const rect = JSON.parse((await evalJs('JSON.stringify(document.getElementById("screen").getBoundingClientRect())')) ?? '{"x":0,"y":0,"width":800,"height":600}');
  const full = process.argv.includes('--full-page');
  const [ww, wh] = arg('window', '820,700').split(',').map(Number);
  const clip = full ? { x: 0, y: 0, width: ww, height: wh, scale: 1 } : { x: rect.x, y: rect.y, width: rect.width, height: rect.height, scale: 1 };
  // a canvas the compositor cannot show (headless with a real GPU) can stall the capture: give up after 5 s
  const r = await Promise.race([s('Page.captureScreenshot', { format: 'png', clip }), sleep(Number(arg("shot-timeout", "5")) * 1000).then(() => ({}))]);
  if (r.result?.data) {
    writeFileSync(`${out}/${name}.png`, Buffer.from(r.result.data, 'base64'));
    note(`screenshot ${out}/${name}.png`);
  }
};
const key = (type, code, keyName, vk) => s('Input.dispatchKeyEvent', { type, code, key: keyName, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk });

// --stack-on-hang S: when the status has not changed for S seconds (a main-loop iteration that does not return), the
// worker is paused through the debugger and its call stack (wasm function names) is written to the log.
const hangSecs = Number(arg('stack-on-hang', '0'));
const workers = [];
handlers.push((m) => {
  if (m.method === 'Target.attachedToTarget' && m.params.targetInfo.type === 'worker') workers.push(m.params.sessionId);
});
await s('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
async function dumpStacks(tag) {
  const { result } = await send('Target.getTargets');
  for (const ti of result.targetInfos.filter((x) => x.type === 'worker' && !x.attached)) {
    const r = await send('Target.attachToTarget', { targetId: ti.targetId, flatten: true });
    if (r.result?.sessionId) workers.push(r.result.sessionId);
  }
  note(`${tag}: ${workers.length} worker session(s)`);
  for (const ws of workers) {
    const paused = new Promise((res) => handlers.push((m) => { if (m.method === 'Debugger.paused' && m.sessionId === ws) res(m.params); }));
    await send('Debugger.enable', {}, ws);
    await send('Debugger.pause', {}, ws);
    const p = await Promise.race([paused, sleep(120000).then(() => null)]);
    if (!p) { note(`${tag}: worker did not pause`); continue; }
    note(`${tag}: worker stack:\n` + p.callFrames.map((f) => `  ${f.functionName}`).join('\n'));
    await send('Debugger.resume', {}, ws);
  }
}
// the audio tap: raw PCM appended to OUT/audio.raw, one RMS row per chunk in OUT/audio-rms.tsv
let lastTap = 0;
if (audioOn) {
  writeFileSync(`${out}/audio.raw`, Buffer.alloc(0));
  writeFileSync(`${out}/audio-delay.tsv`, 't\tring_ms\ttarget_ms\tbase_ms\toutput_ms\ttotal_ms\tunderruns\n');
  writeFileSync(`${out}/audio-rms.tsv`, 't\tstate\tphase\tctx\tseconds\trms_dbfs\tpeak_dbfs\tunderruns\n');
}
const db = (v) => (v > 0 ? (20 * Math.log10(v)).toFixed(1) : '-inf');
async function tapAudio(t, phase) {
  const r = await s('Runtime.evaluate', { expression: 'window.saGame?.audioTap ? window.saGame.audioTap() : null', awaitPromise: true, returnByValue: true });
  const v = r.result?.result?.value;
  if (!v) return;
  const buf = Buffer.from(v.pcm, 'base64');
  appendFileSync(`${out}/audio.raw`, buf);
  let sum = 0, peak = 0;
  const n = buf.length / 2;
  for (let i = 0; i < n; i++) {
    const x = buf.readInt16LE(i * 2) / 32768;
    sum += x * x;
    peak = Math.max(peak, Math.abs(x));
  }
  const rms = n ? Math.sqrt(sum / n) : 0;
  const d = JSON.parse((await evalJs('JSON.stringify(window.saGame?.audio ?? {})')) ?? '{}');
  appendFileSync(`${out}/audio-delay.tsv`, `${t.toFixed(1)}\t${d.ringMs}\t${d.targetMs}\t${d.baseMs}\t${d.outputMs}\t${d.totalMs}\t${d.underruns}\n`);
  appendFileSync(`${out}/audio-rms.tsv`, `${t.toFixed(1)}\t${v.state}\t${phase}\t${v.ctx}\t${(n / 2 / 44100).toFixed(2)}\t${db(rms)}\t${db(peak)}\t${v.underruns}\n`);
}
function writeWav() {
  const raw = readFileSync(`${out}/audio.raw`);
  const h = Buffer.alloc(44);
  h.write('RIFF', 0); h.writeUInt32LE(36 + raw.length, 4); h.write('WAVE', 8); h.write('fmt ', 12);
  h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(2, 22); h.writeUInt32LE(44100, 24);
  h.writeUInt32LE(44100 * 4, 28); h.writeUInt16LE(4, 32); h.writeUInt16LE(16, 34); h.write('data', 36); h.writeUInt32LE(raw.length, 40);
  writeFileSync(`${out}/audio.wav`, Buffer.concat([h, raw]));
  note(`audio: ${out}/audio.wav (${(raw.length / 4 / 44100).toFixed(1)} s), per-chunk levels in ${out}/audio-rms.tsv`);
}
let lastChange = Date.now(), lastStatusText = '', lastProgressText = '', dumped = false, lastProgressNote = -10;

const t0 = Date.now();
let lastShot = -every, inGameAt = null, walking = false, walked = false, lastEnter = 0, logsSeen = 0, lastState = -1;
while ((Date.now() - t0) / 1000 < seconds) {
  await sleep(500);
  const t = (Date.now() - t0) / 1000;
  const st = (await evalJs('JSON.stringify(window.saGame?.status ?? {})')) ?? '{}';
  const pr = (await evalJs('JSON.stringify(window.saGame?.progress ?? {})')) ?? '{}';
  if (pr !== lastProgressText) { lastProgressText = pr; lastChange = Date.now(); if (t - lastProgressNote >= 5) { lastProgressNote = t; note(`t=${t.toFixed(1)} s: progress ${pr}`); } }
  const logs = (await evalJs(`JSON.stringify((window.saGame?.logs ?? []).slice(Math.max(0, ${logsSeen} - (window.saGame?.logBase ?? 0))))`)) ?? '[]';
  const ls = JSON.parse(logs);
  logsSeen = Math.max(logsSeen, (await evalJs('window.saGame?.logBase ?? 0')) ?? 0) + ls.length;
  for (const l of ls) appendFileSync(`${out}/game-log.txt`, l + '\n');
  const status = JSON.parse(st);
  const panicMsg = await evalJs('window.saGame?.panic ?? null');
  if (panicMsg) {
    note(`t=${t.toFixed(1)} s: PANIC ${panicMsg}`);
    await shot(`panic-t${Math.round(t)}`);
    break;
  }
  if (st !== lastStatusText) { lastStatusText = st; lastChange = Date.now(); castEvent({ status }); }
  if (hangSecs > 0 && !dumped && (Date.now() - lastChange) / 1000 > hangSecs) {
    dumped = true;
    await dumpStacks(`t=${t.toFixed(1)} s: no status change for ${hangSecs} s`);
    await shot(`hang-t${Math.round(t)}`);
  }
  if (status.state !== lastState) {
    note(`t=${t.toFixed(1)} s: gGameState ${lastState} -> ${status.state} (${JSON.stringify(status)})`);
    if (lastState !== -1) await shot(`state-${status.state}-t${Math.round(t)}`);
    lastState = status.state;
  }
  if (status.error || status.done) {
    note(`t=${t.toFixed(1)} s: ${status.error ?? status.done}`);
    await shot(`end-t${Math.round(t)}`);
    break;
  }
  if (status.state === 9 && inGameAt === null) inGameAt = t;
  if (frameLimit > 0 && status.scriptClock >= frameLimit) {
    note(`t=${t.toFixed(1)} s: script clock ${status.scriptClock} (--frames ${frameLimit})`);
    break;
  }
  // --menu-mouse S: S seconds after the page opened, while in the menus, real mouse moves across the picture (no
  // pointer lock: the page passes the position to the game), then a screenshot of the menu cursor
  if (menuMouse !== null && !menuMoused && status.state === 7 && t >= menuMouse) {
    menuMoused = true;
    const r = JSON.parse(await evalJs('JSON.stringify(document.getElementById("screen").getBoundingClientRect())'));
    for (let i = 0; i <= 20; i++) {
      await s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: r.x + r.width * (0.2 + 0.03 * i), y: r.y + r.height * (0.3 + 0.015 * i) });
      await sleep(60);
    }
    await sleep(500);
    note(`t=${t.toFixed(1)} s: menu mouse moved (real mouse events, no pointer lock)`);
    await shot(`menu-mouse-t${Math.round(t)}`);
  }
  if (enterEvery > 0 && status.state !== 9 && t - lastEnter >= enterEvery && status.phase === 'running') {
    lastEnter = t;
    castEvent({ event: 'enter' });
    await key('keyDown', 'Enter', 'Enter', 13);
    await sleep(150);
    await key('keyUp', 'Enter', 'Enter', 13);
    note(`t=${t.toFixed(1)} s: Enter (real key event)`);
  }
  for (const p of teleportPlan) {
    if (p.done || inGameAt === null || t - inGameAt < p.secs) continue;
    p.done = true;
    await evalJs(`window.saGame?.teleport?.(${p.x}, ${p.y}, ${p.z}, ${p.h})`);
    note(`t=${t.toFixed(1)} s: teleport to (${p.x}, ${p.y}, ${p.z})`);
  }
  for (const p of resizePlan) {
    if (p.done || inGameAt === null || t - inGameAt < p.secs) continue;
    p.done = true;
    await s('Emulation.setDeviceMetricsOverride', { width: p.w, height: p.h, deviceScaleFactor: Number(arg('dpr', '1')), mobile: false });
    note(`t=${t.toFixed(1)} s: viewport ${p.w} x ${p.h}`);
  }
  for (const p of pointerPlan) {
    if (p.done || inGameAt === null || t - inGameAt < p.secs) continue;
    p.done = true;
    const r = JSON.parse(await evalJs('(() => { const c = document.getElementById("screen"); const b = c.getBoundingClientRect(); return JSON.stringify({ x: b.x, y: b.y, w: b.width, h: b.height, cw: c.width, ch: c.height }); })()'));
    const px = r.x + (p.x + 0.5) * r.w / r.cw, py = r.y + (p.y + 0.5) * r.h / r.ch;
    // a short approach from the left so the page sees several moves, then the target
    for (let i = 4; i >= 0; i--) {
      await s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: px - i * 6, y: py });
      await sleep(30);
    }
    castEvent({ event: `pointer ${p.x},${p.y}${p.click ? ' click' : ''}` });
    if (p.click) {
      await s('Input.dispatchMouseEvent', { type: 'mousePressed', x: px, y: py, button: 'left', clickCount: 1 });
      await sleep(80);
      await s('Input.dispatchMouseEvent', { type: 'mouseReleased', x: px, y: py, button: 'left', clickCount: 1 });
    }
    note(`t=${t.toFixed(1)} s: pointer to (${p.x}, ${p.y})${p.click ? ' + left click' : ''} (real mouse events; uiCursor ${status.uiCursor})`);
    await sleep(300);
    await shot(`pointer-${p.x}x${p.y}${p.click ? '-click' : ''}-t${Math.round(t)}`);
  }
  if (walkAfter !== null && inGameAt !== null && !walking && !walked && t - inGameAt >= walkAfter) {
    await shot(`walk-before-t${Math.round(t)}`);
    walking = t;
    note(`t=${t.toFixed(1)} s: walk starts (${arg('walk', '') || `w:${walkFor}`}, real key events)`);
  }
  if (walking !== false && !walked) {
    // the key set of the plan segment at this time; keys leave and join with real key events
    let at = t - walking, want = [];
    for (const p of walkPlan) {
      if (at < p.secs) { want = p.keys; break; }
      at -= p.secs;
    }
    const look = want.includes('l') ? -1 : want.includes('r') ? 1 : 0;
    want = want.filter((k) => KEYS[k]);
    if (look && !locked) {
      // a real click on the canvas: the page asks for pointer lock (and does not pass this click to the game)
      const r = JSON.parse(await evalJs('JSON.stringify(document.getElementById("screen").getBoundingClientRect())'));
      mx = r.x + r.width / 2; my = r.y + r.height / 2;
      await s('Input.dispatchMouseEvent', { type: 'mousePressed', x: mx, y: my, button: 'left', clickCount: 1 });
      await s('Input.dispatchMouseEvent', { type: 'mouseReleased', x: mx, y: my, button: 'left', clickCount: 1 });
      await sleep(100);
      locked = await evalJs('document.pointerLockElement === document.getElementById("screen")');
      note(`t=${t.toFixed(1)} s: click on the canvas: pointer lock ${locked ? 'on' : 'refused'}`);
      locked = true; // try the moves either way (once)
    }
    if (look) {
      // pointer-lock movement is the difference between successive positions: plans should alternate l and r so
      // the position stays inside the viewport (leaving it jumps back to the centre, one jerk)
      for (let i = 0; i < 5; i++) {
        mx += look * lookPx / 5;
        if (mx < 20 || mx > 800) { mx = 410; }
        await s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: mx, y: my });
        await sleep(20);
      }
      note(`t=${t.toFixed(1)} s: look ${look > 0 ? 'right' : 'left'} (page saw movementX sum ${await evalJs('window.saGame?.mouseX ?? 0')})`);
    }
    for (const k of [...held]) if (!want.includes(k)) {
      await key('keyUp', ...KEYS[k]);
      held.delete(k);
      note(`t=${t.toFixed(1)} s: ${k.toUpperCase()} up`);
    }
    for (const k of want) if (!held.has(k)) {
      await key('keyDown', ...KEYS[k]);
      held.add(k);
      note(`t=${t.toFixed(1)} s: ${k.toUpperCase()} down`);
    }
    if (t - walking >= walkTotal) {
      walked = true;
      note(`t=${t.toFixed(1)} s: walk done (${walkTotal} s)`);
      await shot(`walk-after-t${Math.round(t)}`);
    }
  }
  if (audioOn && t - lastTap >= 2) {
    lastTap = t;
    await tapAudio(t, walking !== false && !walked ? 'walk' : status.state === 9 ? 'in-game' : 'menu/loading');
  }
  // frames read back by the worker itself (the compositor screenshot fails while the GPU process is busy)
  const snaps = JSON.parse((await evalJs('JSON.stringify(window.saGame?.snapshots?.splice(0) ?? [])')) ?? '[]');
  for (const sn of snaps) {
    const name = `frame-t${String(Math.round(t)).padStart(4, '0')}-state${sn.state}-it${sn.iterations}.png`;
    writeFileSync(`${out}/${name}`, Buffer.from(sn.png, 'base64'));
    note(`frame ${out}/${name}`);
  }
  if (t - lastShot >= every) {
    await evalJs('window.saGame?.snapshot?.()');
    lastShot = t;
    await shot(`t${String(Math.round(t)).padStart(4, '0')}-state${status.state}`);
  }
}
if (audioOn) {
  await tapAudio((Date.now() - t0) / 1000, 'end');
  writeWav();
}
note(`final status: ${JSON.stringify(await evalJs('window.saGame?.status'))} progress ${JSON.stringify(await evalJs('window.saGame?.progress'))} cache ${JSON.stringify(await evalJs('window.saGame?.cache ?? null'))}`);
await shot('final');
// the page's log panel (the game's console lines, the last 4000)
writeFileSync(`${out}/page-log.txt`, ((await evalJs('(window.saGame?.logs ?? []).join("\\n")')) ?? '') + '\n');
ws.close();
kill();
process.exit(0);
