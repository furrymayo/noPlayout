// D15: macOS sheet export; Reveal on every desktop platform. PR remains proposed.
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {inTauri} from '../../lib/app';
import {freshId} from '../fields/model';
import {panels as W} from '../../wording/edit-panels';
import type {EditorResult} from '../../../shared/editor-ui';
import type {NativeEditorService} from '../panels/interfaces';

export function nativeErrorMessage(code:unknown,fallback:string=W.nativeUnavailable):string{
  const messages={busy:W.nativeBusy,finishing:W.nativeFinishing,pickerParent:W.nativeParent,pickerUnavailable:W.nativePickerUnavailable,pickerFailed:W.nativePickerFailed,download:W.nativeFetch,fetchTimeout:W.nativeFetchTimeout,write:W.nativeWrite,timeout:W.nativeTimeout,unavailable:W.nativeUnavailable,unsupported:W.nativeFolderPlatforms,name:W.nativeName,archive:W.nativeArchive,revealMissing:W.nativeRevealMissing,revealSpawn:W.nativeRevealSpawn,revealFailed:W.nativeRevealFailed,revealTimeout:W.nativeRevealTimeout};
  return typeof code==='string'&&Object.hasOwn(messages,code)?messages[code as keyof typeof messages]:fallback;
}
function failure(nativeCode:unknown,nativeTarget?:string):EditorResult<void>{const detail=nativeErrorMessage(nativeCode);return{ok:false,error:{type:'about:blank',title:detail,status:503,kind:'failed',nativeCode,nativeTarget}};}
const cancelled=():EditorResult<void>=>({ok:false,error:{type:'about:blank',title:W.failed,status:499,kind:'failed',cancelled:true}});
const codeOf=(error:unknown)=>{const code=typeof error==='object'&&error!==null&&'code'in error?error.code:undefined;return typeof code==='string'&&/^(busy|finishing|pickerParent|pickerUnavailable|pickerFailed|download|fetchTimeout|write|timeout|unavailable|unsupported|name|archive|revealMissing|revealSpawn|revealFailed|revealTimeout|exists)$/.test(code)?code:undefined;};
interface Phase {requestId:string;phase:'choosing'|'writing';budgetMs:number}

export function createNativeEditorService():NativeEditorService|undefined{
  if(!inTauri())return undefined;
  return{
    available:true,
    folderExportAvailable:/^(Mac|Win)/.test(navigator.platform),
    async reveal({resourceId},signal){
      if(signal.aborted)return cancelled();
      // E2's opaque local resource key, never a JS-supplied path.
      if(!/^library-[a-f0-9]{64}$/.test(resourceId))return failure('revealMissing');
      let timer:ReturnType<typeof setTimeout>|undefined;
      try{
        const outcome=await Promise.race([invoke<unknown>('reveal_editor_resource',{resourceId}),new Promise<never>((_,reject)=>{timer=setTimeout(()=>reject({code:'revealTimeout'}),10000);})]);
        return signal.aborted?cancelled():outcome===null?{ok:true,value:undefined}:failure('revealFailed');
      }catch(error){return failure(codeOf(error));}finally{clearTimeout(timer);}
    },
    async materialize({artifactId,fileName,zip,byteLength},signal,onPhase){
      if(signal.aborted)return cancelled();
      if(!/^(Mac|Win)/.test(navigator.platform))return failure('unsupported');
      const requestId=freshId('native');let timer:ReturnType<typeof setTimeout>|undefined,unlisten:(()=>void)|undefined,finished=false;
      let endWatchdog!:(error:unknown)=>void;
      const watchdog=new Promise<never>((_,reject)=>{endWatchdog=reject;});
      try{
        onPhase?.('choosing');
        // Bound event-listener setup BEFORE invoking any picker. Once invoke is
        // sent, choosing has no timer, even if its phase acknowledgement is late.
        timer=setTimeout(()=>endWatchdog({code:'unavailable'}),5000);
        const registration=listen<Phase>('noplayout-native-transfer',({payload})=>{
          if(payload.requestId!==requestId)return;
          if(payload.phase==='choosing')return;
          if(payload.phase==='writing'){
            onPhase?.('writing');clearTimeout(timer);
            // No picker timer. Once writing starts, an IPC failure still cannot
            // leave sticky UI forever. Only Rust's CAS may promise no publication;
            // the JS fallback truthfully reports "still finishing" instead.
            const budget=Number.isFinite(payload.budgetMs)?Math.min(124000,Math.max(0,payload.budgetMs)):124000;
            timer=setTimeout(()=>endWatchdog({code:'finishing'}),budget+1000);
          }
        }).then(stop=>{if(finished)stop();return stop;});
        unlisten=await Promise.race([registration,watchdog]);
        clearTimeout(timer);
        const outcome=await Promise.race([invoke<unknown>('export_to_folder',{artifactId,fileName,zip,byteLength,requestId}),watchdog]);
        if(signal.aborted||outcome==='cancelled'||outcome==='dismissed')return cancelled();
        return outcome==='written'?{ok:true,value:undefined}:failure('unavailable');
      }catch(error){
        const expected=zip?`${fileName}.zip`:fileName;
        // Only the exact requested basename can be displayed. Never expose an OS
        // destination, raw native diagnostic, or an untrusted exception string.
        const exists=typeof error==='object'&&error!==null&&'code'in error&&error.code==='exists'&&'target'in error&&error.target===expected&&!/[\\/:\u0000-\u001f]/.test(expected);
        return failure(codeOf(error),exists?expected:undefined);
      }finally{finished=true;clearTimeout(timer);unlisten?.();}
    },
  };
}
