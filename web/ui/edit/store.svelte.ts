import type { Data, Document, FontRecord } from '../../shared/designed';
import type { CodedMetadata, DocumentResource, EditorEvent, EditorProblem, LibraryRow, MonitorFrame, PreviewCommand, PreviewIdentity, PreviewStatus } from '../../shared/editor-api';
import type { DocumentChange, DraftContext, EditorSelection, EditorService } from '../../shared/editor-ui';
import type { LibraryGraphic } from '../lib/types';
import { call } from '../lib/api';
import { store } from '../lib/store.svelte';
import { createEditorService } from './api';
import type { IssuesSource } from './transfer/model';
import { FrameGuard } from './preview-client';
import { DraftHistory } from './model/draft';
import type { RegisterSaveGuard, SaveGuard } from './composition';
import type {EditorScrubPoint} from './canvas/evaluation';
import { wordingNeeded as N } from '../wording/edit-canvas';

/** Shared Health presentation survives leaving Edit, but never controls playout. */
export const editorHealth = $state<{ status?: PreviewStatus }>({});
export class EditorWorkspace {
  draft = $state.raw<DraftContext>();
  selection = $state.raw<EditorSelection>({ elementIds: [] });
  rows = $state.raw<LibraryRow[]>([]);
  fonts = $state.raw<FontRecord[]>([]);
  data = $state.raw<Data>({});
  preview = $state.raw<PreviewStatus>();
  frame = $state.raw<MonitorFrame>();
  scrubPoint = $state.raw<EditorScrubPoint>();
  // UI-only origin travels atomically with the error; never serialized into the API.
  problem = $state.raw<EditorProblem & {issueSource?:IssuesSource}>();
  coded = $state.raw<{ row: Extract<LibraryRow,{kind:'coded'}>; metadata: CodedMetadata; detail: LibraryGraphic; editSequence: number; dirty: boolean }>();
  saving = $state(false);
  canUndo = $state(false); canRedo = $state(false);
  previewFailed = $state(false);
  private history?: DraftHistory;
  private saveGuards: { guard: SaveGuard; owner?:'fields'|'timeline' }[] = [];
  private guardVersion = 0;
  private activePanel?:'fields'|'timeline';
  private activeForeignVersion=0;
  private externalEditVersion=0;
  readonly registerSaveGuard: RegisterSaveGuard = guard => this.addSaveGuard(guard);
  registerPanelSaveGuard(owner:'fields'|'timeline',guard:SaveGuard):()=>void{return this.addSaveGuard(guard,owner);}
  private addSaveGuard(guard:SaveGuard,owner?:'fields'|'timeline'):()=>void {
    const entry = { guard,owner }; this.saveGuards.push(entry); this.guardVersion++;
    return () => { const index = this.saveGuards.indexOf(entry); if (index >= 0) { this.saveGuards.splice(index,1); this.guardVersion++; } };
  }
  private expectedRequestId?: string;
  private commandRunning = false;
  private commands: { command: PreviewCommand; ticket: number; done(): void }[] = [];
  private commandTicket = 0;
  private refreshTicket = 0;
  private visible = false; private version = 0; private selectionVersion = 0;
  private lease?: PreviewStatus;
  private frameAbort?: AbortController;
  private loadTimer?: ReturnType<typeof setTimeout>; private renewTimer?: ReturnType<typeof setInterval>;
  private loading = false; private loadWanted = false; private frameGuard = new FrameGuard();
  private floors = new Map<string, number>();
  constructor(readonly service: EditorService, private readonly epoch: () => number, private readonly decode: (f: MonitorFrame, signal: AbortSignal) => Promise<void> = async () => {}) {}
  private sync() { if (this.history) { this.draft = { document: this.history.document, documentRevision: this.history.revision, editSequence: this.history.editSequence, dirty: this.history.dirty }; this.canUndo = this.history.canUndo; this.canRedo = this.history.canRedo; } }
  async refresh(): Promise<void> {
    const ticket = ++this.refreshTicket, floor = this.floors.get('editorLibrary'), epoch = this.epoch();
    const [rows, fonts] = await Promise.all([this.service.libraryList({}), this.service.fontsList({})]);
    if (epoch !== this.epoch() || ticket !== this.refreshTicket) return;
    if (rows.ok && floor === this.floors.get('editorLibrary')) this.rows = rows.value;
    else if (!rows.ok) this.problem = rows.error;
    if (fonts.ok) this.fonts = fonts.value;
  }
  async select(selection: EditorSelection): Promise<void> {
    if (selection.documentId === this.selection.documentId && selection.libraryGraphicId === this.selection.libraryGraphicId) { if(selection.segmentId!==this.selection.segmentId)this.scrubPoint=undefined; this.selection = selection; return; }
    if (this.draft?.dirty || this.coded?.dirty) { this.problem = {type:'about:blank',status:409,title:N.unsavedSelection}; return; }
    const version = ++this.selectionVersion, epoch = this.epoch();
    this.stopPreview(); this.selection = selection; this.problem = undefined; this.draft = undefined; this.coded = undefined; this.history = undefined; this.canUndo = this.canRedo = false;
    if (selection.documentId) {
      const result = await this.service.documentGet({params:{id:selection.documentId}});
      if (epoch !== this.epoch() || version !== this.selectionVersion) return;
      if (!result.ok) { this.problem = result.error; return; }
      this.openDocument(result.value); if (this.visible) void this.startPreview();
    } else if (selection.libraryGraphicId) {
      const row = this.rows.find(r => r.id === selection.libraryGraphicId);
      if (row?.kind !== 'coded') return;
      try {
        const { body:detail } = await call<LibraryGraphic>('libraryGraphic',{params:{graphicId:row.id}});
        if (epoch !== this.epoch() || version !== this.selectionVersion) return;
        this.coded = {row,detail,metadata:{name:row.name,defaults:detail.manifest.schema ? Object.fromEntries(Object.entries((detail.manifest.schema.properties ?? {}) as Record<string,{default?:unknown}>).filter(([,p]) => p.default !== undefined).map(([k,p])=>[k,p.default])) : {}},editSequence:0,dirty:false};
        if (this.visible) void this.startPreview();
      } catch { this.problem = {type:'about:blank',status:0,title:N.requestFailed}; }
    }
  }
  private openDocument(resource: DocumentResource) {
    this.scrubPoint=undefined;
    this.history = new DraftHistory(resource.document,resource.revision); this.sync();
    this.data = Object.fromEntries(resource.document.fields.map(f=>[f.id,structuredClone(f.default)]));
  }
  change(next: Document, transaction: DocumentChange,owner?:'fields'|'timeline'): void {
    if (!this.history) return;
    if(this.saving&&owner===this.activePanel&&owner&&this.externalEditVersion!==this.activeForeignVersion)return;
    // Show variables/links stay in the show. U2 composes link-impact checks through
    // the local Save-guard seam, never by putting show data in this document.
    try { const before=this.history.editSequence;this.history.change(next,transaction);if(before!==this.history.editSequence&&(!owner||owner!==this.activePanel))this.externalEditVersion++;this.sync(); this.scheduleLoad(); }
    catch { this.problem = {type:'about:blank',status:422,title:N.invalidValue}; }
  }
  undo(): void { if (this.history?.undo()) { this.externalEditVersion++;this.sync(); this.scheduleLoad(); } }
  redo(): void { if (this.history?.redo()) { this.externalEditVersion++;this.sync(); this.scheduleLoad(); } }
  setScrubPoint(point:EditorScrubPoint):void {
    const draft=this.draft,segment=draft?.document.segments.find(s=>s.id===point.segmentId);
    if(!draft||point.documentId!==draft.document.id||point.documentRevision!==draft.documentRevision||point.editSequence!==draft.editSequence||!segment||!Number.isFinite(point.timeMs)||point.timeMs<0||point.timeMs>segment.durationMs)return;
    this.scrubPoint={documentId:point.documentId,documentRevision:point.documentRevision,editSequence:point.editSequence,segmentId:point.segmentId,timeMs:point.timeMs};this.selection={...this.selection,segmentId:point.segmentId};
  }
  changeCoded(metadata: CodedMetadata): void { if (this.coded) { this.externalEditVersion++;this.coded = {...this.coded,metadata,dirty:true,editSequence:this.coded.editSequence+1}; this.scheduleLoad(); } }
  async save(): Promise<void> {
    if (this.saving) return;
    const sourceDraft = this.draft, sourceCoded = this.coded, history = this.history, epoch = this.epoch(), selection = this.selectionVersion;
    const guards = [...this.saveGuards], guardVersion = this.guardVersion;
    this.saving = true; this.problem = undefined;
    try {
      let approvedDraft = this.draft, approvedCoded = this.coded,approvedFields=JSON.stringify(this.draft?.document.fields),onlyPanels=true;
      for (const [index,entry] of guards.entries()) {
        const foreign=this.externalEditVersion;this.activePanel=entry.owner;this.activeForeignVersion=foreign;
        try{
          const permission=entry.guard(),candidateDraft=this.draft,candidateCoded=this.coded;
          if(await permission!==true)return;
          const changed=approvedDraft?.editSequence!==this.draft?.editSequence||approvedCoded?.editSequence!==this.coded?.editSequence;
          if(entry.owner){
            // Canonical panel guards may flush their nested editors after tick.
            // Permit only their tagged writes; Timeline may not invalidate W6's fields.
            if(foreign!==this.externalEditVersion||index>0&&changed&&(!onlyPanels||entry.owner!=='timeline'||approvedFields!==JSON.stringify(this.draft?.document.fields)))return;
          }else if(index>0&&changed||candidateDraft?.editSequence!==this.draft?.editSequence||candidateCoded?.editSequence!==this.coded?.editSequence)return;
          if(epoch!==this.epoch()||selection!==this.selectionVersion||history!==this.history||guardVersion!==this.guardVersion||sourceDraft?.document.id!==this.draft?.document.id||sourceCoded?.row.id!==this.coded?.row.id)return;
          approvedDraft=this.draft;approvedCoded=this.coded;approvedFields=JSON.stringify(this.draft?.document.fields);onlyPanels&&=entry.owner!==undefined;
        }finally{this.activePanel=undefined;}
      }
      const draft = this.draft, coded = this.coded;
      if (draft) {
        const result = await this.service.documentSave({params:{id:draft.document.id},headers:{'If-Match':`"${draft.documentRevision}"`},body:draft.document});
        if (epoch !== this.epoch() || selection !== this.selectionVersion || history !== this.history) return;
        if (!result.ok) { this.problem={...result.error,issueSource:'save'}; return; }
        history!.markSaved(draft.document,result.value.revision); this.sync();
      } else if (coded) {
        const result=await this.service.codedMetadataSave({params:{id:coded.row.id},headers:{'If-Match':`"${coded.row.revision}"`},body:coded.metadata});
        if (epoch !== this.epoch() || selection !== this.selectionVersion) return;
        if (!result.ok) {this.problem={...result.error,issueSource:'save'};return;}
        if (this.coded) this.coded={...this.coded,row:result.value as typeof coded.row,dirty:this.coded.editSequence !== coded.editSequence};
      }
      this.stopPreview(); if(this.visible) void this.startPreview(); await this.refresh();
    } catch { this.problem = {type:'about:blank',status:0,title:N.requestFailed}; }
    finally { this.saving=false; }
  }
  setVisible(visible: boolean): void {
    if (this.visible === visible) return; this.visible=visible;
    if (visible) void this.startPreview(); else this.stopPreview();
  }
  retireEpoch(): void { this.stopPreview(); this.selectionVersion++; this.floors.clear(); this.problem = {type:'about:blank',status:409,title:N.conflict}; }
  private snapshot() {
    if(this.draft)return {revision:this.draft.documentRevision,sequence:this.draft.editSequence,raster:this.draft.document.raster};
    const format=store.settings.document?.channels[0]?.format;
    if(this.coded && format)return {revision:this.coded.row.revision,sequence:this.coded.editSequence,raster:{width:format.width,height:format.height,frameRate:{numerator:format.rateNum,denominator:format.rateDen}}};
  }
  private identity(): PreviewIdentity | undefined {
    const s=this.snapshot(); return this.lease && s ? {leaseId:this.lease.leaseId,documentRevision:s.revision,editSequence:s.sequence,requestId:crypto.randomUUID()} : undefined;
  }
  async startPreview(): Promise<void> {
    const snapshot=this.snapshot(); if (!this.visible || !snapshot || this.lease || this.loading) return;
    const version=++this.version, epoch=this.epoch(); this.loading=true; this.previewFailed=false;
    try {
      const base={documentRevision:snapshot.revision,editSequence:snapshot.sequence,requestId:crypto.randomUUID(),raster:snapshot.raster};
      const body=this.draft ? {...base,sourceKind:'designed' as const,documentId:this.draft.document.id} : {...base,sourceKind:'coded' as const,graphicId:this.coded!.row.id,graphicVersion:this.coded!.detail.current};
      const result=await this.service.previewStart({body});
      if (version!==this.version || epoch!==this.epoch() || !this.visible) { if(result.ok) await this.release(result.value); return; }
      if(!result.ok) { this.fail(result.error); return; }
      this.lease=result.value; this.preview=result.value; editorHealth.status=result.value;
      this.frameAbort=new AbortController(); void this.consume(result.value.leaseId,this.frameAbort,version,epoch);
      this.renewTimer=setInterval(()=>void this.renew(),2000); this.loadWanted=true;
    } finally {
      this.loading=false;
      if (this.visible && !this.previewFailed && !this.lease && version!==this.version) void this.startPreview();
      else if(this.loadWanted && this.visible && this.lease) void this.load();
    }
  }
  private invalidatePicture(): void {
    this.frame=undefined; this.expectedRequestId=undefined; this.frameGuard.invalidate();
  }
  private scheduleLoad(): void {
    this.invalidatePicture(); this.preview=undefined; this.loadWanted=true; this.commandTicket++;
    for (const queued of this.commands.splice(0)) queued.done();
    if(this.loadTimer) clearTimeout(this.loadTimer);
    if(this.visible) this.loadTimer=setTimeout(()=>{this.loadTimer=undefined;void this.load();},100);
  }
  private async load(): Promise<void> {
    if(!this.visible || this.loading || this.commandRunning || !this.loadWanted) return;
    if(!this.lease) {await this.startPreview();return;}
    const identity=this.identity(); if(!identity) return;
    this.expectedRequestId=identity.requestId;
    const version=this.version, epoch=this.epoch(); this.loadWanted=false;this.loading=true;
    const draft=this.draft,coded=this.coded;
    try {
      const result=draft ? await this.service.previewLoad({params:{leaseId:identity.leaseId},body:{...identity,kind:'load',document:draft.document}}) : await this.service.previewLoadCoded({params:{leaseId:identity.leaseId},body:{...identity,kind:'loadCoded',graphicId:coded!.row.id,graphicVersion:coded!.detail.current,metadata:coded!.metadata}});
      if(version!==this.version || epoch!==this.epoch() || this.snapshot()?.sequence!==identity.editSequence) return;
      if(!result.ok) this.fail(result.error); else this.acceptStatus(result.value);
    } finally {
      this.loading=false;
      if(this.loadWanted && this.visible && this.lease) void this.load();
      else if(this.visible && !this.lease && !this.previewFailed) void this.startPreview();
    }
  }
  private acceptStatus(status: PreviewStatus): void {
    if(status.requestId!==this.expectedRequestId || status.leaseId!==this.lease?.leaseId || status.documentRevision!==this.snapshot()?.revision || status.editSequence!==this.snapshot()?.sequence) return;
    this.lease=status;this.preview=status;editorHealth.status=status;
    if(status.state==='failed') {this.fail({type:'about:blank',status:503,title:N.requestFailed,issues:status.issues});return;}
    const s=this.snapshot(); if(status.state==='running' && s) this.frameGuard.expect({...status,raster:s.raster,frameSeq:0,segmentId:status.segmentId??'in',timeMs:status.timeMs},this.epoch());
  }
  private fail(problem: EditorProblem): void {
    this.problem={...problem,issueSource:'preview'}; const lease=this.lease; this.stopPreview(); this.previewFailed=true;
    if(lease) {this.preview={...lease,state:'failed',issues:problem.issues??[]};editorHealth.status=this.preview;}
  }
  private async consume(leaseId:string,abort:AbortController,version:number,epoch:number): Promise<void> {
    const result=await this.service.previewFrames({params:{leaseId},signal:abort.signal});
    if(!result.ok) {if(!abort.signal.aborted) this.fail(result.error);return;}
    try {
      for await(const frame of result.value) {
        if(abort.signal.aborted || version!==this.version || epoch!==this.epoch()) break;
        if(!this.frameGuard.accept(frame,epoch)) continue;
        await this.decode(frame,abort.signal);
        if(!abort.signal.aborted && version===this.version && this.frameGuard.matches(frame,this.epoch())) this.frame=frame;
      }
    } catch {if(!abort.signal.aborted) this.fail({type:'about:blank',status:0,title:N.requestFailed});}
  }
  private async renew() {
    if(!this.visible || !this.lease) return;
    const lease=this.lease,version=this.version; const result=await this.service.previewRenew({params:{leaseId:lease.leaseId},body:{...lease,kind:'renew',requestId:crypto.randomUUID()}});
    if(version===this.version && !result.ok) this.fail(result.error);
  }
  private async release(status:PreviewStatus) {await this.service.previewStop({params:{leaseId:status.leaseId},body:{...status,kind:'stop',requestId:crypto.randomUUID()}});}
  stopPreview(): void {
    this.version++; this.commandTicket++; this.expectedRequestId=undefined;
    for(const queued of this.commands.splice(0)) queued.done();
    this.frameAbort?.abort();this.frameAbort=undefined;
    if(this.loadTimer) clearTimeout(this.loadTimer); if(this.renewTimer) clearInterval(this.renewTimer); this.loadTimer=this.renewTimer=undefined;
    const lease=this.lease;this.lease=undefined;this.preview=undefined;this.frame=undefined;this.frameGuard.clear();this.loadWanted=false;
    if(lease) {editorHealth.status={...lease,state:'stopped'};void this.release(lease);}
  }
  async command(command:PreviewCommand):Promise<void> {
    const s=this.snapshot(), lease=this.lease;
    if(!this.visible || this.loading || !s || !lease || command.leaseId!==lease.leaseId || command.documentRevision!==s.revision || command.editSequence!==s.sequence || ('draftHash' in command && command.draftHash!==lease.draftHash)) return;
    if(command.kind==='stop') {this.stopPreview();return;}
    if(command.kind==='renew') {await this.renew();return;}
    if(command.kind==='load' || command.kind==='loadCoded' || command.kind==='capture' || command.kind==='captureCurrent') {
      // Capture returns a resource, not PreviewStatus. Panels use the typed service response;
      // never pretend this void callback can deliver a thumbnail/capture result.
      this.problem={type:'about:blank',status:409,title:N.requestFailed};return;
    }
    if(lease.sourceKind==='coded' && command.kind!=='playCoded') return;
    if(lease.sourceKind==='designed' && command.kind==='playCoded') return;
    if(command.kind==='seek'&&this.draft)this.setScrubPoint({documentId:this.draft.document.id,...command});
    if(this.commands.length>=16) {this.problem={type:'about:blank',status:409,title:N.requestFailed};return;}
    const ticket=++this.commandTicket;this.invalidatePicture();this.expectedRequestId=command.requestId;
    const last=this.commands.at(-1);
    if(command.kind==='seek' && last?.command.kind==='seek') {this.commands.pop()!.done();}
    return new Promise<void>(done=>{this.commands.push({command,ticket,done});void this.drainCommands();});
  }
  private async drainCommands():Promise<void> {
    if(this.commandRunning)return;this.commandRunning=true;
    try {
      for(let queued=this.commands.shift();queued;queued=this.commands.shift()) {
        const {command,ticket,done}=queued,epoch=this.epoch(),version=this.version;
        const params={leaseId:command.leaseId};
        try {
          const result=await (command.kind==='seek'?this.service.previewSeek({params,body:command}):command.kind==='play'?this.service.previewPlay({params,body:command}):command.kind==='pause'?this.service.previewPause({params,body:command}):command.kind==='loop'?this.service.previewLoop({params,body:command}):command.kind==='setData'?this.service.previewSetData({params,body:command}):command.kind==='playCoded'?this.service.previewPlayCoded({params,body:command}):Promise.resolve(undefined));
          if(!result || epoch!==this.epoch() || version!==this.version || ticket!==this.commandTicket) continue;
          if(result.ok)this.acceptStatus(result.value);else this.fail(result.error);
        } catch {if(epoch===this.epoch() && version===this.version)this.fail({type:'about:blank',status:0,title:N.requestFailed});}
        finally {done();}
      }
    } finally {this.commandRunning=false;if(this.loadWanted && this.visible)void this.load();}
  }
  previewData(next:Data):void {this.data=structuredClone(next);if(this.preview?.state==='running') void this.command({...this.preview,requestId:crypto.randomUUID(),kind:'setData',data:next});}
  event(event:EditorEvent):void {
    const key=event.kind, floor=this.floors.get(key)??-1;if(event.rev<=floor)return;this.floors.set(key,event.rev);
    if(event.kind==='editorLibrary')this.rows=event.payload.rows;
    if(event.kind==='editorDocument' && event.payload.id===this.draft?.document.id && event.payload.revision>this.draft.documentRevision) this.problem={type:'about:blank',status:409,title:N.conflict};
    if(event.kind==='editorPreview' && event.payload.leaseId===this.lease?.leaseId && event.payload.requestId===this.expectedRequestId && event.payload.editSequence===this.snapshot()?.sequence) this.acceptStatus(event.payload);
  }
}
export const workspace = new EditorWorkspace(createEditorService(),()=>store.generation,async(frame,signal)=>{
  const image=new Image(); image.src=frame.frameUrl;
  await new Promise<void>((resolve,reject)=>{
    const cleanup=()=>{clearTimeout(timer);signal.removeEventListener('abort',abort);image.onload=image.onerror=null;image.src='';};
    const done=(ok:boolean)=>{cleanup();if(ok)resolve();else reject(new Error('Editor picture decode failed'));};
    const abort=()=>done(false),timer=setTimeout(()=>done(false),3000);
    image.onload=()=>done(true);image.onerror=()=>done(false);signal.addEventListener('abort',abort,{once:true});if(signal.aborted)abort();
  });
});
