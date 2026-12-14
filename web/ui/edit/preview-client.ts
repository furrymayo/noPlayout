import { EDITOR_FRAME_CREDIT, MAX_EDITOR_FRAME_TEXT_BYTES, MAX_EDITOR_JPEG_BYTES, type MonitorFrame, type FrameIdentity } from '../../shared/editor-api';
import type { SocketLike } from '../lib/events';
const integer = (v: unknown) => typeof v === 'number' && Number.isSafeInteger(v) && v >= 0;
export function parseMonitorFrame(data: unknown): MonitorFrame | null {
  if (typeof data !== 'string' || data.length > MAX_EDITOR_FRAME_TEXT_BYTES || new TextEncoder().encode(data).length > MAX_EDITOR_FRAME_TEXT_BYTES) return null;
  try {
    const f = JSON.parse(data) as MonitorFrame;
    if (!f || !['designed','coded'].includes(f.sourceKind) || !['leaseId','requestId','segmentId'].every(k => typeof f[k as keyof MonitorFrame] === 'string' && String(f[k as keyof MonitorFrame]).length > 0 && String(f[k as keyof MonitorFrame]).length <= 256) ||
      !integer(f.documentRevision) || !integer(f.editSequence) || !integer(f.frameSeq) || !Number.isFinite(f.timeMs) || f.timeMs < 0 || f.timeMs > 86400000 || !/^[0-9a-f]{64}$/.test(f.draftHash) || f.mediaType !== 'image/jpeg') return null;
    const r = f.raster;
    if (!r || !integer(r.width) || !integer(r.height) || r.width < 1 || r.height < 1 || r.width > 8192 || r.height > 8192 || r.width*r.height > 16777216 || !integer(r.frameRate?.numerator) || !integer(r.frameRate?.denominator) || !r.frameRate.numerator || !r.frameRate.denominator) return null;
    if (typeof f.frameUrl !== 'string' || !f.frameUrl.startsWith('data:image/jpeg;base64,')) return null;
    const b64 = f.frameUrl.slice('data:image/jpeg;base64,'.length);
    if (!b64.length || b64.length % 4 || b64.length/4*3-(b64.endsWith('==') ? 2 : b64.endsWith('=') ? 1 : 0) > MAX_EDITOR_JPEG_BYTES || !/^[A-Za-z0-9+/]+={0,2}$/.test(b64)) return null;
    return f;
  } catch { return null; }
}
/** No eager generator prefetch: credit is granted by next(), after presentation completes. */
export function framesFromSocket(socket: SocketLike, signal: AbortSignal): AsyncIterable<MonitorFrame> {
  let opened = false, ended = false, credit = false, waiter: ((value: IteratorResult<MonitorFrame>) => void) | undefined;
  const finish = () => {
    if (ended) return; ended = true;
    socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
    signal.removeEventListener('abort', finish); socket.close(); waiter?.({ done: true, value: undefined }); waiter = undefined;
  };
  const request = () => { if (opened && waiter && !credit && !ended) { credit = true; socket.send(EDITOR_FRAME_CREDIT); } };
  socket.onopen = () => { opened = true; request(); };
  socket.onmessage = ({ data }) => {
    if (ended) return;
    if (!credit || !waiter) { finish(); return; }
    credit = false;
    const frame = parseMonitorFrame(data);
    if (!frame) { finish(); return; }
    const resolve = waiter; waiter = undefined; resolve({ done: false, value: frame });
  };
  socket.onerror = finish; socket.onclose = finish;
  signal.addEventListener('abort', finish, { once: true }); if (signal.aborted) finish();
  const iterator: AsyncIterableIterator<MonitorFrame> = {
    [Symbol.asyncIterator]() { return this; },
    next() {
      if (ended) return Promise.resolve({ done: true, value: undefined });
      if (waiter) { finish(); return Promise.reject(new Error('Concurrent editor picture reads')); }
      return new Promise(resolve => { waiter = resolve; request(); });
    },
    return() { finish(); return Promise.resolve({ done: true, value: undefined }); },
  };
  return iterator;
}
export class FrameGuard {
  private wanted?: FrameIdentity; private epoch = -1; private lastSeq = -1; private leaseId?: string;
  expect(identity: FrameIdentity, epoch: number): void {
    if (this.leaseId !== identity.leaseId || this.epoch !== epoch) this.lastSeq = -1;
    this.leaseId = identity.leaseId; this.wanted = identity; this.epoch = epoch;
  }
  matches(f: MonitorFrame, epoch: number): boolean {
    const w = this.wanted;
    return !!w && this.epoch === epoch && ['leaseId','sourceKind','documentRevision','editSequence','draftHash','requestId'].every(k => f[k as keyof FrameIdentity] === w[k as keyof FrameIdentity]) &&
      f.raster.width === w.raster.width && f.raster.height === w.raster.height &&
      f.raster.frameRate.numerator === w.raster.frameRate.numerator && f.raster.frameRate.denominator === w.raster.frameRate.denominator;
  }
  accept(f: MonitorFrame, epoch: number): boolean {
    if (!this.matches(f, epoch) || f.frameSeq <= this.lastSeq) return false;
    this.lastSeq = f.frameSeq; return true;
  }
  invalidate(): void { this.wanted = undefined; }
  clear(): void { this.wanted = undefined; this.leaseId = undefined; this.lastSeq = -1; this.epoch = -1; }
}
