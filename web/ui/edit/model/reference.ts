import type { EditorResult, EditorService } from '../../../shared/editor-ui';
import type { UploadedAsset } from '../../../shared/editor-api';
import { wordingNeeded } from '../../wording/edit-canvas';
/** Local composition seam for the reviewed editor-only reference routes.
 * Deliberately not an EditorService fork and never backed by runtime assetUpload. */
export interface ReferenceResources {
  upload(file: Blob, signal: AbortSignal): Promise<EditorResult<UploadedAsset>>;
  download(hash: string, signal: AbortSignal): Promise<EditorResult<Blob>>;
}
export function referenceResources(service:EditorService):ReferenceResources|undefined {
  // Partial embedding services must never fall back to runtime assetUpload.
  if(typeof service.referenceUpload!=='function'||typeof service.referenceDownload!=='function')return;
  return {
    upload(file,signal){
      if(file.type!=='image/png'||file.size<=0||file.size>16*1024*1024)return Promise.resolve({ok:false,error:{type:'about:blank',status:0,title:wordingNeeded.unsupportedImage}});
      return service.referenceUpload({body:{file:new File([file],'reference.png',{type:'image/png'})},signal});
    },
    download(hash,signal){return service.referenceDownload({params:{hash},signal});},
  };
}
