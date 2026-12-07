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

/** A settings frame is emitted on commit, unlike channels updates during an apply. */
export function heldStatusFrame(generation: number): void {
  if (transportStatus.generation !== generation || !transportStatus.title) return;
  clearHeldStatus();
}
