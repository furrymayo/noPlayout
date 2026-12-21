// Wire shapes of the engine's control surface as the UI reads them (M4 UI round, ADR 0128/0129;
// plan §1 and §1.9). Read from E's code on `m4/integrate-1` @ 575ee70: `playout/events.rs`,
// `playout/restore.rs`, `show/document.rs`, `show/model.rs`, `show/numbering.rs`,
// `settings/document.rs`, `settings/store.rs`, `http/problem.rs`, `http/api_v1.rs`,
// `http/events.rs`, `http/rebind.rs`, `health.rs`, `outputs.rs`, `library.rs`,
// `noplayout-app/src/main.rs`. Fields U0-engine adds (GAP-E*, GAP-H*, GAP-A*) are optional and
// marked `// GAP-…`: the UI shows nothing for them until they arrive, never a placeholder.
//
// Serde: playout/show/settings types are camelCase; the M2 health document is snake_case
// (`web/ui/health.ts` already models it and is reused here).

import type { ChannelHealth, ChildHealth, Health } from '../health.ts';

export type Uuid = string;
export type ItemId = Uuid;
export type GroupId = Uuid;
export type ShowId = Uuid;
export type GraphicId = Uuid;
/** Channel slot id, `"1"`–`"4"` (ADR 0108). */
export type ChannelId = string;
/** 1–9999 (D-005). */
export type TakeId = number;
export type UtcMs = number;

// ---- playout snapshot and events (ADR 0123 §13, ADR 0125 §5) --------------------------------

export type Phase = 'loading' | 'loaded' | 'load-failed';
export type RendererState = 'active' | 'restarting';
export type AutosaveState = 'saved' | 'saving' | 'failing';

export interface AutosaveStatus {
  state: AutosaveState;
  reason?: string;
}

export interface Occupancy {
  channel: ChannelId;
  layer: number;
}

/** One rundown item's tally (UI.md §2.7: red on air, green cued). */
export interface TallyItem {
  itemId: ItemId;
  takeId: TakeId;
  name: string;
  onAir: Occupancy[];
  /** Channels whose cue slot preloads this item. */
  cued: ChannelId[];
}

export interface Tally {
  items: TallyItem[];
  selected: ItemId | null;
}

/** One on-air instance as the On-air strip shows it. */
export interface OnAirEntry {
  /** Engine-assigned process-local committed take order, valid only in the current epoch. */
  takeSeq: number;
  layer: number;
  instanceId: string;
  generation: number;
  /** "10 Scorebug" or "API: Basketball – Scorebug" (PLAN §2.9.1). */
  label: string;
  graphicName: string;
  itemId?: ItemId;
  takeId?: TakeId;
  phase: Phase;
  step: number | null;
  /** -1 when the graphic declares no step count. */
  stepCount: number;
  atEnd: boolean;
  journalLen: number;
}

export interface CuedEntry {
  itemId: ItemId;
  takeId: TakeId;
  name: string;
  layer: number;
  phase: Phase;
}

export interface ChannelPlayout {
  renderer: RendererState;
  cued?: CuedEntry;
  onAir: OnAirEntry[];
}

export interface ShowInfo {
  id: ShowId;
  name: string;
  revision: number;
}

export interface RestoreInstance {
  layer: number;
  instanceId: string;
  /** "10 Scorebug" when the instance came from a rundown item, else "API: <graphic name>". */
  label: string;
  itemId?: ItemId;
  takeId?: TakeId;
  /** The last committed step (`null` after a stop or for a graphic that ended). */
  step: number | null;
  graphicName: string;
}

export interface RestoreChannel {
  channel: ChannelId;
  running: boolean;
  /** Plain words when the channel is not running (CHANNEL_SKIPPED). */
  note?: string;
  instances: RestoreInstance[];
}

export interface RestoreOffer {
  channels: RestoreChannel[];
}

/** The whole engine state at `rev` (`GET /api/v1/playout`, the `snapshot` frame). */
export interface PlayoutSnapshot {
  rev: number;
  serverNow: Ts;
  variables: VariableView[];
  show: ShowInfo;
  selected: ItemId | null;
  tally: TallyItem[];
  channels: Record<ChannelId, ChannelPlayout>;
  /** Changed keys not yet sent, per item with Live updates off (UI.md §2.5). */
  pending: Record<ItemId, string[]>;
  restoreOffer?: RestoreOffer;
  autosave: AutosaveStatus;
}

export type EventKind =
  | 'snapshot'
  | 'tally'
  | 'playout'
  | 'show'
  | 'restore'
  | 'autosave'
  | 'health'
  | 'settings'
  | 'channels'
  | 'variableChanged'
  | 'variableDeleted'
  | 'variables'
  | 'media'
  | 'heartbeat';

/** One frame on `/ws/events`. */
export interface EventFrame {
  /** Process identity, independent of the persistent access credential (events v2). */
  epoch: string;
  /** The playout revision this frame belongs to (health/settings frames carry the latest). */
  rev: number;
  kind: EventKind;
  payload: unknown;
}

/** `playout` frame payloads (`playout/actor.rs`), tagged by `op`. */
export type PlayoutOp =
  | { op: 'cue'; itemId: ItemId; takeId: TakeId; channel: ChannelId; layer: number }
  | {
      op: 'take';
      itemId: ItemId;
      takeId: TakeId;
      channel: ChannelId;
      layer: number;
      seq: number;
      fromPreload: boolean;
    }
  | { op: 'nextStep'; channel: ChannelId; layer: number; seq: number }
  | { op: 'out'; channel: ChannelId; layer: number; seq: number }
  | { op: 'clearLayer'; channel: ChannelId; layer: number }
  | { op: 'clearAll'; failed: ChannelId[] }
  | { op: 'customAction'; channel: ChannelId; layer: number; actionId: string; seq: number }
  | { op: 'pending'; itemId: ItemId; keys: string[] }
  | { op: 'update'; itemId: ItemId; keys: string[] }
  | { op: 'discardPending'; itemId: ItemId };

/** `restore` frame payloads. */
export type RestoreEvent = { offer: RestoreOffer | null } | { answered: boolean };

/**
 * `show` frame payloads: the committed `Change` (ids only in E), `{opened}` when another show
 * opened, and the GAP-E3 delta fields once U0-engine ships them.
 */
export type ShowEvent = ShowDelta | { opened: ShowInfo };

export interface ShowDelta extends Change {
  // GAP-E3: content for `affectedItems`, the new order / groups / keys, the show's name.
  items?: RundownItem[];
  order?: ItemId[];
  groups?: Group[];
  takeIdKeys?: TakeIdKey[];
  show?: { id: ShowId; name: string };
}

/** `settings` frame payload: the store's revision and (redacted) status, never the document. */
export interface SettingsEvent {
  rev: number;
  status: SettingsStatus;
}

// ---- show variables (ADR 0171–0173; frozen S1-store contract) --------------------------------

/** Engine UTC advanced from its monotonic clock; anchorServerUs uses utcUs, not nanoseconds. */
export interface Ts { utcUs: number; mono: { run: string; us: number }; slot?: { k: number; epoch: string } }
export type ClockDirection = 'down' | 'up';
export type VariableType = 'number' | 'text' | 'yesNo' | 'clock';
export type LinkFormat = 'mss-tenths' | 'mss' | 'seconds' | 'seconds-tenths' | 'tenths' |
  'as-is' | 'ordinal' | 'upper-case' | 'identity' | 'match-choice';
export interface ItemLink { variableId: Uuid; format: LinkFormat }
export interface ItemLinkBody { variableId: Uuid; format?: LinkFormat }
export interface HiddenActionsBody { actionIds: string[] }
export interface VariableCommon { id: Uuid; name: string; subLabel: string | null; remoteName: string; inPlayout: boolean }
export type NumberVariable = VariableCommon & { type: 'number'; start: number; value: number; min: number | null; max: number | null; steps: number[] };
export type TextVariable = VariableCommon & { type: 'text'; start: string; value: string; quickValues: string[] };
export type YesNoVariable = VariableCommon & { type: 'yesNo'; start: boolean; value: boolean };
export type ClockVariable = VariableCommon & { type: 'clock'; direction: ClockDirection; resetValuesMs: number[]; tenthsUnderMinute: boolean; follows: Uuid | null; running: boolean; valueMs: number; anchorUtcMs: number | null };
/** Persisted form: display order is array order. No stored order or link list. */
export type Variable = NumberVariable | TextVariable | YesNoVariable | ClockVariable;
/** valueMs is at the anchor. display is sampled at the response/event's serverNow. */
export type VariableView = (NumberVariable | TextVariable | YesNoVariable |
  (Omit<ClockVariable, 'anchorUtcMs'> & { anchorServerUs: number | null })) & { display: string };
export type VariableSettings =
  | { type: 'number'; start: number; min?: number | null; max?: number | null; steps?: number[] }
  | { type: 'text'; start: string; quickValues?: string[] }
  | { type: 'yesNo'; start: boolean }
  | { type: 'clock'; direction: ClockDirection; resetValuesMs: number[]; tenthsUnderMinute?: boolean; follows?: Uuid | null };
/** id/value are optional undo restoration inputs; inPlayout defaults to true. */
export type VariableDraft = VariableSettings & { id?: Uuid; name: string; subLabel?: string | null; remoteName?: string; inPlayout?: boolean; value?: number | string | boolean | { ms: number } };
/** Omitted fields stay unchanged; null clears nullable settings. /set owns current values. */
export interface VariablePatch { name?: string; subLabel?: string | null; remoteName?: string; inPlayout?: boolean; order?: number; type?: VariableType; start?: number | string | boolean; min?: number | null; max?: number | null; steps?: number[]; quickValues?: string[]; direction?: ClockDirection; resetValuesMs?: number[]; tenthsUnderMinute?: boolean; follows?: Uuid | null }
export interface VariablesResponse { rev: number; serverNow: Ts; variables: VariableView[] }
export interface UnlinkedField { itemId: ItemId; fieldKey: string }
export interface VariableDeleted { id: Uuid; unlinked: UnlinkedField[] }
export interface VariableAdded { value: number; clamped: boolean; variable: VariableView }
export interface VariableChanged { id: Uuid; serverNow: Ts; variable: VariableView }
export interface VariablesEvent { serverNow: Ts; variables: VariableView[] }

// ---- show document (ADR 0117) ----------------------------------------------------------------

export interface Show {
  schemaVersion: number;
  id: ShowId;
  name: string;
  groups: Group[];
  items: RundownItem[];
  dataSources: unknown[];
  takeIdKeys: TakeIdKey[];
  variables: Variable[];
  /** Schema v3 (ADR 0177 §2): web-linked images pinned to a content-hashed local copy. */
  mediaPins?: Record<string, MediaPin>;
  onAir?: Record<string, unknown> | null;
}

// ---- pinned-link images (ADR 0177, D-064) -------------------------------------------------------

export type MediaType = 'png' | 'jpeg' | 'gif' | 'webp' | 'avif' | 'svg';

export interface PreviousPin {
  sha256: string;
  mediaType: MediaType;
  bytes: number;
  width: number;
  height: number;
  fetchedAt: UtcMs;
}

export interface MediaPin extends PreviousPin {
  etag?: string;
  lastModified?: string;
  /** The pin this one replaced, one level deep ("Use previous image"). */
  previous?: PreviousPin;
}

export type MediaState = 'saved' | 'fetching' | 'notSaved' | 'unreachableUsingCopy' | 'refused';

export type MediaErrorCategory =
  | 'unreachable'
  | 'timeout'
  | 'blockedAddress'
  | 'lanNotApproved'
  | 'notAnImage'
  | 'tooLarge'
  | 'unsafeSvg'
  | 'tls'
  | 'httpStatus';

/** The saved copy air uses (the pin without its hash). */
export interface MediaCopy {
  /** `/media/<sha256>.<ext>` on the engine origin: the only URL the UI may load the copy from (O1 thumbnail). */
  src: string;
  mediaType: MediaType;
  bytes: number;
  width: number;
  height: number;
  fetchedAt: UtcMs;
}

/** One web image of `GET /api/v1/rundown/media`; every optional value is present as `null`. */
export interface MediaEntry {
  url: string;
  state: MediaState;
  /** The latest attempt's error category, or the literal refusal. */
  category: MediaErrorCategory | null;
  copy: MediaCopy | null;
  checkedAt: UtcMs | null;
  previous: { fetchedAt: UtcMs } | null;
  /** For `lanNotApproved`: the `host:port` to approve, as typed. */
  approvalHost: string | null;
  /** What delivery does right now: the field is sent as `""`. */
  blanked: boolean;
  /** The show-open pass replaced the copy with different bytes; cleared by an explicit save. */
  changedAtOpen: boolean;
  /** The copy is above 2048 × 2048. */
  large: boolean;
  items: ItemId[];
  /** Not saved because the show already keeps 512 web images (D64-05). */
  pinLimit: boolean;
  /** Every image field that uses this web image (items[] stays as-is). */
  fields: MediaFieldUse[];
}

export interface MediaFieldUse {
  item: ItemId;
  /** The image field's key in the item's graphic. */
  key: string;
  /** ADR 0177 §3.3: present only when this item has an instance on air whose held value for `key`
   *  differs from what the next CUE/TAKE would send; otherwise null. */
  onAir: OnAirHold | null;
}

export interface OnAirHold {
  /** What the on-air instance holds: a saved copy (`/media/…`), the web address, or nothing (""). */
  held: 'copy' | 'web' | 'none';
  /** The held copy's save time when held === 'copy' and it is still known (current or previous pin), else null. */
  heldFetchedAt: UtcMs | null;
  /** What the next CUE/TAKE would send. */
  next: 'copy' | 'web' | 'none';
}

export interface MediaSummary {
  trigger: 'showOpen' | 'checkAll';
  total: number;
  saved: number;
  notSaved: number;
  blanked: number;
  changed: number;
  failedKeptCopy: number;
}

export interface MediaList {
  media: MediaEntry[];
  notSaved: number;
}

export interface MediaRefreshOutcome {
  queued: string[];
}

/** `POST /api/v1/media/lan-hosts` and `DELETE /api/v1/media/lan-hosts/{host}` answer. */
export interface LanImageHosts {
  lanImageHosts: string[];
}

export interface Group {
  id: GroupId;
  name: string;
  collapsed: boolean;
}

export interface GraphicRef {
  id: GraphicId;
  versionHash: string;
}

export interface Target {
  channelId: ChannelId;
  layer: number;
}

export interface RundownItem {
  id: ItemId;
  takeId: TakeId;
  name: string;
  groupId: GroupId | null;
  graphic: GraphicRef;
  data: Record<string, unknown>;
  target: Target;
  liveUpdate: boolean;
  mappings: unknown[];
  pinnedActions: string[];
  links: Record<string, ItemLink>;
  hiddenActions: string[];
}

export type KeyAction = 'cue' | 'cueAndTake';

export interface TakeIdKey {
  /** A canonical chord (`KeyboardEvent.code` names, Ctrl+Shift+Alt+Meta order). */
  key: string;
  takeId: TakeId;
  action: KeyAction;
}

export type AssignmentRule = 'nextFreeAfterAbove' | 'highestPlusOne';

/** Insert below `after` within the named group; `after: null` = end of that block. */
export interface Position {
  groupId: GroupId | null;
  after: ItemId | null;
}

/** Content for a new item; identity, group and Take ID are assigned by the model. */
export interface ItemDraft {
  name: string;
  graphic: GraphicRef;
  data: Record<string, unknown>;
  target: Target;
  liveUpdate: boolean;
  mappings: unknown[];
  pinnedActions: string[];
}

export type RenumberScope = 'show' | { group: GroupId };
export type GroupNumbering = 'continuous' | 'tens' | 'hundreds';

export interface Renumber {
  scope: RenumberScope;
  start: number;
  step: number;
  grouping: GroupNumbering;
}

/** GAP-E4: `POST /api/v1/rundown/renumber/preview`. */
export interface RenumberPreview {
  assignments: { itemId: ItemId; from: TakeId; to: TakeId }[];
  range: { from: TakeId; to: TakeId } | null;
  /** "New Take IDs: 10–15", or null for an empty selection. */
  message: string | null;
}

/** `POST /api/v1/rundown/edits` body, tagged by `op` (ADR 0117 §9). */
export type Edit =
  | { op: 'add'; items: ItemDraft[]; position: Position; rule: AssignmentRule }
  | { op: 'insert'; items: RundownItem[]; position: Position }
  | { op: 'setTakeId'; itemId: ItemId; takeId: TakeId }
  | { op: 'swapTakeIds'; a: ItemId; b: ItemId }
  | { op: 'duplicate'; itemId: ItemId }
  | { op: 'paste'; items: RundownItem[]; position: Position }
  | { op: 'import'; items: RundownItem[]; position: Position }
  | ({ op: 'renumber' } & Renumber)
  | { op: 'putTakeIdKey'; replace: string | null; binding: TakeIdKey }
  | { op: 'removeTakeIdKey'; key: string }
  | { op: 'renameShow'; name: string }
  | { op: 'delete'; itemIds: ItemId[] }
  | { op: 'renameItem'; itemId: ItemId; name: string }
  | { op: 'move'; itemIds: ItemId[]; position: Position }
  | { op: 'setTarget'; itemId: ItemId; target: Target }
  | { op: 'setData'; itemId: ItemId; data: Record<string, unknown> }
  | { op: 'resetData'; itemId: ItemId; data: Record<string, unknown> }
  | { op: 'patchData'; itemId: ItemId; field: string; value?: unknown }
  | { op: 'setLiveUpdate'; itemId: ItemId; liveUpdate: boolean }
  | { op: 'setPinnedActions'; itemId: ItemId; actions: string[] }
  | { op: 'addGroup'; group: Group }
  | { op: 'renameGroup'; groupId: GroupId; name: string }
  | { op: 'deleteGroup'; groupId: GroupId }
  | { op: 'collapseGroup'; groupId: GroupId; collapsed: boolean }
  | { op: 'moveGroup'; groupId: GroupId; index: number };

export type ChangeKind = 'edit' | 'undo' | 'redo' | 'storedOnAir' | 'noop';

/** One committed transaction (the edit routes' answer and the `show` event). */
export interface Change {
  revision: number;
  kind: ChangeKind;
  /** Items present afterwards whose content differs from before, or that were added. */
  affectedItems: ItemId[];
  /** Items added by this transaction, in input order. */
  insertedItems: ItemId[];
  removedItems: ItemId[];
  /** The rundown order of the items present both before and after changed. */
  orderChanged: boolean;
  /** Simultaneous `[old, new]` remaps. */
  takeIdRemap: [TakeId, TakeId][];
  // GAP-E6: the paste/import remap toast text, composed by the engine (ADR 0117 §9).
  message?: string;
}

// ---- route responses (`http/api_v1.rs`) -----------------------------------------------------

/** Which item an op acts on; absent = the selected item. GAP-E2 adds `layer`. */
export type Selector =
  | { by: 'selected' }
  | { by: 'channel'; channel: ChannelId }
  | { by: 'item'; itemId: ItemId }
  | { by: 'takeId'; takeId: TakeId }
  | { by: 'layer'; channel: ChannelId; layer: number };

export interface SelectorBody {
  selector?: Selector;
}

export interface LayerBody {
  channel?: ChannelId;
  layer?: number;
}

export interface CueOverride {
  channel?: ChannelId;
  layer?: number;
}

export interface ActionResponse {
  channel: ChannelId;
  renderer: RendererState;
  /** `{seq, instanceId, generation, slot?}` of the action on the channel's bus. */
  dispatched: { seq: number; instanceId: string; generation: number; slot?: { k: number; epoch: string } };
}

export interface CueResponse {
  itemId: ItemId;
  takeId: TakeId;
  channel: ChannelId;
  layer: number;
  preloaded: boolean;
  load?: ActionResponse;
}

export interface TakeResponse {
  itemId: ItemId;
  takeId: TakeId;
  channel: ChannelId;
  layer: number;
  fromPreload: boolean;
  play: ActionResponse;
  selected?: ItemId;
  /** TAKE & ADVANCE only: the item cued next. */
  advanced?: ItemId;
  /** TAKE & ADVANCE only: why nothing was cued next ("This is the last item."). */
  advanceRefused?: string;
}

export interface ActionsResponse {
  actions: ActionResponse[];
}

export interface ChannelFailure {
  channel: ChannelId;
  note: string;
}

export interface ClearAllResponse {
  actions: ActionResponse[];
  failed: ChannelFailure[];
}

export interface RestoreBody {
  accept: boolean;
}

export interface RestoreResponse {
  accepted: boolean;
  /** `[channel, instances]` pairs. */
  restored: [ChannelId, number][];
  skipped: ChannelId[];
  failed: ChannelFailure[];
}

export interface ShowSummary {
  id: ShowId;
  name: string;
  // GAP-E7: "Open show ▸" sorts newest first once this exists.
  modifiedUtcMs?: UtcMs;
}

export interface ShowsList {
  shows: ShowSummary[];
}

export interface NameBody {
  name: string;
}

export interface VersionEntry {
  hash: string;
  importedAtUtcMs: UtcMs;
}

/** One library graphic (`library.rs` `GraphicEntry`). */
export interface GraphicEntry {
  id: GraphicId;
  manifestId: string;
  name: string;
  description?: string;
  /** The manifest's `thumbnails[]`, verbatim. */
  thumbnails: unknown[];
  /** The current version's content hash (the newest import). */
  current: string;
  manifestUrl: string;
  versions: VersionEntry[];
}

export interface LibraryList {
  graphics: GraphicEntry[];
}

/** `GET /api/v1/library/{graphicId}`: the entry plus its manifest. */
export interface LibraryGraphic extends GraphicEntry {
  manifest: OgrafManifest;
}

/** The OGraf manifest subset the UI reads (schema form, actions, steps). */
export interface OgrafManifest {
  id: string;
  name: string;
  description?: string;
  schema?: Record<string, unknown>;
  customActions?: OgrafAction[];
  stepCount?: number;
  thumbnails?: unknown[];
  [key: string]: unknown;
}

export interface OgrafAction {
  id: string;
  name: string;
  description?: string;
  schema?: Record<string, unknown> | null;
  [key: string]: unknown;
}

export interface ImportResponse {
  id: GraphicId;
  contentHash: string;
  manifestUrl: string;
  name: string;
  manifestId: string;
}

export interface DeleteResponse {
  deleted: GraphicId;
}

// ---- problems (ADR 0125 §1, ADR 0115) -------------------------------------------------------

/** `PlayoutError.kind`, carried in the problem body as `kind`. */
export type ErrorKind = 'notFound' | 'conflict' | 'invalid' | 'notOnAir' | 'held' | 'busy' | 'failed';

export interface FieldError {
  /** JSON pointer into the request body (`/channels/1/name`, `/points`). */
  path: string;
  message: string;
}

/** `application/problem+json` from `/api/v1` and `/ograf/v1`. */
export interface ApiProblem {
  type: string;
  /** The plain UI.md message, shown verbatim. */
  title: string;
  status: number;
  detail?: string;
  errors?: FieldError[];
  kind?: ErrorKind;
  /** `ShowError::TakeIdTaken`: ["Use 16 (next free)", "Swap with Scorebug"]. */
  options?: string[];
  // GAP-E1: the Take ID conflict facts behind `options`.
  holderItemId?: ItemId;
  holderName?: string;
  number?: TakeId;
  nextFree?: TakeId;
  /** The OGraf 550: the graphic's own status. */
  statusCode?: number;
  [extra: string]: unknown;
}

/** The settings routes' problem (ADR 0115): `detail` is the message. */
export interface SettingsProblem {
  type: string;
  /** "Check your settings." */
  title: string;
  status: number;
  detail: string;
  message?: string;
  errors?: FieldError[];
  step?: string;
  degraded?: Degraded[];
  restartNeeded?: unknown;
  // GAP-E9: which §4.1 row a 503 is, by field, never by text.
  outcome?: 'stepFailed' | 'pendingWriteFailed' | 'saveFailedUndone' | 'degraded';
  [extra: string]: unknown;
}

// ---- settings (ADR 0115) ---------------------------------------------------------------------

export type Scope = 'anyone' | 'lan' | 'localhost';

export interface Server {
  port: number;
  scope: Scope;
  /** As saved from loopback; `{set}` for a LAN peer (R1-8). */
  accessToken: string | null | { set: boolean };
}

export interface VideoFormat {
  width: number;
  height: number;
  rateNum: number;
  rateDen: number;
}

export type NdiMode = 'fillAlpha' | 'separate';
export type NdiFillType = 'shaped' | 'unshaped';

export interface Ndi {
  enabled: boolean;
  /** `null` follows the channel's name with the product prefix (D-001). */
  sourceName: string | null;
  mode: NdiMode;
  /** `null` = the mode's default (D-010 / D-045). */
  fillType: NdiFillType | null;
}

export interface Channel {
  id: ChannelId;
  name: string;
  format: VideoFormat;
  layers: number;
  web: { enabled: boolean };
  ndi: Ndi;
}

export type KeyLayout = 'standard' | 'numpad';

/** Hotkey action ids (`settings/document.rs` `ACTIONS`). */
export type HotkeyAction =
  | 'take'
  | 'takeAndAdvance'
  | 'nextStep'
  | 'out'
  | 'clearAll'
  | 'selectPrevious'
  | 'selectNext'
  | 'sendPending';

export interface Hotkeys {
  layout: KeyLayout;
  /** action → chords (canonical modifier order, `KeyboardEvent.code` names). */
  bindings: Record<string, string[]>;
  inEditMode: boolean;
}

export interface UiSettings {
  clock24h: boolean;
  uiScale: number;
  openLastShow: boolean;
  afterTakeSelectNext: boolean;
  newItemsLiveUpdates: boolean;
  previewMonitors: boolean | null;
  newItemTakeId: AssignmentRule;
}

export interface DiagnosticsSettings {
  logLevel: string;
}

export interface RossTalkSettings {
  enabled: boolean;
  port: number;
}

export interface Settings {
  schemaVersion: number;
  server: Server;
  channels: Channel[];
  hotkeys: Hotkeys;
  ui: UiSettings;
  diagnostics: DiagnosticsSettings;
  rosstalk: RossTalkSettings;
  sourceConnections: Record<string, unknown>;
  /** ADR 0177 §5: LAN image hosts approved on this machine (`host:port`). Additive. */
  media?: { lanImageHosts: string[] };
}

export type LoadedFrom = 'settings' | 'lastGood' | 'defaults';

export interface Rejected {
  file: string;
  reason: string;
  at: string;
}

export interface Migrated {
  fromVersion: number;
  backupFile: string;
}

export interface Degraded {
  /** Structural resource identity; null for non-channel steps. Never parse step text. */
  channelId: ChannelId | null;
  step: string;
  error: string;
  undoError: string;
}

export type WarningKind = 'dirFsync' | 'lastGood';

export interface SettingsWarning {
  kind: WarningKind;
  message: string;
}

/** GAP-E9: one "Running now" line per resource (UI.md §4.1 row 8). */
export interface RunningNow {
  resource: string;
  asSaved: boolean;
  note?: string;
}

/** GAP-E7: the folders Storage shows (UI.md §4). */
export interface StoragePaths {
  data: string;
  shows: string;
  library: string;
  logs: string;
  backups: string;
}

export interface SettingsStatus {
  harnessMode: boolean;
  loadedFrom: LoadedFrom;
  /** ISO time of the last-good file, when the store knows it. */
  lastGoodAt?: string;
  rejected: Rejected[];
  migrated: Migrated | null;
  newerVersionHeld: boolean;
  degraded: Degraded[];
  warnings: SettingsWarning[];
  runningNow?: RunningNow[]; // GAP-E9
  paths?: StoragePaths | null; // null for non-loopback peers (common-ui 17d)
}

/** `GET /api/v1/settings` body (`ETag: "<rev>"`). */
export interface SettingsSnapshot {
  document: Settings;
  rev: number;
  status: SettingsStatus;
}

/** `PUT /api/v1/settings` 200 body. */
export interface ApplyResult {
  rev: number;
  warnings: SettingsWarning[];
}

// ---- health (`health.rs`, `outputs.rs`, `http/rebind.rs`; GAP-H*) ----------------------------

export type ListenerStatus =
  | { state: 'starting' }
  | { state: 'listening'; port: number; scope: Scope }
  | { state: 'failed'; port: number; scope: Scope; reason: string; suggestedPort?: number };

export type StandbyState = 'ready' | 'rebuilding' | 'off' | 'failed';
export type StandbyEligibility = 'exact' | 'ready-inexact' | 'not-ready';
export type PageKind = 'program-active' | 'program-standby' | 'preview';

/** GAP-H3: one timer's note after a replay (UI.md §2.9). */
export interface TimerFlag {
  label: string;
  kind: 'clock' | 'timer';
  behindMs?: number;
  replayAgeMs?: number;
  declared: boolean;
}

/** GAP-H3: how a copy of an instance was built. */
export interface CopyRecord {
  fidelity: 'live' | 'checkpointExact' | 'replayed' | 'replayedTimed';
  rebuiltAtUtcMs?: UtcMs;
  timers: TimerFlag[];
}

export interface StandbyHealth {
  state: StandbyState;
  eligibility: StandbyEligibility;
  launchFailures: number;
  inexact?: { instanceId: string; timers: TimerFlag[] }[]; // GAP-H3
}

export interface InstanceRecovery {
  instanceId: string;
  generation: number;
  layer: number;
  cued: boolean;
  journalLen: number;
  copyOnAir?: CopyRecord; // GAP-H3
  copyInStandby?: CopyRecord; // GAP-H3
  quarantined?: { actionId: string; atUtcMs: UtcMs }; // GAP-H3
  checkpoint?: { discardedAtUtcMs?: UtcMs; overdueMs?: number }; // GAP-H3
}

export interface PageLag {
  page: PageKind;
  inc?: number;
  sinceLastMs: number;
  lagMs?: number;
  behindSeq: number;
}

export interface RecoveryHealth {
  standby: StandbyHealth;
  instances: InstanceRecovery[];
  pages: PageLag[];
  restoring?: boolean; // GAP-H1
  restarts?: number; // GAP-H1
  failovers?: number; // GAP-H1
  lastFailover?: { atUtcMs: UtcMs; durationMs: number; kind: 'warm' | 'cold'; reason: string }; // GAP-H1
  lastRecovered?: { atUtcMs: UtcMs }; // GAP-H1
  cantDraw?: boolean; // GAP-H2
  tries?: number; // GAP-H2
}

/** `health.channels[]` with the D2 recovery block and the GAP-H4/H6 fields. */
export interface ChannelHealthView extends ChannelHealth {
  renderer?: ChildHealth & { paintMs?: { avg: number; budget: number } }; // GAP-H6
  standby?: ChildHealth;
  supervisor?: unknown;
  recovery?: RecoveryHealth;
  output?: ChildHealth & { lastRestart?: { atUtcMs: UtcMs; reason: string } }; // GAP-H4
  memoryMb?: number; // GAP-H6
}

export interface PlayoutHealth {
  show?: { id: ShowId; name: string };
  autosave: { state: string; reason?: string };
  restoreOfferPending: boolean;
  refusedShowFile?: { file: string; reason: string };
  instances: { channel: ChannelId; layer: number; name: string; journalLen: number; warning?: string; warningTone?: 'warn' | 'error' }[];
  unknownTakeIds: { takeId: TakeId; atUtcMs: UtcMs }[];
  /** ADR 0177 §8: distinct web images in the open show. */
  mediaTotal?: number;
  /** Web images without a saved copy in use. */
  mediaNotSaved?: number;
  /** Web images blanked at delivery. */
  mediaBlanked?: number;
}

export interface RossTalkHealth {
  enabled: boolean;
  port: number;
  state: 'off' | 'listening' | 'failed';
  reason?: string;
  tcpClients: number;
  lastCommandAt?: UtcMs;
  unknownCount: number;
}

/** GAP-H5. */
export interface RemoteHealth {
  eventClients: number;
  httpRequestsPerMin: number;
  lastCommand?: { atUtcMs: UtcMs; text: string };
}

/** GAP-H7: one line of the engine's event ring. */
export interface HealthEvent {
  atUtcMs: UtcMs;
  tone: 'ok' | 'warn' | 'error';
  text: string;
}

/** `GET /api/v1/health` and the `health` frame. */
export interface HealthView extends Omit<Health, 'channels'> {
  epoch?: string; // Events v2 (U0-engine).
  standby?: ChildHealth;
  supervisor?: unknown;
  channels?: ChannelHealthView[];
  /** The settings store's (redacted) status; `null` before settings loaded. */
  settings?: SettingsStatus | null;
  listener?: ListenerStatus | null;
  playout?: PlayoutHealth;
  rosstalk?: RossTalkHealth;
  remote?: RemoteHealth; // GAP-H5
  events?: HealthEvent[]; // GAP-H7
}

/** `GET /api/v1/diagnostics` ("Copy diagnostics"). */
export interface DiagnosticsBundle {
  generatedAtUtcMs: number;
  versions: Record<string, unknown>;
  settings: unknown;
  settingsStatus: unknown;
  health: unknown;
  log: string[];
}

// ---- app shell (`noplayout-app`) -------------------------------------------------------------

export type EngineMode = 'starting' | 'spawned' | 'attached' | 'none';

/** What the app shell reports (Tauri command `engine_status`). */
export interface EngineStatus {
  mode: EngineMode;
  port: number;
  health: Health | null;
  error: string | null;
  /**
   * The launch token for the engine's routes and sockets. D-054 (a): `<data>/engine.token` is
   * persistent, so an app that attaches reads it too (GAP-E11/A1); absent only when the file
   * could not be read.
   */
  token?: string | null;
  dataDir?: string; // GAP-A1
  /** The token file's path (never its value in Health, logs or diagnostics). */
  tokenPath?: string; // GAP-E11
}

/** `POST /api/v1/token/rotate` (D-054 a, ADR 0136): the new token, returned once. */
export interface TokenRotateResponse {
  token: string;
}
