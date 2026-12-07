<script lang="ts">
  import { untrack } from 'svelte';
  import { channelSummary, runtimeMissing, runtimeNotice, type RuntimeNotice } from '../health.ts';
  import { call } from '../lib/api.ts';
  import { store } from '../lib/store.svelte.ts';
  import type { FieldError, Settings } from '../lib/types.ts';
  import OutputsCard, { type NdiPatch } from '../setup/OutputsCard.svelte';
  import RuntimeBox from '../setup/RuntimeBox.svelte';
  import { FORMATS, formatLabel, formatByLabel, optionText } from '../setup/formats.ts';
  import { addChannel, canRemoveChannel, removeChannel, renameChannel, setShowFormat, showFormat, updateChannel } from '../setup/wizard.ts';
  import { settings as W } from '../wording/settings.ts';
  import { setup as WS } from '../wording/setup.ts';
  import { errorAt } from './validate.ts';
  let { doc, errors, changed, onedit, onsetup }: { doc: Settings; errors: FieldError[]; changed: string[]; onedit: (doc: Settings) => void; onsetup: () => void } = $props();
  let notice = $state<RuntimeNotice>(null);
  $effect(() => { const next = runtimeNotice(untrack(() => notice), store.health); untrack(() => { notice = next; }); });
  function patch(id: string, patch: NdiPatch) { onedit(updateChannel(doc, id, (ch) => { Object.assign(ch.ndi, patch); if (patch.sourceName === '') ch.ndi.sourceName = null; })); }
  async function checkAgain() { for (const ch of store.settings.document?.channels ?? []) await call('outputsNdiCheck', { body: { channel: ch.id } }); }
</script>
<div class="fields">
  <label>{W.OUTPUTS_FORMAT}<select aria-label={W.OUTPUTS_FORMAT} value={formatLabel(showFormat(doc))} onchange={(e) => { const f = formatByLabel(e.currentTarget.value); if (f) onedit(setShowFormat(doc, f)); }}>{#each FORMATS as row}<option value={row.label}>{optionText(row)}</option>{/each}</select><span class="hint">{W.OUTPUTS_ALL_CHANNELS}</span></label>
  <RuntimeBox {notice} missing={runtimeMissing(store.health)} foundText={WS.RUNTIME_FOUND_WIZARD(doc.channels.map((c) => c.name).join(' and '))} {checkAgain} />
  <div class="output-cards">
    {#each doc.channels as ch, i (ch.id)}
      <div class="fields">
        <label>{WS.CHANNEL_NAME_LABEL}<input aria-label={WS.CHANNEL_NAME_LABEL} value={ch.name} oninput={(e) => onedit(renameChannel(doc, ch.id, e.currentTarget.value))} /></label>
        {#if errorAt(errors, `/channels/${i}/name`)}<p class="error">{errorAt(errors, `/channels/${i}/name`)}</p>{/if}
        <OutputsCard channel={ch} index={i} first={i === 0} {errors} {changed} runtimeMissing={!!runtimeMissing(store.health)} onpatch={(p) => patch(ch.id, p)}>
          {#snippet header()}
            {@const h = store.health?.channels?.find((c) => c.id === ch.id)}
            {#if h}{@const s = channelSummary(h)}<span class={s.tone}>{s.glyph} {s.text}</span>{/if}
            {#if canRemoveChannel(doc, ch.id)}<button type="button" onclick={() => onedit(removeChannel(doc, ch.id))}>{W.REMOVE_CHANNEL}</button>{/if}
          {/snippet}
          {#snippet extra()}
            <div class="fields">
              <label>{W.CHANNEL_FORMAT}<select value={formatLabel(ch.format)} onchange={(e) => { const f = formatByLabel(e.currentTarget.value); if (f) onedit(updateChannel(doc, ch.id, (c) => { c.format = { ...f }; })); }}>{#each FORMATS as row}<option value={row.label}>{row.label}</option>{/each}</select></label>
              <label>{W.LAYERS}<input type="number" min="1" max="998" value={ch.layers} oninput={(e) => onedit(updateChannel(doc, ch.id, (c) => { c.layers = Number(e.currentTarget.value); }))} /></label>
              {#if errorAt(errors, `/channels/${i}/layers`)}<p class="error">{errorAt(errors, `/channels/${i}/layers`)}</p>{/if}
            </div>
          {/snippet}
        </OutputsCard>
      </div>
    {/each}
  </div>
  <div class="actions"><button type="button" disabled={doc.channels.length >= 4} onclick={() => onedit(addChannel(doc))}>{W.ADD_CHANNEL}</button><span class="hint">{W.UP_TO_FOUR}</span><button type="button" onclick={onsetup}>{W.RUN_SETUP_AGAIN}</button></div>
</div>
