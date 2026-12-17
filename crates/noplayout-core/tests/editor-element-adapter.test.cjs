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
function attach(r, observation, stamp = { mono: { run: 'run-a', us: 42 } }) {
  let controller;
  const seen = [];
  const element = { v_noplayoutEditor: { attachController: value => { controller = value; }, observe: value => seen.push(value) } };
  r.context.v_noplayout_prepare_editor(element, 'a'.repeat(64), `https://fixture.invalid/editor/drafts/lease/${'b'.repeat(64)}/graphic.mjs`, { v_noplayout: { ts: stamp } });
  const presentations = [];
  const original = { setPresentation: value => { presentations.push(value); element.v_noplayoutEditor.observe(observation); }, seek() {}, play() {}, resume() {}, pause() {}, loop() {}, setData() {} };
  element.v_noplayoutEditor.attachController(original);
  return { element, controller, original, presentations, seen };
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

test('private resume invalidates the preceding ticket and advances its own command identity', () => {
  const r = rig(); const a = attach(r, { segmentId: 'in', timeMs: 250, paused: true, loop: false });
  a.controller.seek('in', 250);
  r.frame(10, () => assert.equal(a.element.v_noplayoutEditorFrame().commandSeq, 1));
  const before = r.logs.length;
  a.controller.resume();
  assert.equal(r.logs.length, before + 1);
  assert.equal(r.logs.at(-1), 'noplayout-editor-frame-command');
  r.frame(20, () => {
    a.element.v_noplayoutEditor.observe({ segmentId: 'in', timeMs: 275, paused: false, loop: false });
    const frame = a.element.v_noplayoutEditorFrame();
    assert.equal(frame.commandSeq, 2);
    assert.equal(frame.paused, false);
    assert.equal(frame.timeMs, 275);
  });
});

test('identical draft reloads retain their distinct original host-load stamp', () => {
  const r = rig();
  const a = attach(r, { segmentId: 'in', timeMs: 0, paused: true, loop: false });
  const stamp = { mono: { run: 'run-a', us: 43 } };
  const b = attach(r, { segmentId: 'in', timeMs: 0, paused: true, loop: false }, stamp);
  stamp.mono.us = 44;
  r.frame(10, () => {
    assert.equal(a.element.v_noplayoutEditorFrame().loadId, 'run-a/42');
    assert.equal(b.element.v_noplayoutEditorFrame().loadId, 'run-a/43');
    assert.equal(a.element.v_noplayoutEditorFrame().commandSeq, 0);
    a.controller.seek('in', 0);
    assert.equal(a.element.v_noplayoutEditorFrame().commandSeq, 1);
    b.controller.seek('in', 0);
    b.controller.pause();
    assert.equal(b.element.v_noplayoutEditorFrame().commandSeq, 2);
  });
});

test('a refused presentation preserves both command identity and the previous eye filter', () => {
  const r = rig(); const a = attach(r, { segmentId: 'in', timeMs: 0, paused: true, loop: false });
  a.controller.setPresentation({ hiddenElementIds: ['bar'] });
  const apply = a.original.setPresentation;
  a.original.setPresentation = value => {
    if (value.hiddenElementIds.includes('missing')) throw new Error('fixture refusal');
    return apply(value);
  };
  assert.throws(() => a.controller.setPresentation({ hiddenElementIds: ['missing'] }));
  r.frame(10, () => assert.equal(a.element.v_noplayoutEditorFrame().commandSeq, 1));
  assert.deepEqual([...a.presentations.at(-1).hiddenElementIds], ['bar']);
});
