<script lang="ts">
  import {onDestroy} from 'svelte';
  import type {FontRecord} from '../../../shared/designed';
  import type {EditorService} from '../../../shared/editor-ui';
  import {panels as W} from '../../wording/edit-panels';
  import {Operation} from '../library/operation';
  let {service,onImported}:{service:EditorService;onImported(font:FontRecord):void}=$props();
  let permission=$state(false),busy=$state(false),error=$state('');const operation=new Operation();
  onDestroy(()=>operation.cancel());
  async function upload(file:File|undefined){
    if(!file||!permission||busy)return;
    if(!/\.(ttf|otf)$/i.test(file.name)||file.size>16777216){error=W.fontFormats;return;}
    busy=true;error='';try{const result=await operation.run(signal=>service.fontUpload({body:{file},signal}));if(!permission)return;
      if(!result.ok)throw new Error();if(result.value.embedding.verdict!=='allowed'||!['verified','attested'].includes(result.value.embedding.licence)){error=W.fontNotEmbeddable;return;}onImported(result.value);
    }catch{error=W.uploadFailed;}finally{busy=false;}
  }
</script>
<fieldset data-testid="u2-font-import"><legend>{W.importFont}</legend>
  <label class="permission"><input data-testid="u2-font-permission" type="checkbox" checked={permission} onchange={e=>{permission=e.currentTarget.checked;if(!permission){operation.cancel();busy=false;}}} />{W.fontConfirmation}</label>
  <label>{W.importFont}<input data-testid="u2-font-file" type="file" accept=".ttf,.otf" disabled={!permission||busy} onchange={e=>{void upload(e.currentTarget.files?.[0]);e.currentTarget.value='';}} /></label>
  {#if error}<p role="alert">{error}</p>{/if}
</fieldset>
<style>fieldset{border:1px solid var(--border);min-width:0;}label{display:flex;gap:var(--space-2);font-size:var(--size-small);color:var(--text-2);margin:var(--space-2) 0;}.permission{align-items:center;}input[type='file']{height:auto;padding:var(--space-2);max-width:100%;}[role='alert']{color:var(--warn);}</style>
