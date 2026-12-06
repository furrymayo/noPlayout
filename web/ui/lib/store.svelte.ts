// The one state store (ADR 0128 / ADR-A): Svelte 5 `$state` slices for the playout snapshot,
// the show document, health, settings and the link, plus the pure frame application the
// `/ws/events` client feeds. The engine is the only authority (PLAN §2.14): nothing here is
// derived from the UI's own requests; a frame older than the last applied one is dropped.

import type {
  AutosaveStatus,
  Change,
  EngineMode,
  EventFrame,
  HealthView,
  PlayoutOp,
  PlayoutSnapshot,
  RestoreEvent,
  RundownItem,
  Settings,
  SettingsEvent,
  SettingsStatus,
  Show,
  ShowDelta,
  ShowEvent,
  Tally,
} from './types.ts';

export type LinkState = 'connecting' | 'live' | 'stale' | 'stopped';

/** How the engine reached (or did not reach) this window. */
export type EngineState = 'starting' | 'running' | 'unreachable' | 'stopped' | 'attachedNoToken';

export interface EngineSlice {
  state: EngineState;
  mode: EngineMode | null;
  port: number | null;
  /** `http://127.0.0.1:<port>`; `null` until the port is known. */
  origin: string | null;
  token: string | null;
  accessToken: string | null;
  dataDir: string | null;
  /** The app shell's own error line (spawn failed), never shown raw. */
  error: string | null;
}

export interface SettingsSlice {
  document: Settings | null;
  rev: number | null;
  status: SettingsStatus | null;
}

export interface Store {
  playout: PlayoutSnapshot | null;
  document: Show | null;
  health: HealthView | null;
  settings: SettingsSlice;
  link: LinkState;
  engine: EngineSlice;
  /** The last event revision applied; the `since` of a reconnect. */
  lastRev: number;
}

export function initialStore(): Store {
  return {
    playout: null,
    document: null,
    health: null,
    settings: { document: null, rev: null, status: null },
    link: 'connecting',
    engine: {
      state: 'starting',
      mode: null,
      port: null,
      origin: null,
      token: null,
      accessToken: null,
      dataDir: null,
      error: null,
    },
    lastRev: 0,
  };
}

export const store: Store = $state(initialStore());

/** Tests: everything back to the start. */
export function resetStore(): void {
  Object.assign(store, initialStore());
}

/** What the events client asks the session to refetch after a frame it cannot apply itself. */
export interface FrameHooks {
  /** `GET /rundown`: a `show` frame without GAP-E3 content, or another show opened. */
  rundownStale: () => void;
  /** `GET /playout`: a playout op moved strip state the frame does not carry. */
  playoutStale: () => void;
  /** `GET /settings`: the store committed `rev`. */
  settingsChanged: (rev: number) => void;
}

export const noHooks: FrameHooks = {
  rundownStale: () => {},
  playoutStale: () => {},
  settingsChanged: () => {},
};

export type FrameOutcome = 'applied' | 'dropped';

/** Apply one `/ws/events` frame to `s` (the store by default). */
export function applyFrame(frame: EventFrame, hooks: FrameHooks = noHooks, s: Store = store): FrameOutcome {
  if (typeof frame.rev !== 'number' || frame.rev < s.lastRev) {
    return 'dropped';
  }
  switch (frame.kind) {
    case 'snapshot': {
      const snapshot = frame.payload as PlayoutSnapshot;
      const showChanged = s.document !== null && s.document.id !== snapshot.show.id;
      s.playout = snapshot;
      if (showChanged || s.document === null) hooks.rundownStale();
      break;
    }
    case 'tally': {
      const t = frame.payload as Tally;
      if (s.playout) {
        s.playout.tally = t.items;
        s.playout.selected = t.selected;
      }
      break;
    }
    case 'playout':
      applyPlayoutOp(frame.payload as PlayoutOp, hooks, s);
      break;
    case 'show':
      applyShowEvent(frame.payload as ShowEvent, hooks, s);
      break;
    case 'restore': {
      const e = frame.payload as RestoreEvent;
      if (s.playout) {
        if ('offer' in e) {
          if (e.offer) s.playout.restoreOffer = e.offer;
          else delete s.playout.restoreOffer;
        } else if ('answered' in e) {
          delete s.playout.restoreOffer;
        }
      }
      break;
    }
    case 'autosave':
      if (s.playout) s.playout.autosave = frame.payload as AutosaveStatus;
      break;
    case 'health':
      s.health = frame.payload as HealthView;
      break;
    case 'settings': {
      const e = frame.payload as SettingsEvent | null;
      if (e) {
        s.settings.status = e.status;
        if (e.rev !== s.settings.rev) hooks.settingsChanged(e.rev);
      }
      break;
    }
    default:
      return 'dropped';
  }
  s.lastRev = frame.rev;
  return 'applied';
}

function applyPlayoutOp(op: PlayoutOp, hooks: FrameHooks, s: Store): void {
  if (!op || typeof op !== 'object') return;
  switch (op.op) {
    case 'pending':
      if (s.playout) {
        if (op.keys.length) s.playout.pending[op.itemId] = op.keys;
        else delete s.playout.pending[op.itemId];
      }
      break;
    case 'update':
    case 'discardPending':
      if (s.playout) delete s.playout.pending[op.itemId];
      break;
    default:
      // cue / take / nextStep / out / clear* / customAction: the strip's on-air entries
      // (step, atEnd, phase) live in the snapshot only; the session re-reads it, coalesced.
      hooks.playoutStale();
  }
}

function applyShowEvent(e: ShowEvent, hooks: FrameHooks, s: Store): void {
  if (!e || typeof e !== 'object') return;
  if ('opened' in e) {
    if (s.playout) s.playout.show = e.opened;
    hooks.rundownStale();
    return;
  }
  if (s.playout && typeof e.revision === 'number') s.playout.show.revision = e.revision;
  if (!s.document) {
    hooks.rundownStale();
    return;
  }
  const next = applyShowDelta(s.document, e);
  if (next) s.document = next;
  else hooks.rundownStale();
}

/**
 * The show document after a `Change` with GAP-E3 content; `null` when the delta lacks what
 * it needs (ids only, or an order change without `order`), so the caller refetches.
 */
export function applyShowDelta(doc: Show, delta: ShowDelta): Show | null {
  const items = new Map(doc.items.map((i) => [i.id, i]));
  const content = new Map((delta.items ?? []).map((i) => [i.id, i]));
  for (const id of delta.removedItems ?? []) items.delete(id);
  for (const id of delta.affectedItems ?? []) {
    const item = content.get(id);
    if (!item) return null;
    items.set(id, item);
  }
  let ordered: RundownItem[];
  if (delta.order) {
    const index = new Map(delta.order.map((id, i) => [id, i]));
    ordered = [...items.values()].sort((a, b) => (index.get(a.id) ?? 1e9) - (index.get(b.id) ?? 1e9));
  } else if (delta.orderChanged || (delta.insertedItems?.length ?? 0) > 0) {
    return null;
  } else {
    ordered = doc.items.filter((i) => items.has(i.id)).map((i) => items.get(i.id) as RundownItem);
  }
  return {
    ...doc,
    name: delta.show?.name ?? doc.name,
    groups: delta.groups ?? doc.groups,
    takeIdKeys: delta.takeIdKeys ?? doc.takeIdKeys,
    items: ordered,
  };
}

/** The edit routes' answer (ADR-B): applied the same way as the `show` event. */
export function applyChange(change: Change, hooks: FrameHooks = noHooks, s: Store = store): void {
  applyShowEvent(change as ShowDelta, hooks, s);
}

/** A fresh `GET /playout`: replaces the slice unless events already moved past it. */
export function replacePlayout(snapshot: PlayoutSnapshot, s: Store = store): boolean {
  if (snapshot.rev < s.lastRev) return false;
  s.playout = snapshot;
  s.lastRev = snapshot.rev;
  return true;
}

export function replaceDocument(doc: Show, s: Store = store): void {
  s.document = doc;
}

export function replaceSettings(document: Settings, rev: number, status: SettingsStatus, s: Store = store): void {
  s.settings.document = document;
  s.settings.rev = rev;
  s.settings.status = status;
}

// ---- derived helpers (read-only; components call these inside `$derived`) --------------------

/** Channel name by slot id from settings, else from health, else "Channel {id}". */
export function channelName(id: string, s: Store = store): string {
  return (
    s.settings.document?.channels.find((c) => c.id === id)?.name ??
    s.health?.channels?.find((c) => c.id === id)?.name ??
    `Channel ${id}`
  );
}

/** Channel ids in slot order: settings first, else the playout snapshot's keys. */
export function channelIds(s: Store = store): string[] {
  const fromSettings = s.settings.document?.channels.map((c) => c.id);
  if (fromSettings?.length) return fromSettings;
  return Object.keys(s.playout?.channels ?? {}).sort();
}

/** The restore prompt is up and every op answers `busy` until it is answered. */
export function restorePending(s: Store = store): boolean {
  return !!s.playout?.restoreOffer;
}
