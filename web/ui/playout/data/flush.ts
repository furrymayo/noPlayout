// One visible data panel owns pending typing work. Transport uses this narrow hook rather
// than adding another key listener or interpreting PATCH success as a completed TAKE.
type Flush = (itemId: string) => Promise<number>;
let flush: Flush | undefined;
export function registerDataFlush(handler: Flush): () => void {
  flush = handler;
  return () => { if (flush === handler) flush = undefined; };
}
/** Number of refused/timed-out local fields; the operator's TAKE still proceeds (D8). */
export function flushSelectedData(itemId: string | null): Promise<number> {
  return itemId && flush ? flush(itemId) : Promise.resolve(0);
}
