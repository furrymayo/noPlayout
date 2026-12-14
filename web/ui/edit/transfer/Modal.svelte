<script lang="ts">
  import type { Snippet } from 'svelte';
  let { title, testId, onClose, children }: { title:string; testId:string; onClose():void; children:Snippet } = $props();
  function focusScope(node: HTMLElement) {
    const restore = document.activeElement as HTMLElement | null;
    const controls = () => [...node.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),select:not(:disabled),textarea:not(:disabled),summary,[tabindex="0"]')].filter(e => !e.closest('details:not([open])') || e.tagName === 'SUMMARY');
    const focus = () => (node.querySelector<HTMLElement>('[data-dialog-cancel]') ?? controls()[0] ?? node).focus();
    const trap = (e: FocusEvent) => { if (document.querySelectorAll('[data-u2-modal]').item(document.querySelectorAll('[data-u2-modal]').length-1) === node && e.target instanceof Node && !node.contains(e.target)) focus(); };
    const keys = (e: KeyboardEvent) => {
      if(e.key === 'Escape') { e.preventDefault();e.stopPropagation();onClose(); }
      if(e.key === 'Tab') { const items=controls(), i=items.indexOf(document.activeElement as HTMLElement);e.preventDefault();e.stopPropagation();(items[(i+(e.shiftKey?-1:1)+items.length)%items.length]??node).focus(); }
    };
    queueMicrotask(()=>{if(node.isConnected)focus();});node.addEventListener('keydown',keys);document.addEventListener('focusin',trap);
    return { destroy() { node.removeEventListener('keydown',keys);document.removeEventListener('focusin',trap);queueMicrotask(()=>{if(restore?.isConnected)restore.focus();}); } };
  }
</script>
<div class="scrim" role="presentation"><div data-u2-modal data-inline-dialog role="dialog" aria-modal="true" aria-label={title} tabindex="-1" data-testid={testId} use:focusScope>
  <h2>{title}</h2>{@render children()}
</div></div>
<style>
  .scrim { z-index:50; display:grid; place-items:center; }
  [role='dialog'] { width:min(640px,calc(100vw - 48px)); max-height:calc(100vh - 64px); overflow:auto; padding:var(--space-6); background:var(--surface-2); border:1px solid var(--border-strong); border-radius:var(--radius-dialog); box-shadow:var(--dialog-shadow); }
  h2 { margin:0 0 var(--space-4); font-size:var(--size-panel-title); }
</style>
