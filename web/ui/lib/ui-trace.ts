// Kit diagnostics: the UI's own key handling, written to the app log by the shell's `ui_trace`
// command, so a show-kit keyboard FAIL says whether the app saw the key and what it did with it.
// The shell prints only when the kit starts it with NOPLAYOUT_UI_TRACE=1; outside the app, and
// in an app started any other way, this sends nothing after the first check.

import { invoke } from '@tauri-apps/api/core';
import { inTauri } from './app.ts';

let enabled: Promise<boolean> | null = null;

export function uiTrace(line: string): void {
  if (!inTauri()) return;
  const on = enabled ?? (enabled = invoke<boolean>('ui_trace_enabled').catch(() => false));
  const at = Math.round(performance.now());
  void on.then((yes: boolean) => {
    if (yes) void invoke('ui_trace', { line: `${at} ms ${line}` }).catch(() => {});
  });
}
