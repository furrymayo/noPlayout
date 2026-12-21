<script lang="ts">
  // The Playout screen (UI.md §2; rev 4 p.6; U1 owns the grid): rundown left (400 px), the
  // channel tabs / monitors / on-air strip / data panel on the right (U2 renders them into
  // the `monitors`, `strip` and `dataPanel` snippets; nothing is drawn there until it does),
  // the transport bar below. Keys come from the shell's one listener through
  // `shellActions.key` (ADR-D); the Take ID entry machine, the transport derivations and the
  // rundown rows are pure modules fed from the store. The restore prompt sits over all of it.
  import type { Snippet } from 'svelte';
  import { onMount, untrack } from 'svelte';
  import { registerShellAction } from '../lib/actions.svelte.ts';
  import { ApiError, call } from '../lib/api.ts';
  import { takeid as TW } from '../wording/takeid.ts';
  import { DEFAULT_BINDINGS, type Resolved, isFieldElement } from '../lib/hotkeys.ts';
  import { registerRestoreHook } from '../lib/session.svelte.ts';
  import { channelIds, channelName, store } from '../lib/store.svelte.ts';
  import type { ChannelId, GraphicEntry, ItemId, RenumberScope, RestoreOffer, RestoreResponse, RundownItem } from '../lib/types.ts';
  import { toast } from '../lib/ui.svelte.ts';
  import { uiTrace } from '../lib/ui-trace.ts';
  import { errors as E } from '../wording/errors.ts';
  import { playout as W } from '../wording/playout.ts';
  import { data as DW } from '../wording/data.ts';
  import { flushSelectedData } from './data/flush.ts';
  import * as act from './actions.ts';
  import { draftFor, ensureManifest, library, libraryIds, loadLibrary, resetLibrary, stepCountOf } from './library/library.svelte.ts';
  import { importInProgress, pickZip, runImport } from './library/import.ts';
  import LibraryPicker from './library/LibraryPicker.svelte';
  import RestorePrompt from './RestorePrompt.svelte';
  import { neighbour, positionAfter, rundownRows, takeIdIndex, type Row } from './rundown/derive.ts';
  import RenumberDialog from './rundown/RenumberDialog.svelte';
  import Rundown from './rundown/Rundown.svelte';
  import TargetDialog from './rundown/TargetDialog.svelte';
  import { transportModel } from './transport/derive.ts';
  import * as entry from './transport/takeid-entry.ts';
  import Transport from './transport/Transport.svelte';
  import { mediaTags } from '../lib/media.ts';
  import { labelOf, type GddProperty } from './data/schema-form/model.ts';
  import { followSelection, keyHooks, resetView, view } from './view.svelte.ts';

  /** What the right column's snippets get (U2). */
  export interface PlayoutSlot {
    channel: ChannelId | null;
    selectedId: ItemId | null;
  }

  interface Props {
    monitors?: Snippet<[PlayoutSlot]>;
    strip?: Snippet<[PlayoutSlot]>;
    dataPanel?: Snippet<[PlayoutSlot]>;
  }
  let { monitors, strip, dataPanel }: Props = $props();

  // ---- derived state ----
  const doc = $derived(store.document);
  const showId = $derived(doc?.id);
  const playout = $derived(store.playout);
  const ids = $derived(channelIds(store));
  const name = (id: string) => channelName(id, store);
  let expandedGroups = $state<string[]>([]);
  const rowCache = new Map<string, Row>();
  const imageTags = $derived.by(() => {
    const items = new Map((doc?.items ?? []).map(i => [i.id, i]));
    return mediaTags(store.media?.media ?? [], (id, key) => {
      const item = items.get(id);
      const schema = item ? library.manifests[item.graphic.id]?.schema : undefined;
      const property = (schema as GddProperty | undefined)?.properties?.[key];
      return key ? labelOf(key, property ?? {}) : '';
    });
  });
  const rows = $derived(
    doc
      ? rundownRows({
          doc,
          tally: playout?.tally ?? [],
          selected: playout?.selected ?? null,
          channels: playout?.channels ?? {},
          channelIds: ids,
          channelName: name,
          libraryIds: libraryIds(library),
          stepCount: (g) => stepCountOf(g, library),
          expandedGroups,
          mediaTags: imageTags,
        }, rowCache)
      : [],
  );
  const selectedId = $derived(playout?.selected ?? null);
  const lookup = $derived.by(() => {
    const index = takeIdIndex(doc);
    return (n: number) => {
      const i = index.get(n);
      return i ? { takeId: n, itemId: i.id, name: i.name } : null;
    };
  });
  const missing = $derived.by(() => {
    const lib = libraryIds(library);
    return (g: string) => lib !== null && !lib.has(g);
  });
  const model = $derived(
    transportModel({
      doc,
      playout,
      channelName: name,
      bindings: store.settings.document?.hotkeys.bindings ?? DEFAULT_BINDINGS,
      channel: view.channel,
      missing,
    }),
  );
  const slot = $derived<PlayoutSlot>({ channel: view.channel, selectedId });
  // Kit diagnostics: what the TAKE key shows, once per change (lib/ui-trace.ts).
  let takeShown = '';
  $effect(() => {
    const line = `TAKE ${model.take.disabled ? 'disabled' : 'enabled'}: ${model.take.sub}`;
    if (line !== takeShown) {
      takeShown = line;
      uiTrace(line);
    }
  });

  let zone = $state<entry.EntryState>(entry.initial());
  // A request acknowledgement is not tally: show “cued” only once both have arrived.
  let pendingCue = $state<{ number: number; itemId: ItemId; accepted: boolean; answer: Promise<act.TakeIdOutcome> } | null>(null);
  let cueSerial = 0;
  let cueTimer: ReturnType<typeof setTimeout> | undefined;
  let queuedTake: { action: 'take' | 'takeAndAdvance' } | null = null;
  let requestedCue: ItemId | null = null;
  let neighbourPending = false;
  let neighbourSerial = 0;
  const addingLayers = new Set<{ channelId: ChannelId; layer: number }>();
  const zoneView = $derived(pendingCue
    ? { ...entry.view(entry.initial(), lookup), status: TW.CUEING(pendingCue.number) }
    : entry.view(zone, lookup));
  let typing = $state(false);
  let picker = $state(false);
  let renumber = $state<RenumberScope | null>(null);
  let target = $state<RundownItem | null>(null);
  let rundown = $state<Rundown | null>(null);

  // ---- effects: process-bound view state and channel following ----
  $effect(() => {
    void store.generation;
    untrack(() => {
      cancelPendingCue();
      requestedCue = null;
      neighbourPending = false;
      neighbourSerial += 1;
      followedSelection = undefined;
      followedChannel = undefined;
      addingLayers.clear();
      expandedGroups = [];
      zone = entry.initial();
      picker = false;
      renumber = null;
      target = null;
      resetView();
      resetLibrary();
      void loadLibrary().catch(() => {});
    });
  });
  $effect(() => {
    void showId;
    untrack(retireCue);
  });
  const selectionChannel = $derived(selectedId && doc ? doc.items.find((i) => i.id === selectedId)?.target.channelId ?? null : null);
  let followedSelection: ItemId | null | undefined;
  let followedChannel: ChannelId | null | undefined;
  $effect(() => {
    void store.generation;
    const id = selectedId;
    const channel = selectionChannel;
    if (id === followedSelection && channel === followedChannel) return;
    followedSelection = id;
    followedChannel = channel;
    untrack(() => followSelection(channel));
  });
  $effect(() => {
    const id = selectedId;
    // Only a cue moves the view; document replacements and deliberate collapse do not.
    untrack(() => {
      if (id === requestedCue || !neighbourPending) requestedCue = null;
      const item = doc?.items.find((i) => i.id === id);
      const group = doc?.groups.find((g) => g.id === item?.groupId);
      if (group?.collapsed && !expandedGroups.includes(group.id)) expandedGroups = [...expandedGroups, group.id];
    });
  });
  $effect(() => {
    const collapsed = new Set(doc?.groups.filter((g) => g.collapsed).map((g) => g.id));
    untrack(() => {
      const retained = expandedGroups.filter((id) => collapsed.has(id));
      if (retained.length !== expandedGroups.length) expandedGroups = retained;
    });
  });
  $effect(() => {
    if (!view.channel || !ids.includes(view.channel)) view.channel = ids[0] ?? null;
  });
  $effect(() => {
    if (pendingCue?.accepted && selectedId === pendingCue.itemId) {
      zone = { status: 'cued', digits: '', cued: pendingCue.number };
      clearTimeout(cueTimer);
      pendingCue = null;
    }
  });
  $effect(() => {
    const item = selectedId && doc ? doc.items.find((i) => i.id === selectedId) : null;
    if (zone.status === 'cued' && item?.takeId !== zone.cued) zone = entry.initial();
  });

  // ---- restore prompt (UI.md §2.6): from the snapshot, or the `busy` hook refetches the offer ----
  const offer = $derived<RestoreOffer | null>(store.playout?.restoreOffer ?? null);
  let answering = $state(false);

  async function fetchOffer() {
    const revision = store.revisions.restore;
    try {
      const r = await call<{ offer: RestoreOffer | null }>('restoreGet');
      if (store.playout && store.revisions.restore === revision) {
        if (r.body.offer) store.playout.restoreOffer = r.body.offer;
        else delete store.playout.restoreOffer;
      }
    } catch {
      // The next snapshot carries it.
    }
  }

  async function answerRestore(accept: boolean) {
    if (answering) return;
    answering = true;
    try {
      const r = await call<RestoreResponse>('restorePost', { body: { accept } });
      if (store.playout) delete store.playout.restoreOffer;
      const notes = r.body.failed.map((f) => f.note);
      if (notes.length) toast(W.RESTORE_PARTIAL, { tone: 'error', lines: notes, ms: 0 });
    } catch (e) {
      act.report(e);
      if (e instanceof ApiError && (e.status === 404 || e.problem.code === 'NO_RESTORE_OFFER')) {
        if (store.playout) delete store.playout.restoreOffer;
      }
      // Other refusals remain retryable; an expired offer must not hold hotkeys.
    } finally {
      answering = false;
    }
  }

  // ---- keys (ADR-D): the shell resolves, Playout acts ----
  function selectorFor(): { by: 'item'; itemId: ItemId } | { by: 'layer'; channel: ChannelId; layer: number } | null {
    const t = model.actTarget;
    if (!t) return null;
    if (t.selectedItem && t.entry.itemId) return { by: 'item', itemId: t.entry.itemId };
    return { by: 'layer', channel: t.channel, layer: t.layer };
  }

  function cancelPendingCue() {
    cueSerial += 1;
    clearTimeout(cueTimer);
    queuedTake = null;
    pendingCue = null;
  }

  async function cueByNumber(n: number, take: boolean) {
    const match = lookup(n);
    cancelPendingCue();
    if (!match) {
      uiTrace(`cue ${n}: no item with that Take ID`);
      zone = entry.unknownNumber(n);
      return;
    }
    const serial = cueSerial;
    const showId = doc?.id;
    zone = entry.initial();
    let answer!: (outcome: act.TakeIdOutcome) => void;
    pendingCue = { number: n, itemId: match.itemId, accepted: false, answer: new Promise((resolve) => { answer = resolve; }) };
    const cue = pendingCue;
    const sent = performance.now();
    await act.sendTransport(async (dispatched) => {
      const outcome = take ? await act.takeIdTake(n, dispatched) : await act.takeIdCue(n, dispatched);
      uiTrace(`${take ? 'cue+take' : 'cue'} ${n}: ${outcome} after ${Math.round(performance.now() - sent)} ms`);
      answer(outcome);
      // Retiring the entry display must not erase a TAKE already pressed before OUT/cue.
      cue.accepted = outcome === 'ok' && !take;
      if (serial !== cueSerial || store.document?.id !== showId) return;
      if (outcome === 'unknown') zone = entry.unknownNumber(n);
      else if (outcome === 'failed') zone = entry.initial();
      if (outcome === 'ok' && !take) {
        pendingCue = cue;
        cueTimer = setTimeout(() => { pendingCue = null; zone = entry.initial(); }, 2000);
      } else {
        queuedTake = null;
        pendingCue = null;
      }
    });
  }

  function requestTake(action: 'take' | 'takeAndAdvance') {
    if (pendingCue && !pendingCue.accepted) {
      uiTrace(`${action}: waiting for the cue of ${pendingCue.number} to be answered`);
      // One slot shared by keys and buttons, reserved in press order on the chain.
      if (queuedTake) { queuedTake.action = action; return; }
      const cue = pendingCue;
      const slot = { action };
      queuedTake = slot;
      const generation = store.generation;
      const showId = store.document?.id;
      void act.sendTransport(async (dispatched, current) => {
        const outcome = await cue.answer;
        if (queuedTake === slot) queuedTake = null;
        if (outcome === 'ok' && current() && generation === store.generation && showId === store.document?.id) await performTake(slot.action, dispatched, current);
      }, () => {
        if (queuedTake === slot) queuedTake = null;
        takeExpired();
      });
    } else void act.sendTransport((dispatched, current) => performTake(action, dispatched, current), takeExpired);
  }

  function takeExpired() {
    uiTrace('take: not sent (expired before it could be sent)');
    toast(E.TAKE_NOT_SENT, { tone: 'warn' });
  }

  function retireCue() {
    cancelPendingCue();
    zone = entry.initial();
  }

  function clearAllNow() {
    // CLEAR ALL supersedes every unsent press, including preparation already in flight.
    // Invalidate their current() guards, keeping any already-dispatched entry's gap.
    act.resetTransport('preempt');
    void act.sendTransport(act.clearAll);
  }

  async function performTake(action: 'take' | 'takeAndAdvance', onDispatched: () => void, current: () => boolean) {
    const generation = store.generation;
    const showId = store.document?.id;
    const failed = await flushSelectedData(selectedId);
    if (!current() || generation !== store.generation || showId !== store.document?.id) return;
    if (failed) toast(DW.PENDING(failed), { tone: 'warn' });
    uiTrace(`${action}: sending`);
    const r = await (action === 'take' ? act.take(onDispatched) : act.takeAndAdvance(onDispatched));
    uiTrace(`${action}: ${r ? 'answered' : 'failed'}`);
    return r;
  }

  function selectNeighbour(direction: 'up' | 'down') {
    const from = requestedCue ?? selectedId;
    const next = neighbour(rows, from, direction);
    if (!next || next === from) return;
    requestedCue = next;
    neighbourPending = true;
    const origin = selectedId;
    const serial = ++neighbourSerial;
    const generation = store.generation;
    void act.sendTransport((dispatched) => act.cueItem(next, dispatched)).then((result) => {
      if (serial !== neighbourSerial || generation !== store.generation) return;
      neighbourPending = false;
      // Keep the fast-arrow origin only until tally catches up or moves elsewhere.
      if (!result || selectedId === next || selectedId !== origin) requestedCue = null;
    });
  }

  function onKey(resolved: Resolved) {
    switch (resolved.kind) {
      case 'digit':
        cancelPendingCue();
        zone = entry.digit(zone, resolved.digit, lookup).state;
        return;
      case 'backspace':
        cancelPendingCue();
        zone = entry.backspace(zone, lookup).state;
        return;
      case 'enter': {
        if (pendingCue) return;
        const r = entry.enter(zone, lookup);
        if (r.effect.kind === 'cue') void cueByNumber(r.effect.takeId, false);
        else zone = r.state;
        return;
      }
      case 'takeIdKey':
        zone = entry.initial();
        void cueByNumber(resolved.binding.takeId, resolved.binding.action === 'cueAndTake');
        return;
      case 'action':
        break;
      default:
        return;
    }
    switch (resolved.action) {
      case 'take':
      case 'takeAndAdvance': {
        const r = entry.space(zone);
        zone = r.state;
        if (r.effect.kind !== 'take') {
          uiTrace(`${resolved.action}: ignored (Take ID entry ${zone.status})`);
          return;
        }
        if (pendingCue && !pendingCue.accepted) { requestTake(resolved.action); return; }
        const key = resolved.action === 'take' ? model.take : model.takeAndAdvance;
        if (key.disabled) uiTrace(`${resolved.action}: not sent (the key is disabled: ${key.sub})`);
        else requestTake(resolved.action);
        return;
      }
      case 'out': {
        cancelPendingCue();
        const r = entry.escape(zone);
        zone = r.state;
        if (r.effect.kind !== 'out') return;
        const s = selectorFor();
        if (s && !model.out.disabled) void act.sendTransport((dispatched) => act.out(s, dispatched));
        return;
      }
      case 'nextStep': {
        if (zone.status === 'cued') zone = entry.initial();
        const s = selectorFor();
        if (s && !model.nextStep.disabled) void act.sendTransport((dispatched) => act.nextStep(s, dispatched));
        return;
      }
      case 'clearAll':
        clearAllNow();
        return;
      case 'selectPrevious':
      case 'selectNext': {
        cancelPendingCue();
        const r = entry.arrow(zone, resolved.action === 'selectPrevious' ? 'up' : 'down');
        zone = r.state;
        selectNeighbour(resolved.action === 'selectPrevious' ? 'up' : 'down');
        return;
      }
      case 'sendPending':
        keyHooks.sendPending?.();
        return;
    }
  }

  // ---- transport clicks ----
  function clearLayer() {
    const s = model.selected;
    if (s) void act.sendTransport((dispatched) => act.clearLayer(s.target.channelId, s.target.layer, dispatched));
  }
  function nextStepClick() {
    const s = selectorFor();
    if (s) void act.sendTransport((dispatched) => act.nextStep(s, dispatched));
  }
  function outClick() {
    const s = selectorFor();
    if (s) void act.sendTransport((dispatched) => act.out(s, dispatched));
  }

  // ---- add / import ----
  function addPosition() {
    return doc ? positionAfter(doc, selectedId) : { groupId: null, after: null };
  }

  /** "Add to rundown": the draft below the selection, cued once the engine answers. */
  async function addGraphic(g: GraphicEntry): Promise<number | null> {
    let reservation: { channelId: ChannelId; layer: number } | undefined;
    try {
      await ensureManifest(g.id);
      const settings = store.settings.document;
      const channelId = view.channel ?? ids[0] ?? '1';
      // DECISION(franky): OGraf has no default layer. Use the lowest unused rundown
      // layer on this channel (1..20), or L1 when all are used; wording inventory notes Usopp.
      const used = new Set(doc?.items.filter((i) => i.target.channelId === channelId).map((i) => i.target.layer));
      for (const pending of addingLayers) if (pending.channelId === channelId) used.add(pending.layer);
      const layer = Array.from({ length: 20 }, (_, i) => i + 1).find((n) => !used.has(n)) ?? 1;
      const draft = draftFor(g, library.manifests[g.id], {
        channelId,
        layer,
        liveUpdate: settings?.ui.newItemsLiveUpdates ?? true,
      });
      reservation = { channelId, layer };
      addingLayers.add(reservation);
      const change = await act.edit({ op: 'add', items: [draft], position: addPosition(), rule: settings?.ui.newItemTakeId ?? 'nextFreeAfterAbove' });
      const id = change?.insertedItems[0];
      if (!id) return null;
      void act.sendTransport((dispatched) => act.cueItem(id, dispatched));
      return store.document?.items.find((i) => i.id === id)?.takeId ?? null;
    } catch (e) {
      if (e instanceof ApiError) act.report(e);
      else toast(W.ADD_FAILED(g.name), { tone: 'error', lines: [e instanceof Error ? e.message : String(e)] });
      return null;
    } finally {
      if (reservation) addingLayers.delete(reservation);
    }
  }

  async function onPick(g: GraphicEntry) {
    picker = false;
    await addGraphic(g);
    rundown?.focus();
  }

  /** Import from the empty state adds the graphic to the rundown; from the picker it only imports. */
  async function importPackage(addToRundown: boolean) {
    if (importInProgress()) return;
    const file = await pickZip();
    if (!file) return;
    await runImport(file, {
      addedAs: async (r) => {
        if (!addToRundown) return null;
        const g = library.graphics?.find((x) => x.id === r.id);
        return g ? addGraphic(g) : null;
      },
    });
  }

  async function saveTarget(t: { channelId: ChannelId; layer: number }) {
    const item = target;
    target = null;
    if (item) await act.edit({ op: 'setTarget', itemId: item.id, target: t });
  }

  onMount(() => {
    const offReset = act.onTransportReset(retireCue);
    const offKey = registerShellAction('key', (resolved) => onKey(resolved));
    const offFocus = registerShellAction('focusRundown', () => rundown?.focus());
    const offRenumber = registerShellAction('renumber', () => (renumber = 'show'));
    const offRestore = registerRestoreHook(() => void fetchOffer());
    const onFocus = () => (typing = isFieldElement(document.activeElement));
    document.addEventListener('focusin', onFocus);
    const onBlur = () => queueMicrotask(onFocus);
    document.addEventListener('focusout', onBlur);
    if (store.engine.origin && !store.playout?.restoreOffer) void fetchOffer();
    return () => {
      offReset();
      offKey();
      offFocus();
      offRenumber();
      offRestore();
      document.removeEventListener('focusin', onFocus);
      document.removeEventListener('focusout', onBlur);
      cancelPendingCue();
    };
  });
</script>

<div class="playout" data-testid="playout">
  <div class="main">
    <Rundown
      bind:this={rundown}
      {rows}
      empty={doc !== null && doc.items.length === 0}
      {selectedId}
      onadd={() => (picker = true)}
      onimport={() => void importPackage(true)}
      onrenumber={(scope) => (renumber = scope)}
      ontarget={(item) => (target = item)}
      oncollapse={(id) => {
        if (!expandedGroups.includes(id)) return false;
        expandedGroups = expandedGroups.filter((g) => g !== id);
        return true;
      }}
    />
    <div class="right">
      <div class="monitors">{#if monitors}{@render monitors(slot)}{/if}</div>
      <div class="strip">{#if strip}{@render strip(slot)}{/if}</div>
      <div class="data">{#if dataPanel}{@render dataPanel(slot)}{/if}</div>
    </div>
  </div>
  <Transport
    {model}
    zone={zoneView}
    {typing}
    ontake={() => requestTake('take')}
    onnextstep={nextStepClick}
    ontakeandadvance={() => requestTake('takeAndAdvance')}
    onout={outClick}
    onclearlayer={clearLayer}
    onclearall={clearAllNow}
  />
</div>

{#if picker}
  <LibraryPicker onadd={onPick} onimport={() => void importPackage(false)} onclose={() => (picker = false)} />
{/if}
{#if renumber && doc}
  <RenumberDialog scope={renumber} {doc} onclose={() => (renumber = null)} />
{/if}
{#if target}
  <TargetDialog item={target} channels={store.settings.document?.channels ?? []} onsave={saveTarget} onclose={() => (target = null)} />
{/if}
{#if offer}
  <RestorePrompt {offer} channelName={name} onanswer={answerRestore} />
{/if}

<style>
  .playout {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .main {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .right {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: var(--space-3) var(--space-5);
    gap: var(--space-3);
  }
  .monitors {
    flex: none;
  }
  .strip {
    flex: none;
  }
  .data {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
</style>
