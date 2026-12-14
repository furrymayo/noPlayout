// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import FontImport from '../fields/FontImport.svelte';
import type {EditorService} from '../../../shared/editor-ui';
let component:ReturnType<typeof mount>|undefined;afterEach(async()=>{if(component)await unmount(component);component=undefined;document.body.innerHTML='';});
it('requires redistribution confirmation and refuses WOFF2/TTC before any upload',async()=>{
  const upload=vi.fn();component=mount(FontImport,{target:document.body,props:{service:{fontUpload:upload}as unknown as EditorService,onImported:vi.fn()}});flushSync();
  const file=document.querySelector('[data-testid="u2-font-file"]')as HTMLInputElement;expect(file.disabled).toBe(true);
  (document.querySelector('[data-testid="u2-font-permission"]')as HTMLInputElement).click();flushSync();expect(file.disabled).toBe(false);
  Object.defineProperty(file,'files',{configurable:true,value:[new File(['bad'],'example.woff2')]});file.dispatchEvent(new Event('change',{bubbles:true}));flushSync();await new Promise(r=>setTimeout(r,0));flushSync();
  expect(upload).not.toHaveBeenCalled();expect(document.body.textContent).toContain('Choose a TTF or OTF font file of 16 MB or less.');
});
