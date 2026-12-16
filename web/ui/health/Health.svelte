<script module lang="ts">
  // App imports Health eagerly. Install the session observer once when the UI loads, not
  // only after the operator first visits this page (no App/shell fork).
  import { startRing } from './ring.svelte.ts';
  startRing();
</script>
<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { call } from '../lib/api.ts';
  import { copyText, inTauri, openWindow } from '../lib/app.ts';
  import { channelName, store } from '../lib/store.svelte.ts';
  import { toast } from '../lib/ui.svelte.ts';
  import { channelSummary, channelTitle, clockTime, GLYPH, NDI_OUTPUTS_LINK, NDI_SITE, RUNTIME_FOUND_TEXT, runtimeMissing, runtimeNotice, senderHover, senderLabel, senderStatus, senderTone, type RuntimeNotice } from '../health.ts';
  import { openExternal } from '../links.ts';
  import RuntimeBox from '../setup/RuntimeBox.svelte';
  import Page from '../shell/Page.svelte';
  import { hrefFor } from '../shell/router.ts';
  import { health as W } from '../wording/health.ts';
  import { settings as WS } from '../wording/settings.ts';
  import { setup as WSetup } from '../wording/setup.ts';
  import { baselineFor, countersSince, resetCounters, ring } from './ring.svelte.ts';
  import { eventsToShow } from './events.ts';
  import { checkAllWebImages } from '../lib/media.svelte.ts';
  import { mediaHealthNote } from '../lib/media.ts';
  import { mediaW as MW } from '../wording/media.ts';
  import { count, metricTiles, pageLagLine, recoveryNotes, recoveryRows, standbyLine } from './recovery.ts';
  let notice = $state<RuntimeNotice>(null);
  const list = $derived(store.health?.channels ?? []);
  const events = $derived(eventsToShow(store.health, ring.events));
  const since = $derived(countersSince());
  $effect(() => { const next = runtimeNotice(untrack(() => notice), store.health); untrack(() => { notice = next; }); });
  onMount(() => { startRing(); });
  async function checkAgain() { for (const ch of list) await call('outputsNdiCheck', { body: { channel: ch.id } }); }
  async function diagnostics() {
    try { const r = await call('diagnostics'); if (await copyText(JSON.stringify(r.body, null, 2))) toast(WS.DIAGNOSTICS_COPIED); else toast(WS.DIAGNOSTICS_COPY_FAILED, { tone: 'error' }); }
    catch { toast(WS.DIAGNOSTICS_COPY_FAILED, { tone: 'error' }); }
  }
</script>
<Page title={W.TITLE}>
  {#snippet aside()}
    <span class="hint">{W.READ_ONLY}{#if since !== null} · {W.COUNTERS_SINCE(clockTime(since))}{/if}</span>
    <button type="button" onclick={diagnostics}>{W.COPY_DIAGNOSTICS}</button>
    {#if inTauri()}<button type="button" onclick={() => openWindow(hrefFor({ screen: 'health', window: true }))}>{W.OPEN_IN_WINDOW}</button>{/if}
  {/snippet}
  <div class="health">
    <RuntimeBox {notice} missing={runtimeMissing(store.health)} foundText={RUNTIME_FOUND_TEXT} {checkAgain} />
    {#each list as ch (ch.id)}
      {@const summary = channelSummary(ch)}
      {@const onAir = store.playout?.channels[ch.id]?.onAir ?? []}
      {@const rows = recoveryRows(ch.recovery, onAir)}
      {@const instanceWarnings = new Map((store.health?.playout?.instances ?? []).filter(i => i.channel === ch.id && i.warning).map(i => [onAir.find(e => e.layer === i.layer)?.instanceId ?? '', i]))}
      {@const standby = standbyLine(ch.recovery?.standby, (id) => onAir.find((e) => e.instanceId === id)?.graphicName ?? null)}
      {@const lag = pageLagLine(ch.recovery?.pages)}
      <article class="channel" data-testid="channel-{ch.id}">
        <div class="title-row"><h2>{channelTitle(ch)}</h2><span class={summary.tone}>{summary.glyph} {summary.text}</span></div>
        <div class="metrics">{#each metricTiles(ch, baselineFor(ch.id)) as tile}<div class="tile" class:warn={tile.amber} data-metric={tile.key}><div class="label">{tile.label}</div><div class="value">{tile.value}</div><div class="hint">{tile.sub}</div></div>{/each}</div>
        <table data-testid="outputs-{ch.id}"><thead><tr><th>{W.OUTPUT}</th><th>{W.STATUS}</th><th>{W.RECEIVERS}</th></tr></thead><tbody>
          {#if !ch.ndi.enabled}<tr class="off"><td>{WS.NDI_FIRST}</td><td>○ {W.OFF}</td><td>{W.NONE}</td></tr>
          {:else}{#each ch.ndi.senders as s (s.name)}{@const tone = senderTone(s.state)}<tr class={tone}><td class="mono">{senderLabel(s)}</td><td title={senderHover(s)}>{GLYPH[tone]} {senderStatus(s)}</td><td>{s.receivers}</td></tr>{/each}{/if}
        </tbody></table>
        <p class="ndi-link">{NDI_OUTPUTS_LINK} · <button type="button" class="link ndi-link" onclick={() => openExternal(NDI_SITE)}>{WSetup.NDI_LINK}</button></p>
        {#if ch.recovery}
          <div class="title-row"><h3>{W.RECOVERY}</h3>{#if standby}<span class={standby.tone} title={standby.lines.join('\n')}>{GLYPH[standby.tone]} {standby.text}</span>{/if}</div>
          {#if ch.recovery.cantDraw}<p class="error">{W.CANT_DRAW(channelName(ch.id, store), ch.recovery.tries ?? 0)}</p>{/if}
          {#if ch.recovery.restoring}<p class="warn">{W.RESTORING(channelName(ch.id, store))}</p>{/if}
          {#if rows.length}<table class="recovery"><thead><tr><th>{W.COL_ON_AIR}</th><th>{W.COL_COPY_ON_AIR}</th><th>{W.COL_COPY_IN_STANDBY}</th><th>{W.COL_RESTORE}</th></tr></thead><tbody>
            {#each rows as row (row.instanceId)}<tr><td>{row.label}</td><td class:warn={row.copyOnAir?.amber} title={row.copyOnAir?.lines.join('\n')}>{row.copyOnAir?.text ?? ''}</td><td class:warn={row.copyInStandby?.amber} title={row.copyInStandby?.lines.join('\n')}>{row.copyInStandby?.text ?? ''}</td><td>{W.RESTORE_ACTIONS(count(row.journalLen))}</td></tr>{/each}
          </tbody></table>{/if}
          {#if rows.some((r) => r.amber)}<p class="hint">{W.FIX_LINE}</p>{/if}
          {#if lag}<p class="hint">{lag}</p>{/if}
          {#each rows as row (row.instanceId)}
            {@const warning = instanceWarnings.get(row.instanceId)}
            <!-- recoveryNotes emits this instance's engine warning first, then its recovery notes. -->
            {#each recoveryNotes(ch.recovery, [row], new Map(warning?.warning ? [[row.instanceId, warning.warning]] : []), clockTime, false) as note, index}
              {@const line = mediaHealthNote(note, index === 0 && warning?.warning ? warning.warningTone : undefined)}
              <p class={line.tone}>{line.text}</p>
            {/each}
          {/each}
        {/if}
      </article>
    {/each}
    {#if store.settings.status?.degraded.length}<p class="error">● ! {W.EVENT_DEGRADED}</p>{/if}
    {#each store.settings.status?.warnings ?? [] as warning}<p class="warn">▲ {warning.message}</p>{/each}
    {#if store.health?.remote || store.health?.rosstalk || store.health?.listener || store.health?.playout?.unknownTakeIds.length}
      <section class="remote"><h2>{W.REMOTE_TITLE}</h2>
        {#if store.health?.remote}{@const r = store.health.remote}<p>{W.REMOTE_CONTROLLERS(r.eventClients)}{#if r.lastCommand} · {W.REMOTE_LAST_COMMAND(clockTime(r.lastCommand.atUtcMs), r.lastCommand.text)}{/if}</p><p>{W.REMOTE_HTTP(r.httpRequestsPerMin)}</p>{/if}
        {#if store.health?.playout?.unknownTakeIds.length}{@const ids = store.health.playout.unknownTakeIds}<p class="warn">{W.REMOTE_UNKNOWN(ids.length, ids.map((i) => i.takeId).join(', '))}</p>{/if}
        {#if store.health?.listener?.state === 'failed'}<p class="error">{W.LISTENER_FAILED(store.health.listener.reason)}</p>{/if}
        {#if store.health?.rosstalk}{@const r = store.health.rosstalk}<p class:error={r.state === 'failed'}>{r.state === 'off' ? W.ROSSTALK_OFF : r.state === 'failed' ? W.ROSSTALK_FAILED(r.reason ?? '') : W.ROSSTALK_ON(r.port, r.tcpClients)}</p>{/if}
      </section>
    {/if}
    {#if (store.health?.playout?.mediaTotal ?? 0) > 0}
      {@const total = store.health!.playout!.mediaTotal!}
      {@const unsaved = store.health!.playout!.mediaNotSaved ?? 0}
      {@const blanked = store.health!.playout!.mediaBlanked ?? 0}
      <section class="remote" data-testid="health-media"><div class="title-row">
        <h2>{MW.HEALTH_LABEL}</h2>
        <span class:warn={unsaved > 0}>{unsaved > 0 ? '▲' : '●'} {unsaved > 0 ? MW.HEALTH_NOT_SAVED(unsaved, total) : MW.HEALTH_SAVED(total)}{#if blanked > 0} <span class="error">● ! {MW.HEALTH_BLANKED(blanked)}</span>{/if}</span>
        <button type="button" onclick={() => void checkAllWebImages()}>{MW.CHECK_ALL}</button>
      </div></section>
    {/if}
    <section><div class="title-row"><h2>{W.EVENTS} <span class="hint">{W.EVENTS_NEWEST_FIRST}</span></h2><button type="button" onclick={() => resetCounters()}>{W.RESET_COUNTERS}</button></div>
      <ol>{#each events as event}<li class={event.tone} data-testid="event"><time>{clockTime(event.atUtcMs)}</time><span>{event.text}</span></li>{/each}</ol>
    </section>
  </div>
</Page>
<style>
  .health { max-width: 1560px; } .channel, .remote { border: 1px solid var(--border); border-radius: var(--radius-panel); background: var(--surface-1); padding: var(--space-4) var(--space-5); margin-bottom: var(--space-4); }
  .title-row { display: flex; align-items: center; justify-content: space-between; gap: var(--space-4); }
  h2 { font-size: var(--size-panel-title); font-weight: 600; margin: 0 0 var(--space-3); } h3 { font-size: var(--size-body); margin: var(--space-2) 0; }
  .hint, .ndi-link { color: var(--text-3); font-size: var(--size-small); } .warn { color: var(--warn); } .error { color: var(--error); } .off { color: var(--off); }
  .metrics { display: flex; gap: var(--space-6); margin: var(--space-3) 0 var(--space-5); flex-wrap: wrap; } .label { text-transform: uppercase; color: var(--text-3); font-size: var(--size-label); font-weight: 600; } .value { font-size: var(--size-panel-title); font-weight: 600; }
  table { border-collapse: collapse; width: 100%; } th { color: var(--text-3); font-size: var(--size-label); font-weight: 600; text-transform: uppercase; text-align: left; } td, th { padding: var(--space-2) var(--space-4) var(--space-2) 0; border-bottom: 1px solid var(--border); }
  .mono { font-family: var(--font-mono); font-size: var(--size-small); } .recovery td { vertical-align: top; } ol { list-style: none; padding: 0; } li { display: flex; gap: var(--space-5); padding: var(--space-1) 0; } time { color: var(--text-3); min-width: 70px; }
</style>
