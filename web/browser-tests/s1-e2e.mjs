// Real engine, real CEF, built UI, real WebKit. Only /ui static files are intercepted.
// See README-s1-e2e.md. Never record credentials, request headers, full URLs or traces.
// Diagnose independently with --rows 5 or S1_E2E_ROWS=5; default remains all seven.
// browserErrors retains every pageerror. Only correlated restart transport/cancel
// failures are attributed as expected; all unrelated errors still fail the run.
import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { performance } from 'node:perf_hooks';
import assert from 'node:assert/strict';
import { webkit } from 'playwright';

const args = new Map();
for (let i = 2; i < process.argv.length; i += 2) args.set(process.argv[i], process.argv[i + 1]);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const dist = path.resolve(args.get('--dist') ?? 'web/dist/ui');
const port = Number(args.get('--port'));
const dataDir = args.get('--data-dir');
const engine = args.get('--engine');
const outFile = path.resolve(args.get('--out') ?? 'report.json');
const out = path.dirname(outFile);
if (!port || !dataDir || !engine) throw new Error('Required: --dist DIR --port N --engine FILE --data-dir SCRATCH --out FILE');
const origin = `http://127.0.0.1:${port}`;
const tokenFile = args.get('--token-file') ?? path.join(dataDir, 'engine.token');
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
let token = '', child, browser, page, reportHandle, activeRow = 0;
const requestedRows = (args.get('--rows') ?? process.env.S1_E2E_ROWS ?? '1,2,3,4,5,6,7').split(',').map(Number);
assert(requestedRows.length && new Set(requestedRows).size === requestedRows.length && requestedRows.every(n => Number.isInteger(n) && n >= 1 && n <= 7), '--rows must list unique S1 row numbers');
const report = { buildProfile: 'debug', browser: 'webkit', realEngine: true, realCef: true,
  ndiProven: false, timingQualified: false, requestedRows, checks: [], rows: [], preconditions: [],
  panelNavigation: [], browserErrors: [], consoleErrors: [], failedRequests: [], latencyMs: null };
let restartWindow = null;
const apiRequests = new Map();
let requestId = 0;
const env = { ...process.env, NOPLAYOUT_DATA_DIR: dataDir, NOPLAYOUT_HOST_DIR: path.join(root, 'web/dist/host'), NOPLAYOUT_CHANNELS: '1' };
for (const key of ['NOPLAYOUT_UI_TOKEN', 'NOPLAYOUT_DEV_ORIGIN', 'NOPLAYOUT_RENDERER', 'NOPLAYOUT_OUTPUT']) delete env[key];
function safe(text) {
  let s = String(text);
  for (const secret of [token, dataDir, root, process.env.HOME]) if (secret) s = s.replaceAll(secret, '[redacted]');
  return s.replaceAll(new URL(origin).host, '[engine]')
    .replace(/(?:https?|wss?):\/\/[^\s"')<>]+/g, '[url]').replace(/token=[^\s&]+/gi, 'token=[redacted]');
}
async function api(method, endpoint, body) {
  const response = await fetch(origin + endpoint, { method, signal: AbortSignal.timeout(5000),
    headers: { 'x-noplayout-token': token, ...(body === undefined ? {} : { 'content-type': 'application/json' }) },
    body: body === undefined ? undefined : JSON.stringify(body) });
  assert(response.ok, `${method} ${endpoint}: HTTP ${response.status}`);
  return response.json();
}
const get = endpoint => api('GET', endpoint);
const ctl = (op, extra = {}) => api('POST', '/api/v1/internal/ctl', { op, channel: '1', ...extra });
async function poll(read, accept, label, timeout = 10000, interval = 15) {
  const end = performance.now() + timeout;
  let last;
  do {
    last = await read();
    if (await accept(last)) return last;
    await sleep(interval);
  } while (performance.now() < end);
  throw new Error(`${label}: condition not reached in ${timeout} ms`);
}
async function startEngine() {
  const log = await fs.open(path.join(dataDir, `engine-${Date.now()}.log`), 'w', 0o600);
  child = spawn(engine, ['--port', String(port)], { cwd: root, env, stdio: ['ignore', log.fd, log.fd] });
  child.on('error', () => {});
  await log.close();
  const end = performance.now() + 45000;
  while (performance.now() < end) {
    assert(child.exitCode === null, 'Owned engine exited during startup (logs remain outside evidence until cleanup)');
    try {
      token = (await fs.readFile(tokenFile, 'utf8')).trim();
      const state = await get('/api/v1/playout');
      const health = await get('/api/v1/health');
      if (state.channels['1'] && health.channels[0]?.renderer?.state === 'ok') return;
    } catch { /* startup publishes services after the channel starts */ }
    await sleep(100);
  }
  throw new Error('Owned engine did not become ready within 45 s');
}
async function stopEngine() {
  if (!child || child.exitCode !== null || child.signalCode !== null) return;
  const exited = once(child, 'exit');
  child.kill('SIGTERM');
  let timer;
  try { await Promise.race([exited, new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('Owned engine did not stop after SIGTERM')), 25000); })]); }
  catch (error) {
    child.kill('SIGKILL'); // Only our ChildProcess, never a name/port-based kill.
    await exited;
    throw error;
  } finally { clearTimeout(timer); }
  assert.equal(child.exitCode, 0, 'Owned engine SIGTERM shutdown must exit successfully');
}
for (const [signal, code] of [['SIGINT', 130], ['SIGTERM', 143]]) process.once(signal, async () => {
  try { await browser?.close(); await stopEngine(); }
  finally { process.exit(code); }
});
async function importPreset() {
  const fixture = JSON.parse(await fs.readFile(path.join(root, 'fixtures/test-shows/basketball-s1.show.json'), 'utf8'));
  const pkg = path.join(root, 'fixtures/basketball-ograf-package');
  for (const name of (await fs.readdir(pkg)).filter(n => n.startsWith('bball-'))) {
    // Match show_fixtures.py's curated inventory, excluding Finder metadata.
    const source = path.join(pkg, name), staged = path.join(dataDir, 'imports', name);
    await fs.cp(source, staged, { recursive: true, filter: file =>
      path.relative(source, file).split(path.sep).every(p => !p.startsWith('.') && p !== '__MACOSX') });
    await ctl('import', { path: staged });
  }
  const library = (await get('/api/v1/library')).graphics;
  const graphics = [];
  for (const entry of library) graphics.push({ entry, manifest: (await get(`/api/v1/library/${entry.id}`)).manifest });
  // Import identities are generated, immutable content hashes are not. Never rewrite fixtures.
  for (const item of fixture.items) {
    const match = graphics.find(g => g.entry.current === item.graphic.versionHash);
    assert(match, `Preset graphic for Take ID ${item.takeId} has no exact imported content hash`);
    item.graphic.id = match.entry.id;
  }
  await fs.mkdir(path.join(dataDir, 'shows'), { recursive: true });
  await fs.writeFile(path.join(dataDir, 'shows', `${fixture.id}.show.json`), JSON.stringify(fixture));
  await api('POST', `/api/v1/shows/${fixture.id}/open`);
  assert.equal((await get('/api/v1/rundown')).id, fixture.id, 'Preset must be open');
  showId = fixture.id;
  return fixture.items.find(i => i.takeId === 10).id;
}
let bugId, showId;
const variableRow = remote => page.locator(`[data-variable="${remote}"]`);
const field = key => page.getByTestId(`field-${key}`);
const bugRow = () => page.locator('[data-testid="rundown-row"][data-take-id="10"]');
const vars = () => get('/api/v1/variables');
const variable = async remote => (await vars()).variables.find(v => v.remoteName === remote);
const item = async () => (await get('/api/v1/rundown')).items.find(i => i.id === bugId);
const instance = view => view.instances.find(i => i.layer === 1 && !i.cued);
const inspect = () => ctl('inspect');
const sent = async () => instance(await inspect());
async function expectSent(key, value, timeout = 10000) {
  return poll(sent, i => i?.data[key] === value && i.pending === 0, `Renderer committed ${key}=${value}`, timeout);
}
async function text(locator, includes) {
  await poll(() => locator.innerText(), s => s.includes(includes), `DOM contains ${includes}`);
}
async function showVariable(remote) {
  const rail = page.getByTestId('variables-rail');
  if (await rail.isVisible()) await rail.click();
  const panel = page.getByTestId('variables-panel');
  await panel.waitFor();
  const target = variableRow(remote);
  if (await target.count()) return target;
  const mounted = () => panel.locator('[data-variable]').evaluateAll(nodes => nodes.map(n => n.dataset.variable));
  const turn = async direction => {
    const before = await mounted();
    await panel.locator(`button.cue.${direction}`).click();
    const after = await poll(mounted, rows => rows.join() !== before.join(), `Variables ${direction} page changed`);
    report.panelNavigation.push({ row: activeRow, remote, direction, before, after });
  };
  // Virtual rows are absent, not merely below the scroll viewport. Use the operator's
  // page cues, never DOM writes, force clicks, a larger viewport or a longer timeout.
  for (let n = 0; n < 200 && await panel.locator('button.cue.above').isEnabled(); n++) await turn('above');
  for (let n = 0; n < 200 && !(await target.count()) && await panel.locator('button.cue.below').isEnabled(); n++) await turn('below');
  assert.equal(await target.count(), 1, `Variable ${remote} must be reachable through panel paging`);
  await target.waitFor();
  return target;
}
async function pillText(remote, expected) {
  await text((await showVariable(remote)).locator('.pill'), expected);
}
async function domScore(value) {
  await (await showVariable('home-score')).getByRole('button', { name: String(value), exact: true }).waitFor();
  await poll(() => field('homeScore').locator('input').inputValue(), v => v === String(value), 'Linked Home score DOM');
}
async function clickResponse(locator, endpoint, method = 'POST') {
  const response = page.waitForResponse(r => new URL(r.url()).pathname === endpoint && r.request().method() === method)
    .then(r => ({ response: r, timestamp: performance.now() }));
  // Observe response time before Playwright's click post-wait; settle both promises
  // on failure so an old click cannot leak into the following row's setup.
  const [observed, click] = await Promise.allSettled([response, locator.click()]);
  if (click.status === 'rejected') throw click.reason;
  if (observed.status === 'rejected') throw new Error(`UI ${method} ${endpoint}: ${observed.reason.message}`);
  assert(observed.value.response.ok(), `UI ${method} ${endpoint}: HTTP ${observed.value.response.status()}`);
  return observed.value;
}
async function step(remote, name) {
  return clickResponse((await showVariable(remote)).getByRole('button', { name, exact: true }), `/api/v1/variables/${remote}/add`);
}
async function clockButton(remote, name, op) {
  return clickResponse((await showVariable(remote)).getByRole('button', { name, exact: true }), `/api/v1/variables/${remote}/${op}`);
}
async function setNumber(remote, value) {
  const row = await showVariable(remote);
  await row.locator('.value-button').click();
  const input = row.locator('.value input');
  await input.fill(String(value));
  await clickResponse({ click: () => input.press('Enter') }, `/api/v1/variables/${remote}/set`);
  assert.equal((await variable(remote)).value, value, `UI setup ${remote}`);
  await row.getByRole('button', { name: String(value), exact: true }).waitFor();
}
async function setClock(remote, value) {
  await (await showVariable(remote)).getByRole('button', { name: 'Set…', exact: true }).click();
  const dialog = variableRow(remote).getByRole('dialog');
  await dialog.getByRole('textbox').fill(value);
  await clickResponse(dialog.getByRole('button', { name: 'Set Enter', exact: true }), `/api/v1/variables/${remote}/set`);
}
async function take() {
  await clickResponse(page.getByTestId('key-take'), '/api/v1/rundown/take');
  await poll(sent, i => i && i.phase === 'loaded' && i.pending === 0, 'TAKE committed');
  await text(bugRow().getByTestId('row-tag'), 'ON');
}
async function moreFields() {
  if (await field('gameClock').count() === 0) await page.getByRole('button', { name: /▸ More fields/ }).click();
}
function clockMs(display) {
  const p = String(display).trim().split(':').map(Number);
  assert(p.every(Number.isFinite), 'Clock display must be parseable');
  return (p.length === 2 ? p[0] * 60 + p[1] : p[0]) * 1000;
}
async function currentClock() {
  const row = await showVariable('game-clock');
  const state = await vars(), v = state.variables.find(v => v.remoteName === 'game-clock');
  const actual = await sent();
  assert(actual, 'Scorebug must have a renderer instance');
  const dom = await row.locator('.pill').innerText();
  const domDisplay = dom.replace(/[▶❚]/g, '').trim();
  assert(Math.abs(clockMs(actual.data.gameClock) - clockMs(v.display)) <= 1000, 'Sent Game clock must equal current variable within one display unit');
  assert(Math.abs(clockMs(domDisplay) - clockMs(v.display)) <= 1000, 'DOM Game clock must equal current variable within one display unit');
  return { sent: actual.data.gameClock, engine: v.display, dom: domDisplay, score: actual.data.homeScore };
}
async function check(row, what, work) {
  try {
    const evidence = await work();
    report.checks.push({ row, what, ok: true, ...(evidence === undefined ? {} : { evidence }) });
    console.log(`ok ${row} ${what}`);
    return true;
  } catch (error) {
    const reason = safe(error.message);
    report.checks.push({ row, what, ok: false, reason });
    console.log(`FAIL ${row} ${what}: ${reason.replaceAll('\n', ' ')}`);
    return false;
  }
}
const variableEvents = [];
const rowNames = { 1: 'off-air +2 and TAKE', 2: 'freeze, pending, Update now',
  3: 'OUT/TAKE clock, scores, period and fouls', 4: 'K1 renderer recovery',
  5: 'SIGTERM restart and clock carry-on', 6: 'follower start/stop, reset and zero',
  7: 'unlink and delete linked variable' };
async function prepareRow(number) {
  const incoming = await variable('game-clock');
  const evidence = { row: number, incomingGameRunning: incoming.running };
  report.preconditions.push(evidence);
  await bugRow().click();
  await field('homeScore').waitFor();
  if (!(await item()).liveUpdate) await clickResponse(page.getByTestId('live-updates'), '/api/v1/rundown/edits');
  await clockButton('game-clock', '❚❚ Stop', 'stop');
  await clockButton('game-clock', '↺ 20:00', 'reset');
  await clockButton('shot-clock', '↺ 30', 'reset');
  const score = { 1: 0, 2: 2, 3: 6, 4: 6, 5: 8, 6: 8, 7: 8 }[number];
  await setNumber('home-score', score);
  await setNumber('away-score', 0);
  if (number === 3) {
    await setNumber('home-fouls', 0);
    await setNumber('away-fouls', 0);
    await clickResponse((await showVariable('period')).locator('.controls').getByRole('button', { name: '1ST', exact: true }), '/api/v1/variables/period/set');
  }
  if (number === 1) {
    if (await sent()) {
      await clickResponse(page.getByTestId('key-out'), '/api/v1/rundown/out');
      await poll(sent, i => !i, 'Row 1 setup off air');
    }
  } else {
    if (!(await sent())) await take();
    await expectSent('homeScore', score);
    await domScore(score);
  }
  if (number === 4 || number === 5) {
    await clockButton('game-clock', '▶ Start', 'start');
    await pillText('game-clock', '▶');
  }
  const game = await variable('game-clock');
  evidence.gameRunning = game.running;
  evidence.gameDisplay = game.display;
  evidence.homeScore = (await variable('home-score')).value;
  assert.equal(game.running, number === 4 || number === 5, 'Each row establishes its own clock state');
}
async function row(number, work) {
  if (!requestedRows.includes(number)) return;
  activeRow = number;
  await check(number, rowNames[number], async () => { await prepareRow(number); return work(); });
  try { await page.screenshot({ path: path.join(out, `row-${number}.png`), fullPage: true }); }
  catch (e) { await check(number, 'screenshot', () => { throw e; }); }
  if (report.productBug) throw new Error('Stopped after confirmed running-clock restart failure; product code is unchanged');
}
async function navigatePlayout() {
  if (activeRow === 5 && restartWindow?.readyAt) {
    restartWindow.reloadStartedAt = performance.now();
    restartWindow.reloading = true;
  }
  try { await page.goto(`${origin}/ui/index.html?token=${encodeURIComponent(token)}#/playout`); }
  finally { if (restartWindow) restartWindow.reloading = false; }
  await page.getByTestId('variables-panel').waitFor();
  if ((await get('/api/v1/restore')).offer) {
    await clickResponse(page.getByTestId('restore-accept'), '/api/v1/restore');
    await page.getByTestId('restore-prompt').waitFor({ state: 'hidden' });
  }
  await bugRow().click();
  await field('homeScore').waitFor();
}
try {
  await fs.mkdir(out, { recursive: true });
  assert.equal((await fs.readdir(out)).length, 0, 'Evidence folder must be empty; never overwrite an earlier run');
  reportHandle = await fs.open(outFile, 'wx', 0o600);
  const scratch = path.join(process.env.HOME, '.hermes/profiles/franky/cache/scratch');
  assert(path.resolve(dataDir).startsWith(scratch + path.sep + 's1e2e-'), 'Data directory must be a disposable s1e2e-* folder in the active profile scratch');
  assert(!out.startsWith(path.resolve(dataDir) + path.sep), 'Keep evidence outside the engine data directory');
  assert.equal((await fs.readdir(dataDir)).length, 0, 'Initial engine data directory must be empty');
  await startEngine();
  const format = (await get('/api/v1/health')).channels[0].format;
  assert.equal(format.rate_num, 60000, 'Timing observation requires the default frame rate');
  assert.equal(format.rate_den, 1001, 'Timing observation requires the default frame rate');
  bugId = await importPreset();
  browser = await webkit.launch({ headless: true });
  page = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
  page.setDefaultTimeout(7000);
  page.on('pageerror', e => {
    const endpoint = ['/api/v1/rundown', '/api/v1/settings', '/api/v1/library'].find(p =>
      e.message.includes(new URL(origin).host + p + ' due to access control checks.'));
    report.browserErrors.push({ row: activeRow, message: safe(e.message), atMs: performance.now(),
      duringRestart: !!restartWindow && !restartWindow.readyAt, duringRestartReload: !!restartWindow?.reloading,
      endpoint: endpoint ?? null, accessControlFailure: /due to access control checks\.$/.test(e.message), expected: false });
  });
  page.on('request', request => {
    const url = new URL(request.url());
    if (url.origin === origin && url.pathname.startsWith('/api/')) apiRequests.set(request, { id: ++requestId, startedAt: performance.now() });
  });
  page.on('requestfinished', request => apiRequests.delete(request));
  page.on('requestfailed', request => {
    const metadata = apiRequests.get(request);
    apiRequests.delete(request);
    const url = new URL(request.url());
    if (url.origin !== origin || !url.pathname.startsWith('/api/')) return;
    const message = safe(request.failure()?.errorText ?? '');
    report.failedRequests.push({ row: activeRow, endpoint: url.pathname, message, id: metadata?.id,
      atMs: performance.now(), duringRestart: !!restartWindow && !restartWindow.readyAt,
      cancelledByRestartReload: !!restartWindow?.reloading && !!metadata && metadata.startedAt < restartWindow.reloadStartedAt && message === 'cancelled' });
  });
  page.on('console', m => { if (m.type() === 'error') report.consoleErrors.push({ row: activeRow, message: safe(m.text()) }); });
  let monitorFrames = 0;
  page.on('websocket', socket => {
    const pathname = new URL(socket.url()).pathname;
    if (pathname === '/ws/monitor/1/program') socket.on('framereceived', f => { if (Buffer.isBuffer(f.payload)) monitorFrames++; });
    if (pathname === '/ws/events') socket.on('framereceived', f => {
      try {
        const event = JSON.parse(String(f.payload));
        if (event.kind === 'variableChanged') variableEvents.push(event.payload);
      } catch { /* non-JSON frames cannot be variable events */ }
    });
  });
  const mime = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2', '.svg': 'image/svg+xml', '.png': 'image/png' };
  await page.route(`${origin}/ui/**`, async route => {
    const rel = decodeURIComponent(new URL(route.request().url()).pathname.slice('/ui/'.length));
    const file = path.resolve(dist, rel || 'index.html');
    if (!file.startsWith(dist + path.sep)) return route.fulfill({ status: 403, body: '' });
    try { await route.fulfill({ status: 200, contentType: mime[path.extname(file)] ?? 'application/octet-stream', body: await fs.readFile(file) }); }
    catch { await route.fulfill({ status: 404, body: '' }); }
  });
  await navigatePlayout();
  await row(1, async () => {
    assert.equal(await sent(), undefined, 'Scorebug starts off air');
    assert(!(await bugRow().innerText()).includes('ON AIR'), 'DOM must not say on air');
    await step('home-score', '+2');
    assert.equal((await variable('home-score')).value, 2);
    await domScore(2);
    assert.equal(await page.locator('.toast.error, [role="alert"]').count(), 0, 'No error toast or 409 off air');
    await take();
    const i = await expectSent('homeScore', 2);
    await poll(async () => ({ health: await get('/api/v1/health'), monitorFrames }), x => x.health.channels[0].renderer.paints > 0 && x.monitorFrames > 0, 'Real CEF paints and real program monitor frames');
    return { homeScore: i.data.homeScore, monitorFrames, rendererPaints: (await get('/api/v1/health')).channels[0].renderer.paints };
  });
  await row(2, async () => {
    await check(2, 'live +2 response-to-inspect latency', async () => {
      const observed = await step('home-score', '+2');
      await expectSent('homeScore', 4);
      report.latencyMs = Number((performance.now() - observed.timestamp).toFixed(3));
      await domScore(4);
      assert(report.latencyMs <= 100 + 1000 * 1001 / 60000, `Response-to-inspect ${report.latencyMs} ms exceeds 100 ms plus one frame`);
      return { responseToInspectMs: report.latencyMs, thresholdMs: 100 + 1000 * 1001 / 60000 };
    });
    try {
      await clickResponse(page.getByTestId('live-updates'), '/api/v1/rundown/edits');
      await page.getByTestId('frozen-chip').waitFor();
      await step('home-score', '+2');
      await domScore(6);
      await text(page.getByTestId('data-panel'), '1 change not sent');
      assert.equal((await variable('home-score')).value, 6);
      assert.equal((await sent()).data.homeScore, 4, 'Frozen renderer must retain 4');
      assert((await get('/api/v1/playout')).pending[bugId].includes('homeScore'));
      await sleep(250);
      assert.equal((await sent()).data.homeScore, 4, 'Frozen renderer still holds 4 after update gate');
      await page.screenshot({ path: path.join(out, 'row-2-frozen.png'), fullPage: true });
      await clickResponse(page.getByTestId('update-now'), `/api/v1/rundown/items/${bugId}/update-now`);
      await expectSent('homeScore', 6);
      await domScore(6);
      await poll(() => get('/api/v1/playout'), s => !s.pending[bugId]?.length, 'Pending keys cleared after Update now');
      return { frozen: 4, pending: 6, updateNow: 6 };
    } finally {
      if (!(await item()).liveUpdate) await clickResponse(page.getByTestId('live-updates'), '/api/v1/rundown/edits');
    }
  });
  await row(3, async () => {
    await clickResponse((await showVariable('period')).locator('.controls').getByRole('button', { name: '2ND', exact: true }), '/api/v1/variables/period/set');
    await step('home-fouls', '+1');
    await step('away-fouls', '+1');
    await clockButton('game-clock', '▶ Start', 'start');
    await pillText('game-clock', '▶');
    await text((await showVariable('period')).locator('.value-button'), '2ND');
    await moreFields();
    const before = clockMs((await variable('game-clock')).display);
    await clickResponse(page.getByTestId('key-out'), '/api/v1/rundown/out');
    await poll(sent, i => !i, 'Scorebug OUT');
    assert(!(await bugRow().innerText()).includes('ON AIR'));
    const offStart = performance.now();
    await sleep(5200);
    assert.equal(await sent(), undefined, 'Still no instance while clock runs off air');
    const beforeTakeClick = (await variable('game-clock')).display;
    assert(before - clockMs(beforeTakeClick) >= 5000, 'At least five seconds must elapse off air');
    // Sample at the TAKE response, not before WebKit scrolls/clicks the transport.
    await clickResponse(page.getByTestId('key-take'), '/api/v1/rundown/take');
    const [atTakeVariable, atTakeInstance] = await Promise.all([variable('game-clock'), sent()]);
    const atTake = atTakeVariable.display;
    assert(atTakeInstance, 'TAKE dispatched an instance');
    assert(Math.abs(clockMs(atTakeInstance.data.gameClock) - clockMs(atTake)) <= 1000, `TAKE sent ${atTakeInstance.data.gameClock}, variable ${atTake}: expected within one display unit`);
    await poll(sent, i => i && i.phase === 'loaded' && i.pending === 0, 'TAKE committed');
    await text(bugRow().getByTestId('row-tag'), 'ON');
    const i = await sent();
    for (const [key, value] of Object.entries({ homeScore: 6, awayScore: 0, period: '2ND', homeFouls: 1, awayFouls: 1 })) {
      assert.equal(i.data[key], value, `${key} retained across OUT/TAKE`);
      assert.equal(await field(key).locator('input').inputValue(), String(value), `${key} DOM retained`);
    }
    return { offAirMs: performance.now() - offStart, atTake, sentAtTake: atTakeInstance.data.gameClock, ...(await currentClock()), data: i.data };
  });
  await row(4, async () => {
    const old = await inspect();
    await ctl('kill-renderer');
    // Change score through the UI during recovery: stale journal data cannot pass.
    await step('home-score', '+2');
    await poll(inspect, v => v.activeInc !== old.activeInc && instance(v)?.pending === 0 && instance(v)?.data.homeScore === 8, 'K1 recovery with latest score', 25000);
    await expectSent('homeScore', 8);
    await domScore(8);
    await text(bugRow().getByTestId('row-tag'), 'ON');
    return { incarnationChanged: true, ...(await currentClock()) };
  });
  await row(5, async () => {
    const before = await variable('game-clock');
    assert(before.running, 'Game clock is running BEFORE graceful engine restart');
    const score = (await variable('home-score')).value;
    const stoppedAt = Date.now();
    restartWindow = { startedAt: performance.now(), downVerified: false, readyAt: null };
    await stopEngine();
    const saved = JSON.parse(await fs.readFile(path.join(dataDir, 'shows', `${showId}.show.json`), 'utf8'));
    const savedGame = saved.variables.find(v => v.remoteName === 'game-clock');
    const savedRunning = savedGame.running && savedGame.anchorUtcMs !== null;
    if (!savedRunning) report.productBug = { row: 5, what: 'Graceful shutdown lost a clock confirmed running before SIGTERM' };
    assert(savedRunning, 'Graceful shutdown persists running Game clock and wall anchor');
    let offline = false;
    try { await get('/api/v1/health'); } catch { offline = true; }
    assert(offline, 'Owned engine is actually unavailable during the restart window');
    restartWindow.downVerified = true;
    // Diagnostic-only negative probe: unrelated JS errors must still FAIL, even
    // inside the controlled outage. No pageerror class is globally ignored.
    if (process.env.S1_E2E_PROBE_RESTART_ERRORS === 'unrelated') {
      await page.evaluate(() => { setTimeout(() => { throw new Error('S1 unrelated restart-window error probe'); }, 0); });
      await poll(() => report.browserErrors, errors => errors.some(e => e.message.includes('unrelated restart-window error probe')), 'Unrelated pageerror observed');
    }
    await sleep(1800);
    await startEngine();
    restartWindow.readyAt = performance.now();
    // The normal startup path opens the last show. Never replace its saved variables.
    if ((await get('/api/v1/rundown')).id !== showId) await api('POST', `/api/v1/shows/${showId}/open`);
    await navigatePlayout();
    const after = await variable('game-clock');
    const elapsedMs = Date.now() - stoppedAt;
    assert.equal((await variable('home-score')).value, score);
    if (!after.running) report.productBug = { row: 5, what: 'Persisted running Game clock loaded stopped after graceful restart' };
    assert(after.running, 'Game clock still running after engine restart');
    assert(Math.abs(clockMs(after.display) - (clockMs(before.display) - elapsedMs)) <= 1000, 'Restart clock carried on within one display unit');
    await domScore(score);
    await pillText('game-clock', '▶');
    await text(bugRow().getByTestId('row-tag'), 'ON');
    await expectSent('homeScore', score);
    return { score, before: before.display, after: after.display, runningBefore: before.running, savedRunning, runningAfter: after.running,
      outageVerified: restartWindow.downVerified, elapsedMs, ...(await currentClock()) };
  });
  await row(6, async () => {
    // Put a nonzero stopped follower in place before testing propagation.
    await clockButton('game-clock', '❚❚ Stop', 'stop');
    await clockButton('shot-clock', '↺ 30', 'reset');
    const sharedEvents = async (op, running) => {
      const from = variableEvents.length;
      await clockButton('game-clock', running ? '▶ Start' : '❚❚ Stop', op);
      const changes = await poll(() => variableEvents.slice(from), events =>
        ['game-clock', 'shot-clock'].every(remote => events.some(e => e.variable.remoteName === remote && e.variable.running === running)),
      `Both ${op} events`);
      const leader = changes.find(e => e.variable.remoteName === 'game-clock' && e.variable.running === running);
      const follower = changes.find(e => e.variable.remoteName === 'shot-clock' && e.variable.running === running);
      assert.equal(leader.serverNow.utcUs, follower.serverNow.utcUs, `Identical engine ${op} timestamps`);
      assert.deepEqual(leader.serverNow.mono, follower.serverNow.mono, `Identical engine monotonic ${op} timestamps`);
    };
    await sharedEvents('start', true);
    let game = await variable('game-clock'), shot = await variable('shot-clock');
    assert(game.running && shot.running);
    assert.equal(game.anchorServerUs, shot.anchorServerUs, 'Leader and follower have identical start anchors');
    await pillText('game-clock', '▶');
    await pillText('shot-clock', '▶');
    const g0 = game, s0 = shot;
    await sleep(250);
    await sharedEvents('stop', false);
    game = await variable('game-clock'); shot = await variable('shot-clock');
    assert(!game.running && !shot.running);
    assert(Math.abs((g0.valueMs - game.valueMs) - (s0.valueMs - shot.valueMs)) <= 1, 'Identical elapsed deltas within integer-ms truncation');
    const stopDeltaMs = { game: g0.valueMs - game.valueMs, shot: s0.valueMs - shot.valueMs };
    await pillText('game-clock', '❚❚');
    await pillText('shot-clock', '❚❚');
    await sharedEvents('start', true);
    await clockButton('shot-clock', '↺ 30', 'reset');
    shot = await variable('shot-clock');
    assert(shot.running && shot.valueMs === 30000, 'Shot reset returns to 30 and keeps running');
    assert((await variable('game-clock')).running, 'Shot reset does not stop Game clock');
    const resetPill = await poll(() => variableRow('shot-clock').locator('.pill').innerText(), t => t.trim() === '▶ 30', 'Shot reset DOM is running at 30');
    await setClock('shot-clock', '0.4');
    await poll(() => variable('shot-clock'), v => !v.running && v.valueMs === 0, 'Shot reaches exact zero', 4000);
    assert((await variable('game-clock')).running, 'Shot expiration must not stop leader');
    const zeroPill = await poll(() => variableRow('shot-clock').locator('.pill').innerText(), t => t.trim() === '❚❚ 0', 'Shot zero DOM is stopped at 0');
    await pillText('game-clock', '▶');
    return { startTimestampEqual: true, stopTimestampEqual: true, stopDeltaMs, shotResetRunning: true, shotAtZero: true, gameStillRunning: true, resetPill, zeroPill };
  });
  await row(7, async () => {
    await moreFields();
    const score = (await variable('home-score')).value;
    await field('homeScore').locator('..').getByRole('button', { name: '⇄ Home score ▾', exact: true }).click();
    await clickResponse(page.getByRole('button', { name: `Unlink: keep ${score} as typed`, exact: true }), `/api/v1/rundown/items/${bugId}/links/homeScore`, 'DELETE');
    let doc = await item();
    assert(!doc.links.homeScore);
    assert.equal(doc.data.homeScore, score);
    assert.equal(await field('homeScore').locator('input').inputValue(), String(score));
    await page.getByRole('button', { name: 'Home score · ⇄ Link…', exact: true }).waitFor();
    await step('away-score', '+3');
    const away = (await variable('away-score')).value;
    await expectSent('awayScore', away);
    // Open Data sources through the real shell gear menu.
    await page.getByRole('button', { name: 'Menu', exact: true }).click();
    await page.getByRole('menuitem', { name: 'Data sources', exact: true }).click();
    await page.getByRole('button', { name: 'Away score ⋯', exact: true }).click();
    await page.getByRole('button', { name: 'Delete…', exact: true }).click();
    await clickResponse(page.getByRole('dialog').getByRole('button', { name: 'Delete', exact: true }), '/api/v1/variables/away-score', 'DELETE');
    assert.equal(await variable('away-score'), undefined);
    doc = await item();
    assert(!doc.links.awayScore);
    assert.equal(doc.data.awayScore, away);
    await text(page.locator('.toasts'), 'Away score');
    await page.getByRole('button', { name: 'Close', exact: true }).click();
    await moreFields();
    assert.equal(await field('awayScore').locator('input').inputValue(), String(away));
    await page.getByRole('button', { name: 'Away score · ⇄ Link…', exact: true }).waitFor();
    return { unlinkedHome: score, deletedAway: away, remainingLinks: Object.keys(doc.links) };
  });
} catch (error) {
  await check(activeRow || 0, 'harness', () => { throw error; });
} finally {
  await browser?.close();
  for (const error of report.browserErrors) {
    const failure = report.failedRequests.find(request => request.row === 5 && request.endpoint === error.endpoint &&
      Math.abs(request.atMs - error.atMs) <= 1000 && ((error.duringRestart && request.duringRestart) ||
        (error.duringRestartReload && request.cancelledByRestartReload)));
    error.expected = !!restartWindow?.downVerified && !!restartWindow.readyAt && error.row === 5 &&
      error.accessControlFailure && !!error.endpoint && !!failure;
    if (error.expected) {
      error.failedRequestId = failure.id;
      error.attribution = failure.cancelledByRestartReload ? 'Controlled restart reload cancelled an old-document API read' :
        'Controlled engine outage: matching failed API request before readiness';
    }
  }
  const unexpected = report.browserErrors.filter(e => !e.expected);
  await check('browser', 'no unexpected pageerrors', () => assert.equal(unexpected.length, 0, safe(JSON.stringify(unexpected))));
  await check('browser', 'restart-window pageerrors attributed', () => ({ expected: report.browserErrors.filter(e => e.expected).length, errors: report.browserErrors }));
  await check('browser', 'console errors logged', () => ({ count: report.consoleErrors.length, errors: report.consoleErrors }));
  await check('engine', 'owned engine SIGTERM and wait', stopEngine);
  for (const n of requestedRows) {
    const checks = report.checks.filter(c => c.row === n);
    report.rows.push({ row: n, ok: checks.length > 0 && checks.every(c => c.ok) });
  }
  report.ok = report.rows.every(r => r.ok) && report.checks.every(c => c.ok);
  if (reportHandle) {
    await reportHandle.writeFile(safe(JSON.stringify(report, null, 2)) + '\n');
    await reportHandle.close();
  }
}
process.exitCode = report.ok ? 0 : 1;
