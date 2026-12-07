<script lang="ts">
  // The On-air strip (UI.md §2.2 "On-air strip" Δ9, §2.9; rev 4 p.6–p.10; ADR 0133): under
  // Program, always visible regardless of selection, following the channel tab: "ON AIR" +
  // one chip per layer on air, the "NDI output restarted…" line for 60 s, the "⟳ Renderer
  // restarting" badge while the channel's renderer restarts (a 202 answer), the channel name
  // and its standby light. It also watches the health frames for a failover / recovery and
  // raises the §2.9 toasts once per event. [■] sends OUT by layer selector; pinned actions go
  // to `POST /rundown/items/{id}/action/{actionId}`; refusals show their title as a toast.
  import { ApiError, call } from '../../lib/api.ts';
  import { channelName, store } from '../../lib/store.svelte.ts';
  import type { ActionResponse, Change } from '../../lib/types.ts';
  import { toast } from '../../lib/ui.svelte.ts';
  import { navigate } from '../../shell/router.ts';
  import { recovery as R } from '../../wording/recovery.ts';
  import { strip as W } from '../../wording/strip.ts';
  import { untrack } from 'svelte';
  import { sendTransport } from '../actions.ts';
  import { manifestFor, load, manifestCache } from '../data/manifests.svelte.ts';
  import { currentChannel } from '../monitors/channel.svelte.ts';
  import Chip from './Chip.svelte';
  import { RecoveryWatcher, ndiRestartLine, standbyLight } from './recovery.ts';
  import StandbyLight from './StandbyLight.svelte';
  import { type ChipModel, type PinnedAction, actionNameFor, chipsFor } from './strip.ts';

  let { now = () => new Date() }: { now?: () => Date } = $props();

  // A ticking clock for the 60 s line (one tick a second while the strip is mounted).
  let tick = $state(new Date(0));
  $effect(() => {
    tick = now();
    const t = setInterval(() => (tick = now()), 1000);
    return () => clearInterval(t);
  });

  const channel = $derived(currentChannel(store));
  const name = $derived(channel ? channelName(channel, store) : '');
  const playout = $derived(channel ? store.playout?.channels[channel] : undefined);
  const health = $derived(channel ? store.health?.channels?.find((c) => c.id === channel) : undefined);
  $effect(() => {
    const ids = (playout?.onAir ?? []).flatMap((entry) => {
      const item = store.document?.items.find((item) => item.id === entry.itemId);
      return item ? [item.graphic.id] : [];
    });
    void store.generation;
    void manifestCache.revision;
    untrack(() => { for (const id of new Set(ids)) void load(id); });
  });
  const chips = $derived(
    chipsFor({
      channel: playout,
      recovery: health?.recovery,
      document: store.document,
      manifestFor,
      ctx: {
        channelName: name,
        switchedAt: health?.recovery?.lastFailover?.atUtcMs ?? null,
        now: tick,
        actionName: actionNameFor(undefined, store.document, manifestFor),
      },
    }),
  );
  const light = $derived(standbyLight(health, { channelName: name, onAir: playout?.onAir ?? [], now: tick }));
  const ndiLine = $derived(ndiRestartLine(health, tick));
  let accepted = $state(false);
  const restarting = $derived(playout?.renderer === 'restarting' || accepted);
  let acceptedTimer: ReturnType<typeof setTimeout> | null = null;

  /** A 202: the badge shows for a few seconds even before the snapshot says `restarting`. */
  function noteAccepted(r: { accepted: boolean }) {
    if (!r.accepted) return;
    accepted = true;
    if (acceptedTimer) clearTimeout(acceptedTimer);
    acceptedTimer = setTimeout(() => (accepted = false), 4000);
  }

  // Failover / recovered toasts, once per health change (§2.9 "After a failover", §2.5).
  const watcher = new RecoveryWatcher();
  $effect(() => {
    const channels = store.health?.channels;
    const specs = watcher.observe(channels, {
      names: (id) => channelName(id, store),
      onAir: (id) => store.playout?.channels[id]?.onAir ?? [],
      now: now(),
      actionName: actionNameFor(undefined, store.document, manifestFor),
    });
    for (const s of specs) toast(s.text, { tone: s.tone, ms: s.ms, lines: s.lines });
  });

  async function out(chip: ChipModel) {
    if (!channel) return;
    const selector = { by: 'layer' as const, channel, layer: chip.entry.layer };
    await sendTransport(async (onDispatched) => {
      try {
        const r = await call<ActionResponse>('rundownOut', { body: { selector }, onDispatched });
        noteAccepted(r);
      } catch (e) {
        if (e instanceof ApiError && e.kind !== 'busy' && e.kind !== 'held') toast(e.title, { tone: 'error' });
      }
    });
  }

  async function action(chip: ChipModel, p: PinnedAction, payload: Record<string, unknown>) {
    const itemId = chip.entry.itemId;
    if (!itemId) return;
    try {
      const r = await call<ActionResponse | Change>('itemAction', {
        params: { itemId, actionId: p.id },
        body: Object.keys(payload).length ? payload : {},
      });
      noteAccepted(r);
    } catch (e) {
      if (e instanceof ApiError && !e.errors.length && e.kind !== 'busy' && e.kind !== 'held') toast(e.title, { tone: 'error' });
      throw e;
    }
  }

  const openHealth = () => navigate({ screen: 'health', window: false });
</script>

<div class="onair" data-testid="on-air-strip" data-channel={channel ?? ''}>
  <span class="label">{W.ON_AIR}</span>
  {#each chips as chip (chip.entry.instanceId)}
    <Chip {chip} onOut={out} onAction={action} onOpenHealth={openHealth} />
  {/each}
  <span class="spacer"></span>
  {#if ndiLine}
    <span class="fl" data-testid="ndi-restarted">{ndiLine}</span>
  {/if}
  {#if restarting && channel}
    <span class="badge" title={R.RENDERER_RESTARTING_HOVER(name)} data-testid="renderer-restarting">{R.RENDERER_RESTARTING_BADGE}</span>
  {/if}
  {#if light && channel}
    <StandbyLight {light} channelName={name} />
  {/if}
</div>

<style>
  .onair {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 44px;
    padding: 0 12px;
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    overflow: visible;
  }
  .label {
    color: var(--tally-program);
  }
  .spacer {
    flex: 1;
  }
  .fl {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 0 8px;
    border-radius: var(--radius-chip);
    background: var(--warn-tint);
    border: 1px solid var(--warn);
    color: var(--warn);
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
  }
  .badge {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-2);
    white-space: nowrap;
  }
</style>
