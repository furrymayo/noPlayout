<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { Document } from '../../../shared/designed';
  import { copyJson } from '../../lib/clone';
  import { panels as W } from '../../wording/edit-panels';
  import { Operation } from '../library/operation';
  import type { LinkImpact,LinkImpactService,RegisterSaveGuard } from './links';
  import Confirm from './LinkSaveConfirm.svelte';
  let {document:design,candidate,service,onReport,registerSaveGuard}:{document:Document;candidate:Document;service?:LinkImpactService;onReport(report:LinkImpact|undefined):void;registerSaveGuard?:RegisterSaveGuard}=$props();
  let report=$state<LinkImpact>(),confirm=$state<LinkImpact>(),error=$state('');
  let resolveConfirm:((ok:boolean)=>void)|undefined;const check=new Operation(),save=new Operation();let disposed=false;
  function finish(ok:boolean){confirm=undefined;resolveConfirm?.(ok);resolveConfirm=undefined;}
  $effect(()=>{
    const source=service,next=copyJson(candidate);
    if(!source){report=undefined;onReport(undefined);finish(false);return;}
    const timer=setTimeout(()=>{
      if(!source)return;void check.run(signal=>source.inspect(next,signal)).then(result=>{if(!disposed){report=result.ok?result.value:undefined;onReport(report);}}).catch(()=>{if(!disposed){report=undefined;onReport(undefined);}});
    },150);
    finish(false);
    return()=>{clearTimeout(timer);check.cancel();save.cancel();};
  });
  $effect(()=>{
    if(!service||!registerSaveGuard)return;
    return registerSaveGuard(async()=>{
      finish(false);error='';const documentId=design.id,bytes=JSON.stringify(design);
      try{const result=await save.run(signal=>service!.inspect(copyJson(design),signal));if(disposed||design.id!==documentId||JSON.stringify(design)!==bytes)return false;
        if(!result.ok){error=W.failed;return false;}
        if(!result.value.breaks.length)return true;
        confirm=result.value;return await new Promise<boolean>(resolve=>resolveConfirm=resolve);
      }catch{if(!disposed)error=W.failed;return false;}
    });
  });
  onDestroy(()=>{disposed=true;check.cancel();save.cancel();finish(false);});
  const brokenFields=$derived(report?[...new Map(report.breaks.map(use=>[use.fieldId,use])).values()]:[]);
</script>
{#if brokenFields.length}<aside class="warning" data-testid="u2-link-break-banner"><strong>⚠ Changes not saved yet stop links in this show</strong>{#each brokenFields.slice(0,3) as use(use.fieldId)}<p>{use.fieldLabel}{use.control==='deleted'?' (deleted)':''}{use.control==='deleted'?'':`: ${use.reason}`} · {report?.breaks.filter(b=>b.fieldId===use.fieldId).length} {report?.breaks.filter(b=>b.fieldId===use.fieldId).length===1?'item':'items'}</p>{/each}{#if brokenFields.length>3}<p>+{brokenFields.length-3} more</p>{/if}</aside>{/if}
{#if error}<p role="alert">{error}</p>{/if}
{#if confirm}<Confirm breaks={confirm.breaks} onCancel={()=>finish(false)} onSaveAnyway={()=>finish(true)} />{/if}
<style>.warning{color:var(--warn);font-size:var(--size-small);}p{margin:var(--space-1) 0;}[role='alert']{color:var(--error);}</style>
