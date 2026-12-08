// Held keys in real browsers (ADR 0130 "Held keys"; pre-merge review t_5862947a R1).
//
// happy-dom runs no native keyboard defaults, so it cannot show the browser turning a held
// Space or Enter into a native press of the focused button. This runs the production keyboard
// modules (lib/hotkeys.ts, lib/tab-order.ts), installed the way App.svelte installs them, in
// real Chromium and WebKit through Playwright: one physical key down, its auto-repeat
// keydown(s), then the real keyup, with an actual focused TAKE or CLEAR ALL button whose click
// is a transport action (Transport.svelte's buttons call the transport directly on click).
//
// Usage: node browser-tests/held-keys.mjs [--lib <dir with hotkeys.ts and tab-order.ts>]
// Exit 0 when every case passes in both engines, 1 otherwise. `--lib` exists so the RED run
// against an older copy of the modules can be repeated (see the PR's test notes).
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { chromium, webkit } from 'playwright';

const here = path.dirname(fileURLToPath(import.meta.url));
const libArg = process.argv.indexOf('--lib');
const lib = libArg > 0 ? path.resolve(process.argv[libArg + 1]) : path.join(here, '../ui/lib');

const script = ['hotkeys.ts', 'tab-order.ts']
  .map((name) => ts.transpileModule(fs.readFileSync(path.join(lib, name), 'utf8'), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ES2022 },
  }).outputText)
  // Classic script: drop the module syntax (the only import is type-only and is erased).
  .map((js) => js.replace(/^import .*$/gm, '').replace(/^export \{[^}]*\};?$/gm, '').replace(/^export /gm, ''))
  .join('\n');

const PAGE = `<!doctype html><html><body>
<button id="take">TAKE</button>
<button id="clear">CLEAR ALL</button>
<input id="field" type="text">
<div id="modal" hidden><button id="ok">OK</button></div>
</body></html>`;

const INSTALL = `
window.counts = { take: 0, cue: 0, takeClick: 0, clearClick: 0, okClick: 0, other: [] };
window.seen = [];
document.querySelector('#take').onclick = () => counts.takeClick++;
document.querySelector('#clear').onclick = () => counts.clearClick++;
document.querySelector('#ok').onclick = () => counts.okClick++;
// App.svelte order: the Tab layer first, then the capturing hotkey layer.
installTabOrder(window);
install(window, {
  bindings: DEFAULT_BINDINGS,
  layout: 'standard',
  context: () => ({
    screen: 'playout',
    dialogOpen: document.querySelector('[aria-modal="true"]') !== null,
    fieldFocused: isFieldElement(document.activeElement),
  }),
  onKey: (r) => {
    if (r.kind === 'enter') counts.cue++;
    else if (r.kind === 'action' && r.action === 'take') counts.take++;
    else counts.other.push(r.kind === 'action' ? r.action : r.kind);
  },
});
// Bubble-phase observer on the button's ancestors: what the browser default saw.
document.addEventListener('keydown', (e) => seen.push({ key: e.key, repeat: e.repeat, prevented: e.defaultPrevented }));
`;

/** One physical press held for `repeats` auto-repeat keydowns, then released. */
async function hold(page, key, { shift = false, ctrl = false, repeats = 1 } = {}) {
  if (ctrl) await page.keyboard.down('Control');
  if (shift) await page.keyboard.down('Shift');
  for (let i = 0; i <= repeats; i++) await page.keyboard.down(key); // 2nd+ are repeat: true
  await page.keyboard.up(key);
  if (shift) await page.keyboard.up('Shift');
  if (ctrl) await page.keyboard.up('Control');
  // Let a keyup-driven native click (Space on a button) and any task run.
  await page.evaluate(() => new Promise((r) => setTimeout(r, 30)));
}

const CASES = [
  {
    name: 'held Space on focused CLEAR ALL: one TAKE, no CLEAR',
    focus: '#clear', run: (p) => hold(p, 'Space', { repeats: 2 }),
    expect: { take: 1, cue: 0, takeClick: 0, clearClick: 0 },
  },
  {
    name: 'held Space on focused TAKE: one TAKE, no native TAKE click',
    focus: '#take', run: (p) => hold(p, 'Space', { repeats: 2 }),
    expect: { take: 1, cue: 0, takeClick: 0, clearClick: 0 },
  },
  {
    name: 'held Enter on focused CLEAR ALL: one cue, no CLEAR',
    focus: '#clear', run: (p) => hold(p, 'Enter', { repeats: 2 }),
    expect: { take: 0, cue: 1, takeClick: 0, clearClick: 0 },
  },
  {
    name: 'held Enter on focused TAKE: one cue, no native TAKE click',
    focus: '#take', run: (p) => hold(p, 'Enter', { repeats: 2 }),
    expect: { take: 0, cue: 1, takeClick: 0, clearClick: 0 },
  },
  {
    name: 'held Shift+Enter on focused CLEAR ALL: exactly one CLEAR',
    focus: '#clear', run: (p) => hold(p, 'Enter', { shift: true, repeats: 2 }),
    expect: { take: 0, cue: 0, takeClick: 0, clearClick: 1 },
  },
  {
    name: 'held Shift+Enter on focused TAKE: exactly one TAKE click',
    focus: '#take', run: (p) => hold(p, 'Enter', { shift: true, repeats: 2 }),
    expect: { take: 0, cue: 0, takeClick: 1, clearClick: 0 },
  },
  {
    name: 'two separate Shift+Enter presses on CLEAR ALL: two CLEARs (one per press)',
    focus: '#clear',
    run: async (p) => { await hold(p, 'Enter', { shift: true, repeats: 0 }); await hold(p, 'Enter', { shift: true, repeats: 0 }); },
    expect: { take: 0, cue: 0, takeClick: 0, clearClick: 2 },
  },
  {
    name: 'two separate Space presses on CLEAR ALL: two TAKEs, no CLEAR',
    focus: '#clear',
    run: async (p) => { await hold(p, 'Space', { repeats: 0 }); await hold(p, 'Space', { repeats: 0 }); },
    expect: { take: 2, cue: 0, takeClick: 0, clearClick: 0 },
  },
  {
    name: 'held Backspace in a text field still deletes on every repeat (field keeps its keys)',
    focus: '#field', value: 'abcd', run: (p) => hold(p, 'Backspace', { repeats: 2 }),
    expect: { take: 0, cue: 0, takeClick: 0, clearClick: 0, value: 'a' },
  },
  {
    name: 'held letter in a text field types on every repeat',
    focus: '#field', value: '', run: (p) => hold(p, 'KeyX', { repeats: 2 }),
    expect: { take: 0, cue: 0, takeClick: 0, clearClick: 0, value: 'xxx' },
  },
  {
    name: 'held Space in a text field types spaces, no TAKE',
    focus: '#field', value: '', run: (p) => hold(p, 'Space', { repeats: 1 }),
    expect: { take: 0, cue: 0, takeClick: 0, clearClick: 0, value: '  ' },
  },
  {
    name: 'held Ctrl+Space (typing-safe alternate) in a field: one TAKE',
    focus: '#field', value: '', run: (p) => hold(p, 'Space', { ctrl: true, repeats: 2 }),
    expect: { take: 1, cue: 0, takeClick: 0, clearClick: 0, value: '' },
  },
  {
    name: 'modal open: Enter on its focused button stays the dialog\'s own (no cue, not consumed)',
    focus: '#ok', modal: true, run: (p) => hold(p, 'Enter', { repeats: 1 }),
    expect: { take: 0, cue: 0, takeClick: 0, clearClick: 0, okClickAtLeast: 1, repeatNotPrevented: 'Enter' },
  },
];

let failures = 0;
for (const [engineName, engine] of Object.entries({ chromium, webkit })) {
  const browser = await engine.launch({ headless: true });
  try {
    for (const c of CASES) {
      const page = await browser.newPage();
      await page.setContent(PAGE);
      await page.addScriptTag({ content: script + INSTALL });
      await page.evaluate(({ focus, value, modal }) => {
        if (modal) {
          const m = document.querySelector('#modal');
          m.hidden = false;
          m.setAttribute('aria-modal', 'true');
        }
        const el = document.querySelector(focus);
        if (value !== undefined) el.value = value;
        el.focus();
        if (value !== undefined) el.setSelectionRange(value.length, value.length);
      }, { focus: c.focus, value: c.value, modal: c.modal === true });
      await c.run(page);
      const got = await page.evaluate(() => ({ ...counts, value: document.querySelector('#field').value, seen }));
      const problems = [];
      for (const k of ['take', 'cue', 'takeClick', 'clearClick', 'value']) {
        if (k in c.expect && got[k] !== c.expect[k]) problems.push(`${k} ${JSON.stringify(got[k])} != ${JSON.stringify(c.expect[k])}`);
      }
      if (c.expect.okClickAtLeast && got.okClick < c.expect.okClickAtLeast) problems.push(`okClick ${got.okClick} < ${c.expect.okClickAtLeast}`);
      if (c.expect.repeatNotPrevented) {
        const rep = got.seen.find((s) => s.key === c.expect.repeatNotPrevented && s.repeat);
        if (!rep || rep.prevented) problems.push(`repeat ${c.expect.repeatNotPrevented} reached the dialog prevented=${rep?.prevented}`);
      }
      if (got.other.length) problems.push(`unexpected actions ${JSON.stringify(got.other)}`);
      const verdict = problems.length ? 'FAIL' : 'PASS';
      if (problems.length) failures++;
      console.log(`${verdict} ${engineName}: ${c.name}${problems.length ? ` (${problems.join('; ')})` : ''}`);
      await page.close();
    }
  } finally {
    await browser.close();
  }
}
console.log(failures ? `${failures} FAILED` : `all ${CASES.length * 2} passed`);
process.exit(failures ? 1 : 0);
