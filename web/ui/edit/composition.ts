// Canonical U1 Save-guard contract; U2 imports it here. Other panel/service types
// come from U2's single integrated composition entry, never structural copies.
import type {EditorPanels,FieldsProps,TimelineProps,TransferProps} from './panels';
export type SaveGuard=()=>Promise<boolean>;
export type RegisterSaveGuard=(guard:SaveGuard)=>()=>void;
export const SAVE_GUARD_CONTEXT='noplayout.edit.registerSaveGuard';
export type FieldsCompositionProps=FieldsProps;
export type TimelineCompositionProps=TimelineProps;
export type TransferCompositionProps=TransferProps;
export type Panels=Partial<EditorPanels>;
