import {expect,it} from 'vitest';
import {FrameGuard} from './preview-client';
import type {MonitorFrame} from '../../shared/editor-api';
const frame:MonitorFrame={sourceKind:'designed',leaseId:'one',requestId:'one',draftHash:'a'.repeat(64),documentRevision:1,editSequence:1,frameSeq:10,segmentId:'in',timeMs:10,raster:{width:1920,height:1080,frameRate:{numerator:60000,denominator:1001}},mediaType:'image/jpeg',frameUrl:'data:image/jpeg;base64,/9j/2Q=='};
it('invalidating a pending intent rejects old frames and retains the per-lease frame sequence floor',()=>{
  const g=new FrameGuard();g.expect(frame,1);expect(g.accept(frame,1)).toBe(true);g.invalidate();expect(g.accept({...frame,frameSeq:11},1)).toBe(false);
  g.expect({...frame,requestId:'two'},1);expect(g.accept({...frame,requestId:'two',frameSeq:9},1)).toBe(false);expect(g.accept({...frame,requestId:'two',frameSeq:11},1)).toBe(true);
});
it('raster identity compares values rather than JSON key insertion order',()=>{
  const g=new FrameGuard();g.expect(frame,1);expect(g.accept({...frame,raster:{frameRate:{denominator:1001,numerator:60000},height:1080,width:1920}},1)).toBe(true);
});
