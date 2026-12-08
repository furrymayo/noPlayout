import { invoke } from '@tauri-apps/api/core';
import { run } from './driver.ts';

// Deliberately not a generic eval/remote-run API. Native bootstrap is one compiled scenario.
// TODO(M5-K): attach F1–F7 only after the real-window spike and U selector handoff; see STATUS.md.
if ((window as unknown as { __NOPLAYOUT_M5_BOOTSTRAP__?: boolean }).__NOPLAYOUT_M5_BOOTSTRAP__) {
  void (async () => {
    const rows = await run([
      { kind: 'click', target: 'show-menu-button' },
      { kind: 'expect', target: 'show-menu', text: 'New' },
      { kind: 'click', target: 'show-menu-button' },
    ]);
    await invoke('m5_acceptance_finish', { report: {
      scenario: 'bootstrap', evidence: 'real-tauri-shell-gestures',
      passed: rows.length === 3 && rows.every((r) => r.status === 'passed'), rows,
    } });
  })();
}
