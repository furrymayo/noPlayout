const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const vm = require('node:vm');
const code = readFileSync(join(__dirname, '../src/editor/element-adapter.js'), 'utf8');
function rig() {
  const callbacks = [];
  const logs = [];
  const context = vm.createContext({ URL, console: { debug: text => logs.push(text) }, requestAnimationFrame: cb => { callbacks.push(cb); return callbacks.length; } });
  vm.runInContext(code, context);
  const frame = (stamp, callback) => { context.requestAnimationFrame(callback); while (callbacks.length) callbacks.shift()(stamp); };
  return { context, frame, logs };
}
function attach(r, observation) {
  let controller;
  const seen = [];
  const element = { v_noplayoutEditor: { attachController: value => { controller = value; }, observe: value => seen.push(value) } };
  r.context.v_noplayout_prepare_editor(element, 'a'.repeat(64), `https://fixture.invalid/editor/drafts/lease/${'b'.repeat(64)}/graphic.mjs`);
  const presentations = [];
  const original = { setPresentation: value => { presentations.push(value); element.v_noplayoutEditor.observe(observation); }, seek() {}, play() {}, pause() {}, loop() {}, setData() {} };
  element.v_noplayoutEditor.attachController(original);
  return { element, controller, presentations, seen };
}
test('ordinary OGraf host does not acquire an editor sampler or rAF wrapper', () => {
  const r = rig(); const request = r.context.requestAnimationFrame; const element = {};
  r.context.v_noplayout_prepare_editor(element, 'a'.repeat(64), 'https://fixture.invalid/graphic.mjs');
  assert.equal(element.v_noplayoutEditorFrame, undefined);
  assert.equal(r.context.requestAnimationFrame, request);
});
test('paused sampling refreshes within the current rAF and preserves presentation', () => {
  const r = rig(); const a = attach(r, { segmentId: 'in', timeMs: 250, paused: true, loop: false });
  assert.equal(a.element.v_noplayoutEditorFrame(), null);
  a.controller.setPresentation({ hiddenElementIds: ['bar'] });
  r.frame(10, () => {
    const sample = a.element.v_noplayoutEditorFrame();
    assert.equal(sample.timeMs, 250);
    assert.equal(sample.draftHash, 'b'.repeat(64));
    assert.equal(sample.documentHash, 'a'.repeat(64));
  });
  assert.equal(a.presentations.at(-1).hiddenElementIds[0], 'bar');
  assert.equal(a.element.v_noplayoutEditorFrame(), null, 'rAF context is restored afterwards');
});
test('playback never substitutes a previous or outside-rAF observation', () => {
  const r = rig(); const a = attach(r, { segmentId: 'step', timeMs: 100, paused: false, loop: false });
  a.element.v_noplayoutEditor.observe({ segmentId: 'step', timeMs: 100, paused: false, loop: false });
  r.frame(10, () => assert.equal(a.element.v_noplayoutEditorFrame(), null));
  r.frame(20, () => {
    a.element.v_noplayoutEditor.observe({ segmentId: 'step', timeMs: 200, paused: false, loop: false });
    assert.equal(a.element.v_noplayoutEditorFrame().timeMs, 200);
  });
  r.frame(30, () => assert.equal(a.element.v_noplayoutEditorFrame(), null));
});

test('page controls invalidate an in-flight ticket; sampler refresh does not', () => {
  const r = rig(); const a = attach(r, { segmentId: 'in', timeMs: 250, paused: true, loop: false });
  a.controller.seek('in', 250);
  assert.equal(r.logs.at(-1), 'noplayout-editor-frame-command');
  a.controller.setPresentation({ hiddenElementIds: [] });
  const before = r.logs.length;
  r.frame(10, () => a.element.v_noplayoutEditorFrame());
  assert.equal(r.logs.length, before, 'private paused refresh must not cancel its own frame');
});
