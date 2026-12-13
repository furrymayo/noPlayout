<script lang="ts">
  import type { Settings } from '../lib/types.ts';
  import { settings as W } from '../wording/settings.ts';
  import { store } from '../lib/store.svelte.ts';
  import Disclosure from './Disclosure.svelte';
  import { UI_SCALES } from './hotkeys-edit.ts';
  let { doc, onedit }: { doc: Settings; onedit: (doc: Settings) => void } = $props();
  const previews = $derived(doc.ui.previewMonitors === store.settings.document?.ui.previewMonitors
    ? store.health?.engine.previewMonitorsEffective ?? doc.ui.previewMonitors ?? false
    : doc.ui.previewMonitors ?? store.health?.engine.previewMonitorsEffective ?? false);
  // Hint B states a running fact: only a saved manual ON that Health reports effective (never a draft, never without Health).
  const manualOn = $derived(doc.ui.previewMonitors === true && store.health?.engine.previewMonitorsEffective === true);
  function ui(patch: Partial<Settings['ui']>) { onedit({ ...doc, ui: { ...doc.ui, ...patch } }); }
</script>
<div class="general fields">
  <label><input type="checkbox" checked={doc.ui.openLastShow} onchange={(e) => ui({ openLastShow: e.currentTarget.checked })} />{W.GENERAL_OPEN_LAST_SHOW}</label>
  <label><input type="checkbox" checked={doc.ui.clock24h} onchange={(e) => ui({ clock24h: e.currentTarget.checked })} />{W.GENERAL_CLOCK_24H}</label>
  <label><input type="checkbox" data-testid="preview-monitors" checked={previews} onchange={(e) => ui({ previewMonitors: e.currentTarget.checked })} />{W.GENERAL_PREVIEW_MONITORS}</label>
  {#if doc.ui.previewMonitors === null && store.health?.engine.previewMonitorsAutomatic && !store.health.engine.previewMonitorsEffective}<p class="hint">{W.GENERAL_PREVIEW_MONITORS_HINT_AUTO_OFF}</p>{/if}
  {#if manualOn}<p class="hint" data-testid="preview-monitors-manual-on">{W.GENERAL_PREVIEW_MONITORS_HINT_MANUAL_ON}</p>{/if}
  <Disclosure label={W.ADVANCED}>
    <div class="fields">
      <label><input type="checkbox" checked={doc.ui.afterTakeSelectNext} onchange={(e) => ui({ afterTakeSelectNext: e.currentTarget.checked })} />{W.GENERAL_AFTER_TAKE}</label>
      <label>{W.GENERAL_NEW_ITEM_TAKE_ID}<select value={doc.ui.newItemTakeId} onchange={(e) => ui({ newItemTakeId: e.currentTarget.value as Settings['ui']['newItemTakeId'] })}><option value="nextFreeAfterAbove">{W.RULE_NEXT_FREE}</option><option value="highestPlusOne">{W.RULE_HIGHEST_PLUS_ONE}</option></select></label>
      <label><input type="checkbox" checked={doc.ui.newItemsLiveUpdates} onchange={(e) => ui({ newItemsLiveUpdates: e.currentTarget.checked })} />{W.GENERAL_NEW_ITEMS_LIVE} <span class="hint">{W.GENERAL_NEW_ITEMS_LIVE_HINT}</span></label>
      <label>{W.GENERAL_UI_SIZE}<select value={doc.ui.uiScale} onchange={(e) => ui({ uiScale: Number(e.currentTarget.value) })}>{#each UI_SCALES as scale}<option value={scale}>{W.UI_SIZE(scale * 100)}</option>{/each}</select></label>
    </div>
  </Disclosure>
</div>
