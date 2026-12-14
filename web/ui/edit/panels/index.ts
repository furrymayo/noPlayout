import DataFieldsPane from './DataFieldsPane.svelte';
import TimelinePane from './TimelinePane.svelte';
import LibraryPane from './LibraryPane.svelte';
import CodedPane from './CodedPane.svelte';
import ImportExportDialogs from './ImportExportDialogs.svelte';
import FontImport from '../fields/FontImport.svelte';
import { formatLinkImpact } from '../fields/links';
import { createLinkImpactService } from '../fields/link-service';
export { DataFieldsPane, TimelinePane, LibraryPane, CodedPane, ImportExportDialogs, FontImport, formatLinkImpact, createLinkImpactService };
export { default as FieldLinkTag } from '../fields/FieldLinkTag.svelte';
export { default as LinkReview } from '../fields/LinkReview.svelte';
export { default as LinkSaveConfirm } from '../fields/LinkSaveConfirm.svelte';
export { decodeLinkImpact, LINK_IMPACT_ROUTE } from '../fields/link-service';
export type { LinkImpactTransport } from '../fields/link-service';
export type { MachineBrokenUse, LinkImpact, LinkedUse, BrokenUse, LinkImpactService, RegisterSaveGuard, FormatLinkImpact } from '../fields/links';
export type { GuardProps, FieldsProps, TimelineProps, CodedProps, TransferProps, LibraryProps, NativeEditorService, ExportContext } from './interfaces';
/** One real composition entry. The shell may derive Partial<EditorPanels> for test injection. */
export const editorPanels = { LibraryPane, DataFieldsPane, TimelinePane, CodedPane, ImportExportDialogs, FontImport, createLinkImpactService, formatLinkImpact };
export type EditorPanels = typeof editorPanels;
