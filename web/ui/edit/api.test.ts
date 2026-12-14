// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../lib/api';
import { createEditorService } from './api';
import example from '../../../fixtures/designed/contract-example/document.json';
import type { Document } from '../../shared/designed';
beforeEach(resetApi);
describe('U1 frozen service over the existing client', () => {
  it('uses encoded ids, exactly quoted If-Match, structured conflict issues, no on-air request', async () => {
    const fetch = vi.fn(async (_url: RequestInfo | URL, _opts?: RequestInit) => new Response(JSON.stringify({ type: 'about:blank', title: 'Conflict', status: 409, currentRevision: 5, issues: [{ reasonCode: 'stale', reason: 'Changed', where: 'Document' }] }), { status: 409, headers: { 'content-type': 'application/problem+json' } }));
    configureApi({ origin: () => 'http://engine.invalid', fetch });
    const r = await createEditorService().documentSave({ params: { id: 'a/b' }, headers: { 'If-Match': '"4"' }, body: example as Document });
    expect(fetch).toHaveBeenCalledOnce(); expect(fetch.mock.calls[0]?.[0]).toBe('http://engine.invalid/api/v1/editor/documents/a%2Fb');
    expect((fetch.mock.calls[0] as unknown as [string, RequestInit])[1].headers).toMatchObject({ 'if-match': '"4"' });
    expect(r).toMatchObject({ ok: false, error: { status: 409, currentRevision: 5, issues: [{ reasonCode: 'stale' }] } });
  });
  it('preserves binary downloads as Blob and multipart uploads as one file part', async () => {
    const fetch = vi.fn(async (_url: RequestInfo | URL, opts?: RequestInit) => opts?.method === 'GET' ? new Response(new Uint8Array([1,2,3]), { headers: { 'content-type': 'image/png' } }) : new Response('{}', { headers: { 'content-type': 'application/json' } }));
    configureApi({ origin: () => 'http://engine.invalid', fetch }); const service = createEditorService();
    const result = await service.captureDownload({ params: { captureId: 'one' } });
    expect(result.ok && result.value instanceof Blob).toBe(true);
    const file = new Blob(['png']); await service.assetUpload({ body: { file } });
    expect((fetch.mock.calls[1][1]?.body as FormData).get('file')).toBeInstanceOf(Blob);
    expect(fetch.mock.calls[1][1]?.headers).not.toHaveProperty('content-type');
  });
  it('does not turn missing routes or aborted requests into successful placeholders', async () => {
    configureApi({ origin: () => 'http://engine.invalid', fetch: vi.fn(async () => new Response('', { status: 404 })) });
    expect(await createEditorService().fontsList({})).toMatchObject({ ok: false, error: { status: 404 } });
  });
});
