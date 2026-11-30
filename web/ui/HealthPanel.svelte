<script lang="ts">
  // Health (UI.md rev 4 §6), M2 part only: per-channel summary line + light, the frame line,
  // the NDI output rows (Status, Receivers), the "NDI® outputs  ndi.video ↗" link line, and
  // the NDI-runtime-missing red box (§1.5 wording) with its two buttons. Hidden, not greyed
  // (§0.7): no web rows, no data sources, no recovery block yet (M4).
  import {
    CHECK_AGAIN_BUTTON,
    GET_RUNTIME_BUTTON,
    NDI_OUTPUTS_LINK,
    NDI_SITE,
    RUNTIME_MISSING_TEXT,
    type ChannelHealth,
    type Health,
    channelLight,
    channelSummary,
    channelTitle,
    channels,
    droppedIsAmber,
    framesLine,
    installUrl,
    runtimeMissing,
    senderLabel,
    senderLight,
    senderStatus,
  } from './health.ts';
  import { openExternal } from './links.ts';

  let {
    health,
    checkAgain,
  }: { health: Health | null; checkAgain: () => Promise<void> } = $props();

  let checking = $state(false);
  let checkError = $state<string | null>(null);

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

<section class="health" data-testid="health">
  <h2>Health</h2>

  {#if missing}
    <div class="runtime-missing" role="alert" data-testid="runtime-missing">
      <span class="light red">!</span>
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
  {/if}

  {#each list as ch (ch.id)}
    {@const summary = channelSummary(ch)}
    <article class="channel" data-testid="channel-{ch.id}">
      <div class="title-row">
        <span class="title">{channelTitle(ch)}</span>
        <span class="summary">
          <span class="light {summary.light}">{summary.light === 'red' ? '!' : ''}</span>
          {summary.text}
        </span>
      </div>
      <div class="frames" class:amber={droppedIsAmber(ch)}>{framesLine(ch)}</div>
      {#if ch.ndi.senders.length > 0}
        <table class="outputs">
          <thead>
            <tr><th>Output</th><th>Status</th><th>Receivers</th></tr>
          </thead>
          <tbody>
            {#each ch.ndi.senders as s (s.name)}
              <tr class="sender {s.state}">
                <td>
                  <span class="light {senderLight(s.state)}">{s.state === 'error' ? '!' : ''}</span>
                  {senderLabel(s)}
                </td>
                <td>{senderStatus(s)}</td>
                <td>{s.receivers}</td>
              </tr>
              {#if s.state === 'error' && missing}
                <tr class="row-actions">
                  <td colspan="3">
                    <button type="button" onclick={() => openExternal(installUrl(missing))}>
                      {GET_RUNTIME_BUTTON}
                    </button>
                    <button type="button" onclick={onCheckAgain} disabled={checking}>
                      {CHECK_AGAIN_BUTTON}
                    </button>
                  </td>
                </tr>
              {/if}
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
      <span class="light {channelLight(ch)} hidden-light" aria-hidden="true"></span>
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
    color: #9aa3b2;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .runtime-missing {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 10px;
    align-items: start;
    border: 1px solid #e0322e;
    background: rgba(224, 50, 46, 0.12);
    padding: 12px 14px;
    margin-bottom: 14px;
    max-width: 720px;
  }
  .runtime-missing p {
    margin: 0;
    grid-column: 2;
  }
  .runtime-missing .light {
    margin-top: 3px;
  }
  .runtime-missing .actions {
    grid-column: 2;
    display: flex;
    gap: 8px;
  }
  .check-error {
    color: #ffb4a8;
    font-size: 12px;
  }
  .channel {
    padding: 10px 0 12px;
    border-top: 1px solid #262a33;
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
    color: #c7ccd6;
  }
  .frames {
    margin: 6px 0 8px 16px;
    color: #c7ccd6;
  }
  .frames.amber {
    color: #ffb84d;
  }
  table.outputs {
    margin-left: 16px;
    border-collapse: collapse;
  }
  th {
    text-align: left;
    color: #9aa3b2;
    font-weight: 500;
    font-size: 12px;
    padding: 2px 24px 2px 0;
  }
  td {
    padding: 3px 24px 3px 0;
    white-space: pre;
  }
  tr.sender.error td {
    color: #ffb4a8;
  }
  .row-actions td {
    padding-left: 22px;
  }
  .ndi-link {
    margin: 8px 0 0 16px;
    color: #9aa3b2;
  }
  .light {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    font-size: 9px;
    font-weight: 700;
    line-height: 1;
    color: #16191f;
    vertical-align: middle;
    margin-right: 4px;
  }
  .light.green {
    background: #39c46b;
  }
  .light.amber {
    background: #ffb84d;
  }
  .light.red {
    background: #e0322e;
    color: #fff;
  }
  .light.grey {
    background: #5b6270;
  }
  .hidden-light {
    display: none;
  }
  button {
    background: #262a33;
    color: #e8eaee;
    border: 1px solid #3a404c;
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
    color: #7fb4ff;
    text-decoration: underline;
  }
</style>
