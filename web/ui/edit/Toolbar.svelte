<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { Element } from '../../shared/designed';
  import type { Zoom } from './canvas/geometry';
  import { validateReference, checkPixels, imageReference, stillPng } from './model/media';
  import { editWords as W, wordingNeeded as N } from '../wording/edit-canvas';
  import FilePicker from './FilePicker.svelte';
  interface Props { safe: boolean; grid: boolean; reference: boolean; zoom: Zoom; canUndo: boolean; canRedo: boolean; referenceAvailable?: boolean; referenceMissing?: boolean; onAdd(kind: Element['kind']): void; onSafe(value:boolean):void; onGrid(value:boolean):void; onZoom(value:Zoom):void; onReferenceToggle(value:boolean):void; onReference(blob:Blob,width:number,height:number):Promise<void>; onUndo():void; onRedo():void; onError(value:string):void }
  let {safe,grid,reference,zoom,canUndo,canRedo,referenceAvailable=false,referenceMissing=false,onAdd,onSafe,onGrid,onZoom,onReferenceToggle,onReference,onUndo,onRedo,onError}:Props=$props();
  let videoUrl=$state<string>(),video=$state<HTMLVideoElement>(null!),ready=$state(false),time=$state(0),duration=$state(0);
  let abort=new AbortController(),generation=0,busy=$state(false);
  function closeVideo(){if(video){video.pause();video.removeAttribute('src');video.load();}if(videoUrl)URL.revokeObjectURL(videoUrl);videoUrl=undefined;ready=false;}
  onDestroy(()=>{generation++;abort.abort();closeVideo();});
  async function pick(file:File){
    if(!referenceAvailable){onError(N.referenceUnavailable);return;}
    const token=++generation;abort.abort();abort=new AbortController();closeVideo();
    try {const kind=validateReference(file);if(kind==='video'){videoUrl=URL.createObjectURL(file);return;}
      busy=true;const result=await imageReference(file,abort.signal);if(token===generation)await onReference(result.blob,result.width,result.height);
    }catch{if(token===generation)onError(N.unsupportedReference);}finally{busy=false;}
  }
  async function capture(){if(!ready||busy)return;const token=generation;busy=true;try{const blob=await stillPng(video,video.videoWidth,video.videoHeight);if(token===generation){await onReference(blob,video.videoWidth,video.videoHeight);closeVideo();}}catch{onError(N.unsupportedReference);}finally{busy=false;}}
</script>
<div class="toolbar" data-testid="edit-toolbar" role="toolbar" aria-label="Canvas">
  {#each [['rectangle','Rectangle'],['text','Text'],['image','Image'],['clock','Clock'],['group','Group']] as [kind,label]}<button type="button" data-testid="add-{kind}" onclick={()=>onAdd(kind as Element['kind'])}>+ {label}</button>{/each}
  <span class="divider"></span>
  <button data-testid="safe-toggle" aria-pressed={safe} onclick={()=>onSafe(!safe)}>{W.SAFE}</button><button data-testid="grid-toggle" aria-pressed={grid} onclick={()=>onGrid(!grid)}>{W.GRID}</button><button data-testid="reference-toggle" aria-pressed={reference} onclick={()=>onReferenceToggle(!reference)}>{W.REF}</button>
  <div class="reference-file"><FilePicker testId="reference-file" label={W.CHOOSE} disabled={!referenceAvailable} title={!referenceAvailable?N.referenceUnavailable:undefined} accept="image/png,image/jpeg,image/webp,video/mp4,video/quicktime,video/webm" onFiles={files=>void pick(files[0])} />{#if referenceMissing}<span role="status" data-testid="reference-missing">{N.referenceMissing}</span>{/if}</div>
  <select aria-label="Zoom" data-testid="zoom" value={String(zoom)} onchange={ev=>onZoom(ev.currentTarget.value==='fit'?'fit':Number(ev.currentTarget.value) as Zoom)}><option value="fit">fit</option><option value="0.5">50%</option><option value="1">100%</option></select>
  <button data-testid="edit-undo" disabled={!canUndo} title={N.undo} aria-label={N.undo} onclick={onUndo}>↶</button><button data-testid="edit-redo" disabled={!canRedo} title={N.redo} aria-label={N.redo} onclick={onRedo}>↷</button>
</div>
{#if videoUrl}<div class="reference-picker" data-inline-dialog="true">
  <video bind:this={video} src={videoUrl} preload="auto" muted playsinline onloadedmetadata={()=>{try{checkPixels(video.videoWidth,video.videoHeight);if(!Number.isFinite(video.duration)||video.duration<=0)throw new Error();duration=video.duration;time=0;}catch{onError(N.unsupportedReference);closeVideo();}}} onloadeddata={()=>ready=true} onseeked={()=>ready=true} onerror={()=>{onError(N.unsupportedReference);closeVideo();}}></video>
  <label>{N.referenceTime}<input data-testid="reference-time" type="number" min="0" max={duration} step="0.001" value={time} onchange={ev=>{const value=ev.currentTarget.valueAsNumber;if(!Number.isFinite(value)||value<0||value>duration)return;ready=false;time=value;video.currentTime=value;}} /></label><button data-testid="reference-capture" disabled={!ready||busy} onclick={capture}>{N.referenceFrame}</button><button data-testid="reference-cancel" onclick={()=>{generation++;closeVideo();}}>Cancel</button>
</div>{/if}
<style>
  .toolbar { display:flex;align-items:center;gap:4px;flex-wrap:wrap;padding:8px 12px;border-bottom:1px solid var(--border);flex-shrink:0; } button { font-size:var(--size-small);padding:0 8px; } button[aria-pressed='true'] { border-color:var(--focus);background:var(--surface-3); } .divider {width:1px;height:24px;background:var(--border);margin:0 4px;} select {width:70px;} .reference-file {flex:1 1 180px;min-width:0;max-width:100%;color:var(--text-2);font-size:var(--size-small);} .reference-file [role='status'] {display:block;overflow-wrap:anywhere;} .reference-picker {display:flex;align-items:center;flex-wrap:wrap;gap:8px;padding:8px 16px;border-bottom:1px solid var(--border);} video {max-width:160px;max-height:90px;} label {color:var(--text-2);font-size:var(--size-small);} .reference-picker input {width:110px;}
</style>
