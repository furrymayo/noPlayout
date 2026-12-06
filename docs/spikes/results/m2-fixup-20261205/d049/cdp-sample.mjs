// Passive CDP sampler (diagnostic, not timing): while a graphic's `play` is pending, read the
// page's Web Animations and timeline state without adding rAF callbacks or animations.
// Usage: node cdp-sample.mjs <port> <seconds> <label> [raf]
// With `raf` it, after the passive window, registers ONE rAF and reports whether it fires and
// whether the pending animations then advance (an intentional perturbation, logged as such).
const [port, secs, label, mode] = process.argv.slice(2);
const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const page = list.find((t) => t.type === 'page');
if (!page) { console.log(`${label} no page target`); process.exit(2); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let id = 0; const waiters = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiters.has(d.id)) { waiters.get(d.id)(d); waiters.delete(d.id); } };
const send = (method, params = {}) => new Promise((r) => { const i = ++id; waiters.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const ev = async (expr) => {
  const d = await send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: false });
  return d.result?.result?.value ?? d.result?.exceptionDetails?.text ?? d.error?.message;
};
const SAMPLE = `(() => {
  const all = document.getAnimations ? document.getAnimations({subtree:true}) : [];
  const deep = [];
  const walk = (root) => { for (const el of root.querySelectorAll('*')) { if (el.shadowRoot) { for (const a of el.shadowRoot.getAnimations()) deep.push(a); walk(el.shadowRoot); } } };
  try { walk(document); } catch (e) {}
  const anims = [...new Set([...all, ...deep])];
  return JSON.stringify({
    perf: Math.round(performance.now()),
    tl: document.timeline.currentTime == null ? null : Math.round(document.timeline.currentTime),
    vis: document.visibilityState,
    anims: anims.map(a => ({ ps: a.playState, pend: a.pending, ct: a.currentTime == null ? null : Math.round(a.currentTime), st: a.startTime == null ? null : Math.round(a.startTime), dur: a.effect && a.effect.getComputedTiming().duration }))
  });
})()`;
const t0 = Date.now();
while (Date.now() - t0 < Number(secs) * 1000) {
  console.log(`${label} t+${Date.now() - t0}ms ${await ev(SAMPLE)}`);
  await new Promise((r) => setTimeout(r, 400));
}
if (mode === 'raf') {
  await ev(`window.__rafFired = 0; requestAnimationFrame(() => { window.__rafFired = performance.now(); }); 0`);
  await new Promise((r) => setTimeout(r, 1000));
  console.log(`${label} after-one-rAF rafFired=${await ev('window.__rafFired')} ${await ev(SAMPLE)}`);
}
ws.close();
