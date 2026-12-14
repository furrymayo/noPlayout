// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import FontImport from '../fields/FontImport.svelte';
import type {EditorService} from '../../../shared/editor-ui';
let component:ReturnType<typeof mount>|undefined;afterEach(async()=>{if(component)await unmount(component);component=undefined;document.body.innerHTML='';});
it('passes the existing confirmation checkbox value to the font service',async()=>{
  const upload=vi.fn<EditorService['fontUpload']>(async()=>({ok:false,error:{type:'about:blank',title:'Test refusal',status:422}}));
  component=mount(FontImport,{target:document.body,props:{service:{fontUpload:upload}as unknown as EditorService,onImported:vi.fn()}});flushSync();
  (document.querySelector('[data-testid="u2-font-import"]')as HTMLButtonElement).click();flushSync();
  const input=document.querySelector('[data-testid="import-font-file"]')as HTMLInputElement;
  Object.defineProperty(input,'files',{configurable:true,value:[new File(['font'],'example.ttf',{type:'font/ttf'})]});
  input.dispatchEvent(new Event('change',{bubbles:true}));flushSync();
  (document.querySelector('[data-testid="import-font-permission"]')as HTMLInputElement).click();flushSync();
  (document.querySelector('[data-testid="import-font-confirm"]')as HTMLButtonElement).click();flushSync();
  await vi.waitFor(()=>expect(upload).toHaveBeenCalledOnce());
  expect(upload.mock.calls[0][0]).toMatchObject({body:{redistributionConfirmed:true}});
});
it('requires redistribution confirmation and refuses WOFF2/TTC before any upload',async()=>{
  const upload=vi.fn();component=mount(FontImport,{target:document.body,props:{service:{fontUpload:upload}as unknown as EditorService,onImported:vi.fn()}});flushSync();
  (document.querySelector('[data-testid="u2-font-import"]')as HTMLButtonElement).click();flushSync();
  const file=document.querySelector('[data-testid="import-font-file"]')as HTMLInputElement;expect(file.disabled).toBe(false);
  expect((document.querySelector('[data-testid="import-font-confirm"]')as HTMLButtonElement).disabled).toBe(true);
  Object.defineProperty(file,'files',{configurable:true,value:[new File(['bad'],'example.woff2')]});file.dispatchEvent(new Event('change',{bubbles:true}));flushSync();
  (document.querySelector('[data-testid="import-font-permission"]')as HTMLInputElement).click();flushSync();
  (document.querySelector('[data-testid="import-font-confirm"]')as HTMLButtonElement).click();flushSync();await new Promise(r=>setTimeout(r,0));flushSync();
  expect(upload).not.toHaveBeenCalled();expect(document.body.textContent).toContain('Choose a TTF or OTF font file of 16 MB or less.');
});
