// PROPOSED app-only capabilities (ADR 0146; do not integrate without Caleb approval).
// The engine prepares immutable bytes; the shell chooses a destination/resolves ids.
import {invoke} from '@tauri-apps/api/core';
import {inTauri} from '../../lib/app';
import {panels as W} from '../../wording/edit-panels';
import type {EditorResult} from '../../../shared/editor-ui';
import type {NativeEditorService} from '../panels/interfaces';

function failure(detail:string,nativeTarget?:string):EditorResult<void>{return{ok:false,error:{type:'about:blank',title:detail,status:503,kind:'failed',nativeTarget}};}
const cancelled=():EditorResult<void>=>({ok:false,error:{type:'about:blank',title:W.failed,status:499,kind:'failed',cancelled:true}});

export function createNativeEditorService():NativeEditorService|undefined{
  if(!inTauri())return undefined;
  return{
    available:true,
    async reveal({resourceId},signal){
      if(signal.aborted)return cancelled();
      // E2's opaque local resource key, never a JS-supplied path.
      if(!/^library-[a-f0-9]{64}$/.test(resourceId))return failure(W.failed);
      try{const outcome=await invoke<unknown>('reveal_editor_resource',{resourceId});return signal.aborted?cancelled():outcome===null?{ok:true,value:undefined}:failure(W.failed);}
      catch{return failure(W.failed);}
    },
    async materialize({artifactId,fileName,zip},signal){
      if(signal.aborted)return cancelled();
      try{
        const outcome=await invoke<unknown>('export_to_folder',{artifactId,fileName,zip});
        if(signal.aborted||outcome==='cancelled')return cancelled();
        return outcome==='written'?{ok:true,value:undefined}:failure(W.downloadFailed);
      }catch(error){
        const expected=zip?`${fileName}.zip`:fileName;
        // Only the exact requested basename can be displayed. Never expose an OS
        // destination, raw native diagnostic, or an untrusted exception string.
        const exists=typeof error==='object'&&error!==null&&'code'in error&&error.code==='exists'&&'target'in error&&error.target===expected&&!/[\\/:\u0000-\u001f]/.test(expected);
        return failure(W.downloadFailed,exists?expected:undefined);
      }
    },
  };
}
