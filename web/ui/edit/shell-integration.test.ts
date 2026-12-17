// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import App from '../App.svelte';
import TopBar from '../shell/TopBar.svelte';
import {shellActions} from '../lib/actions.svelte';
import {configureApi,resetApi} from '../lib/api';
import {resetStore,store} from '../lib/store.svelte';
import {defaultSettings} from '../settings/fixtures';
import type {OnAirEntry} from '../lib/types';
vi.mock('../lib/session.svelte.ts',()=>({startSession:()=>()=>{},linkInfo:{reason:'ok'}}));
let instance:ReturnType<typeof mount>|undefined;
afterEach(()=>{if(instance)unmount(instance);instance=undefined;resetStore();resetApi();delete shellActions.key;document.body.innerHTML='';location.hash='';});
it('the actual App never forwards Edit transport chords, even if legacy settings enable Edit hotkeys',()=>{
  resetStore();location.hash='#/edit';const key=vi.fn();shellActions.key=key;
  store.settings.document=defaultSettings();store.settings.document.hotkeys.inEditMode=true;
  const fetch=vi.fn(async()=>new Response('[]',{headers:{'content-type':'application/json'}}));configureApi({origin:()=> 'http://engine.invalid',fetch});
  instance=mount(App,{target:document.body});flushSync();
  for(const [code,ctrlKey] of [['Space',false],['ArrowRight',false],['Escape',false],['Space',true],['Enter',false],['Digit1',false]] as const){window.dispatchEvent(new KeyboardEvent('keydown',{code,ctrlKey,bubbles:true}));window.dispatchEvent(new KeyboardEvent('keyup',{code,ctrlKey,bubbles:true}));}
  expect(key).not.toHaveBeenCalled();expect(document.querySelector('[data-testid="edit-workspace"]')).not.toBeNull();
  for(const call of fetch.mock.calls as unknown as [string,RequestInit][])expect(call[1].method).toBe('GET');
});
it('the Edit badge counts authoritative channel entries and disappears on a real store update',()=>{
  resetStore();const air:OnAirEntry={takeSeq:1,layer:1,instanceId:'i',generation:1,label:'Graphic',graphicName:'Graphic',phase:'loaded',step:0,stepCount:1,atEnd:false,journalLen:1};
  store.playout={rev:1,serverNow:{utcUs:0,mono:{run:'test',us:0}},variables:[],show:{id:'s',name:'Show',revision:1},selected:null,tally:[],pending:{},autosave:{state:'saved'},channels:{'1':{renderer:'active',onAir:[air]},'2':{renderer:'active',onAir:[{...air,instanceId:'j'}]}}};
  instance=mount(TopBar,{target:document.body,props:{screen:'edit'}});flushSync();expect(document.querySelector('[data-testid="edit-on-air"]')?.textContent).toBe('2 ON AIR');
  const before=JSON.stringify(store.playout);(document.querySelector('[data-testid="mode-playout"]') as HTMLButtonElement).click();flushSync();expect(location.hash).toBe('#/playout');expect(JSON.stringify(store.playout)).toBe(before);
  store.playout.channels['1'].onAir=[];store.playout.channels['2'].onAir=[];flushSync();expect(document.querySelector('[data-testid="edit-on-air"]')).toBeNull();
});
