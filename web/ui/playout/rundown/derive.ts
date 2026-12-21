// Rundown row derivations (UI.md §2.2 rows; ADR-A: everything comes from the store, nothing
// from the UI's own requests). Pure functions so vitest covers tags, steps, the channel chip
// and the missing-graphic mark without a DOM.

import type {
  ChannelId,
  ChannelPlayout,
  GraphicId,
  ItemId,
  RundownItem,
  Show,
  TallyItem,
} from '../../lib/types.ts';
import { playout as W } from '../../wording/playout.ts';
import type { MediaRowTag } from '../../lib/media.ts';

export interface ItemRow {
  kind: 'item';
  id: ItemId;
  takeId: number;
  name: string;
  groupId: string | null;
  /** "2 steps" / "0/2" / null */
  meta: string | null;
  /** ON AIR (red) wins over PVW (green). */
  tag: 'on' | 'pvw' | null;
  /** The channel chip ("VB") when the show has more than one channel and this isn't the first. */
  chip: string | null;
  /** The graphic is not in the library: greyed row, "!" mark, TAKE disabled (UI.md §2.5). */
  missing: boolean;
  selected: boolean;
  item: RundownItem;
  media?: MediaRowTag;
}

export interface GroupRow {
  kind: 'group';
  id: string;
  name: string;
  collapsed: boolean;
  /** Items in the group (shown when collapsed). */
  count: number;
}

export type Row = ItemRow | GroupRow;

export interface RowsInput {
  doc: Show;
  tally: readonly TallyItem[];
  selected: ItemId | null;
  channels: Record<ChannelId, ChannelPlayout>;
  /** Channel ids in slot order; the first never gets a chip. */
  channelIds: readonly string[];
  channelName: (id: string) => string;
  /** Library graphic ids, or `null` while the library has not been read (then nothing is "missing"). */
  libraryIds: ReadonlySet<GraphicId> | null;
  /** The manifest's `stepCount` for a graphic, when known. */
  stepCount: (graphicId: GraphicId) => number | undefined;
  /** Auto-expansion on cue is view-only, never a document edit (D12). */
  expandedGroups?: readonly string[];
  mediaTags?: ReadonlyMap<ItemId, MediaRowTag>;
}

/** "Video Board" → "VB", "Main" → "M" (up to three initials). */
export function initials(name: string): string {
  return name
    .split(/[\s·-]+/)
    .filter(Boolean)
    .map((w) => w[0]?.toUpperCase() ?? '')
    .join('')
    .slice(0, 3);
}

/** The on-air entry of an item across channels (the first found: a VB-only item has one). */
export function onAirEntryOf(channels: Record<ChannelId, ChannelPlayout>, itemId: ItemId) {
  for (const [channel, c] of Object.entries(channels)) {
    const e = c.onAir.find((x) => x.itemId === itemId);
    if (e) return { channel, entry: e };
  }
  return null;
}

export function stepMeta(
  item: RundownItem,
  channels: Record<ChannelId, ChannelPlayout>,
  stepCount: (graphicId: GraphicId) => number | undefined,
): string | null {
  const on = onAirEntryOf(channels, item.id);
  if (on) {
    const { step, stepCount: count } = on.entry;
    if (count > 1) return W.STEP_OF(step ?? 0, count);
    return null;
  }
  const n = stepCount(item.graphic.id);
  if (n !== undefined && n > 1) {
    const cued = Object.values(channels).some((c) => c.cued?.itemId === item.id);
    return cued ? W.STEP_OF(0, n) : W.STEPS(n);
  }
  return null;
}

export function rundownRows(input: RowsInput, cache?: Map<string, Row>): Row[] {
  const { doc, tally, selected, channels, channelIds, channelName, libraryIds, stepCount } = input;
  const byItem = new Map(tally.map((t) => [t.itemId, t]));
  const groups = new Map(doc.groups.map((g) => [g.id, g]));
  const counts = new Map<string, number>();
  for (const i of doc.items) {
    if (i.groupId) counts.set(i.groupId, (counts.get(i.groupId) ?? 0) + 1);
  }
  const rows: Row[] = [];
  const seen = new Set<string>();
  const retained = new Set<string>();
  function groupRow(id: string, name: string, collapsed: boolean, count: number): GroupRow {
    const key = `group:${id}`;
    const previous = cache?.get(key);
    const row = previous?.kind === 'group' && previous.name === name && previous.collapsed === collapsed && previous.count === count
      ? previous : { kind: 'group' as const, id, name, collapsed, count };
    cache?.set(key, row); retained.add(key);
    return row;
  }
  let currentGroup: string | null = null;
  let hidden = false;
  const pushGroup = (id: string) => {
    const g = groups.get(id);
    if (!g) return;
    seen.add(id);
    const collapsed = g.collapsed && !input.expandedGroups?.includes(id);
    rows.push(groupRow(id, g.name, collapsed, counts.get(id) ?? 0));
    hidden = collapsed;
  };
  for (const item of doc.items) {
    const gid = item.groupId && groups.has(item.groupId) ? item.groupId : null;
    if (gid !== currentGroup) {
      currentGroup = gid;
      hidden = false;
      if (gid && !seen.has(gid)) pushGroup(gid);
    }
    if (hidden) continue;
    const t = byItem.get(item.id);
    const onAir = (t?.onAir.length ?? 0) > 0;
    const cued = (t?.cued.length ?? 0) > 0 || selected === item.id;
    const chip =
      channelIds.length > 1 && item.target.channelId !== channelIds[0]
        ? initials(channelName(item.target.channelId))
        : null;
    const meta = stepMeta(item, channels, stepCount);
    const media = input.mediaTags?.get(item.id);
    const tag = onAir ? 'on' : cued ? 'pvw' : null;
    const missing = libraryIds !== null && !libraryIds.has(item.graphic.id);
    const isSelected = selected === item.id;
    const key = `item:${item.id}`;
    const previous = cache?.get(key);
    // Compare item identity plus the row-relevant tally/on-air facts, not enclosing frame
    // identities. Identical full channels/tally frames must not invalidate every child.
    const row: ItemRow = previous?.kind === 'item' && previous.item === item &&
      previous.takeId === item.takeId && previous.name === item.name && previous.groupId === gid &&
      previous.meta === meta && previous.tag === tag && previous.chip === chip &&
      previous.media?.tone === media?.tone && previous.media?.hover === media?.hover &&
      previous.missing === missing && previous.selected === isSelected
      ? previous : {
          kind: 'item', id: item.id, takeId: item.takeId, name: item.name, groupId: gid,
          meta, tag, chip, missing, selected: isSelected, item, ...(media ? { media } : {}),
        };
    cache?.set(key, row); retained.add(key);
    rows.push(row);
  }
  // Groups without items keep their place at the end, in document order.
  for (const g of doc.groups) {
    if (!seen.has(g.id)) rows.push(groupRow(g.id, g.name, g.collapsed, 0));
  }
  if (cache) for (const key of cache.keys()) if (!retained.has(key)) cache.delete(key);
  return rows;
}

/** Item ids in rundown order, skipping collapsed groups (what ↑ / ↓ walk). */
export function visibleItemIds(rows: readonly Row[]): ItemId[] {
  return rows.filter((r): r is ItemRow => r.kind === 'item').map((r) => r.id);
}

/** The item after `id` in rundown order (TAKE & ADVANCE's "then cues …"), collapsed or not. */
export function nextItem(doc: Show, id: ItemId | null): RundownItem | null {
  if (id === null) return null;
  const i = doc.items.findIndex((x) => x.id === id);
  return i >= 0 ? (doc.items[i + 1] ?? null) : null;
}

/** The item before / after `id` among the visible rows; the first / last when nothing is selected. */
export function neighbour(rows: readonly Row[], id: ItemId | null, direction: 'up' | 'down'): ItemId | null {
  const ids = visibleItemIds(rows);
  if (!ids.length) return null;
  const i = id ? ids.indexOf(id) : -1;
  if (i < 0) return direction === 'down' ? (ids[0] ?? null) : (ids[ids.length - 1] ?? null);
  const j = direction === 'down' ? i + 1 : i - 1;
  return ids[j] ?? ids[i] ?? null;
}

/** `takeId → item` for the Take ID zone. */
export function takeIdIndex(doc: Show | null): Map<number, RundownItem> {
  return new Map((doc?.items ?? []).map((i) => [i.takeId, i]));
}

/** The item's group and predecessor, for `Position` of an add / duplicate below it. */
export function positionAfter(doc: Show, id: ItemId | null): { groupId: string | null; after: ItemId | null } {
  const item = id ? doc.items.find((i) => i.id === id) : undefined;
  if (!item) {
    const last = doc.items[doc.items.length - 1];
    return { groupId: last?.groupId ?? null, after: last?.id ?? null };
  }
  return { groupId: item.groupId, after: item.id };
}
