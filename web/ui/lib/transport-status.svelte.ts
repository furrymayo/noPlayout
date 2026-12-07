// One non-modal refusal line. No delayed operation is kept or retried (D4/F6).
export const transportStatus: { title: string | null; generation: number; channelId: string | null } =
  $state({ title: null, generation: 0, channelId: null });
let expiry: ReturnType<typeof setTimeout> | undefined;

export function clearHeldStatus(): void {
  clearTimeout(expiry); expiry = undefined;
  transportStatus.title = null; transportStatus.channelId = null;
}

export function showHeldStatus(title: string, generation: number, channelId: string | null): void {
  clearHeldStatus();
  Object.assign(transportStatus, { title, generation, channelId });
  expiry = setTimeout(clearHeldStatus, 5000);
}

/** Settings is a complete status frame; channels identifies which channel it covers. */
export function heldStatusFrame(generation: number, channels?: readonly string[]): void {
  if (transportStatus.generation !== generation || !transportStatus.title) return;
  if (!channels || transportStatus.channelId === null || channels.includes(transportStatus.channelId)) clearHeldStatus();
}
