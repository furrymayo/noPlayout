import { editorRoutes, type EditorProblem, type EditorRoute, type EditorResponse } from '../../shared/editor-api';
import type { EditorService, EditorServiceInput, EditorResult } from '../../shared/editor-ui';
import { ApiError, call } from '../lib/api';
import { fillPath, queryString, wsOrigin } from '../lib/routes';
import { store } from '../lib/store.svelte';
import type { SocketLike } from '../lib/events';
import { framesFromSocket } from './preview-client';
import { wordingNeeded } from '../wording/edit-canvas';
import { imageReference } from './model/media';

export function editorProblem(error: unknown): EditorProblem {
  if (error instanceof ApiError) return { type: 'about:blank', title: error.title, status: error.status, errors: error.errors, ...error.problem } as EditorProblem;
  return { type: 'about:blank', title: wordingNeeded.requestFailed, status: 0 };
}
export function createEditorService(): EditorService {
  async function invoke<R extends EditorRoute>(route: R, input: EditorServiceInput<R>): Promise<EditorResult<unknown>> {
    try {
      const descriptor = editorRoutes[route];
      if (descriptor.transport === 'websocket') {
        const origin = store.engine.origin;
        if (!origin) return { ok: false, error: { type: 'about:blank', status: 0, title: wordingNeeded.requestFailed } };
        const signal = input.signal;
        if (!signal) throw new Error('Editor picture consumer requires cancellation');
        const url = `${wsOrigin(origin)}${fillPath(descriptor.path, input.params)}${queryString({ token: store.engine.token ?? store.engine.accessToken })}`;
        return { ok: true, value: framesFromSocket(new WebSocket(url) as unknown as SocketLike, signal) };
      }
      const rev = input.headers?.['If-Match'];
      if (descriptor.ifMatch && (!rev || !/^"\d+"$/.test(rev))) throw new Error('Quoted editor revision required');
      let body: unknown = input.body;
      if (descriptor.contentType === 'multipart/form-data') {
        let file = (input.body as {file:Blob}).file;
        if(route==='assetUpload' && ['image/jpeg','image/webp'].includes(file.type)) {
          const signal=input.signal??new AbortController().signal;
          const decoded=await imageReference(new File([file],'asset',{type:file.type}),signal);
          signal.throwIfAborted();
          file=new File([decoded.blob],'asset.png',{type:'image/png'});
        }
        const form = new FormData(); form.append('file', file); body = form;
        if(route==='fontUpload') {
          const confirmed=(input.body as {redistributionConfirmed:boolean}).redistributionConfirmed;
          if(typeof confirmed!=='boolean')throw new Error('Explicit font confirmation required');
          form.append('redistributionConfirmed',String(confirmed));
        }
      }
      const response = await call<EditorResponse<R>>(`editor:${route}`, { params: input.params, body, signal: input.signal, ifMatch: rev?.slice(1,-1), retryHeld: false });
      return { ok: true, value: response.body };
    } catch (e) {
      // Log safe operation/status, never raw exceptions, paths, payloads or credentials.
      if (!input.signal?.aborted) console.warn('Edit request failed', route, e instanceof ApiError ? e.status : 0);
      return { ok: false, error: editorProblem(e) };
    }
  }
  // Object.fromEntries loses mapped-function inference; each entry delegates to the same
  // descriptor-driven adapter and the externally visible frozen signature remains intact.
  return Object.fromEntries(Object.keys(editorRoutes).map(route => [route, (input: EditorServiceInput<EditorRoute>) => invoke(route as EditorRoute, input)])) as unknown as EditorService;
}
