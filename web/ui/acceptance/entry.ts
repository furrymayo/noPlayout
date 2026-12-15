import { invoke } from '@tauri-apps/api/core';
import { run } from './driver.ts';
import { execute, scenarios, f4Linked, type Execution, type PickerPath } from './scenarios.ts';
import {runBehaviours} from './behaviours';

// Compiled ids only. No generic eval/remote-run API, document reducer or API authoring.
const flags=window as unknown as {__NOPLAYOUT_M5_BOOTSTRAP__?:boolean;__NOPLAYOUT_M5_SCENARIO__?:string};
if(flags.__NOPLAYOUT_M5_BOOTSTRAP__){
  void(async()=>{
    const rows=await run([{kind:'click',target:'show-menu-button'},{kind:'expect',target:'show-menu',text:'New'},{kind:'click',target:'show-menu-button'}]);
    await invoke('m5_acceptance_finish',{report:{scenario:'bootstrap',evidence:'real-tauri-shell-gestures',passed:rows.length===3&&rows.every(r=>r.status==='passed'),rows}});
  })();
}else if(flags.__NOPLAYOUT_M5_SCENARIO__){
  void(async()=>{
    const scenario=flags.__NOPLAYOUT_M5_SCENARIO__!;
    if(scenario==='native-transfer'){
      const {runNative}=await import('./native-transfer');
      const result=await runNative().catch(()=>({status:'failed',reason:'native scenario initialization failed',actions:[]}));
      await invoke('m5_scenario_finish',{report:{scenario,evidence:'real-tauri-control-sequence',...result}});return;
    }
    let result:Execution={status:'blocked',reason:'compiled scenario unavailable',actions:[]};
    try{
      if(Object.hasOwn(scenarios,scenario)||scenario==='F4-linked'||scenario==='behaviours'){
        const sequence=scenario==='F4-linked'?f4Linked.author():scenarios[scenario as keyof typeof scenarios];
        if(scenario==='behaviours'||sequence.some(action=>action.kind==='picker')){
          try{await invoke('m5_picker_preflight');}catch(error){
            result={status:'blocked',reason:'native picker preflight: '+String(error),actions:[]};
            await invoke('m5_scenario_finish',{report:{scenario,evidence:'real-tauri-control-sequence',...result}});return;
          }
        }
        const picker=async(target:string,asset:string)=>{
          // Start the native waiter before opening the real input; WKWebView may suspend
          // page JS while its picker is open. System Events touches only that owned sheet.
          const selected=invoke<PickerPath>('m5_picker',{asset});void selected.catch(()=>{});
          const rows=await run([{kind:'click',target}]);
          if(rows.some(r=>r.status==='failed'))throw new Error('native file input unavailable');
          const receipt=await selected;
          if(target==='u2-field-image-upload'){
            const ready=await run([{kind:'expect',target,text:''}]);
            if(ready.some(r=>r.status==='failed'))throw new Error('image upload did not finish');
          }
          return receipt;
        };
        result=scenario==='behaviours'?await runBehaviours(picker):await execute(sequence,picker);
      }
    }catch(error){result.status='failed';result.reason=String(error);}
    await invoke('m5_scenario_finish',{report:{scenario,evidence:'real-tauri-control-sequence',...result}});
  })();
}
