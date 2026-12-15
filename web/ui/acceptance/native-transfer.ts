// M2-only compiled UI scenario; no document mutation, auth changes or direct native bypass.
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {call} from '../lib/api';
import type {PlayoutSnapshot} from '../lib/types';
import type {Health} from '../health';
import {panels as W} from '../wording/edit-panels';
import {run,locate,type Action} from './driver';
export const NATIVE_STEPS=['before','cancel','folder','zip','exists','reveal'] as const;
// Declared test-graphic progression cadence, NOT a playout/recovery tolerance.
export const NATIVE_CADENCE_MS=1000;
const pause=(ms:number)=>new Promise<void>(r=>setTimeout(r,ms));
const control=(target:string)=>`u2-export-dialog::${target}`;
async function gesture(action:Action,wait=5000){const rows=await run([action],wait);if(rows.some(r=>r.status!=='passed'))throw new Error('native control unavailable: '+action.target);}
export async function runNative(){
  const actions:Record<string,unknown>[]=[];let status='passed',reason:string|undefined,alive=true,pump:Promise<void>|undefined,observerFailure=false,writingSeen=false;
  const emit=(kind:string,values:Record<string,number>={})=>invoke('m5_native_emit',{row:{kind,atMs:performance.now(),...values}});
  const checkpoint=(op:string,namedExists=false)=>invoke('m5_native_check',{op,writingSeen,namedExists});
  const stop=await listen<{phase:string}>('noplayout-native-transfer',({payload})=>{if(payload.phase==='writing')writingSeen=true;});
  try{
    await invoke('m5_native_ready');
    await invoke('m5_picker_preflight');
    const initial=(await call<PlayoutSnapshot>('playout',{retryHeld:false,signal:AbortSignal.timeout(NATIVE_CADENCE_MS)})).body;
    const ids=[...new Set(initial.tally.map(item=>item.takeId))].slice(0,2);
    if(ids.length!==2)throw new Error('two isolated rundown test graphics are required');
    let nextTake=0,take=0,observedSeq=0;
    pump=(async()=>{
      while(alive){
        const started=performance.now();let takeAckMs=0;
        try{
          if(started>=nextTake){const sent=performance.now();await call('takeidTake',{params:{n:String(ids[take++%2])},retryHeld:false,signal:AbortSignal.timeout(NATIVE_CADENCE_MS)});takeAckMs=performance.now()-sent;nextTake=started+500;}
          const sent=performance.now();
          const [health,playout]=await Promise.all([call<Health>('health',{retryHeld:false,signal:AbortSignal.timeout(NATIVE_CADENCE_MS)}),call<PlayoutSnapshot>('playout',{retryHeld:false,signal:AbortSignal.timeout(NATIVE_CADENCE_MS)})]);
          const loaded=Object.values(playout.body.channels).flatMap(ch=>ch.onAir).filter(item=>item.phase==='loaded');
          const paints=health.body.renderer.paints;
          if(paints===null)throw new Error('output progression not observable');
          if(loaded.length)observedSeq=Math.max(observedSeq,...loaded.map(item=>item.takeSeq));
          await emit('sample',{apiRttMs:performance.now()-sent,paints,takeSeq:observedSeq,takeAckMs});
        }catch{observerFailure=true;}
        await pause(Math.max(0,100-(performance.now()-started)));
      }
    })();
    await pause(500);await emit('baseline-start');await pause(5000);await emit('baseline-end');
    if(observerFailure)throw new Error('native baseline API/output observation failed');
    await checkpoint('before');
    await gesture({kind:'click',target:'edit-export'});
    await gesture({kind:'input',target:control('u2-export-name'),value:'M5-native-check'});
    await gesture({kind:'click',target:control('u2-export-prepare')});
    await gesture({kind:'expect',target:control('u2-export-download'),text:''},125000);
    for(const op of ['cancel','folder','zip','exists'] as const){
      writingSeen=false;
      if(op==='zip')await gesture({kind:'check',target:control('u2-export-zip'),checked:true});
      else await gesture({kind:'click',target:control('u2-export-folder')});
      await emit(op+'-start');
      // Waiter first: WKWebView may suspend the click continuation while its sheet opens.
      const chosen=invoke('m5_picker',{asset:op==='cancel'?'native-cancel':'native-destination'});void chosen.catch(()=>{});
      await gesture({kind:'click',target:control('u2-export-download')});
      const pickerPath=await chosen;
      await gesture({kind:'expect',target:control('u2-export-download'),text:''},125000);
      const dialog=locate('u2-export-dialog')[0];const error=dialog?.querySelector('[role="alert"]')?.textContent??'';
      const namedExists=op==='exists'&&error===W.nativeExists('M5-native-check');
      if((op==='exists'&&!namedExists)||(op!=='exists'&&error))throw new Error('native export outcome differs from required step');
      await checkpoint(op,namedExists);await emit(op+'-end');
      actions.push({step:op,verdict:'PASS',pickerPath});
      if(observerFailure)throw new Error('API/output observation failed during native export');
    }
    await gesture({kind:'click',target:control('u2-export-cancel')});
    const selected=document.querySelector('[data-testid="u2-library"] li.selected [data-testid^="u2-library-select-"]') as HTMLElement|null;
    const id=selected?.dataset.testid?.slice('u2-library-select-'.length);
    if(!id)throw new Error('selected indexed library resource is missing');
    await gesture({kind:'click',target:'u2-library-menu-'+id});
    await emit('reveal-start');await gesture({kind:'click',target:'u2-library-reveal-'+id});
    await pause(5000);
    if(locate('u2-native-reveal-error').length)throw new Error('native Reveal failed');
    await checkpoint('reveal');await emit('reveal-end');await pause(200);
    actions.push({step:'reveal',verdict:'PASS'});
    if(observerFailure)throw new Error('API/output observation failed during Reveal');
  }catch{status='failed';reason='native transfer controls, checkpoint or no-hang observation failed; see retained samples/audit';}
  finally{alive=false;if(pump)await pump;stop();}
  return{status,reason,actions};
}
