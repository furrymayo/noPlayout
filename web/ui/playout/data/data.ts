// The data panel's derivations (UI.md §2.2 "Data panel", §2.5 states, rev 4 p.6; m4-wording
// Q1/Q2; ADR 0140): the title states (cued / on air / updates frozen), the pending footer,
// whether custom actions work, and what "Reset to the graphic's defaults" does. Pure.

import type { PlayoutSnapshot, RundownItem, Show, TallyItem } from '../../lib/types.ts';
import { data as W } from '../../wording/data.ts';

export interface PanelTitle {
  takeId: number;
  name: string;
  /** The first chip: ON AIR (red) or CUED (green), or none. */
  chip: 'onAir' | 'cued' | null;
  chipText: string;
  /** "Not on air yet" / "changes go live", or none. */
  sub: string | null;
  frozen: boolean;
}

export interface PanelModel {
  item: RundownItem;
  tally: TallyItem | null;
  /** The item has an on-air instance on some channel. */
  onAir: boolean;
  cued: boolean;
  title: PanelTitle;
  /** Keys typed but not sent (Live updates off). */
  pending: string[];
  pendingText: string | null;
  /** Custom-action buttons act (the item is on air); else the hint line shows. */
  actionsEnabled: boolean;
  actionsHint: string | null;
  /** The channel names the item is on air on, for the reset confirm ("on air on Main"). */
  onAirChannels: string[];
}

export function selectedItem(doc: Show | null, selected: string | null): RundownItem | null {
  if (!doc || !selected) return null;
  return doc.items.find((i) => i.id === selected) ?? null;
}

export function panelFor(
  doc: Show | null,
  playout: PlayoutSnapshot | null,
  channelName: (id: string) => string,
): PanelModel | null {
  const item = selectedItem(doc, playout?.selected ?? null);
  if (!item) return null;
  const tally = playout?.tally.find((t) => t.itemId === item.id) ?? null;
  const onAir = (tally?.onAir.length ?? 0) > 0;
  const cued = (tally?.cued.length ?? 0) > 0;
  const frozen = !item.liveUpdate;
  const chip: PanelTitle['chip'] = onAir ? 'onAir' : cued ? 'cued' : null;
  const pending = playout?.pending[item.id] ?? [];
  return {
    item,
    tally,
    onAir,
    cued,
    title: {
      takeId: item.takeId,
      name: item.name,
      chip,
      chipText: chip === 'onAir' ? W.ON_AIR_CHIP : chip === 'cued' ? W.CUED_CHIP : '',
      sub: chip === 'onAir' ? (frozen ? null : W.ON_AIR_SUB) : chip === 'cued' ? W.CUED_SUB : null,
      frozen,
    },
    pending,
    pendingText: pending.length ? W.PENDING(pending.length) : null,
    actionsEnabled: onAir,
    actionsHint: onAir ? null : W.ACTIONS_WAIT(item.name),
    onAirChannels: [...new Set((tally?.onAir ?? []).map((o) => channelName(o.channel)))],
  };
}

/** m4-wording Q1: the reset confirms only when the item is on air with Live updates on. */
export function resetNeedsConfirm(m: PanelModel): boolean {
  return m.onAir && m.item.liveUpdate;
}

/** The toast after a reset: with Undo off air, without it when frozen (Discard is the way back). */
export function resetToast(m: PanelModel): string {
  if (Object.keys(m.item.links).length) {
    return m.item.liveUpdate ? W.RESET_TOAST_LINKED(m.item.name) : W.RESET_TOAST_FROZEN_LINKED(m.item.name);
  }
  return m.item.liveUpdate ? W.RESET_TOAST(m.item.name) : W.RESET_TOAST_FROZEN(m.item.name);
}

/** The reset confirm dialog's body ("Scorebug is on air on Main."; several channels joined). */
export function resetBody(m: PanelModel): string {
  const channels = m.onAirChannels.length ? m.onAirChannels.join(' and ') : '';
  return Object.keys(m.item.links).length ? W.RESET_BODY_LINKED(m.item.name, channels) : W.RESET_BODY(m.item.name, channels);
}
