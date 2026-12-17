// Test-only observer injected into copied host HTML. Never bundled into an export.
(() => {
  const down = [], up = [], inputs = [];
  const push = (list, value) => { list.push(value); if (list.length > 128) list.shift(); };
  const stamp = value => value && { utcUs: value.utcUs, mono: { run: value.mono?.run, us: value.mono?.us },
    ...(value.slot ? { slot: structuredClone(value.slot) } : {}) };
  const entry = value => ({ seq: value.seq, method: value.method, ts: stamp(value.ts) });
  const layer = value => ({ instanceId: value.instanceId, generation: value.generation,
    loadTs: stamp(value.loadTs), journal: value.journal.map(entry) });
  const NativeSocket = globalThis.WebSocket;
  globalThis.WebSocket = class extends NativeSocket {
    constructor(...args) {
      super(...args);
      this.addEventListener('message', event => {
        const value = JSON.parse(event.data);
        if (value.type === 'TimeSync') push(down, { type: value.type, serverNow: stamp(value.serverNow) });
        if (value.type === 'Action') push(down, { type: value.type, ...entry(value) });
        if (value.type === 'Snapshot') push(down, { type: value.type, serverNow: stamp(value.serverNow),
          layers: value.layers.map(layer) });
      });
    }
    send(text) {
      const value = JSON.parse(text);
      // Strict allow-list: registration credentials, locations and arbitrary payloads are not retained.
      if (value.type === 'Beat') push(up, { type: value.type, n: value.n, rafCount: value.rafCount,
        lagMs: value.lagMs, lastAppliedSeq: value.lastAppliedSeq });
      super.send(text);
    }
  };
  globalThis.__noplayoutProtocolTest = {
    recordInput(method, input) {
      if (input.v_noplayout) push(inputs, { method, id: input.id, ts: stamp(input.v_noplayout.ts), replay: input.v_noplayout.replay });
    },
    read(now1, now2) {
      return structuredClone({ role: document.documentElement.dataset.role, down, up, inputs,
        now1: stamp(now1), now2: stamp(now2), visibility: [...document.querySelectorAll('[data-designed-id]')]
          .map(node => ({ id: node.dataset.designedId, visibility: getComputedStyle(node).visibility })) });
    },
  };
})();
