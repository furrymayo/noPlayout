<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import type { GuardProps } from './interfaces';
  import FieldLinkTag from '../fields/FieldLinkTag.svelte';
  import type { LinkedUse } from '../fields/links';
  import type { CodedMetadata } from '../../../shared/editor-api';
  import type { CodedPaneProps } from '../../../shared/editor-ui';
  import { panels as W } from '../../wording/edit-panels';
  import { copyJson } from '../../lib/clone';
  import SchemaForm from '../../playout/data/schema-form/SchemaForm.svelte';
  import { defaultsOf, fieldsOf, validateAll } from '../../playout/data/schema-form/model';
  import { freshId } from '../fields/model';
  import { Operation } from '../library/operation';
  let { graphic, metadata, detail, preview, service, onCodedMetadataChange, onPreviewCommand, registerSaveGuard, onPendingChange, linkedUses = [] }: CodedPaneProps & GuardProps & { linkedUses?: LinkedUse[] } = $props();
  let name=$state(''),values=$state<Record<string,unknown>>({}),error=$state(''),busy=$state(false),pendingSequence=$state(-1);
  let errors=$state<Record<string,string>>({}); const operation=new Operation(); let disposed=false;
  const fields=$derived(fieldsOf(detail.manifest.schema));
  const steps=$derived(Number.isInteger(detail.manifest.stepCount)&&detail.manifest.stepCount!>=1&&detail.manifest.stepCount!<=128?detail.manifest.stepCount!:1);
  const running=$derived(preview?.state==='running'&&preview.documentRevision===graphic.revision&&preview.editSequence>pendingSequence?preview:undefined);
  const canonicalValues=$derived({...defaultsOf(detail.manifest.schema),...copyJson(metadata.defaults)});
  const pending=$derived(name!==metadata.name||JSON.stringify(values)!==JSON.stringify(canonicalValues));
  let metadataBasis='';
  $effect(()=>{const basis=JSON.stringify([graphic.id,metadata.name,canonicalValues]);if(metadataBasis===basis)return;metadataBasis=basis;name=metadata.name;values=copyJson(canonicalValues);errors={};error='';});
  $effect(()=>{onPendingChange?.(pending);});
  $effect(()=>registerSaveGuard?.(async()=>{const id=graphic.id,revision=graphic.revision;if(disposed||busy)return false;if(pending&&!apply())return false;await tick();return !disposed&&graphic.id===id&&graphic.revision===revision;}));
  $effect(()=>{const _graphic=graphic.id;operation.cancel();busy=false;pendingSequence=-1;});
  onDestroy(()=>{disposed=true;operation.cancel();onPendingChange?.(false);});
  function publish(next:CodedMetadata){pendingSequence=preview?.editSequence??-1;onCodedMetadataChange(next,{transactionId:freshId('coded')});}
  function apply():boolean{errors=validateAll(fields,values);if(!name.trim()||name.length>256||Object.keys(errors).length){error=W.invalid;return false;}publish({...copyJson(metadata),name:name.trim(),defaults:copyJson(values)});error='';return true;}
  async function upload(file:File|undefined){
    if(!file||busy)return;if(!['image/png','image/jpeg','image/webp'].includes(file.type)||file.size>16777216){error=W.uploadFailed;return;}
    const id=graphic.id,revision=graphic.revision;busy=true;error='';
    try{const result=await operation.run(signal=>service.assetUpload({body:{file},signal}));if(graphic.id!==id||graphic.revision!==revision)return;if(!result.ok||!result.value.asset.mediaType.startsWith('image/'))throw new Error();publish({...copyJson(metadata),thumbnail:{kind:'asset',hash:result.value.hash}});}catch{if(graphic.id===id)error=W.uploadFailed;}finally{if(graphic.id===id)busy=false;}
  }
  async function capture(){
    if(!running||busy)return;busy=true;error='';const id=graphic.id,identity={leaseId:running.leaseId,documentRevision:running.documentRevision,editSequence:running.editSequence,draftHash:running.draftHash,requestId:freshId('capture')};
    try{const result=await operation.run(signal=>service.previewCaptureCurrent({params:{leaseId:identity.leaseId},body:{...identity,kind:'captureCurrent',format:'png'},signal}));
      if(graphic.id!==id||!running||running.leaseId!==identity.leaseId||running.editSequence!==identity.editSequence||running.draftHash!==identity.draftHash)return;
      if(!result.ok)throw new Error();const frame=result.value;
      if(frame.sourceKind!=='coded'||frame.leaseId!==identity.leaseId||frame.documentRevision!==identity.documentRevision||frame.editSequence!==identity.editSequence||frame.draftHash!==identity.draftHash||frame.requestId!==identity.requestId||frame.mediaType!=='image/png'||!frame.clean||!/^[0-9a-f]{64}$/.test(frame.hash)||!frame.captureId)throw new Error();
      publish({...copyJson(metadata),thumbnail:{kind:'capture',captureId:frame.captureId}});
    }catch{if(graphic.id===id)error=W.failed;}finally{if(graphic.id===id)busy=false;}
  }
  function play(target:{segment:'in'|'out'}|{segment:'step';step:number}){if(running)onPreviewCommand({kind:'playCoded',leaseId:running.leaseId,documentRevision:running.documentRevision,editSequence:running.editSequence,draftHash:running.draftHash,requestId:freshId('play'),target});}
</script>
<section class="coded" data-testid="u2-coded" aria-label={W.coded}>
  <p class="banner" data-testid="u2-coded-banner">{W.codedBanner}</p>
  <label>{W.name}<input data-testid="u2-coded-name" bind:value={name} maxlength="256" /></label>
  <fieldset><legend>{W.thumbnail}</legend><div class="row"><button data-testid="u2-coded-capture" disabled={!running||busy} onclick={capture}>{W.capture}</button><label>{W.chooseImage}<input type="file" data-testid="u2-coded-thumbnail-file" accept="image/png,image/jpeg,image/webp" disabled={busy} onchange={e=>{void upload(e.currentTarget.files?.[0]);e.currentTarget.value='';}} /></label></div></fieldset>
  <div data-testid="u2-coded-defaults">{#each fields as field (field.key)}<SchemaForm fields={[field]} {errors} bind:values /><FieldLinkTag uses={linkedUses.filter(use=>use.fieldId===field.key)} fieldId={`coded-${field.key}`} />{/each}</div>
  <button data-testid="u2-coded-apply" disabled={busy} onclick={apply}>{W.apply}</button>
  <div class="segments" data-testid="u2-coded-segments"><button data-testid="u2-coded-in" disabled={!running} onclick={()=>play({segment:'in'})}>▶ {W.in}</button>{#each Array.from({length:steps-1},(_,i)=>i+1) as step(step)}<button data-testid={`u2-coded-step-${step}`} disabled={!running} onclick={()=>play({segment:'step',step})}>▶ {W.step(step)}</button>{/each}<button data-testid="u2-coded-out" disabled={!running} onclick={()=>play({segment:'out'})}>▶ {W.out}</button></div>
  {#if graphic.usedInRundownItems>0}<p class="usage">{W.usage(graphic.usedInRundownItems)}</p>{/if}
  {#if error}<p role="alert" data-testid="u2-coded-error">{error}</p>{/if}
</section>
<style>
  .coded { display:flex;flex-direction:column;gap:var(--space-4);padding:var(--space-4);height:100%;overflow:auto;background:var(--surface-1);min-width:0; }
  .banner { margin:0;padding:var(--space-3);background:var(--surface-3);color:var(--text-2);border-left:3px solid var(--border-strong); }
  label { display:flex;flex-direction:column;gap:var(--space-1);color:var(--text-2);font-size:var(--size-small); }
  .row,.segments { display:flex;flex-wrap:wrap;align-items:center;gap:var(--space-2); }
  fieldset { border:1px solid var(--border);min-width:0; } input[type='file'] { height:auto;padding:var(--space-2);max-width:100%; }
  .usage { color:var(--text-2);font-size:var(--size-small); } [role='alert'] { color:var(--error); }
</style>
