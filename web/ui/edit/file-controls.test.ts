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
it('R4 font picker hides the native control, uses an app button, retains the filename and permits choosing the same file again',()=>{
 const uploaded=vi.fn();instance=mount(Properties,{target:document.body,props:{document:unlocked(),elementId:'title',onDocumentChange:vi.fn(),onError:vi.fn(),onFontFile:uploaded}});flushSync();
 const input=document.querySelector('[data-testid="font-file"]')as HTMLInputElement;
 expect(input.hidden).toBe(true);
 const button=document.querySelector('[data-testid="font-file-button"]')as HTMLButtonElement;expect(button).not.toBeNull();expect(button.disabled).toBe(true);
 const licence=document.querySelector('[data-testid="font-licence"]')as HTMLInputElement;
 const confirm=()=>{licence.checked=true;licence.dispatchEvent(new Event('change',{bubbles:true}));flushSync();};confirm();
 const clicked=vi.spyOn(input,'click').mockImplementation(()=>{});button.click();expect(clicked).toHaveBeenCalledOnce();
 const file=new File(['test fixture'],'Review.ttf');select(input,file);expect(uploaded).toHaveBeenCalledWith(file,true);expect(input.value).toBe('');
 expect(document.querySelector('[data-testid="font-file-name"]')?.textContent).toBe('Review.ttf');expect(button.disabled).toBe(true);
 confirm();select(input,file);expect(uploaded).toHaveBeenCalledTimes(2);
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
