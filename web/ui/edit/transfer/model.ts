import type { ExportChecklist, Issue, PortableFile } from '../../../shared/editor-api';
import {panels as W} from '../../wording/edit-panels';
import { insist } from '../fields/model';
export type IssuesSource = 'import'|'save'|'preview';
export function exportAllowed(c: ExportChecklist): boolean { return !!c && c.manifestValid === 'pass' && c.noExternalDependencies === 'pass' && c.thumbnailRendered === 'pass' && c.fontEmbedding === 'pass'; }
export function fontFallbackAllowed(c: ExportChecklist): boolean { return c.manifestValid === 'pass' && c.noExternalDependencies === 'pass' && c.thumbnailRendered === 'pass' && c.fontEmbedding === 'warning'; }
export function importReport(issues: Issue[]): string {
  return issues.map(i => `${i.where}: ${i.reason}${i.technical ? `\n${i.technical}` : ''}${i.schemaPath !== undefined ? `\n${i.schemaPath || W.wholeManifest}` : ''}`).join('\n\n');
}
export const MAX_TRANSFER_BYTES = 64 * 1024 * 1024;
export async function portableFiles(files: File[], signal?: AbortSignal): Promise<PortableFile[]> {
  insist(files.length > 0 && files.length <= 4096 && files.reduce((n, f) => n + f.size, 0) <= MAX_TRANSFER_BYTES);
  const seen = new Set<string>(), root = files[0].webkitRelativePath.split('/')[0];
  const paths = files.map(file => {
    const parts = file.webkitRelativePath.split('/');
    insist(parts.length > 1 && parts[0] === root && parts.every(p => p.length > 0 && p !== '.' && p !== '..' && !/[\\:\u0000-\u001f]/.test(p)));
    const path = parts.slice(1).join('/'); insist(!seen.has(path.toLowerCase())); seen.add(path.toLowerCase()); return path;
  });
  const entries: PortableFile[] = [];
  // Sequential reads avoid an unbounded Promise.all/base64 allocation burst.
  for (let i = 0; i < files.length; i++) {
    insist(!signal?.aborted); const bytes = new Uint8Array(await files[i].arrayBuffer()); insist(!signal?.aborted);
    let binary = ''; for (let j = 0; j < bytes.length; j += 8192) binary += String.fromCharCode(...bytes.subarray(j, j + 8192));
    entries.push({ path: paths[i], bytesBase64: btoa(binary) });
  }
  return entries;
}
export function safeFilename(name: string): string { return name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, '-').slice(0, 120).replace(/^\.+/, '') || 'graphic'; }
export function safeThumbnail(url?: string): string | undefined {
  // E provides contained API/library URLs, never user file:/script:/external URLs.
  if (!url || !/^\/(?:api\/v1\/|library\/)/.test(url) || /[\\\u0000-\u001f]/.test(url) || url.split('/').includes('..')) return undefined;
  return url;
}
