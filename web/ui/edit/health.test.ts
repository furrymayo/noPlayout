// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {it,expect} from 'vitest';
import Health from '../health/Health.svelte';
import {editorHealth} from './store.svelte';
it('Health separates editor metrics from channel recovery and never prints raw failures',()=>{
  editorHealth.status={leaseId:'lease',sourceKind:'designed',documentRevision:1,editSequence:1,requestId:'r',state:'stopped',health:{rssBytes:1048576,capFps:10,cefVersion:'156',gpu:'GPU',priority:'utility',lastFailure:{reasonCode:'test',reason:'/private/unsafe-path'}}};
  const instance=mount(Health,{target:document.body});flushSync();
  const row=document.querySelector('[data-testid="editor-health"]');expect(row?.textContent).toContain('Preview renderer');expect(row?.textContent).toContain('156');expect(row?.textContent).not.toContain('/private/unsafe-path');
  unmount(instance);editorHealth.status=undefined;document.body.innerHTML='';
});
