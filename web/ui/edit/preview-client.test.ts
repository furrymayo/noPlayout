// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { FrameGuard, framesFromSocket, parseMonitorFrame } from './preview-client';
import type { MonitorFrame } from '../../shared/editor-api';
import type { SocketLike } from '../lib/events';
const frame = (patch: Partial<MonitorFrame> = {}): MonitorFrame => ({ sourceKind: 'designed', leaseId: 'lease', documentRevision: 3, editSequence: 4, draftHash: 'a'.repeat(64), requestId: 'seek', frameSeq: 1, segmentId: 'in', timeMs: 0, raster: { width: 1920, height: 1080, frameRate: { numerator: 60000, denominator: 1001 } }, mediaType: 'image/jpeg', frameUrl: 'data:image/jpeg;base64,/9j/2Q==', ...patch });
function socket(): SocketLike { return { send: vi.fn(), close: vi.fn(), onopen: null, onmessage: null, onclose: null, onerror: null }; }

describe('bounded editor picture stream', () => {
  it('rejects non-text, arbitrary URLs, malformed/oversized media and invalid identities before decoding', () => {
    expect(parseMonitorFrame(JSON.stringify(frame()))).toEqual(frame());
    for (const f of [frame({ frameUrl: 'https://example.invalid/x.jpg' }), frame({ frameUrl: 'data:image/png;base64,AAAA' }), frame({ frameSeq: NaN }), frame({ timeMs: -1 }), frame({ frameUrl: 'data:image/jpeg;base64,!!!!' }), frame({ draftHash: 'bad' }), frame({ frameUrl: 'data:image/jpeg;base64,'+'A'.repeat(6*1024*1024) })]) expect(parseMonitorFrame(JSON.stringify(f))).toBeNull();
    expect(parseMonitorFrame(new ArrayBuffer(1))).toBeNull();
  });
  it('one exact text next credit only after consumer presents/drops; abort detaches callbacks', async () => {
    const s = socket(), abort = new AbortController(); const stream = framesFromSocket(s, abort.signal)[Symbol.asyncIterator]();
    const first = stream.next(); s.onopen?.(); expect(s.send).toHaveBeenCalledExactlyOnceWith('next');
    s.onmessage?.({ data: JSON.stringify(frame()) }); expect((await first).value).toEqual(frame());
    expect(s.send).toHaveBeenCalledTimes(1);
    const second = stream.next(); expect(s.send).toHaveBeenCalledTimes(2);
    abort.abort(); expect((await second).done).toBe(true); expect(s.close).toHaveBeenCalledOnce(); expect(s.onmessage).toBeNull();
  });
  it('unsolicited second frame fails closed instead of building a queue', async () => {
    const s = socket(), stream = framesFromSocket(s, new AbortController().signal)[Symbol.asyncIterator]();
    const first = stream.next(); s.onopen?.(); s.onmessage?.({ data: JSON.stringify(frame()) }); await first;
    s.onmessage?.({ data: JSON.stringify(frame({ frameSeq: 2 })) });
    expect(s.close).toHaveBeenCalledOnce(); expect((await stream.next()).done).toBe(true);
  });
  it('rejects previous draft, same-revision stale seek, non-monotonic seq, different raster or epoch', () => {
    const guard = new FrameGuard(); guard.expect(frame(), 1);
    expect(guard.accept(frame(), 1)).toBe(true); expect(guard.accept(frame(), 1)).toBe(false);
    expect(guard.accept(frame({ frameSeq: 2, editSequence: 3 }), 1)).toBe(false);
    expect(guard.accept(frame({ frameSeq: 2, requestId: 'previous' }), 1)).toBe(false);
    expect(guard.accept(frame({ frameSeq: 2, leaseId: 'old' }), 1)).toBe(false);
    expect(guard.accept(frame({ frameSeq: 2, raster: { ...frame().raster, width: 1280 } }), 1)).toBe(false);
    expect(guard.accept(frame({ frameSeq: 2 }), 2)).toBe(false);
  });
});
