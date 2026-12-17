import { readFileSync } from 'node:fs';
import { createContext, runInContext } from 'node:vm';
import { describe, expect, it } from 'vitest';

const script = readFileSync(new URL('../../../fixtures/designed/checkpoint-probe/protocol-observer.js', import.meta.url), 'utf8');

class NativeSocket {
  sent: string[] = [];
  onMessage?: (event: { data: string }) => void;
  addEventListener(name: string, listener: (event: { data: string }) => void) {
    if (name === 'message') this.onMessage = listener;
  }
  send(text: string) { this.sent.push(text); }
  receive(value: unknown) { this.onMessage?.({ data: JSON.stringify(value) }); }
}
function observer() {
  const context = createContext({
    WebSocket: NativeSocket, structuredClone,
    document: { documentElement: { dataset: { role: 'editor' } }, querySelectorAll: () => [] },
  });
  runInContext(script, context);
  const socket = runInContext('new WebSocket()', context) as NativeSocket;
  const read = () => JSON.parse(JSON.stringify(runInContext('__noplayoutProtocolTest.read(null, null)', context)));
  return { context, socket, read };
}

// Synthetic observer vectors, not browser/CEF acceptance evidence.
describe('test-only native protocol observer', () => {
  it('forwards native sends untouched and never records registration or arbitrary payloads', () => {
    const { socket, read } = observer();
    const registration = JSON.stringify({ type: 'Register', token: 'CREDENTIAL_SENTINEL', url: 'LOCATION_SENTINEL' });
    socket.send(registration);
    socket.send(JSON.stringify({ type: 'Beat', n: 1, rafCount: 2, lagMs: 3, lastAppliedSeq: 4, token: 'CREDENTIAL_SENTINEL' }));
    const ts = { utcUs: 5, mono: { run: 'unit-vector', us: 5 } };
    socket.receive({ type: 'Action', seq: 1, method: 'load', ts, params: { privateData: 'PAYLOAD_SENTINEL' } });
    const observed = read();
    expect(socket.sent[0]).toBe(registration);
    expect(observed.up).toEqual([{ type: 'Beat', n: 1, rafCount: 2, lagMs: 3, lastAppliedSeq: 4 }]);
    expect(observed.down).toEqual([{ type: 'Action', seq: 1, method: 'load', ts }]);
    const encoded = JSON.stringify(observed);
    for (const marker of ['CREDENTIAL_SENTINEL', 'LOCATION_SENTINEL', 'PAYLOAD_SENTINEL']) expect(encoded).not.toContain(marker);
  });

  it('keeps only the latest bounded native observations without changing their values', () => {
    const { socket, read } = observer();
    for (let n = 0; n < 200; n++) socket.send(JSON.stringify({ type: 'Beat', n, rafCount: n, lagMs: n, lastAppliedSeq: n }));
    const observed = read();
    expect(observed.up).toHaveLength(128);
    expect(observed.up[0].n).toBe(72);
    expect(observed.up.at(-1)).toEqual({ type: 'Beat', n: 199, rafCount: 199, lagMs: 199, lastAppliedSeq: 199 });
    expect(socket.sent).toHaveLength(200);
  });
});
