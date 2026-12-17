// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import type {EditorService} from '../../../shared/editor-ui';
import type {NativeEditorService} from './interfaces';
import {panels as W} from '../../wording/edit-panels';
import {nativeErrorMessage} from '../transfer/native';
import Transfer from './ImportExportDialogs.svelte';
import Library from './LibraryPane.svelte';
const instances:ReturnType<typeof mount>[]=[];
afterEach(async()=>{for(const instance of instances.splice(0))await unmount(instance);document.body.innerHTML='';});
const browserHint='Only available in the noPlayout desktop app.';

const controlledHint='Saving straight to a folder is available on macOS and Windows. On this computer, use Zip.';
const revealFailed="Your file browser couldn't show this graphic's files. Try again.";
it('§13 applies design-final picker causes and removes obsolete macOS-only copy',()=>{
 expect(nativeErrorMessage('pickerUnavailable')).toBe("The folder picker couldn't open on the Edit window. Make sure Edit is showing and has no other dialog open, then try again.");
 expect(nativeErrorMessage('pickerFailed')).toBe("The folder picker didn't work this time. Nothing was saved. Try exporting again, or turn on Zip.");
 expect('nativeMacOnly' in W).toBe(false);
});
const native=(folderExportAvailable:boolean):NativeEditorService=>({available:true,folderExportAvailable,reveal:vi.fn(async()=>({ok:true as const,value:undefined})),materialize:vi.fn(async()=>({ok:true as const,value:undefined}))});
it.each(['browser','desktop','mac']as const)('N1 renders only the correct native availability hint for %s',platform=>{
 instances.push(mount(Transfer,{target:document.body,props:{service:{}as EditorService,selection:{elementIds:[],documentId:'graphic'},issues:[],onLibraryChange:vi.fn(),onSelectionChange:vi.fn(),exportContext:{dirty:false,revision:1},native:platform==='browser'?undefined:native(platform==='mac')}}));flushSync();
 (document.querySelector('[data-testid="u2-export-open"]')as HTMLButtonElement).click();flushSync();
 const dialog=document.querySelector('[data-testid="u2-export-dialog"]')!;expect(dialog).not.toBeNull();expect(dialog.textContent?.includes(browserHint)).toBe(platform==='browser');expect(dialog.textContent?.includes(controlledHint)).toBe(platform==='desktop');
 expect((dialog.querySelector('[data-testid="u2-export-folder"]')as HTMLButtonElement).disabled).toBe(platform!=='mac');
});
it('D16 maps unsupported to design-final macOS/Windows platform advice',()=>{expect(nativeErrorMessage('unsupported')).toBe(controlledHint);});
it('N2 unknown Reveal failure uses Reveal wording rather than folder-export wording',async()=>{
 const bridge=native(false);bridge.reveal=vi.fn(async()=>({ok:false as const,error:{type:'about:blank',status:503,title:'private fixture',nativeCode:'new-unknown-code'}}));
 const service={libraryLocation:async()=>({ok:true,value:{resourceId:`library-${'a'.repeat(64)}`}})}as unknown as EditorService;
 instances.push(mount(Library,{target:document.body,props:{rows:[{id:'local',kind:'coded',name:'Graphic',revision:1,warnings:[],usedInRundownItems:0}],service,selection:{elementIds:[]},onSelectionChange:vi.fn(),native:bridge}}));flushSync();
 (document.querySelector('[data-testid="u2-library-reveal-local"]')as HTMLButtonElement).click();await vi.waitFor(()=>expect(document.querySelector('[data-testid="u2-native-reveal-error"] [role="alert"]')?.textContent).toBe('!'+revealFailed));
 expect(document.body.textContent).not.toContain('private fixture');expect(document.body.textContent).not.toContain('Saving to a folder');
});
it.each([0,3])('R3 browser Library places desktop advice only with each Reveal item for %s rows',count=>{
 const rows=Array.from({length:count},(_,i)=>({id:`graphic-${i}`,kind:'coded' as const,name:`Graphic ${i}`,revision:1,warnings:[],usedInRundownItems:0}));
 instances.push(mount(Library,{target:document.body,props:{rows,service:{}as EditorService,selection:{elementIds:[]},onSelectionChange:vi.fn()}}));flushSync();
 const library=document.querySelector('[data-testid="u2-library"]')!,matches=[...library.querySelectorAll('p')].filter(p=>p.textContent===browserHint);
 expect(matches).toHaveLength(0);expect(library.querySelectorAll('.reveal-caption')).toHaveLength(count);for(const row of rows){const button=library.querySelector<HTMLButtonElement>(`[data-testid="u2-library-reveal-${row.id}"]`)!;expect(button.disabled).toBe(true);expect(button.title).toBe(browserHint);expect(button.nextElementSibling?.textContent).toBe('Desktop app only');}
});
it('§10 native copy matches Usopp and keeps abandonment separate from still-finishing',()=>{
 expect(W).toMatchObject({
  nativeChoosing:'Waiting for you to choose a folder…',nativeExporting:'Saving…',
  nativeBusy:'noPlayout is still finishing an earlier export or Show file location. Try again in a moment.',
  nativeFinishing:'The export is taking longer than expected and may still finish. Check the folder you chose before you export again.',
  nativeParent:'The folder picker opens on the Edit window. Bring Edit to the front, then try again.',
  nativeFetch:"The package couldn't be prepared for saving. Nothing was saved. Try exporting again.",
  nativeFetchTimeout:'Export timed out before saving started. Nothing was saved. Try exporting again.',
  nativeWrite:"The package couldn't be saved in the folder you chose. Check that the disk has space and that you can save there, then try again.",
  nativeTimeout:'Export timed out and nothing was saved. Wait a moment, then export again.',
  nativeUnavailable:"Saving to a folder isn't working right now. Try exporting again.",
  nativeName:"This file name can't be used, or the package is over the size limit. Try a different file name and export again.",
  nativeArchive:"The package couldn't be unpacked into a folder. Nothing was saved. Try exporting again, or turn on Zip.",
  nativeNeeded:browserHint,nativeFolderPlatforms:controlledHint,
  nativeRevealTitle:"Couldn't show file location",nativeRevealMissing:"This graphic's files couldn't be found in the library.",
  nativeRevealSpawn:"Your file browser couldn't be opened. Try again.",nativeRevealFailed:revealFailed,nativeRevealTimeout:"Your file browser didn't respond. Try again.",
 });
 expect(W.nativeExists('Graphic.zip')).toBe('“Graphic.zip” already exists in that folder. Choose another name.');
 const guaranteed=new Set(['timeout','download','fetchTimeout','archive']);
 for(const code of ['busy','finishing','pickerParent','download','fetchTimeout','write','timeout','unavailable','unsupported','name','archive','revealMissing','revealSpawn','revealFailed','revealTimeout'])expect(/nothing was saved/i.test(nativeErrorMessage(code))).toBe(guaranteed.has(code));
});
