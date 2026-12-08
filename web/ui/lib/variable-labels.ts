// Reset presets are labels, not live clock drawing: whole seconds below a minute (UI.md §2.11).
import { clockDisplay } from './variable-format.ts';
export function resetLabel(ms: number): string {
  return ms < 60000 ? String(ms / 1000) : clockDisplay(ms, 'down', false);
}
