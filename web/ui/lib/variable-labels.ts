// Reset presets are labels, not live clock drawing: whole seconds below a minute (UI.md §2.11).
import type { VariableView } from './types.ts';
import { clockDisplay } from './variable-format.ts';
export function displayClock(v: Extract<VariableView, { type: 'clock' }>, ms: number): string {
  if (!v.tenthsUnderMinute && Math.max(...v.resetValuesMs) <= 60000) return String((v.direction === 'down' ? Math.ceil : Math.floor)(ms / 1000));
  return clockDisplay(ms, v.direction, v.tenthsUnderMinute);
}
export function resetLabel(ms: number): string {
  return ms < 60000 ? String(ms / 1000) : clockDisplay(ms, 'down', false);
}
