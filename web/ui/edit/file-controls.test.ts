// @vitest-environment happy-dom
import {afterEach,expect,it,vi} from 'vitest';
import {flushSync,mount,unmount} from 'svelte';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import Properties from './Properties.svelte';
let instance:ReturnType<typeof mount>|undefined;
const unlocked=()=>{const d=structuredClone(example)as Document;d.editor={elements:{}};return d;};
afterEach(async()=>{if(instance)await unmount(instance);instance=undefined;document.body.innerHTML='';vi.restoreAllMocks();});
function select(input:HTMLInputElement,file:File){Object.defineProperty(input,'files',{configurable:true,value:[file]});input.dispatchEvent(new Event('change',{bubbles:true}));flushSync();}
it('F3 Properties uses a button for the shared dialog instead of an inline permission/file picker',()=>{
 const open=vi.fn();instance=mount(Properties,{target:document.body,props:{document:unlocked(),elementId:'title',onDocumentChange:vi.fn(),onError:vi.fn(),onImportFont:open}});flushSync();
 expect(document.querySelector('[data-testid="font-file"]')).toBeNull();expect(document.querySelector('[data-testid="font-licence"]')).toBeNull();
 const button=document.querySelector('[data-testid="property-import-font"]')as HTMLButtonElement;expect(button.textContent).toBe('Import font');expect(button.disabled).toBe(false);button.click();expect(open).toHaveBeenCalledWith('title');
});
it('R4 image picker hides native chrome and shows only the chosen basename beside its button',()=>{
 const uploaded=vi.fn();instance=mount(Properties,{target:document.body,props:{document:unlocked(),elementId:'logo',onDocumentChange:vi.fn(),onError:vi.fn(),onImageFile:uploaded}});flushSync();
 const input=document.querySelector('[data-testid="image-file"]')as HTMLInputElement;expect(input.hidden).toBe(true);
 const file=new File(['test fixture'],'review image.png',{type:'image/png'});select(input,file);
 expect(uploaded).toHaveBeenCalledWith(file,'logo');expect(document.querySelector('[data-testid="image-file-name"]')?.textContent).toBe(file.name);
});
it('R4 an inherited locked fieldset still refuses forged hidden-input file changes',()=>{
 const uploaded=vi.fn();instance=mount(Properties,{target:document.body,props:{document:structuredClone(example)as Document,elementId:'logo',onDocumentChange:vi.fn(),onError:vi.fn(),onImageFile:uploaded}});flushSync();
 const input=document.querySelector('[data-testid="image-file"]')as HTMLInputElement;expect(input.closest('fieldset')?.disabled).toBe(true);select(input,new File(['fixture'],'locked.png',{type:'image/png'}));expect(uploaded).not.toHaveBeenCalled();
});
