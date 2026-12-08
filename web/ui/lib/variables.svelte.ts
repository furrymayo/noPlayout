// ADR 0175: event-owned variable slice. HTTP mutation results deliberately are not applied:
// the frozen mutation response has no revision, so events are the sole authority.
import type { EventFrame, PlayoutSnapshot, Ts, VariableChanged, VariableDeleted, VariablesEvent, VariableView } from './types.ts';
export function createVariablesStore(now: () => number = () => (performance.timeOrigin + performance.now()) * 1000) {
  let items = $state<VariableView[]>([]);
  let offsets: number[] = [];
  let revision = -1;
  const byId = $derived(new Map(items.map(v => [v.id, v])));
  const byRemoteName = $derived(new Map(items.map(v => [v.remoteName, v])));
  const deletions = new Set<(event: VariableDeleted, old: VariableView | undefined) => void>();
  function sample(ts: Ts) {
    if (!Number.isFinite(ts?.utcUs)) return;
    offsets.push(ts.utcUs - now());
    if (offsets.length > 16) offsets.shift();
  }
  function reset() { items = []; offsets = []; revision = -1; }
  function frame(frame: EventFrame) {
    const payload = frame.payload as Partial<{ serverNow: Ts }>;
    if (payload?.serverNow) sample(payload.serverNow);
    if (frame.rev < revision) return;
    switch (frame.kind) {
      case 'snapshot':
      case 'variables': {
        const p = frame.payload as PlayoutSnapshot | VariablesEvent;
        items = p.variables ?? []; revision = frame.rev; break;
      }
      case 'variableChanged': {
        const { variable } = frame.payload as VariableChanged;
        if (!variable) return;
        const index = items.findIndex(v => v.id === variable.id);
        if (index < 0) items = [...items, variable];
        else items = items.map((v, i) => i === index ? variable : v);
        revision = frame.rev; break;
      }
      case 'variableDeleted': {
        const event = frame.payload as VariableDeleted;
        const old = byId.get(event.id);
        items = items.filter(v => v.id !== event.id); revision = frame.rev;
        for (const listener of deletions) listener(event, old);
      }
    }
  }
  return { get items() { return items; }, get byId() { return byId; }, get byRemoteName() { return byRemoteName; },
    sample, frame, reset, serverNowUs: () => now() + (offsets.length ? Math.max(...offsets) : 0),
    onDeleted(listener: (event: VariableDeleted, old: VariableView | undefined) => void) { deletions.add(listener); return () => deletions.delete(listener); } };
}
export const variables = createVariablesStore();
export const serverNowUs = () => variables.serverNowUs();
