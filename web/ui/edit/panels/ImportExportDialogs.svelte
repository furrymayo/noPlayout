<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { EditorResult } from '../../../shared/editor-ui';
  import type { ExportState, Issue } from '../../../shared/editor-api';
  import type { TransferProps } from './interfaces';
  import { panels as W } from '../../wording/edit-panels';
  import { copyText } from '../../lib/app';
  import { freshId } from '../fields/model';
  import { Operation } from '../library/operation';
  import { createNativeEditorService, nativeErrorMessage } from '../transfer/native';
  import { exportAllowed, fontFallbackAllowed, importReport, MAX_TRANSFER_BYTES, portableFiles, safeFilename, type IssuesSource } from '../transfer/model';
  import Modal from '../transfer/Modal.svelte';
  import FilePicker from '../FilePicker.svelte';
  let { service, selection, exportState, issues, issueSource='import', onLibraryChange, exportContext, native = createNativeEditorService(), onSaveFirst, statusInDialog=false }: TransferProps = $props();
  let view = $state<'errors'|'export'|'save'|undefined>(), localIssues = $state<Issue[]>([]), job = $state<ExportState>();
  let localIssueSource=$state<IssuesSource>('import');
  const issueTitle=$derived(localIssueSource==='save'?W.saveIssuesTitle:localIssueSource==='preview'?W.previewIssuesTitle:W.importTitle);
  const issuesHint=$derived(localIssueSource==='save'?W.saveIssuesHint:localIssueSource==='preview'?W.previewIssuesHint:localIssues.some(issue=>issue.reasonCode!=='importFailed')?W.importIssuesHint:undefined);
  let busy=$state(false), error=$state(''), fileName=$state('graphic'), zip=$state(true), fallback=$state(false);
  let nativePhase=$state<'choosing'|'writing'>();
  const operation=new Operation(); let downloadUrl:string|undefined;
  const identity=()=>[selection.documentId,selection.libraryGraphicId,exportContext?.revision,exportContext?.dirty].join('|');
  const eligible=$derived(exportContext?.dirty===false && Number.isInteger(exportContext.revision) && exportContext.revision>=1);
  const currentJob=$derived(job && exportContext?.revision===('documentRevision' in job?job.documentRevision:job.graphicRevision)
    && ('documentId' in job?job.documentId===selection.documentId:job.graphicId===selection.libraryGraphicId));
  const ready=$derived(!!currentJob && !!job?.artifact && (exportAllowed(job.checklist)||(fallback&&fontFallbackAllowed(job.checklist))));

  $effect(()=>{const _identity=identity();operation.cancel();busy=false;job=undefined;fallback=false;error='';});
  $effect(()=>{if(issues.length){localIssues=issues;localIssueSource=issueSource;view='errors';}});
  $effect(()=>{if(exportState){job=exportState;view='export';}});
  onDestroy(()=>{operation.cancel();if(downloadUrl)URL.revokeObjectURL(downloadUrl);});
  function close(){if(nativePhase)return;operation.cancel();busy=false;view=undefined;error='';if(downloadUrl){URL.revokeObjectURL(downloadUrl);downloadUrl=undefined;}}
  function openExport(){error='';view=eligible?'export':'save';}
  async function importFiles(files:File[],folder:boolean){
    if(busy||files.length===0)return;busy=true;error='';const requested=identity();
    try{
      const result=await operation.run(async signal=>{
        if(folder)return service.importFolder({body:{kind:'folder',files:await portableFiles(files,signal)},signal});
        if(files.length!==1||files[0].size>MAX_TRANSFER_BYTES)throw new Error();
        return service.importZip({body:{file:files[0]},signal});
      });
      if(identity()!==requested)return;
      localIssueSource='import';
      if(!result.ok){localIssues=result.error.issues?.length?result.error.issues:[{reasonCode:'importFailed',where:W.importAt,reason:W.failed}];view='errors';return;}
      // ImportResult rows are the imported rows, not a replacement full library snapshot.
      const rows=await operation.run(signal=>service.libraryList({signal}));
      if(identity()!==requested)return;
      if(rows.ok)onLibraryChange(rows.value);else error=W.failed;
      if(result.value.issues.length){localIssueSource='import';localIssues=result.value.issues;view='errors';}
    }catch{if(identity()===requested)error=W.failed;}finally{if(identity()===requested)busy=false;}
  }
  function sameResult(next:ExportState,revision:number,requestId:string){return next.requestId===requestId&&('documentId'in next?next.documentId===selection.documentId&&next.documentRevision===revision:next.graphicId===selection.libraryGraphicId&&next.graphicRevision===revision);}
  async function prepare(allowFontFallback=false){
    if(busy)return;if(!eligible){view='save';return;}
    busy=true;error='';const requested=identity(),revision=exportContext!.revision,requestId=freshId('export');
    try{
      const result=await operation.run(async signal=>{
        const headers={'If-Match':`"${revision}"`};
        let response:EditorResult<ExportState>=selection.documentId
          ?await service.exportPrepare({params:{id:selection.documentId},headers,body:{documentRevision:revision,requestId,allowFontFallback},signal})
          :await service.codedExportPrepare({params:{id:selection.libraryGraphicId!},headers,body:{graphicRevision:revision,requestId,allowFontFallback},signal});
        while(response.ok&&Object.values(response.value.checklist).some(s=>s==='pending')){
          if(!sameResult(response.value,revision,requestId))throw new Error();
          await new Promise<void>((resolve,reject)=>{const done=()=>{signal.removeEventListener('abort',abort);resolve();};const timer=setTimeout(done,200);const abort=()=>{clearTimeout(timer);reject(new Error());};signal.addEventListener('abort',abort,{once:true});});
          response=await service.exportState({params:{jobId:response.value.jobId},signal});
        }
        return response;
      });
      if(identity()!==requested||view!=='export')return;
      if(!result.ok){error=W.exportFailed;return;}
      if(!sameResult(result.value,revision,requestId)){error=W.revisionChanged;return;}
      job=result.value;fallback=allowFontFallback;
    }catch{if(identity()===requested&&view)error=W.exportFailed;}finally{if(identity()===requested)busy=false;}
  }
  async function download(){
    if(!ready||busy||!job?.artifact||!eligible)return;busy=true;error='';const requested=identity(),artifact=job.artifact;
    try{
      if(native?.folderExportAvailable){
        const intent={artifactId:artifact.artifactId,fileName,zip,byteLength:artifact.byteLength},expected=zip?`${fileName}.zip`:fileName;
        // The open AppKit sheet has no deadline. The service starts its bounded
        // watchdog only on Rust's write-phase notification; do not wrap it in
        // Operation's generic 30s timer or pretend that closing UI cancels IPC.
        const result=await native.materialize(intent,new AbortController().signal,phase=>{nativePhase=phase;});
        if(identity()!==requested||view!=='export')return;
        if(!result.ok&&!result.error.cancelled)error=result.error.nativeTarget===expected?W.nativeExists(expected):nativeErrorMessage(result.error.nativeCode);
        return;
      }
      if(!zip)throw new Error();
      const result=await operation.run(signal=>service.artifactDownload({params:{artifactId:artifact.artifactId},signal}));
      if(identity()!==requested||view!=='export')return;
      if(!result.ok||result.value.size!==artifact.byteLength||result.value.type!=='application/zip')throw new Error();
      downloadUrl=URL.createObjectURL(result.value);const anchor=document.createElement('a');anchor.href=downloadUrl;anchor.download=`${safeFilename(fileName).replace(/\.zip$/i,'')}.zip`;document.body.append(anchor);anchor.click();anchor.remove();
      const retiring=downloadUrl;downloadUrl=undefined;setTimeout(()=>URL.revokeObjectURL(retiring),0);
    }catch{if(identity()===requested&&view)error=W.downloadFailed;}finally{nativePhase=undefined;if(identity()===requested)busy=false;}
  }
</script>
{#snippet transferStatus()}
  {#if busy}<span role="status" aria-live="polite" data-testid="u2-transfer-status">{nativePhase==='choosing'?W.nativeChoosing:nativePhase==='writing'?W.nativeExporting:W.working}</span>{/if}
{/snippet}
<div class="transfer-buttons" data-testid="u2-transfer-controls">
  <FilePicker testId="u2-import-zip" label={W.importZip} accept=".zip,application/zip" disabled={busy} onFiles={files=>{void importFiles(files,false);}} />
  <FilePicker testId="u2-import-folder" label={W.importFolder} multiple directory disabled={busy} onFiles={files=>{void importFiles(files,true);}} />
  <button data-testid="u2-export-open" disabled={!selection.documentId&&!selection.libraryGraphicId} onclick={openExport}>{W.exportButton}</button>
  {#if !statusInDialog}{@render transferStatus()}{/if}
  {#if error&&!view}<p role="alert">{error}</p>{/if}
</div>
{#if view==='errors'}
  <Modal title={issueTitle} testId="u2-import-errors" onClose={close}>
    <ul>{#each localIssues as issue,i(i)}<li data-testid={`u2-import-issue-${i}`}><p>{localIssueSource==='import'?`${issue.where}: ${issue.reason}`:issue.reason}</p>{#if localIssueSource==='import'&&issue.technical}<p class="technical">{issue.technical.split(/\r?\n/)[0]}</p>{/if}</li>{/each}</ul>
    {#if localIssues.some(issue=>issue.schemaPath!==undefined)}<details data-testid="u2-import-details"><summary>{W.details}</summary>{#each localIssues as issue,i(i)}{#if issue.schemaPath!==undefined}<p>{i+1}. {issue.schemaPath||W.wholeManifest}</p>{/if}{/each}</details>{/if}
    {#if issuesHint}<p class="technical">{issuesHint}</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="buttons"><button data-testid="u2-import-copy" onclick={async()=>{if(!await copyText(`${issueTitle}\n\n${importReport(localIssues)}`))error=W.copyFailed;}}>{W.copyReport}</button><button data-testid="u2-import-close" data-dialog-cancel onclick={close}>{W.close}</button></div>
  </Modal>
{:else if view==='save'}
  <Modal title={W.exportTitle} testId="u2-save-first-dialog" onClose={close}><p>{W.saveFirst}</p><div class="buttons"><button data-dialog-cancel data-testid="u2-export-cancel" onclick={close}>{W.cancel}</button><button data-testid="u2-export-save-first" disabled={!onSaveFirst} onclick={()=>{close();onSaveFirst?.();}}>{W.save}</button></div></Modal>
{:else if view==='export'}
  <Modal title={W.exportTitle} testId="u2-export-dialog" onClose={close}>
    <label>{W.fileName}<input data-testid="u2-export-name" bind:value={fileName} maxlength="120" /></label>
    <div class="row"><button data-testid="u2-export-folder" disabled={!native?.folderExportAvailable||busy} onclick={()=>zip=false}>{W.folder}</button><label class="row"><input data-testid="u2-export-zip" type="checkbox" checked={zip} disabled={busy} onchange={e=>{if(e.currentTarget.checked||native?.folderExportAvailable)zip=e.currentTarget.checked;}} />{W.zip}</label></div>
    {#if native?.available&&!native.folderExportAvailable}<p class="technical">{W.nativeMacOnly}</p>{:else if !native?.available}<p class="technical">{W.nativeNeeded}</p>{/if}
    {#if !eligible}<p role="status">{W.saveFirst}</p>{/if}
    {#if job}<ul class="checks" data-testid="u2-export-checklist">{#each Object.entries(W.checklist) as [key,label](key)}{@const status=job.checklist[key as keyof typeof job.checklist]}<li data-testid={`u2-check-${key}`} class:warning={status==='warning'} class:failure={status==='fail'}>{status==='pass'?'✓':status==='warning'?'⚠':status==='fail'?'!':'◌'} {label} · {status==='pass'?W.passed:status==='warning'?W.warning:status==='fail'?W.failedCheck:W.pending}</li>{/each}</ul>
      {#each job.issues as issue,i(i)}<p class="warning">{issue.reason}</p>{/each}
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if statusInDialog}{@render transferStatus()}{/if}
    <div class="buttons"><button data-dialog-cancel data-testid="u2-export-cancel" disabled={!!nativePhase} onclick={close}>{W.cancel}</button>
      {#if job&&fontFallbackAllowed(job.checklist)&&!fallback}<button data-testid="u2-export-anyway" disabled={busy||!eligible||!currentJob} onclick={()=>prepare(true)}>{W.exportAnyway}</button>{/if}
      <button data-testid="u2-export-prepare" disabled={busy||!eligible} onclick={()=>prepare()}>{busy?W.working:W.export}</button>
      <button data-testid="u2-export-download" disabled={!ready||!eligible||busy||(!zip&&!native?.folderExportAvailable)} onclick={download}>{zip?W.zip:W.folder}</button>
    </div>
  </Modal>
{/if}
<style>
  .transfer-buttons,.row,.buttons { display:flex;gap:var(--space-2);flex-wrap:wrap;align-items:center; }
  .transfer-buttons { margin:var(--space-2) 0; }
  .buttons { justify-content:flex-end;margin-top:var(--space-5); } .buttons button { height:var(--control-height-dialog); }
  label { display:flex;flex-direction:column;gap:var(--space-1);margin:var(--space-2) 0;color:var(--text-2); }
  label.row { flex-direction:row; }
  ul { padding-left:var(--space-5); } li { margin:var(--space-2) 0;overflow-wrap:anywhere; } p { overflow-wrap:anywhere; }
  .checks { list-style:none;padding:0; } .technical { color:var(--text-2);font-size:var(--size-small); }
  .warning { color:var(--warn); } .failure,[role='alert'] { color:var(--error); } details { max-height:180px;overflow:auto; } summary { cursor:pointer; }
</style>
