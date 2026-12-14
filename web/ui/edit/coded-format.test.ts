// @vitest-environment happy-dom
import {afterEach,expect,it,vi} from 'vitest';
import {EditorWorkspace} from './store.svelte';
import {store,resetStore} from '../lib/store.svelte';
import {defaultSettings} from '../settings/fixtures';
import type {EditorService} from '../../shared/editor-ui';
const turns=async()=>{for(let i=0;i<10;i++)await Promise.resolve();};
afterEach(()=>{vi.useRealTimers();resetStore();});
it('coded preview uses configured raster/rate, not a hard-coded development format',async()=>{
  vi.useFakeTimers();store.settings.document=defaultSettings();store.settings.document.channels[0].format={width:1280,height:720,rateNum:50,rateDen:1};
  const previewStart=vi.fn<EditorService['previewStart']>(async c=>({ok:true,value:{...c.body,sourceKind:'coded',leaseId:'coded',state:'starting'}}));
  const service={previewStart,previewLoadCoded:async()=>({ok:false,error:{type:'about:blank',title:'Unavailable',status:503}}),previewFrames:async()=>({ok:true,value:{async *[Symbol.asyncIterator](){}}}),previewStop:async()=>({ok:true,value:{}})} as unknown as EditorService;
  const w=new EditorWorkspace(service,()=>1);w.coded={row:{kind:'coded',id:'local',name:'Coded',revision:1,warnings:[],usedInRundownItems:0},metadata:{name:'Coded',defaults:{}},detail:{id:'local',manifestId:'coded',name:'Coded',current:'a'.repeat(64),manifestUrl:'graphic/manifest.json',versions:[],thumbnails:[],manifest:{id:'coded',name:'Coded'}},editSequence:0,dirty:false};
  w.setVisible(true);await turns();expect(previewStart.mock.calls[0][0].body.raster).toEqual({width:1280,height:720,frameRate:{numerator:50,denominator:1}});w.setVisible(false);
});
