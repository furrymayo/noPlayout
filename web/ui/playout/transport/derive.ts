// Transport derivations (UI.md §2.2 Transport, §2.3 behaviour; tokens; m4-wording): what each
// key says and whether it is enabled, and what it acts on, computed from the store's snapshot
// and document only (ADR-A). Pure, so vitest covers every enable/disable row.

import { displayChord } from '../../lib/hotkeys.ts';
import type {
  ChannelId,
  GraphicId,
  OnAirEntry,
  PlayoutSnapshot,
  RundownItem,
  Show,
} from '../../lib/types.ts';
import { itemLabel, playout as W } from '../../wording/playout.ts';
import { nextItem } from '../rundown/derive.ts';

/** The on-air instance NEXT STEP / OUT act on (UI.md §2.3). */
export interface ActTarget {
  channel: ChannelId;
  layer: number;
  entry: OnAirEntry;
  /** It is the selected item (→ `by: item`), else a layer selector (GAP-E2). */
  selectedItem: boolean;
}

export interface KeyModel {
  label: string;
  /** The key cap ("Space", "⇧Space", "→", "Esc"); `null` when the action has no binding. */
  key: string | null;
  sub: string;
  disabled: boolean;
}

export interface TransportModel {
  /** The selected (cued) item, when any. */
  selected: RundownItem | null;
  take: KeyModel;
  nextStep: KeyModel;
  takeAndAdvance: KeyModel;
  out: KeyModel;
  /** NEXT STEP / OUT act on this. */
  actTarget: ActTarget | null;
  /** TAKE & ADVANCE's "then cues …" item. */
  next: RundownItem | null;
  target: { line1: string; line2: string };
  clearLayer: KeyModel;
  clearAll: KeyModel;
}

export interface TransportInput {
  doc: Show | null;
  playout: PlayoutSnapshot | null;
  channelName: (id: ChannelId) => string;
  bindings: Readonly<Record<string, readonly string[]>>;
  /** The instance this window saw taken last (UI.md §2.3 "most recently taken"), if known. */
  lastTaken: { channel: ChannelId; instanceId: string } | null;
  /** Arrival order of on-air instances as this window observed them (higher = newer). */
  arrival: (instanceId: string) => number;
  /** The item's graphic is missing from the library (TAKE disabled, UI.md §2.5). */
  missing: (graphicId: GraphicId) => boolean;
}

/** "Shift+Space" → "⇧Space", "Shift+Escape" → "⇧Esc", "Ctrl+Enter" → "Ctrl+Enter". */
export function keyCap(chord: string | undefined): string | null {
  if (!chord) return null;
  return displayChord(chord).replace(/Shift\+/g, '⇧').replace(/Meta\+/g, '⌘');
}

function cap(bindings: TransportInput['bindings'], action: string): string | null {
  return keyCap(bindings[action]?.[0]);
}

export function selectedItemOf(doc: Show | null, playout: PlayoutSnapshot | null): RundownItem | null {
  const id = playout?.selected ?? null;
  return id ? (doc?.items.find((i) => i.id === id) ?? null) : null;
}

/** The selected item's on-air instance, else the most recently taken instance still on air. */
export function actTargetOf(input: TransportInput): ActTarget | null {
  const { playout, lastTaken, arrival } = input;
  if (!playout) return null;
  const selected = playout.selected;
  let best: ActTarget | null = null;
  let bestStamp = -Infinity;
  for (const [channel, c] of Object.entries(playout.channels)) {
    for (const entry of c.onAir) {
      if (selected && entry.itemId === selected) {
        return { channel, layer: entry.layer, entry, selectedItem: true };
      }
      if (lastTaken && lastTaken.channel === channel && lastTaken.instanceId === entry.instanceId) {
        best = { channel, layer: entry.layer, entry, selectedItem: false };
        bestStamp = Infinity;
        continue;
      }
      const stamp = arrival(entry.instanceId);
      if (stamp > bestStamp) {
        best = { channel, layer: entry.layer, entry, selectedItem: false };
        bestStamp = stamp;
      }
    }
  }
  return best;
}

/** True when every on-air instance declares one step (the "1-step graphics on air" sub-line). */
function allOneStep(playout: PlayoutSnapshot): boolean {
  const all = Object.values(playout.channels).flatMap((c) => c.onAir);
  return all.length > 0 && all.every((e) => e.stepCount === 1);
}

export function transportModel(input: TransportInput): TransportModel {
  const { doc, playout, channelName, bindings, missing } = input;
  const selected = selectedItemOf(doc, playout);
  const cuedOnChannel = selected ? playout?.channels[selected.target.channelId]?.cued : undefined;
  const cuedLabel = selected
    ? itemLabel(selected.takeId, cuedOnChannel?.itemId === selected.id ? cuedOnChannel.name : selected.name)
    : null;
  const takeBlocked = !selected || missing(selected.graphic.id);

  const take: KeyModel = {
    label: W.TAKE,
    key: cap(bindings, 'take'),
    sub: cuedLabel ? W.TAKE_CUED(cuedLabel) : W.NOTHING_CUED,
    disabled: takeBlocked,
  };

  const actTarget = actTargetOf(input);
  const e = actTarget?.entry ?? null;
  let nextSub: string;
  let nextDisabled = true;
  if (!e) {
    nextSub = W.NOTHING_ON_AIR_SUB;
  } else if (e.stepCount === 1 || (playout && allOneStep(playout))) {
    nextSub = W.ONE_STEP_ON_AIR;
  } else if (e.atEnd) {
    nextSub = W.LAST_STEP_SUB(e.label);
  } else if (e.stepCount > 1) {
    nextSub = W.STEP_SUB(e.label, e.step ?? 0, e.stepCount);
    nextDisabled = false;
  } else {
    nextSub = W.STEP_SUB_OPEN(e.label, e.step ?? 0);
    nextDisabled = false;
  }
  const nextStep: KeyModel = { label: W.NEXT_STEP, key: cap(bindings, 'nextStep'), sub: nextSub, disabled: nextDisabled };

  const next = doc && selected ? nextItem(doc, selected.id) : null;
  const takeAndAdvance: KeyModel = {
    label: W.TAKE_AND_ADVANCE,
    key: cap(bindings, 'takeAndAdvance'),
    sub: next ? W.THEN_CUES(itemLabel(next.takeId, next.name)) : W.LAST_ITEM_SUB,
    disabled: takeBlocked || !next,
  };

  const out: KeyModel = {
    label: W.OUT,
    key: cap(bindings, 'out'),
    sub: e ? W.OUT_SUB(e.label) : W.NOTHING_ON_AIR_SUB,
    disabled: !e,
  };

  let target: TransportModel['target'];
  if (selected && cuedLabel) {
    const { channelId, layer } = selected.target;
    const occupant = playout?.channels[channelId]?.onAir.find((x) => x.layer === layer) ?? null;
    target = {
      line1: W.TARGET_LINE(cuedLabel, channelName(channelId), layer),
      line2: occupant ? W.TARGET_REPLACES(occupant.label) : W.TARGET_EMPTY(layer),
    };
  } else {
    target = { line1: W.NOTHING_CUED, line2: W.TARGET_NONE_HINT };
  }

  const clearLayer: KeyModel = {
    label: W.CLEAR_LAYER,
    key: null,
    sub: selected ? W.CLEAR_LAYER_SUB(selected.target.layer) : W.NOTHING_CUED,
    disabled: !selected,
  };
  const clearAll: KeyModel = {
    label: W.CLEAR_ALL,
    key: cap(bindings, 'clearAll'),
    sub: W.CLEAR_ALL_SUB,
    disabled: false,
  };

  return { selected, take, nextStep, takeAndAdvance, out, actTarget, next, target, clearLayer, clearAll };
}
