// The On-air strip's chip model (UI.md §2.2 "On-air strip", §2.9, §2.10 (a) / D-032; ADR 0133):
// one chip per on-air instance of the active channel, with its step readout, its recovery
// notes (from `recovery.ts`) and the pinned actions of its rundown item (the item's
// `pinnedActions` ∩ the manifest's `customActions`). Pure; `OnAirStrip.svelte` renders it.

import type { ChannelPlayout, OgrafAction, OgrafManifest, OnAirEntry, RecoveryHealth, Show } from '../../lib/types.ts';
import { strip as W } from '../../wording/strip.ts';
import { type Note, type NoteContext, chipTags, notesFor } from './recovery.ts';

export interface PinnedAction {
  id: string;
  /** The graphic's own action name ("Set clock"). */
  name: string;
  /** The chip label: the name, with "…" when the action takes a payload. */
  label: string;
  schema: Record<string, unknown> | null;
}

export interface ChipModel {
  entry: OnAirEntry;
  /** "L1 · 10 Scorebug" */
  text: string;
  /** "1/2" for a graphic with more than one step, else `null`. */
  step: string | null;
  /** "loading…" / "didn't load" for a phase other than `loaded`. */
  phase: string | null;
  notes: Note[];
  tags: { first: string; more: string | null };
  pinned: PinnedAction[];
}

export interface ChipsInput {
  channel: ChannelPlayout | undefined;
  recovery: RecoveryHealth | undefined;
  document: Show | null;
  /** The manifest of a library graphic, when loaded. */
  manifestFor: (graphicId: string) => OgrafManifest | null;
  ctx: NoteContext;
}

/** The action's display name: `name`, else its id. */
export function actionName(a: OgrafAction): string {
  return (typeof a.name === 'string' && a.name.trim()) || a.id;
}

/** An action takes a payload when its schema declares properties. */
export function hasPayload(a: OgrafAction): boolean {
  const props = a.schema?.properties;
  return !!props && typeof props === 'object' && Object.keys(props as object).length > 0;
}

export function pinnedFor(entry: OnAirEntry, doc: Show | null, manifestFor: ChipsInput['manifestFor']): PinnedAction[] {
  if (!entry.itemId || !doc) return [];
  const item = doc.items.find((i) => i.id === entry.itemId);
  if (!item || item.pinnedActions.length === 0) return [];
  const manifest = manifestFor(item.graphic.id);
  const actions = manifest?.customActions ?? [];
  return item.pinnedActions
    .filter(id => !item.hiddenActions?.includes(id))
    .map((id) => actions.find((a) => a.id === id))
    .filter((a): a is OgrafAction => !!a)
    .map((a) => {
      const name = actionName(a);
      const payload = hasPayload(a);
      return { id: a.id, name, label: payload ? W.PINNED_WITH_PAYLOAD(name) : name, schema: payload ? (a.schema ?? null) : null };
    });
}

export function chipsFor(input: ChipsInput): ChipModel[] {
  const entries = [...(input.channel?.onAir ?? [])].sort((a, b) => a.layer - b.layer);
  return entries.map((entry) => {
    const rec = input.recovery?.instances.find((i) => i.instanceId === entry.instanceId);
    const notes = notesFor(entry, rec, { ...input.ctx, actionName: actionNameFor(entry, input.document, input.manifestFor) });
    return {
      entry,
      text: W.CHIP(entry.layer, entry.label),
      step: entry.stepCount > 1 && entry.step !== null ? W.CHIP_STEP(entry.step, entry.stepCount) : null,
      phase: entry.phase === 'loading' ? W.CHIP_LOADING : entry.phase === 'load-failed' ? W.CHIP_LOAD_FAILED : null,
      notes,
      tags: chipTags(notes),
      pinned: pinnedFor(entry, input.document, input.manifestFor),
    };
  });
}

/** The action name for a quarantined action id, from the on-air entry's manifest. */
export function actionNameFor(entry: OnAirEntry | undefined, doc: Show | null, manifestFor: ChipsInput['manifestFor']): (id: string) => string {
  return (id) => {
    const item = entry?.itemId ? doc?.items.find((i) => i.id === entry.itemId) : undefined;
    const manifest = item ? manifestFor(item.graphic.id) : null;
    const a = manifest?.customActions?.find((x) => x.id === id);
    return a ? actionName(a) : id;
  };
}
