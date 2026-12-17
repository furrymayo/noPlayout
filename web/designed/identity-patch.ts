import type { RuntimeFactory } from './runtime-contract';
import { EDITOR_HOOK, type EditorMount } from './editor-hook';
export interface Binding { documentId: string; documentHash: string; fixture: number; revision: number | null; segments: Record<string, number>; editor?: boolean }
export interface Patch { fixture: number; revision: number; action: number; segment: number; timeUs: bigint }
const u32 = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value <= 0xffffffff;
/** ADR0167 packet. This module is a separate test-only asset, never imported by runtime.ts. */
export function packet(patch: Patch): Uint8Array {
  if (!u32(patch.revision) || !u32(patch.action) || !Number.isInteger(patch.fixture) || patch.fixture < 0 || patch.fixture > 8 || !Number.isInteger(patch.segment) || patch.segment < 0 || patch.segment > 255 || patch.timeUs < 0n || patch.timeUs > 0xffffffffffffffffn) throw new Error('Invalid identity packet');
  const bytes = new Uint8Array(32); const view = new DataView(bytes.buffer);
  bytes.set([0x4d, 0x35, 0x54, 0x31]); bytes[4] = patch.fixture; bytes[5] = patch.segment;
  view.setUint32(6, patch.revision, true); view.setUint32(10, patch.action, true); view.setBigUint64(14, patch.timeUs, true);
  let crc = 0xffffffff;
  for (const byte of bytes.subarray(0, 28)) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
  }
  view.setUint32(28, (crc ^ 0xffffffff) >>> 0, true); return bytes;
}
/** Installed ONLY by the cfg-only Rust library response, on the normal generated factory. */
export function wrap(factory: RuntimeFactory, binding: Binding): RuntimeFactory {
  return (document, injection) => {
    const mount = injection.mount as EditorMount | undefined;
    let canvas: HTMLCanvasElement | undefined, context: CanvasRenderingContext2D | null | undefined;
    let sequence: unknown;
    let restoreSequence: unknown;
    const errors = new Set<string>();
    const history: Record<string, unknown>[] = [];
    const error = (reason: string) => { if (!errors.has(reason)) { errors.add(reason); console.error(`M5 identity: ${reason}`); } };
    if (mount) {
      const old = mount[EDITOR_HOOK];
      const paint = (sample: {segmentId?: string; timeMs: number}) => {
          // No additional clock read, evaluation or rAF: this is the value just painted.
          context?.clearRect(0, 0, 512, 32);
          if (binding.editor && sequence === undefined) return; // No successful Host Action yet.
          if (!u32(binding.revision) || !u32(sequence)) { error('revision/action outside u32 range'); return; }
          if (document.id !== binding.documentId || injection.documentHash !== binding.documentHash) { error('loaded document differs from bound export'); return; }
          const timeUs = Math.round(sample.timeMs * 1000);
          const segment = binding.fixture === 0 || sample.segmentId === undefined ? 0
            : Object.hasOwn(binding.segments, sample.segmentId) ? binding.segments[sample.segmentId] : undefined;
          if (!Number.isSafeInteger(timeUs) || timeUs < 0 || segment === undefined) { error('evaluation time/segment is not registered'); return; }
          if (!canvas) {
            canvas = mount.ownerDocument.createElement('canvas'); canvas.width = 512; canvas.height = 32;
            Object.assign(canvas.style, { position: 'absolute', left: '0', top: '0', width: '512px', height: '32px', zIndex: '2147483647', pointerEvents: 'none' });
            mount.append(canvas); context = canvas.getContext('2d');
          }
          if (!context) { error('identity canvas is unavailable'); return; }
          context.clearRect(0, 0, 512, 32);
          const patch = { fixture: binding.fixture, revision: binding.revision, action: sequence, segment, timeUs: BigInt(timeUs) };
          const bytes = packet(patch);
          bytes.forEach((byte, i) => {
            for (let bit = 0; bit < 8; bit++) {
              const cell = i * 8 + bit; context!.fillStyle = byte & (1 << bit) ? '#ffffff' : '#000000';
              context!.fillRect(cell % 64 * 8, Math.floor(cell / 64) * 8, 8, 8);
            }
          });
          // Read-only bounded native-test evidence; never the source of captured pixels.
          history.push({ ...patch, segmentId: sample.segmentId, timeUs: patch.timeUs.toString(), timeMs: sample.timeMs });
          if (history.length > 128) history.shift();
      };
      mount[EDITOR_HOOK] = {
        ...old, attachController(controller) {
          old?.attachController(binding.editor ? { ...controller, hostActionIdentity(action: number | null) { sequence = action; } } : controller);
        },
        programSample(sample) { if (!binding.editor) paint(sample); old?.programSample?.(sample); },
        editorSample(sample) { if (binding.editor) paint(sample); old?.editorSample?.(sample); },
      };
    }
    const graphic = factory(document, injection); const result = { ...graphic };
    for (const method of ['load', 'playAction', 'stopAction', 'updateAction', 'customAction', 'dispose'] as const) {
      const invoke = graphic[method] as (input: unknown) => unknown;
      (result as unknown as Record<string, unknown>)[method] = (input: unknown) => {
        const envelope = input as { id?: string; renderCharacteristics?: { v_noplayout_m5_identity?: { loadSeq: unknown; restoreSeq: unknown } }; v_noplayout_m5_identity_seq?: unknown } | undefined;
        const load = envelope?.renderCharacteristics?.v_noplayout_m5_identity;
        if (binding.editor) {
          const pending = method === 'customAction' && envelope?.id === '__m5_identity_samples'
            ? Promise.resolve({statusCode: 200, result: structuredClone(history)}) : invoke.call(graphic, input);
          return Promise.resolve(pending).then(value => {
            const status = (value as {statusCode?: number} | undefined)?.statusCode;
            // Only the session's authoritative EditorIdentity notification changes sequence.
            if (method === 'dispose' && status !== undefined && status >= 200 && status < 300) canvas?.remove();
            return value;
          });
        }
        if (method === 'load' && load) { sequence = load.loadSeq; restoreSequence = load.restoreSeq; }
        else if (envelope && Object.hasOwn(envelope, 'v_noplayout_m5_identity_seq')) sequence = envelope.v_noplayout_m5_identity_seq;
        else if (method === 'customAction' && envelope?.id === 'v_noplayout_restore') sequence = restoreSequence;

        if (method === 'customAction' && envelope?.id === '__m5_identity_samples') return Promise.resolve({ statusCode: 200, result: structuredClone(history) });
        if (method === 'dispose') canvas?.remove();
        return invoke.call(graphic, input);
      };
    }
    return result;
  };
}
