<script lang="ts">
  // Health (UI.md rev 4.1 §6), M2 part only: one NDI-runtime box at the top (the §1.5 red box
  // with its two buttons while the runtime is missing; the neutral "Runtime found" line after
  // Check again finds it, until no output is still "Starting…"), then per channel the summary
  // line + light, the frames line, the NDI output rows (Status, Receivers; status only, no
  // buttons) and the "NDI® outputs  ndi.video ↗" link line. Hidden, not greyed (§0.7): no web
  // rows, no data sources, no recovery block yet (M4).
  import {
    CHECK_AGAIN_BUTTON,
    GET_RUNTIME_BUTTON,
    GLYPH,
    NDI_OUTPUTS_LINK,
    NDI_SITE,
    RUNTIME_FOUND_TEXT,
    RUNTIME_MISSING_TEXT,
    type ChannelHealth,
    type Health,
    type RuntimeNotice,
    channelSummary,
    channelTitle,
    channels,
    framesSegments,
    installUrl,
    runtimeMissing,
    runtimeNotice,
    senderHover,
    senderLabel,
    senderStatus,
    senderTone,
  } from './health.ts';
  import { untrack } from 'svelte';
  import { openExternal } from './links.ts';

  let {
    health,
    checkAgain,
  }: { health: Health | null; checkAgain: () => Promise<void> } = $props();

  let checking = $state(false);
  let checkError = $state<string | null>(null);
  let notice = $state<RuntimeNotice>(null);

  // The notice depends on its own previous value (missing → found), so it is stepped, not
  // derived, each time health changes.
  $effect(() => {
    const next = runtimeNotice(untrack(() => notice), health);
    untrack(() => {
      if (next !== notice) notice = next;
    });
  });

  const missing = $derived(runtimeMissing(health));
  const list = $derived<ChannelHealth[]>(channels(health));

  async function onCheckAgain() {
    checking = true;
    checkError = null;
    try {
      await checkAgain();
    } catch (e) {
      checkError = String(e);
    } finally {
      checking = false;
    }
  }
</script>

<section class="health" data-testid="health" id="health">
  <h2>Health</h2>

  {#if notice === 'missing' && missing}
    <div class="runtime-box missing" role="alert" data-testid="runtime-missing">
      <span class="light error">{GLYPH.error}</span>
      <p>{RUNTIME_MISSING_TEXT}</p>
      <div class="actions">
        <button type="button" onclick={() => openExternal(installUrl(missing))}>
          {GET_RUNTIME_BUTTON}
        </button>
        <button type="button" onclick={onCheckAgain} disabled={checking}>
          {CHECK_AGAIN_BUTTON}
        </button>
      </div>
      {#if checkError}
        <p class="check-error">{checkError}</p>
      {/if}
    </div>
  {:else if notice === 'found'}
    <div class="runtime-box found" role="status" data-testid="runtime-found">
      <span class="glyph ok">{GLYPH.ok}</span>
      <p>{RUNTIME_FOUND_TEXT}</p>
    </div>
  {/if}

  {#each list as ch (ch.id)}
    {@const summary = channelSummary(ch)}
    <article class="channel" data-testid="channel-{ch.id}">
      <div class="title-row">
        <span class="title">{channelTitle(ch)}</span>
        <span class="summary {summary.tone}">
          {#if summary.tone === 'error'}
            <span class="light error">{summary.glyph}</span>
          {:else}
            <span class="glyph {summary.tone}">{summary.glyph}</span>
          {/if}
          {summary.text}
        </span>
      </div>
      <div class="frames">
        {#each framesSegments(ch) as seg, i (i)}
          {#if i > 0}<span class="sep"> · </span>{/if}
          <span class:amber={seg.amber}>{seg.text}</span>
        {/each}
      </div>
      {#if ch.ndi.senders.length > 0}
        <table class="outputs">
          <thead>
            <tr><th>Output</th><th>Status</th><th>Receivers</th></tr>
          </thead>
          <tbody>
            {#each ch.ndi.senders as s (s.name)}
              {@const tone = senderTone(s.state)}
              <tr class="sender {tone}">
                <td>{senderLabel(s)}</td>
                <td title={senderHover(s)}>
                  {#if tone === 'error'}
                    <span class="light error">{GLYPH.error}</span>
                  {:else}
                    <span class="glyph {tone}">{GLYPH[tone]}</span>
                  {/if}
                  {senderStatus(s)}
                </td>
                <td>{s.receivers}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
      {#if ch.ndi.enabled}
        <div class="ndi-link">
          {NDI_OUTPUTS_LINK}
          <button type="button" class="link" onclick={() => openExternal(NDI_SITE)}>ndi.video ↗</button>
        </div>
      {/if}
    </article>
  {/each}
</section>

<style>
  .health {
    margin-top: 24px;
  }
  h2 {
    font-size: 14px;
    font-weight: 600;
    margin: 0 0 10px;
    color: var(--text-3);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .runtime-box {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 10px;
    align-items: start;
    padding: 12px 14px;
    margin-bottom: 14px;
    max-width: 720px;
  }
  .runtime-box.missing {
    border: 1px solid var(--error);
    background: var(--error-tint);
  }
  .runtime-box.found {
    border: 1px solid var(--border);
    background: var(--surface-1);
  }
  .runtime-box p {
    margin: 0;
  }
  .runtime-box .light,
  .runtime-box .glyph {
    margin-top: 3px;
  }
  .runtime-box .actions {
    grid-column: 2;
    display: flex;
    gap: 8px;
  }
  .check-error {
    grid-column: 2;
    color: var(--error);
    font-size: 12px;
  }
  .channel {
    padding: 10px 0 12px;
    border-top: 1px solid var(--border);
    max-width: 720px;
  }
  .title-row {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 16px;
  }
  .title {
    font-size: 15px;
    font-weight: 600;
  }
  .summary {
    color: var(--text);
  }
  .summary.warn {
    color: var(--warn);
  }
  .summary.error {
    color: var(--error);
  }
  .summary.off {
    color: var(--off);
  }
  .frames {
    margin: 6px 0 8px 16px;
    color: var(--text-2);
  }
  .frames .amber {
    color: var(--warn);
  }
  table.outputs {
    margin-left: 16px;
    border-collapse: collapse;
  }
  th {
    text-align: left;
    color: var(--text-3);
    font-weight: 500;
    font-size: 12px;
    padding: 2px 24px 2px 0;
  }
  td {
    padding: 3px 24px 3px 0;
    white-space: pre;
  }
  tr.sender.warn td {
    color: var(--warn);
  }
  tr.sender.error td {
    color: var(--error);
  }
  tr.sender.off td {
    color: var(--off);
  }
  .ndi-link {
    margin: 8px 0 0 16px;
    color: var(--text-3);
  }
  /* State glyphs (design tokens): ● ok neutral, ▲ warn, ○ off; the error light is a filled
     circle with a white "!". */
  .glyph {
    display: inline-block;
    width: 12px;
    text-align: center;
    margin-right: 4px;
    font-size: 11px;
    line-height: 1;
  }
  .glyph.ok {
    color: var(--ok);
  }
  .glyph.warn {
    color: var(--warn);
  }
  .glyph.off {
    color: var(--off);
  }
  .light {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    font-size: 9px;
    font-weight: 700;
    line-height: 1;
    vertical-align: middle;
    margin-right: 4px;
  }
  .light.error {
    background: var(--error);
    color: #fff;
  }
  button {
    background: var(--surface-2);
    color: var(--text);
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    padding: 4px 10px;
    font: inherit;
    cursor: pointer;
  }
  button:disabled {
    opacity: 0.6;
    cursor: default;
  }
  button.link {
    background: none;
    border: none;
    padding: 0 0 0 6px;
    color: var(--text-3);
    text-decoration: underline;
  }
</style>
