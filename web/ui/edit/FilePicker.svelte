<script lang="ts">
  // Button + chosen basename follows the app import control; native picker chrome stays hidden.
  interface Props { testId:string; label:string; accept?:string; disabled?:boolean; title?:string; multiple?:boolean; directory?:boolean; onFiles(files:File[]):void }
  let {testId,label,accept,disabled=false,title,multiple=false,directory=false,onFiles}:Props=$props();
  let picker:HTMLInputElement,filename=$state('');
  function chosen(){
    if(picker.matches(':disabled'))return;
    const files=[...picker.files??[]];picker.value='';if(!files.length)return;
    filename=directory?(files[0].webkitRelativePath.split('/')[0]||files[0].name):files.map(file=>file.name).join(', ');
    onFiles(files);
  }
</script>
<div class="file-picker">
  <input hidden bind:this={picker} data-testid={testId} type="file" {accept} {disabled} {multiple} {...(directory?{webkitdirectory:true}:{})} onchange={chosen} />
  <button type="button" data-testid={testId+'-button'} {disabled} {title} onclick={()=>picker.click()}>{label}</button>
  {#if filename}<span class="filename" data-testid={testId+'-name'}>{filename}</span>{/if}
</div>
<style>
  .file-picker {display:flex;align-items:center;gap:var(--space-2);flex-wrap:wrap;min-width:0;max-width:100%;}
  button {flex:0 1 auto;max-width:100%;height:auto;min-height:var(--control-height);padding:var(--space-1) var(--space-3);overflow-wrap:anywhere;}
  .filename {flex:1 1 100px;min-width:0;color:var(--text-2);font-size:var(--size-small);overflow-wrap:anywhere;}
</style>
