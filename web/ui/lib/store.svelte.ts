// The one state store (ADR 0128 / ADR-A): Svelte 5 `$state` slices for the playout snapshot,
// the show document, health, settings and the link, plus the pure frame application the
// `/ws/events` client feeds. The engine is the only authority (PLAN §2.14): nothing here is
// derived from the UI's own requests; a frame older than the last applied one is dropped.

import { variables } from './variables.svelte.ts';
import { mediaAirIdentity, mediaSummary, mediaVariableChange } from './media.ts';
import { channelLabel } from '../wording/errors.ts';
import { clearHeldStatus, heldStatusFrame } from './transport-status.svelte.ts';
import type {
  AutosaveStatus,
  Change,
  EngineMode,
  EventFrame,
  HealthView,
  MediaList,
  MediaSummary,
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
export type EngineState = 'starting' | 'running' | 'unreachable' | 'stopped' | 'attachedNoToken' | 'tokenRequired';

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
  media: MediaList | null;
  /** Monotonic invalidation within a process: an older HTTP answer cannot overwrite a Media event. */
  mediaRevision: number;
  mediaSummary: MediaSummary | null;
  mediaBanner: MediaSummary | null;
  settings: SettingsSlice;
  link: LinkState;
  engine: EngineSlice;
  /** The last event revision applied; the `since` of a reconnect. */
  lastRev: number;
  epoch: string | null;
  /** Changes on epoch/connection identity changes; HTTP work captures this generation. */
  generation: number;
  documentRevision: number | null;
  /** Floors are per slice, never the event-consumption cursor. */
  revisions: { snapshot: number; channels: number; tally: number; pending: number; restore: number; autosave: number };
  wanted: { playout: number; settings: number };
}

export function initialStore(): Store {
  return {
    playout: null,
    document: null,
    health: null,
    media: null,
    mediaRevision: 0,
    mediaSummary: null,
    mediaBanner: null,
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
    epoch: null,
    generation: 0,
    documentRevision: null,
    revisions: { snapshot: -1, channels: -1, tally: -1, pending: -1, restore: -1, autosave: -1 },
    wanted: { playout: -1, settings: -1 },
  };
}

export const store: Store = $state(initialStore());

/** Tests: everything back to the start. */
export function resetStore(): void {
  variables.reset();
  clearHeldStatus();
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
  /** Coalesced GET /rundown/media; payload is present for per-image completion events. */
  mediaChanged?: (payload?: unknown) => void;
}

export const noHooks: FrameHooks = {
  rundownStale: () => {},
  playoutStale: () => {},
  settingsChanged: () => {},
};

export type FrameOutcome = 'applied' | 'dropped';

/** Invalidate all state owned by a process, preserving only connection credentials. */
export function resetEpoch(epoch: string | null, s: Store = store): void {
  const engine = s.engine;
  const generation = s.generation + 1;
  if (s === store) { clearHeldStatus(); variables.reset(); }
  Object.assign(s, initialStore(), { engine, epoch, generation });
}

/** Apply one ordered event. Only socket consumption advances lastRev, never HTTP. */
export function applyFrame(frame: EventFrame, hooks: FrameHooks = noHooks, s: Store = store): FrameOutcome {
  if (!Number.isSafeInteger(frame.rev) || frame.rev < 0 || !frame.epoch) return 'dropped';
  if (frame.epoch !== s.epoch) resetEpoch(frame.epoch, s);
  const mediaVariablesChanged = s === store &&
    (frame.kind === 'variableChanged' || frame.kind === 'variableDeleted' || frame.kind === 'variables') &&
    mediaVariableChange(frame, variables.byId);
  if (s === store) variables.frame(frame);
  // Heartbeats check process identity only; they never consume state or raise a floor.
  if (frame.kind === 'heartbeat') return 'applied';
  if (frame.rev < s.lastRev) return 'dropped';
  // Hooks may start a read synchronously: publish its required revision first.
  s.lastRev = frame.rev;
  const fresh = (slice: keyof Store['revisions']) => {
    if (frame.rev < s.revisions[slice]) return false;
    s.revisions[slice] = frame.rev;
    return true;
  };
  switch (frame.kind) {
    case 'snapshot': {
      replacePlayout(frame.payload as PlayoutSnapshot, s);
      s.mediaRevision += 1;
      hooks.mediaChanged?.();
      if (!s.document || s.document.id !== s.playout?.show.id || s.documentRevision !== s.playout?.show.revision)
        hooks.rundownStale();
      break;
    }
    case 'channels': {
      // Events v2 carries the same slot-keyed channels object as the snapshot.
      const e = frame.payload as { channels: PlayoutSnapshot['channels'] };
      if (frame.rev > s.revisions.channels) {
        s.revisions.channels = frame.rev;
        if (s.playout) {
          const mediaChanged = mediaAirIdentity(s.playout.channels) !== mediaAirIdentity(e.channels);
          s.playout.channels = e.channels;
          if (mediaChanged) { s.mediaRevision += 1; hooks.mediaChanged?.(); }
        } else hooks.playoutStale();
      }
      break;
    }
    case 'tally': {
      const t = frame.payload as Tally;
      if (s.playout && fresh('tally')) {
        s.playout.tally = t.items;
        s.playout.selected = t.selected;
      }
      break;
    }
    case 'playout':
      if (fresh('pending')) applyPlayoutOp(frame.payload as PlayoutOp, hooks, s);
      break;
    case 'show':
      applyShowEvent(frame.payload as ShowEvent, hooks, s);
      s.mediaRevision += 1;
      hooks.mediaChanged?.();
      break;
    case 'media': {
      s.mediaRevision += 1;
      const summary = mediaSummary(frame.payload);
      if (summary) s.mediaSummary = summary;
      hooks.mediaChanged?.(frame.payload);
      break;
    }
    case 'restore': {
      const e = frame.payload as RestoreEvent;
      if (s.playout && fresh('restore')) {
        if ('offer' in e && e.offer) s.playout.restoreOffer = e.offer;
        else delete s.playout.restoreOffer;
      }
      break;
    }
    case 'autosave':
      if (s.playout && fresh('autosave')) s.playout.autosave = frame.payload as AutosaveStatus;
      break;
    case 'variableChanged':
    case 'variableDeleted':
    case 'variables':
      if (mediaVariablesChanged) { s.mediaRevision += 1; hooks.mediaChanged?.(); }
      break; // The variable slice consumes these at the same subscription point.
    case 'health':
      s.health = frame.payload as HealthView;
      break;
    case 'settings': {
      const e = frame.payload as SettingsEvent | null;
      if (e && e.rev >= (s.settings.rev ?? -1) && e.rev >= s.wanted.settings) {
        s.wanted.settings = e.rev;
        if (s === store) heldStatusFrame(s.generation);
        s.settings.status = e.status;
        if (e.rev !== s.settings.rev) hooks.settingsChanged(e.rev);
        s.mediaRevision += 1;
        hooks.mediaChanged?.();
      }
      break;
    }
    default:
      return 'dropped';
  }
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
      // A dispatch-time read is only an interim snapshot. Events v2 channels frames carry
      // the later committed renderer result (including direct OGraf operations).
      s.wanted.playout = Math.max(s.wanted.playout, s.lastRev);
      hooks.playoutStale();
  }
}

function applyShowEvent(e: ShowEvent, hooks: FrameHooks, s: Store): void {
  if (!e || typeof e !== 'object') return;
  if ('opened' in e) {
    s.media = null;
    s.mediaSummary = null;
    s.mediaBanner = null;
    if (s.playout) s.playout.show = e.opened;
    s.document = null;
    s.documentRevision = null;
    s.wanted.playout = Math.max(s.wanted.playout, s.lastRev);
    hooks.rundownStale();
    hooks.playoutStale();
    return;
  }
  const known = s.playout?.show.revision ?? s.documentRevision ?? -1;
  if (e.revision < known || e.revision <= (s.documentRevision ?? -1)) return;
  if (s.playout) {
    s.playout.show.revision = e.revision;
    if (e.show?.id === s.playout.show.id) s.playout.show.name = e.show.name;
  }
  if (!s.document) {
    hooks.rundownStale();
    return;
  }
  // An item delta is relative to the preceding document. A skipped document revision
  // requires a full read even if this delta itself contains item content.
  const contiguous = s.documentRevision === null || e.revision === s.documentRevision + 1;
  const next = contiguous ? applyShowDelta(s.document, e) : null;
  if (next) {
    s.document = next;
    s.documentRevision = e.revision;
    if (s.playout) s.playout.show.name = next.name;
  } else hooks.rundownStale();
}

/**
 * The show document after a `Change` with GAP-E3 content; `null` when the delta lacks what
 * it needs (ids only, or an order change without `order`), so the caller refetches.
 */
export function applyShowDelta(doc: Show, delta: ShowDelta): Show | null {
  // Bare Change has no evidence about show/group/key metadata, even when no items moved.
  const hasContent = ['items', 'order', 'groups', 'takeIdKeys', 'show'].some((key) => key in delta);
  if (!hasContent && delta.kind !== 'noop') return null;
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

/** A GET snapshot applies against slice floors, never against unrelated event traffic. */
export function replacePlayout(snapshot: PlayoutSnapshot, s: Store = store): boolean {
  if (snapshot.rev < s.wanted.playout || snapshot.rev < s.revisions.snapshot) return false;
  const old = s.playout;
  if (old && old.show.id !== snapshot.show.id) { s.media = null; s.mediaSummary = null; s.mediaBanner = null; s.mediaRevision += 1; }
  const next = { ...snapshot };
  if (old) {
    for (const slice of ['channels', 'tally', 'pending', 'restore', 'autosave'] as const) {
      if (snapshot.rev >= s.revisions[slice]) continue;
      if (slice === 'tally') { next.tally = old.tally; next.selected = old.selected; }
      else if (slice === 'restore') {
        if (old.restoreOffer) next.restoreOffer = old.restoreOffer;
        else delete next.restoreOffer;
      } else if (slice === 'channels') next.channels = old.channels;
      else if (slice === 'pending') next.pending = old.pending;
      else next.autosave = old.autosave;
    }
    if (old.show.id === next.show.id && old.show.revision > next.show.revision) next.show = old.show;
  }
  s.playout = next;
  for (const slice of Object.keys(s.revisions) as (keyof Store['revisions'])[])
    s.revisions[slice] = Math.max(s.revisions[slice], snapshot.rev);
  if (s.document && s.document.id !== next.show.id) { s.document = null; s.documentRevision = null; }
  return true;
}

export function replaceDocument(doc: Show, s: Store = store, revision: number | null = s.playout?.show.revision ?? null): boolean {
  if (s.playout && (s.playout.show.id !== doc.id || revision !== s.playout.show.revision)) return false;
  if (revision !== null && revision < (s.documentRevision ?? -1)) return false;
  s.document = doc;
  s.documentRevision = revision;
  if (s.playout) s.playout.show = { ...s.playout.show, name: doc.name };
  return true;
}

export function replaceSettings(document: Settings, rev: number, status: SettingsStatus, s: Store = store): boolean {
  if (rev < (s.settings.rev ?? -1) || rev < s.wanted.settings) return false;
  s.settings = { document, rev, status };
  return true;
}

// ---- derived helpers (read-only; components call these inside `$derived`) --------------------

/** Channel name by slot id from settings, else from health, else "Channel {id}". */
export function channelName(id: string, s: Store = store): string {
  return channelLabel(id,
    s.settings.document?.channels.find((c) => c.id === id)?.name ??
    s.health?.channels?.find((c) => c.id === id)?.name,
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
