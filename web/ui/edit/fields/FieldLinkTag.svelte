<script lang="ts">
  import { linkLine,type LinkedUse } from './links';
  let {uses,fieldId,advanced=false}:{uses:LinkedUse[];fieldId:string;advanced?:boolean}=$props();
  const variables=$derived([...new Set(uses.map(u=>u.variableId))]);
</script>
{#if uses.length}
  <details class="tag" data-testid={`u2-link-tag-${fieldId}`} onmouseenter={e=>e.currentTarget.open=true} onmouseleave={e=>{if(!e.currentTarget.contains(document.activeElement))e.currentTarget.open=false;}}>
    <summary onclick={e=>{e.preventDefault();const details=e.currentTarget.closest('details');if(details)details.open=true;}}>{variables.length===1?`⇄ ${uses[0].variableName}`:`⇄ ${variables.length} variables`}</summary>
    <div class="popover" data-testid={`u2-link-popover-${fieldId}`}><button class="close" data-testid={`u2-link-close-${fieldId}`} aria-label="Close" onclick={e=>{const details=e.currentTarget.closest('details');if(details)details.open=false;}}>✕</button><strong>Linked in this show</strong><p>{uses.length===1?'1 item links this field to a variable.':`${uses.length} items link this field to a variable.`}</p>
      {#each uses.slice(0,8) as use,i(i)}<p>{linkLine(use)}</p>{/each}{#if uses.length>8}<p>+{uses.length-8} more</p>{/if}
      <p>Links are set in Playout. They keep working if you change this field's name, default or limits. Changing its id, type or choices, or deleting it, can stop them.</p>
    </div>
  </details>
  {#if advanced}<p class="advanced" data-testid="u2-link-id-warning">{uses.length===1?'⇄ 1 item in this show links this id. Changing it stops that link.':`⇄ ${uses.length} items in this show link this id. Changing it stops those links.`}</p>{/if}
{/if}
<style>
  .tag { color:var(--text-2);font-size:var(--size-small);position:relative;min-width:0; } summary { cursor:pointer;overflow:hidden;text-overflow:ellipsis;white-space:nowrap; }
  .popover { padding:var(--space-3);border:1px solid var(--border-strong);background:var(--surface-2);max-height:260px;overflow:auto;overflow-wrap:anywhere; }
  p { margin:var(--space-2) 0; } .advanced { color:var(--text-2);font-size:var(--size-small); }
</style>
