// A single animation-frame driver; subscribers publish only changed display strings.
// Time and frame scheduling are injectable; no endpoint or timer supplies time.
import { serverNowUs } from './variables.svelte.ts';
export function createClockTicker(now = serverNowUs, request: (cb: FrameRequestCallback) => number = cb => requestAnimationFrame(cb), cancel: (id: number) => void = id => cancelAnimationFrame(id)) {
  const mounted = new Set<{ draw: (now: number) => string; publish: (text: string) => void; last: string | null }>();
  let pending: number | null = null;
  function tick() {
    pending = null;
    const time = now();
    for (const row of mounted) {
      const text = row.draw(time);
      if (text !== row.last) { row.last = text; row.publish(text); }
    }
    if (mounted.size) pending = request(tick);
  }
  return { mount(draw: (now: number) => string, publish: (text: string) => void) {
    const row = { draw, publish, last: null as string | null }; mounted.add(row);
    const text = draw(now()); row.last = text; publish(text);
    if (pending === null) pending = request(tick);
    return () => { mounted.delete(row); if (!mounted.size && pending !== null) { cancel(pending); pending = null; } };
  } };
}
export const clockTicker = createClockTicker();
