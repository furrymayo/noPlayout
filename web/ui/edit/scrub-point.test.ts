// @vitest-environment happy-dom
import {expect,it,vi} from 'vitest';
import type {EditorService} from '../../shared/editor-ui';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import {EditorWorkspace} from './store.svelte';
it('offline scrub changes only the UI point and rejects stale document/revision/sequence and invalid positions',async()=>{
  const document=structuredClone(example) as Document,seek=vi.fn();
  const service={documentGet:async()=>({ok:true,value:{id:document.id,document,revision:2}}),previewSeek:seek} as unknown as EditorService;
  const w=new EditorWorkspace(service,()=>1);await w.select({documentId:document.id,elementIds:[]});
  const point={documentId:document.id,documentRevision:2,editSequence:0,segmentId:'in',timeMs:125};
  w.setScrubPoint(point);expect(w.scrubPoint).toEqual(point);expect(w.selection.segmentId).toBe('in');expect(seek).not.toHaveBeenCalled();expect(w.draft?.dirty).toBe(false);
  for(const wrong of [{documentId:'other'},{documentRevision:1},{editSequence:1},{segmentId:'missing'},{timeMs:-1},{timeMs:Infinity},{timeMs:501}]){w.setScrubPoint({...point,...wrong});expect(w.scrubPoint).toEqual(point);}
});
