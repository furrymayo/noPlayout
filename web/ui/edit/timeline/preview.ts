import type { DraftContext } from '../../../shared/editor-ui';
import type { PreviewDraftIdentity, PreviewStatus } from '../../../shared/editor-api';
import { freshId } from '../fields/model';
export function previewIdentity(draft: DraftContext, status: PreviewStatus | undefined): PreviewDraftIdentity | undefined {
  if (status?.state !== 'running' || status.sourceKind !== 'designed' || status.documentRevision !== draft.documentRevision || status.editSequence !== draft.editSequence) return undefined;
  return { leaseId: status.leaseId, documentRevision: draft.documentRevision, editSequence: draft.editSequence, draftHash: status.draftHash, requestId: freshId('preview') };
}
