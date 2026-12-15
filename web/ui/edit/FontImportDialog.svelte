<script lang="ts">
  import {onDestroy} from 'svelte';
  import type {FontRecord} from '../../shared/designed';
  import type {EditorService} from '../../shared/editor-ui';
  import {wordingNeeded as N} from '../wording/edit-canvas';
  import {panels as W} from '../wording/edit-panels';
  import {validateFontFile} from './model/media';
  import {Operation} from './library/operation';
  import Modal from './transfer/Modal.svelte';
  import FilePicker from './FilePicker.svelte';
  let {service,onImported,onClose}:{service:EditorService;onImported(font:FontRecord):void;onClose():void}=$props();
  // Mounted only while open: neither file nor consent survives a close/reopen.
  let file=$state<File>(),permission=$state(false),busy=$state(false),error=$state('');
  let active=true;const operation=new Operation();
  onDestroy(()=>{active=false;operation.cancel();});
  function close(){active=false;operation.cancel();onClose();}
  async function upload(){
    if(!file||!permission||busy||!active)return;
    try{validateFontFile(file,permission);}catch{error=N.unsupportedFont;return;}
    busy=true;error='';
    try{
      const result=await operation.run(signal=>service.fontUpload({body:{file:file!,redistributionConfirmed:permission},signal}));
      if(!active)return;
      if(!result.ok){error=[413,422].includes(result.error.status)?N.unsupportedFont:W.uploadFailed;return;}
      if(result.value.embedding.verdict!=='allowed'||!['verified','attested'].includes(result.value.embedding.licence)){error=W.fontNotEmbeddable;return;}
      onImported(result.value);
    }catch{if(active)error=W.uploadFailed;}finally{if(active)busy=false;}
  }
</script>
<Modal title={N.importFont} testId="import-font-dialog" onClose={close}>
  <FilePicker testId="import-font-file" label={N.chooseFontFile} accept=".ttf,.otf" disabled={busy} onFiles={files=>{file=files[0];permission=false;error='';}} />
  <p class="hint">{N.fontFileHint}</p>
  <label class="permission"><input data-testid="import-font-permission" type="checkbox" bind:checked={permission} disabled={busy} />{N.fontLicence}</label>
  {#if error}<p role="alert" data-testid="import-font-error">{error}</p>{/if}
  <div class="buttons"><button data-dialog-cancel data-testid="import-font-cancel" onclick={close}>{W.cancel}</button><button class="primary" data-testid="import-font-confirm" disabled={!file||!permission||busy} title={!file||!permission?N.importFontNotReady:undefined} onclick={upload}>{busy?W.working:N.importFontConfirm}</button></div>
</Modal>
<style>
  .hint {color:var(--text-2);font-size:var(--size-small);}
  .permission {display:flex;align-items:center;gap:var(--space-2);margin:var(--space-5) 0;color:var(--text-2);}
  .buttons {display:flex;justify-content:flex-end;gap:var(--space-2);margin-top:var(--space-5);}
  .buttons button {height:var(--control-height-dialog);}
  [role='alert'] {color:var(--error);}
</style>
