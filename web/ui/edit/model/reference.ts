import type { EditorResult } from '../../../shared/editor-ui';
import type { UploadedAsset } from '../../../shared/editor-api';
/** Local composition seam pending A0's reviewed editor-only reference routes.
 * Deliberately not an EditorService fork and never backed by runtime assetUpload. */
export interface ReferenceResources {
  upload(file: Blob, signal: AbortSignal): Promise<EditorResult<UploadedAsset>>;
  download(hash: string, signal: AbortSignal): Promise<EditorResult<Blob>>;
}
