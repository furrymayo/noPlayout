<script module lang="ts">
  // Per-service session memory survives switching away from Edit without persistent consent.
  const disclosure = new WeakMap<object,boolean>();
</script>
<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { LibraryProps } from './interfaces';
  import type { LibraryRow } from '../../../shared/editor-api';
  import type { Document } from '../../../shared/designed';
  import { copyJson } from '../../lib/clone';
  import { panels as W } from '../../wording/edit-panels';
  import {wordingNeeded as N} from '../../wording/edit-canvas';
  import { freshId } from '../fields/model';
  import { Operation } from '../library/operation';
  import { safeThumbnail } from '../transfer/model';
  import { createNativeEditorService, nativeErrorMessage } from '../transfer/native';
  import ImportExportDialogs from './ImportExportDialogs.svelte';
  import Modal from '../transfer/Modal.svelte';
  import ErrorGlyph from '../ErrorGlyph.svelte';
  let { rows, selection, service, onSelectionChange, native = createNativeEditorService(), fonts, onImportFont, raster = {width:1920,height:1080,frameRate:{numerator:60000,denominator:1001}} }: LibraryProps = $props();
  let fontsOpen=$state(false),fontsInitialized=false;
  $effect(()=>{if(fonts!==undefined&&!fontsInitialized){fontsInitialized=true;fontsOpen=disclosure.get(service)??fonts.length===0;}});
  function fontToggle(ev:Event){if(!fontsInitialized)return;fontsOpen=(ev.currentTarget as HTMLDetailsElement).open;disclosure.set(service,fontsOpen);}
  let visible=$state<LibraryRow[]>([]), action=$state<'new'|'rename'|'duplicate'|'delete'>(), target=$state<LibraryRow>(), name=$state(''), busy=$state(false), error=$state('');
  const operation=new Operation();let generation=0;
  let revealError=$state('');
  $effect(()=>{visible=rows;});onDestroy(()=>{generation++;operation.cancel();});
  function choose(row:LibraryRow){onSelectionChange({libraryGraphicId:row.id,...(row.kind==='designed'?{documentId:row.documentId}:{}),elementIds:[]});}
  function open(kind:typeof action,row?:LibraryRow){generation++;operation.cancel();busy=false;action=kind;target=row;name=kind==='duplicate'&&row?W.duplicateName(row.name):row?.name??W.newGraphic;error='';}
  function close(){generation++;operation.cancel();busy=false;action=undefined;error='';}
  async function reveal(row:LibraryRow){if(!native?.available||busy)return;busy=true;revealError='';const version=++generation;try{const result=await operation.run(signal=>service.libraryLocation({params:{id:row.id},signal}));if(!result.ok){revealError=W.nativeRevealMissing;return;}const shown=await operation.run(signal=>native!.reveal({resourceId:result.value.resourceId},signal));if(!shown.ok&&generation===version)revealError=nativeErrorMessage(shown.error.nativeCode,W.nativeRevealFailed);}catch{if(generation===version)revealError=W.nativeRevealFailed;}finally{if(generation===version)busy=false;}}
  async function confirm(){
    if(busy||!action||(action!=='delete'&&(!name.trim()||name.length>256)))return;
    busy=true;error='';const work=action,row=target,requestedName=name.trim(),version=++generation;
    try{
      if(work==='new'){
        const document:Document={formatVersion:1,id:freshId('graphic'),name:requestedName,raster:copyJson(raster),elements:[],fields:[],segments:[{id:freshId('in'),kind:'in',durationMs:1000,tracks:[]},{id:freshId('out'),kind:'out',durationMs:1000,tracks:[]}],updateTransitions:[],actions:[],assets:{},fonts:[]};
        const result=await operation.run(signal=>service.documentCreate({body:{document},signal}));if(version!==generation)return;if(!result.ok)throw new Error();onSelectionChange({documentId:result.value.id,elementIds:[]});
      }else if(row){
        const input={params:{id:row.id},headers:{'If-Match':`"${row.revision}"`}};
        if(work==='delete'){
          const result=await operation.run(signal=>service.libraryDelete({...input,signal}));if(version!==generation)return;if(!result.ok)throw new Error();visible=visible.filter(r=>r.id!==row.id);if(selection.libraryGraphicId===row.id)onSelectionChange({elementIds:[]});
        }else{
          const result=await operation.run(signal=>service[work==='rename'?'libraryRename':'libraryDuplicate']({...input,body:{name:requestedName},signal}));if(version!==generation)return;if(!result.ok)throw new Error();
          if((visible.find(r=>r.id===result.value.id)?.revision??-1)<=result.value.revision)visible=[...visible.filter(r=>r.id!==result.value.id),result.value];choose(result.value);
        }
      }
      action=undefined;
    }catch{if(version===generation)error=W.failed;}finally{if(version===generation)busy=false;}
  }
</script>
{#if revealError}<Modal title={W.nativeRevealTitle} testId="u2-native-reveal-error" onClose={()=>revealError=''}><p role="alert"><ErrorGlyph />{revealError}</p><div class="row"><button class="primary" data-dialog-cancel onclick={()=>revealError=''}>{W.close}</button></div></Modal>{/if}
<section class="library" aria-label={W.library} data-testid="u2-library">
  <header><h2>{W.library}</h2><ImportExportDialogs libraryHeader {service} {selection} {onSelectionChange} issues={[]} onLibraryChange={next=>visible=next} /><button data-testid="u2-library-new" disabled={busy} onclick={()=>open('new')}>{W.newShort}</button></header>

  <ul class="graphics">{#each visible as row(row.id)}<li class:selected={selection.libraryGraphicId===row.id}>
    <button class="graphic" data-testid={`u2-library-select-${row.id}`} onclick={()=>choose(row)}>
      {#if safeThumbnail(row.thumbnailUrl)}<img src={safeThumbnail(row.thumbnailUrl)} alt="" loading="lazy" />{/if}
      <span>{row.name}<span class="badge">{row.kind==='designed'?W.designed:W.coded}</span></span>
    </button>
    <details class="menu"><summary data-testid={`u2-library-menu-${row.id}`}>⋯</summary>
      <button data-testid={`u2-library-duplicate-${row.id}`} disabled={busy} onclick={()=>open('duplicate',row)}>{W.duplicate}</button>
      <button data-testid={`u2-library-rename-${row.id}`} disabled={busy} onclick={()=>open('rename',row)}>{W.rename}</button>
      <button data-testid={`u2-library-delete-${row.id}`} disabled={busy} onclick={()=>open('delete',row)}>{W.delete}</button>
      <button data-testid={`u2-library-reveal-${row.id}`} title={!native?.available?W.nativeNeeded:undefined} aria-describedby={!native?.available?`u2-library-reveal-caption-${row.id}`:undefined} disabled={busy||!native?.available} onclick={()=>reveal(row)}>{W.reveal}</button>
      {#if !native?.available}<p class="reveal-caption" id={`u2-library-reveal-caption-${row.id}`} data-testid={`u2-library-reveal-caption-${row.id}`}>{W.revealDesktopOnly}</p>{/if}
    </details>
    {#if row.usedInRundownItems>0}<p class="usage">{W.usage(row.usedInRundownItems)}</p>{/if}
    {#if row.warnings.length}<ul class="warnings">{#each row.warnings as issue,i(i)}<li>▲ {issue.reason}</li>{/each}</ul>{/if}
  </li>{/each}</ul>
  {#if fonts!==undefined}<details class="fonts" data-testid="library-fonts" open={fontsOpen} ontoggle={fontToggle}>
    <summary aria-label={`Fonts, ${fonts.length}`} aria-expanded={fontsOpen}>{N.fonts(fonts.length)}</summary>
    {#if !fonts.length}<p>{N.fontsEmpty}</p>{:else}<ul>{#each fonts as font(font.hash)}<li>{font.family} · {font.weight}</li>{/each}</ul>{/if}
    <button data-testid="library-import-font" disabled={!onImportFont} onclick={()=>onImportFont?.()}>{N.importFont}</button>
  </details>{/if}
  {#if error&&!action}<p role="alert">{error}</p>{/if}
</section>
{#if action}
  <Modal title={action==='new'?W.newGraphicButton:action==='rename'?W.rename:action==='delete'?W.deleteConfirm(target?.name ?? ''):W.duplicate} testId="u2-library-dialog" onClose={close}>
    {#if action!=='delete'}<label>{W.name}<input data-testid="u2-library-name" maxlength="256" bind:value={name} /></label>{:else}<p>{target?.name}</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="row"><button data-dialog-cancel data-testid="u2-library-cancel" onclick={close}>{W.cancel}</button><button data-testid="u2-library-confirm" disabled={busy} onclick={confirm}>{busy?W.working:action==='delete'?W.delete:W.apply}</button></div>
  </Modal>
{/if}
<style>
  .library { min-width:0;min-height:100%;padding:var(--space-3);background:var(--surface-1); }
  header {display:flex;align-items:center;gap:4px;min-width:0;} header h2 {margin:0 auto 0 0;} header button {padding:0 6px;font-size:var(--size-small);white-space:nowrap;} header :global(.transfer-buttons) {margin:0;flex-wrap:nowrap;} header :global(.import-control > button) {padding:0 6px;font-size:var(--size-small);white-space:nowrap;} .graphics {min-height:204px;} .reveal-caption {color:var(--text-3);font-size:var(--size-small);margin:4px 8px;}
  h2 { font-size:var(--size-label);color:var(--text-3);text-transform:uppercase;letter-spacing:var(--tracking-label);margin:0 0 var(--space-3); }
  ul { list-style:none;padding:0;margin:var(--space-2) 0; } li { position:relative;border-bottom:1px solid var(--border); }
  .graphic { display:flex;width:100%;height:auto;padding:var(--space-2);gap:var(--space-2);align-items:center;text-align:left;border:none;background:transparent;overflow-wrap:anywhere; }
  img { width:48px;height:27px;object-fit:contain;background:var(--checker-a); } .badge { display:block;color:var(--text-2);font-size:var(--size-small); }
  .selected { outline:2px solid var(--focus);outline-offset:-2px; } .menu button { display:block;width:100%; }
  summary { cursor:pointer; } .menu {position:absolute;top:4px;right:4px;margin:0;} .menu summary {padding:0 4px;min-height:28px;} .menu[open] {z-index:5;width:200px;background:var(--surface-2);border:1px solid var(--border-strong);border-radius:var(--radius-control);padding:4px;} .graphic > span {min-width:0;padding-right:24px;} .usage { font-size:var(--size-small);color:var(--text-2);margin:var(--space-1) 0; }
  .warnings { color:var(--warn);font-size:var(--size-small); } .row { display:flex;gap:var(--space-2);margin-top:var(--space-4);justify-content:flex-end; }
  .row button { height:var(--control-height-dialog); } label { display:flex;flex-direction:column;gap:var(--space-2); }
  .fonts {border-top:1px solid var(--border);margin-top:var(--space-4);padding-top:var(--space-3);font-size:var(--size-small);color:var(--text-2);}
  .fonts summary {color:var(--text);} .fonts li {border:0;padding:var(--space-1) 0;}
  [role='alert'] { color:var(--error); }
</style>
