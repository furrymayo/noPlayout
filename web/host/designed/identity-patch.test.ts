// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import vectors from '../../../fixtures/designed/identity/patch-vectors.json';
import { packet, wrap } from '../../designed/identity-patch';
import { createDesignedRuntime } from '../../designed/runtime';
import { document as fixture, load, ts } from './support';

const hash = 'a'.repeat(64);
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); document.body.replaceChildren(); });
it.each(vectors)('ADR0167 byte packet and CRC match the shared golden: $name', row => {
  const bytes = packet({ ...row, timeUs: BigInt(row.timeUs) });
  expect([...bytes].map(b => b.toString(16).padStart(2, '0')).join('')).toBe(row.packetHex);
});
function page(fixtureByte = 6, revision = 3, registered = true, segmentId = 'in') {
  let now = 0;
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { frames.push(cb); return 1; });
  vi.stubGlobal('cancelAnimationFrame', vi.fn());
  const fills: { x: number; y: number; w: number; h: number; level: string }[] = [];
  const clear = vi.fn(() => { fills.length = 0; });
  const context = { fillStyle: '', clearRect: clear, fillRect(x: number, y: number, w: number, h: number) { fills.push({ x, y, w, h, level: this.fillStyle }); } };
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as unknown as CanvasRenderingContext2D);
  const node = document.createElement('div'); document.body.append(node);
  const doc = fixture();
  doc.segments[0].id = segmentId;
  const factory = wrap(createDesignedRuntime, { documentId: doc.id, documentHash: hash, fixture: registered ? fixtureByte : 0, revision, segments: registered ? { in: 13, step: 27, out: 91 } : {} });
  const runtime = factory(doc, { documentHash: hash, mount: node });
  const input = (seq: number) => ({ ...load(), renderCharacteristics: { ...load().renderCharacteristics, v_noplayout_m5_identity: { loadSeq: seq, restoreSeq: null } }, v_noplayout_m5_identity_seq: seq, v_noplayout: { ts: ts(), replay: false, serverNow: () => ts(now), seq, skipAnimationRequested: false } });
  return { runtime, input, fills, clear, node, advance(ms: number) { now = ms; frames.shift()!(ms); } };
}
it('program paint uses the exact evaluated time and registry segment, LSB first in all cells', async () => {
  const p = page(); await p.runtime.load(p.input(101));
  await p.runtime.playAction({ ...p.input(102), goto: 0, skipAnimation: true });
  p.advance(250);
  const bytes = packet({ fixture: 6, revision: 3, action: 102, segment: 13, timeUs: 250000n });
  expect(p.fills).toHaveLength(256);
  p.fills.forEach((cell, n) => expect(cell).toEqual({ x: n % 64 * 8, y: Math.floor(n / 64) * 8, w: 8, h: 8, level: bytes[Math.floor(n / 8)] & (1 << (n % 8)) ? '#ffffff' : '#000000' }));
  const result = await p.runtime.customAction({ id: '__m5_identity_samples', payload: {} });
  expect(result).toMatchObject({ statusCode: 200, result: expect.arrayContaining([expect.objectContaining({ fixture: 6, revision: 3, action: 102, segment: 13, timeMs: 250, timeUs: '250000' })]) });
  await p.runtime.dispose({});
});
it('unregistered documents paint decodable fixture0/segment0 with real revision/action/time', async () => {
  const p = page(6, 19, false); await p.runtime.load(p.input(8));
  await p.runtime.playAction({ ...p.input(9), goto: 0, skipAnimation: true }); p.advance(500);
  const result = await p.runtime.customAction({ id: '__m5_identity_samples', payload: {} });
  expect(result).toMatchObject({ result: expect.arrayContaining([expect.objectContaining({ fixture: 0, segment: 0, revision: 19, action: 9, timeUs: '500000' })]) });
  expect(p.fills).toHaveLength(256); await p.runtime.dispose({});
});
it('registered but no current segment uses segment0, not an invented ordinal', async () => {
  const p = page(); await p.runtime.load(p.input(7));
  expect(await p.runtime.customAction({ id: '__m5_identity_samples', payload: {} })).toMatchObject({ result: expect.arrayContaining([expect.objectContaining({ segment: 0, action: 7, timeUs: '0' })]) });
  await p.runtime.dispose({});
});
it('a prototype-looking missing segment fails the diagnostic without rejecting real playback', async () => {
  const error = vi.spyOn(console, 'error').mockImplementation(() => {});
  const p = page(6, 3, true, 'constructor'); await p.runtime.load(p.input(1));
  expect(await p.runtime.playAction({ ...p.input(2), goto: 0, skipAnimation: true })).toMatchObject({ statusCode: 200 });
  expect(p.fills).toEqual([]); expect(error).toHaveBeenCalledTimes(1);
  await p.runtime.dispose({});
});
it.each(['revision', 'action'] as const)('out-of-range %s clears the old patch and logs once, never truncates', async field => {
  const error = vi.spyOn(console, 'error').mockImplementation(() => {});
  const p = page(6, field === 'revision' ? 4294967296 : 3);
  await p.runtime.load(p.input(1));
  if (field === 'action') expect(p.fills).toHaveLength(256);
  await p.runtime.playAction({ ...p.input(field === 'action' ? 4294967296 : 2), goto: 0, skipAnimation: true });
  p.advance(250); p.advance(500);
  expect(p.fills).toEqual([]); expect(error).toHaveBeenCalledTimes(1);
  await p.runtime.dispose({});
});
it('ordinary runtime has no canvas/patch without the Rust-only wrapper signal', async () => {
  const node = document.createElement('div'); document.body.append(node);
  const runtime = createDesignedRuntime(fixture(), { documentHash: hash, mount: node });
  await runtime.load(load()); expect(node.querySelector('canvas')).toBeNull(); await runtime.dispose({});
});
it('does not invent an identity from an unbound timing-envelope seq field', async () => {
  const error = vi.spyOn(console, 'error').mockImplementation(() => {});
  const p = page();
  await p.runtime.load({ ...load(), v_noplayout: p.input(999).v_noplayout });
  expect(p.fills).toEqual([]);
  expect(await p.runtime.customAction({ id: '__m5_identity_samples', payload: {} })).toMatchObject({ result: [] });
  expect(error).toHaveBeenCalledTimes(1);
  await p.runtime.dispose({});
});
it('cfg metadata keeps the actual load, restore and replay identities, not channel lastSeq', async () => {
  const p = page();
  const input = { ...p.input(999), renderCharacteristics: { ...load().renderCharacteristics, v_noplayout_m5_identity: { loadSeq: 11, restoreSeq: 17 } } };
  await p.runtime.load(input);
  const samples = async () => {
    const value = await p.runtime.customAction({ id: '__m5_identity_samples', payload: {} });
    expect(value).toMatchObject({ statusCode: 200 });
    return (value as unknown as { result: { action: number }[] }).result;
  };
  expect((await samples()).at(-1)?.action).toBe(11);
  const play = { ...p.input(999), goto: 0, skipAnimation: true, v_noplayout_m5_identity_seq: 13 };
  await p.runtime.playAction(play); p.advance(250);
  expect((await samples()).at(-1)?.action).toBe(13);
  const checkpoint = await p.runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} });
  await p.runtime.customAction({ ...load(), v_noplayout: p.input(999).v_noplayout, id: 'v_noplayout_restore', payload: { state: checkpoint.result, cutTs: ts(250), nowTs: ts(250) } });
  expect((await samples()).at(-1)?.action).toBe(17);
  await p.runtime.playAction({ ...play, v_noplayout_m5_identity_seq: 19 });
  expect((await samples()).at(-1)?.action).toBe(19);
  const liveRestore = { ...p.input(999), id: 'v_noplayout_restore', payload: { state: checkpoint.result, cutTs: ts(250), nowTs: ts(250) }, v_noplayout_m5_identity_seq: 23 };
  await p.runtime.customAction(liveRestore);
  expect((await samples()).at(-1)?.action).toBe(23);
  await p.runtime.dispose({});
});
