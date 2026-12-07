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
  import { call } from '../lib/api.ts';
  import { DEFAULT_BINDINGS, type Resolved, isFieldElement } from '../lib/hotkeys.ts';
  import { registerRestoreHook } from '../lib/session.svelte.ts';
  import { channelIds, channelName, store } from '../lib/store.svelte.ts';
  import type { ChannelId, GraphicEntry, ItemId, RenumberScope, RestoreOffer, RestoreResponse, RundownItem } from '../lib/types.ts';
  import { toast } from '../lib/ui.svelte.ts';
  import { playout as W } from '../wording/playout.ts';
  import * as act from './actions.ts';
  import { draftFor, ensureManifest, library, libraryIds, loadLibrary, resetLibrary, stepCountOf } from './library/library.svelte.ts';
  import { pickZip, runImport } from './library/import.ts';
  import LibraryPicker from './library/LibraryPicker.svelte';
  import RestorePrompt from './RestorePrompt.svelte';
  import { neighbour, positionAfter, rundownRows, takeIdIndex } from './rundown/derive.ts';
  import RenumberDialog from './rundown/RenumberDialog.svelte';
  import Rundown from './rundown/Rundown.svelte';
  import TargetDialog from './rundown/TargetDialog.svelte';
  import { transportModel } from './transport/derive.ts';
  import * as entry from './transport/takeid-entry.ts';
  import Transport from './transport/Transport.svelte';
  import { arrivalOf, followSelection, keyHooks, noteArrivals, resetView, view } from './view.svelte.ts';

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
  const playout = $derived(store.playout);
  const ids = $derived(channelIds(store));
  const name = (id: string) => channelName(id, store);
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
        })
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
      lastTaken: view.lastTaken,
      arrival: arrivalOf,
      missing,
    }),
  );
  const slot = $derived<PlayoutSlot>({ channel: view.channel, selectedId });

  let zone = $state<entry.EntryState>(entry.initial());
  // A request acknowledgement is not tally: show “cued” only once both have arrived.
  let pendingCue = $state<{ number: number; itemId: ItemId; accepted: boolean } | null>(null);
  let cueSerial = 0;
  const zoneView = $derived(entry.view(zone, lookup));
  let typing = $state(false);
  let picker = $state(false);
  let renumber = $state<RenumberScope | null>(null);
  let target = $state<RundownItem | null>(null);
  let rundown = $state<Rundown | null>(null);

  // ---- effects: process-bound view state, arrivals, channel following ----
  $effect(() => {
    void store.generation;
    untrack(() => {
      cancelPendingCue();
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
    if (playout) noteArrivals(playout.channels);
  });
  $effect(() => {
    const item = selectedId && doc ? doc.items.find((i) => i.id === selectedId) : null;
    followSelection(item?.target.channelId ?? null);
  });
  $effect(() => {
    const id = selectedId;
    // A selection change may come from TAKE & ADVANCE or remote control. Read collapse
    // untracked so deliberately collapsing the current group does not immediately reopen it.
    untrack(() => {
      const item = doc?.items.find((i) => i.id === id);
      const group = doc?.groups.find((g) => g.id === item?.groupId);
      if (group?.collapsed) void act.edit({ op: 'collapseGroup', groupId: group.id, collapsed: false });
    });
  });
  $effect(() => {
    if (!view.channel || !ids.includes(view.channel)) view.channel = ids[0] ?? null;
  });
  $effect(() => {
    if (pendingCue?.accepted && selectedId === pendingCue.itemId) {
      zone = { status: 'cued', digits: '', cued: pendingCue.number };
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
    try {
      const r = await call<{ offer: RestoreOffer | null }>('restoreGet');
      if (store.playout && r.body.offer) store.playout.restoreOffer = r.body.offer;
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
      // Keep the offer on a refused/failed request so the operator can retry.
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
    pendingCue = null;
  }

  async function cueByNumber(n: number, take: boolean) {
    const match = lookup(n);
    cancelPendingCue();
    if (!match) {
      zone = entry.unknownNumber(n);
      return;
    }
    const serial = cueSerial;
    const showId = doc?.id;
    pendingCue = { number: n, itemId: match.itemId, accepted: false };
    const outcome = take ? await act.takeIdTake(n) : await act.takeIdCue(n);
    if (serial !== cueSerial || store.document?.id !== showId) return;
    if (outcome === 'unknown') zone = entry.unknownNumber(n);
    else if (outcome === 'failed') zone = entry.initial();
    if (outcome === 'ok' && !take) pendingCue = { number: n, itemId: match.itemId, accepted: true };
    else pendingCue = null;
  }

  function selectNeighbour(direction: 'up' | 'down') {
    const next = neighbour(rows, selectedId, direction);
    if (next && next !== selectedId) void act.cueItem(next);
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
        if (r.effect.kind !== 'take') return;
        if (resolved.action === 'take') {
          if (!model.take.disabled) void act.take();
        } else if (!model.takeAndAdvance.disabled) {
          void act.takeAndAdvance();
        }
        return;
      }
      case 'out': {
        cancelPendingCue();
        const r = entry.escape(zone);
        zone = r.state;
        if (r.effect.kind !== 'out') return;
        const s = selectorFor();
        if (s && !model.out.disabled) void act.out(s);
        return;
      }
      case 'nextStep': {
        if (zone.status === 'cued') zone = entry.initial();
        const s = selectorFor();
        if (s && !model.nextStep.disabled) void act.nextStep(s);
        return;
      }
      case 'clearAll':
        if (zone.status === 'cued') zone = entry.initial();
        void act.clearAll();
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
    if (s) void act.clearLayer(s.target.channelId, s.target.layer);
  }
  function nextStepClick() {
    const s = selectorFor();
    if (s) void act.nextStep(s);
  }
  function outClick() {
    const s = selectorFor();
    if (s) void act.out(s);
  }

  // ---- add / import ----
  function addPosition() {
    return doc ? positionAfter(doc, selectedId) : { groupId: null, after: null };
  }

  /** "Add to rundown": the draft below the selection, cued once the engine answers. */
  async function addGraphic(g: GraphicEntry): Promise<number | null> {
    await ensureManifest(g.id);
    const settings = store.settings.document;
    const draft = draftFor(g, library.manifests[g.id], {
      channelId: view.channel ?? ids[0] ?? '1',
      layer: 1,
      liveUpdate: settings?.ui.newItemsLiveUpdates ?? true,
    });
    const change = await act.edit({ op: 'add', items: [draft], position: addPosition(), rule: settings?.ui.newItemTakeId ?? 'nextFreeAfterAbove' });
    const id = change?.insertedItems[0];
    if (!id) return null;
    void act.cueItem(id);
    return store.document?.items.find((i) => i.id === id)?.takeId ?? null;
  }

  async function onPick(g: GraphicEntry) {
    picker = false;
    await addGraphic(g);
    rundown?.focus();
  }

  /** Import from the empty state adds the graphic to the rundown; from the picker it only imports. */
  async function importPackage(addToRundown: boolean) {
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
    ontake={() => void act.take()}
    onnextstep={nextStepClick}
    ontakeandadvance={() => void act.takeAndAdvance()}
    onout={outClick}
    onclearlayer={clearLayer}
    onclearall={() => void act.clearAll()}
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
