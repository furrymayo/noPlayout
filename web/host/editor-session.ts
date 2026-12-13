import type { EditorController } from '../designed/runtime-contract';
import { EDITOR_HOOK, type EditorMount, type EditorObservation } from '../designed/editor-hook';
import type { EditorCommand, EditorDown, EditorUp } from './editor-protocol';
import type { LoadParams } from './protocol';
import { HostRuntime, type CreatedGraphic, type InstanceIdentity } from './runtime';

export interface EditorPageAdapters {
  send(message: EditorUp): void;
  now(): number;
  /** Creates the graphic; the loader calls `prepare` on the constructed element before load. */
  create(params: LoadParams, identity: InstanceIdentity): Promise<CreatedGraphic>;
  /** Defaults to requestAnimationFrame; the result of a command is sent after this fires. */
  afterPaint?(callback: () => void): void;
}
const key = (i: InstanceIdentity) => `${i.instanceId}/${i.generation}`;
/** Observation sends are coalesced to this interval while editor playback runs; pause/seek send at once. */
const OBSERVATION_INTERVAL_MS = 100;

/**
 * The private editor page (ADR 0145 §11, ADR 0144 §10): the same HostRuntime, clock envelopes and
 * loader as the program page, on a private session socket. Editor commands reach the runtime's
 * injected controller; they are observational and never journal a playout action. Results, beats
 * and checkpoints from this page affect only the editor session, never program authority.
 */
export class EditorPage {
  readonly host: HostRuntime;
  private readonly controllers = new Map<string, EditorController>();
  private readonly observations = new Map<string, EditorObservation>();
  private lastObservationSent = new Map<string, { at: number; observation: EditorObservation }>();
  constructor(private readonly adapters: EditorPageAdapters) {
    this.host = new HostRuntime({ send: m => adapters.send(m), now: adapters.now, create: (p, identity) => adapters.create(p, identity) });
  }
  /** Loader seam: set the mount hook on the element the page constructed, before the host calls load. */
  prepare(graphic: HTMLElement, identity: InstanceIdentity | undefined): void {
    if (!identity) return;
    const k = key(identity);
    (graphic as EditorMount)[EDITOR_HOOK] = {
      attachController: controller => { this.controllers.set(k, controller); },
      observe: observation => this.observed(identity, k, observation),
    };
  }
  receive(message: EditorDown, roundTripMs?: number): Promise<void> {
    if (message.type !== 'EditorCommand') return this.host.receive(message, roundTripMs);
    this.command(message.command);
    return Promise.resolve();
  }
  close(): void { this.host.close(); this.controllers.clear(); this.observations.clear(); }
  private command(command: EditorCommand): void {
    const identity = { instanceId: command.instanceId, generation: command.generation }; const k = key(identity);
    const base = { type: 'EditorCommandResult' as const, requestId: command.requestId, ...identity };
    const controller = this.controllers.get(k);
    if (!controller || !this.host.inspect(command.instanceId, command.generation)) {
      this.adapters.send({ ...base, statusCode: 404, statusMessage: 'Editor instance is not present', painted: false }); return;
    }
    try {
      switch (command.kind) {
        case 'seek': controller.seek(command.segmentId, command.timeMs); break;
        case 'play': controller.play(command.segmentId); break;
        case 'pause': controller.pause(); break;
        case 'loop': controller.loop(command.enabled); break;
        case 'setData': controller.setData(command.data); break;
        case 'setPresentation': controller.setPresentation({ hiddenElementIds: command.hiddenElementIds }); break;
      }
    } catch (cause) {
      // Reasons are the runtime's fixed validation strings: no data values, paths or stacks.
      const reason = cause instanceof Error ? cause.message : 'unexpected failure';
      console.warn(`Editor command ${command.kind} refused: ${reason}`);
      this.adapters.send({ ...base, statusCode: 422, statusMessage: `Editor ${command.kind} refused: ${reason}`, painted: false }); return;
    }
    const afterPaint = this.adapters.afterPaint ?? (typeof requestAnimationFrame === 'function' ? (cb: () => void) => { requestAnimationFrame(() => cb()); } : (cb: () => void) => { setTimeout(cb, 0); });
    afterPaint(() => {
      if (!this.controllers.has(k)) return;
      const observation = this.observations.get(k);
      this.adapters.send({ ...base, statusCode: 200, painted: true, ...(observation ? { observation } : {}) });
      if (observation) this.lastObservationSent.set(k, { at: this.adapters.now(), observation });
    });
  }
  private observed(identity: InstanceIdentity, k: string, observation: EditorObservation): void {
    this.observations.set(k, observation);
    const last = this.lastObservationSent.get(k); const at = this.adapters.now();
    const same = last && last.observation.segmentId === observation.segmentId && last.observation.timeMs === observation.timeMs
      && last.observation.paused === observation.paused && last.observation.loop === observation.loop;
    if (same || (last && !observation.paused && at - last.at < OBSERVATION_INTERVAL_MS)) return;
    this.lastObservationSent.set(k, { at, observation });
    this.adapters.send({ type: 'EditorObservation', ...identity, ...observation });
  }
}
