<script lang="ts">
  import { onMount, setContext, untrack } from 'svelte';
  import type { CodedPaneProps, EditorSelection } from '../../shared/editor-ui';
  import type { ExportState } from '../../shared/editor-api';
  import type { Element, FontRecord } from '../../shared/designed';
  import { subscribeEditorEvents } from '../lib/events';
  import { store } from '../lib/store.svelte';
  import { workspace, type EditorWorkspace } from './store.svelte';
  import { addElement, changeProperty } from './model/draft';
  import type { ReferenceResources } from './model/reference';
  import {referenceResources as serviceReferenceResources} from './model/reference';
  import { SAVE_GUARD_CONTEXT, type Panels, type RegisterSaveGuard } from './composition';
  import { validateReference, referenceMetadata, imageReference } from './model/media';
  import type { Zoom } from './canvas/geometry';
  import type {EvaluateTransforms} from './canvas/evaluation';
  import {editorPanels as integratedPanels} from './panels';
  import type {LinkImpactService} from './fields/links';
  import {linkImpactTransport} from './model/link-transport';
  import { editWords as W, wordingNeeded as N } from '../wording/edit-canvas';
  import Canvas from './Canvas.svelte';
  import Elements from './Elements.svelte';
  import Properties from './Properties.svelte';
  import FontImportDialog from './FontImportDialog.svelte';
  import {editorFlag} from './canvas/geometry';
  import Toolbar from './Toolbar.svelte';

  let { editor = workspace, referenceResources, components, evaluateTransforms, linkService }: { editor?: EditorWorkspace; referenceResources?: ReferenceResources; components?: Panels; evaluateTransforms?:EvaluateTransforms; linkService?:LinkImpactService } = $props();
  const registerSaveGuard: RegisterSaveGuard = guard => editor.registerPanelSaveGuard('fields',guard);
  const registerTimelineGuard:RegisterSaveGuard=guard=>editor.registerPanelSaveGuard('timeline',guard);
  const registerCodedGuard:RegisterSaveGuard=guard=>editor.registerSaveGuard(guard);
  setContext(SAVE_GUARD_CONTEXT,registerSaveGuard);
  let fieldsPending = $state(false),timelinePending=$state(false),codedPending=$state(false);
  const exportContext = $derived(editor.draft ? {dirty:editor.draft.dirty||fieldsPending||timelinePending,revision:editor.draft.documentRevision} : editor.coded ? {dirty:editor.coded.dirty||codedPending,revision:editor.coded.row.revision} : undefined);
  const format=$derived(store.settings.document?.channels[0]?.format);
  const libraryRaster=$derived(format?{width:format.width,height:format.height,frameRate:{numerator:format.rateNum,denominator:format.rateDen}}:editor.draft?.document.raster);
  const resources=$derived(referenceResources??serviceReferenceResources(editor.service));
  let referenceMissing=$state(false);
  let referenceAbort = new AbortController(), referenceIdentity: string | undefined;
  let mounted = false;
  function clearReference() { referenceAbort.abort(); referenceAbort = new AbortController(); if(referenceUrl)URL.revokeObjectURL(referenceUrl); referenceUrl=undefined; referenceIdentity=undefined;referenceMissing=false; }
  $effect(()=>{
    const id=editor.draft?.document.id, hash=editor.draft?.document.editor?.referenceImage?.hash, epoch=store.generation;
    untrack(()=>{if(`${id}:${hash}:${epoch}`!==referenceIdentity){clearReference();if(id && hash && resources)void restoreReference(id,hash,epoch);}});
  });
  const panels=$derived(components??integratedPanels);
  let safe = $state(true), grid = $state(false), reference = $state(true), zoom = $state<Zoom>('fit');
  const effectiveLinks=$derived(linkService??(panels.createLinkImpactService??integratedPanels.createLinkImpactService)(linkImpactTransport));
  let referenceUrl = $state<string>(), exportState = $state.raw<ExportState>();
  let epoch = store.generation;
  let imagePicker: HTMLInputElement, imageTarget: { id:string; epoch:number } | undefined;
  let imageTicket=0;
  function error(title:string){editor.problem={type:'about:blank',status:0,title};}
  $effect(()=>{const next=store.generation;if(next!==epoch){epoch=next;untrack(()=>{editor.retireEpoch();void editor.refresh();});}});
  onMount(()=>{
    mounted=true;

    const unsubscribe=subscribeEditorEvents(event=>editor.event(event));
    void editor.refresh().then(()=>{if(mounted)fontsReady=true;});
    const visible=()=>editor.setVisible(document.visibilityState!=='hidden');visible();
    const hide=()=>editor.setVisible(false);document.addEventListener('visibilitychange',visible);window.addEventListener('pagehide',hide);
    return()=>{mounted=false;clearReference();unsubscribe();editor.setVisible(false);document.removeEventListener('visibilitychange',visible);window.removeEventListener('pagehide',hide);};
  });
  function select(selection:EditorSelection){void editor.select(selection);}
  let fontsReady=$state(false);
  type FontTarget={documentId?:string;epoch:number;kind?:'text'|'clock';elementId?:string};
  let fontTarget=$state<FontTarget>(),fontRefusal=$state<FontTarget>();
  function openFont(target:Partial<FontTarget>={}){fontTarget={epoch:store.generation,...target};}
  function closeFont(){fontTarget=undefined;fontRefusal=undefined;}
  $effect(()=>{const id=editor.draft?.document.id,epoch=store.generation;untrack(()=>{if(fontTarget&&(fontTarget.epoch!==epoch||fontTarget.documentId&&fontTarget.documentId!==id))closeFont();if(fontRefusal&&(fontRefusal.epoch!==epoch||fontRefusal.documentId!==id))fontRefusal=undefined;});});
  function importedFont(font:FontRecord){
    const target=fontTarget;if(!target||target.epoch!==store.generation)return;
    editor.fonts=[...editor.fonts.filter(f=>f.hash!==font.hash),font];closeFont();
    if(target.documentId!==editor.draft?.document.id)return;
    if(target.kind){void add(target.kind,font);return;}
    if(target.elementId){
      const doc=editor.draft?.document,element=doc?.elements.find(e=>e.id===target.elementId);
      if(!doc||!element||!('style'in element.properties)||editorFlag(doc,element.id,'locked'))return;
      const next=structuredClone(doc),el=next.elements.find(e=>e.id===target.elementId)!;
      if('style'in el.properties)el.properties.style.font={hash:font.hash,family:font.family};
      next.fonts=[...next.fonts.filter(f=>f.hash!==font.hash),font];editor.change(next,{transactionId:crypto.randomUUID()});
    }
  }
  async function add(kind:Element['kind'],imported?:FontRecord){
    let doc=editor.draft?.document;if(!doc)return;
    fontRefusal=undefined;
    if(kind==='image'){imageTarget={id:doc.id,epoch:store.generation};imagePicker.click();return;}
    if(kind==='text'||kind==='clock'){
      const font=imported??doc.fonts.find(f=>f.embedding.verdict==='allowed')??editor.fonts.find(f=>f.embedding.verdict==='allowed');
      if(!font){editor.problem=undefined;fontRefusal={documentId:doc.id,epoch:store.generation,kind};return;}
      // addElement uses the first allowed document font; F2 must use this import instead.
      doc={...doc,fonts:[font,...doc.fonts.filter(f=>f.hash!==font.hash)]};
    }
    try{const id=crypto.randomUUID(),next=addElement(doc,kind,id);editor.change(next,{transactionId:id});editor.selection={...editor.selection,elementIds:[id]};}catch{error(N.invalidValue);}
  }
  async function image(file:File,id?:string){
    const target=editor.draft?.document.id,epoch=store.generation,ticket=++imageTicket;if(!target)return;
    try{if(validateReference(file)!=='image')throw new Error();}catch{error(N.unsupportedImage);return;}
    const result=await editor.service.assetUpload({body:{file}});if(!mounted || ticket!==imageTicket || epoch!==store.generation||target!==editor.draft?.document.id)return;
    if(!result.ok){editor.problem=result.error;return;}
    try{
      let doc={...editor.draft.document,assets:{...editor.draft.document.assets,[result.value.hash]:result.value.asset}};
      if(id)doc=changeProperty(doc,id,'assetHash',result.value.hash);
      else {id=crypto.randomUUID();doc=addElement(doc,'image',id);doc=changeProperty(doc,id,'assetHash',result.value.hash);}
      editor.change(doc,{transactionId:crypto.randomUUID()});editor.selection={...editor.selection,elementIds:[id]};
    }catch{error(N.invalidValue);}
  }
  async function ref(blob:Blob,width:number,height:number){
    const id=editor.draft?.document.id,epoch=store.generation;if(!id || !resources){error(N.referenceUnavailable);return;}
    if(blob.type!=='image/png'||blob.size<=0||blob.size>16*1024*1024){error(N.unsupportedImage);return;}
    clearReference();const signal=referenceAbort.signal;
    const result=await resources.upload(blob,signal);
    if(signal.aborted || !mounted || epoch!==store.generation || id!==editor.draft?.document.id)return;
    if(!result.ok){editor.problem=result.error;return;}
    if(result.value.asset.mediaType!=='image/png' || result.value.asset.extension!=='png'){error(N.unsupportedImage);return;}
    const doc=structuredClone(editor.draft.document);doc.editor??={elements:{}};doc.editor.referenceImage=referenceMetadata(result.value.hash,width,height);
    referenceIdentity=`${id}:${result.value.hash}:${epoch}`;
    editor.change(doc,{transactionId:crypto.randomUUID()});referenceUrl=URL.createObjectURL(blob);reference=true;
  }
  async function restoreReference(id:string,hash:string,epoch:number){
    if(!resources)return;
    const signal=referenceAbort.signal;referenceIdentity=`${id}:${hash}:${epoch}`;
    try {
      const result=await resources.download(hash,signal);
      if(signal.aborted || !mounted || epoch!==store.generation || id!==editor.draft?.document.id)return;
      if(!result.ok){if(result.error.status===404)referenceMissing=true;else editor.problem=result.error;return;}
      // Decode/bound a resource before exposing its local object URL. No remote img URL.
      const decoded=await imageReference(new File([result.value],'reference.png',{type:'image/png'}),signal);
      if(!signal.aborted && mounted && epoch===store.generation && id===editor.draft?.document.id)referenceUrl=URL.createObjectURL(decoded.blob);
    } catch {if(!signal.aborted && mounted)error(N.unsupportedImage);}
  }
  async function exportGraphic(){
    const draft=editor.draft,coded=editor.coded,epoch=store.generation;
    if(draft?.dirty||coded?.dirty||fieldsPending||timelinePending||codedPending||draft?.documentRevision===0){error(N.unsavedSelection);return;}
    const requestId=crypto.randomUUID();
    const result=draft?await editor.service.exportPrepare({params:{id:draft.document.id},headers:{'If-Match':`"${draft.documentRevision}"`},body:{documentRevision:draft.documentRevision,requestId,allowFontFallback:false}}):coded?await editor.service.codedExportPrepare({params:{id:coded.row.id},headers:{'If-Match':`"${coded.row.revision}"`},body:{graphicRevision:coded.row.revision,requestId,allowFontFallback:false}}):undefined;
    if(epoch!==store.generation||!result)return;if(result.ok)exportState=result.value;else editor.problem=result.error;
  }
</script>
<div class="edit" data-testid="edit-workspace">
  <input hidden bind:this={imagePicker} data-testid="add-image-file" type="file" accept="image/png,image/jpeg,image/webp" onchange={ev=>{const file=ev.currentTarget.files?.[0],target=imageTarget;imageTarget=undefined;ev.currentTarget.value='';if(file&&target&&target.id===editor.draft?.document.id&&target.epoch===store.generation)void image(file);}} />
  <aside class="left" class:hasGraphic={!!editor.draft}>
    <div class="library-pane">{#if panels?.LibraryPane}{@const Library=panels.LibraryPane}<Library rows={editor.rows} service={editor.service} selection={editor.selection} raster={libraryRaster} native={undefined} onSelectionChange={select} fonts={fontsReady?editor.fonts:undefined} onImportFont={()=>openFont()} />
    {:else}<section class="library"><h2>{W.LIBRARY}</h2>{#each editor.rows as row (row.id)}<button data-testid="library-{row.id}" onclick={()=>select({libraryGraphicId:row.id,...(row.kind==='designed'?{documentId:row.documentId}:{}),elementIds:[]})}>{row.name} · {row.kind==='designed'?W.DESIGNED:'Coded'}</button>{/each}</section>{/if}</div>
    {#if editor.draft}<div class="elements-pane"><Elements document={editor.draft.document} selectedIds={editor.selection.elementIds} onSelect={ids=>editor.selection={...editor.selection,elementIds:ids}} onDocumentChange={(doc,change)=>editor.change(doc,change)} onError={error} /></div>{/if}
  </aside>
  <section class="center">
    <header class="graphic-header"><select aria-label="Graphic" data-testid="editor-graphic" value={editor.selection.libraryGraphicId??''} onchange={ev=>{const row=editor.rows.find(r=>r.id===ev.currentTarget.value);if(row)select({libraryGraphicId:row.id,...(row.kind==='designed'?{documentId:row.documentId}:{}),elementIds:[]});}}><option value="">{editor.draft?.document.name??editor.coded?.metadata.name??N.noGraphic}</option>{#each editor.rows as row}<option value={row.id}>{row.name} · {row.kind==='designed'?W.DESIGNED:'Coded'}</option>{/each}</select><span class="spacer"></span><button data-testid="edit-save" disabled={editor.saving||(!editor.draft&&!editor.coded)} onclick={()=>editor.save()}>{W.SAVE}</button>{#if panels?.ImportExportDialogs}<button data-testid="edit-export" disabled={!editor.draft&&!editor.coded} onclick={exportGraphic}>{W.EXPORT}</button>{/if}</header>
    {#if fontRefusal}<p class="problem attention" role="alert" data-testid="editor-error"><span aria-hidden="true">▲</span> {N.fontRequired} <button data-testid="refusal-import-font" onclick={()=>openFont(fontRefusal)}>{N.importFont}</button></p>
    {:else if editor.problem && !(editor.previewFailed&&editor.problem.issueSource==='preview'&&!editor.problem.issues?.length)}<p class="problem" role="alert" data-testid="editor-error">{editor.problem.status===409?N.conflict:N.requestFailed}</p>{/if}
    {#if editor.draft}
      {#key editor.draft.document.id}<Toolbar {safe} {grid} {reference} {zoom} {referenceMissing} canUndo={editor.canUndo} canRedo={editor.canRedo} referenceAvailable={!!resources} onAdd={add} onSafe={value=>safe=value} onGrid={value=>grid=value} onZoom={value=>zoom=value} onReferenceToggle={value=>reference=value} onReference={ref} onUndo={()=>editor.undo()} onRedo={()=>editor.redo()} onError={error} />{/key}
      <Canvas document={editor.draft.document} selectedIds={editor.selection.elementIds} data={editor.data} scrubPoint={editor.scrubPoint??{segmentId:editor.selection.segmentId??editor.draft.document.segments[0]?.id??'',timeMs:0}} {evaluateTransforms} frame={editor.frame} preview={editor.preview} previewFailed={editor.previewFailed} {safe} {grid} {zoom} referenceUrl={reference?referenceUrl:undefined} onSelect={ids=>editor.selection={...editor.selection,elementIds:ids}} onDocumentChange={(doc,change)=>editor.change(doc,change)} onError={error} onRetry={()=>editor.startPreview()} />
    {:else if editor.coded}<p class="coded-banner">{W.CODED}</p><div class="coded-frame">{#if editor.frame}<img src={editor.frame.frameUrl} alt="Preview renderer" />{:else}<p>{editor.previewFailed||editor.preview?.state==='failed'?W.FAILED:W.STARTING}</p>{/if}</div>
    {:else}<div class="empty">{N.selectGraphic}</div>{/if}
  </section>
  <aside class="right" class:designed={!!editor.draft}>
    {#if editor.draft}<div class="properties-pane" data-testid="properties-region"><Properties document={editor.draft.document} elementId={editor.selection.elementIds[0]} fonts={editor.fonts} onDocumentChange={(doc,change)=>editor.change(doc,change)} onError={error} onImageFile={image} onImportFont={elementId=>openFont({documentId:editor.draft?.document.id,elementId})} /></div>
      {#if panels?.DataFieldsPane}{@const Fields=panels.DataFieldsPane}<div class="fields-pane" data-testid="fields-region"><Fields draft={editor.draft} service={editor.service} data={editor.data} preview={editor.preview} selection={editor.selection} linkService={effectiveLinks} {registerSaveGuard} onPendingChange={pending=>fieldsPending=pending} onSelectionChange={select} onDocumentChange={(doc,change)=>editor.change(doc,change,'fields')} onPreviewData={data=>editor.previewData(data)} onPreviewCommand={cmd=>void editor.command(cmd)} /></div>{/if}
    {:else if editor.coded&&panels?.CodedPane}{@const Coded=panels.CodedPane}<Coded graphic={editor.coded.row} metadata={editor.coded.metadata} detail={editor.coded.detail} service={editor.service} preview={editor.preview?.sourceKind==='coded'?editor.preview as CodedPaneProps['preview']:undefined} selection={editor.selection} registerSaveGuard={registerCodedGuard} onPendingChange={pending=>codedPending=pending} onSelectionChange={select} onCodedMetadataChange={metadata=>editor.changeCoded(metadata)} onPreviewCommand={cmd=>void editor.command(cmd)} />{/if}
  </aside>
  {#if editor.draft&&panels?.TimelinePane}{@const Timeline=panels.TimelinePane}<section class="timeline"><Timeline draft={editor.draft} service={editor.service} data={editor.data} preview={editor.preview} selection={editor.selection} registerSaveGuard={registerTimelineGuard} onPendingChange={pending=>timelinePending=pending} scrubPoint={editor.scrubPoint} onScrubPoint={point=>editor.setScrubPoint(point)} onSelectionChange={select} onDocumentChange={(doc,change)=>editor.change(doc,change,'timeline')} onPreviewData={data=>editor.previewData(data)} onPreviewCommand={cmd=>void editor.command(cmd)} /></section>{/if}
  {#if panels?.ImportExportDialogs}{@const Dialogs=panels.ImportExportDialogs}<div class="transfer-dialogs"><Dialogs service={editor.service} selection={editor.selection} onSelectionChange={select} {exportState} {exportContext} native={undefined} statusInDialog onSaveFirst={()=>void editor.save()} issues={editor.problem?.issues??[]} issueSource={editor.problem?.issueSource} onLibraryChange={rows=>{editor.rows=rows;void editor.refresh();}} /></div>{/if}
  {#if fontTarget}<FontImportDialog service={editor.service} onImported={importedFont} onClose={closeFont} />{/if}
</div>
<style>
  .edit {height:100%;min-height:0;display:grid;grid-template-columns:220px minmax(0,1fr) 280px;grid-template-rows:minmax(0,1fr) auto;background:var(--bg);} .left,.right {background:var(--surface-1);min-height:0;overflow:auto;} .left {border-right:1px solid var(--border);} .right {border-left:1px solid var(--border);} .center {display:flex;flex-direction:column;min-height:0;min-width:0;} .graphic-header {display:flex;align-items:center;gap:8px;padding:8px 16px;border-bottom:1px solid var(--border);} .graphic-header select {min-width:0;max-width:55%;} .spacer {flex:1;} .timeline {grid-column:1/-1;border-top:1px solid var(--border);max-height:230px;overflow:auto;} h2 {font-size:var(--size-label);letter-spacing:var(--tracking-label);} .library {padding:16px;} .library button {display:block;text-align:left;width:100%;height:auto;min-height:38px;margin-bottom:4px;overflow-wrap:anywhere;} .empty {display:grid;place-items:center;flex:1;color:var(--text-2);} .problem {margin:0;padding:8px 16px;color:var(--error);font-size:var(--size-small);} .coded-banner {margin:0;padding:12px 16px;background:var(--surface-3);color:var(--text-2);font-size:var(--size-small);} .coded-frame {margin:16px;background:#000;aspect-ratio:16/9;display:grid;place-items:center;color:var(--text-2);} .coded-frame img {width:100%;height:100%;object-fit:contain;}
  .edit {grid-template-columns:280px minmax(0,1fr) 300px;} .attention {color:var(--warn);} .right.designed {display:grid;grid-template-rows:minmax(140px,1fr) minmax(250px,1fr);overflow:hidden;} .properties-pane,.fields-pane {min-height:0;overflow:auto;} .fields-pane {border-top:1px solid var(--border);}
  .left {display:flex;flex-direction:column;overflow:hidden;} .library-pane {flex:0 0 310px;min-height:310px;overflow:auto;} .elements-pane {flex:1;min-height:0;overflow:auto;}
  .transfer-dialogs {display:contents;} .transfer-dialogs :global(.transfer-buttons) {display:none;}
  .left:not(.hasGraphic) .library-pane {flex:1;min-height:0;}
  @media(max-width:1300px){.edit {grid-template-columns:220px minmax(0,1fr) 280px;} .graphic-header {padding:8px;}}
</style>
