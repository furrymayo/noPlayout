const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const vm = require('node:vm');
const code = readFileSync(join(__dirname, '../src/editor/coded-adapter.js'), 'utf8');
function rig() {
  let now = 100000; const logs = [];
  const ctx = vm.createContext({ console: { debug: text => logs.push(text) } });
  vm.runInContext(code, ctx);
  const input = (us = now) => ({ v_noplayout: { ts: { mono: { run: 'run', us } }, serverNow: () => ({ mono: { run: 'run', us: now } }) } });
  const calls = [];
  const element = {};
  for (const name of ['load', 'playAction', 'stopAction', 'dispose']) element[name] = async function(p) { assert.equal(this, element); calls.push([name, p]); return { statusCode: 200 }; };
  ctx.v_noplayout_prepare_coded(element, 'a'.repeat(64), 'b'.repeat(64));
  return { element, input, calls, logs, advance: us => { now += us; } };
}
test('coded source labels host-control time and delegates original methods unchanged', async () => {
  const r = rig(); assert.equal(r.element.v_noplayoutEditorFrameSourceReady(), false);
  const load = r.input(); await r.element.load(load);
  assert.equal(r.calls[0][1], load);
  assert.equal(r.element.v_noplayoutEditorFrame().segmentId, 'loaded');
  r.advance(250000); const play = { ...r.input(), goto: 0 }; await r.element.playAction(play);
  r.advance(123000);
  const sample = r.element.v_noplayoutEditorFrame();
  assert.equal(sample.segmentId, 'in'); assert.equal(sample.timeMs, 123);
  assert.equal(sample.loadId, 'run/100000'); assert.equal(sample.commandSeq, 1);
  assert.equal(sample.documentHash, 'a'.repeat(64)); assert.equal(sample.draftHash, 'b'.repeat(64));
  await r.element.playAction({ ...r.input(), goto: 2 });
  assert.equal(r.element.v_noplayoutEditorFrame().segmentId, 'step:2');
  await r.element.stopAction(r.input());
  assert.equal(r.element.v_noplayoutEditorFrame().segmentId, 'out');
  await r.element.dispose({}); assert.equal(r.element.v_noplayoutEditorFrame(), null);
});
test('pending and refused actions never relabel an old paint with a new control', async () => {
  let release;
  const ctx = vm.createContext({ console: { debug() {} } }); vm.runInContext(code, ctx);
  const element = { load: async () => ({ statusCode: 200 }), playAction: () => new Promise(resolve => { release = resolve; }), stopAction() {}, dispose() {} };
  ctx.v_noplayout_prepare_coded(element, 'a'.repeat(64), 'b'.repeat(64));
  const input = { v_noplayout: { ts: { mono: { run: 'r', us: 1 } }, serverNow: () => ({ mono: { run: 'r', us: 2 } }) } };
  await element.load(input);
  const pending = element.playAction({ ...input, goto: 0 });
  assert.equal(element.v_noplayoutEditorFrameSourceReady(), false);
  assert.equal(element.v_noplayoutEditorFrame(), null);
  release({ statusCode: 422 }); await pending;
  assert.equal(element.v_noplayoutEditorFrame(), null, 'unknown partial effects fail closed');
});
test('void OGraf successes keep their original return value and acquire a host-control sample', async () => {
  const ctx = vm.createContext({ console: { debug() {} } }); vm.runInContext(code, ctx);
  const element = { async load() {}, async playAction() {}, async stopAction() {}, dispose() {} };
  ctx.v_noplayout_prepare_coded(element, 'a'.repeat(64), 'b'.repeat(64));
  const input = { v_noplayout: { ts: { mono: { run: 'r', us: 1 } }, serverNow: () => ({ mono: { run: 'r', us: 2 } }) } };
  assert.equal(await element.load(input), undefined);
  assert.equal(element.v_noplayoutEditorFrame().segmentId, 'loaded');
  assert.equal(await element.playAction({ ...input, goto: 0 }), undefined);
  assert.equal(element.v_noplayoutEditorFrame().segmentId, 'in');
});
