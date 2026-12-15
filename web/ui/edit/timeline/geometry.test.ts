import {expect,it} from 'vitest';
import trackSource from './TrackEditor.svelte?raw';
import timelineSource from '../panels/TimelinePane.svelte?raw';
// The module is deliberately absent on the reviewed head: this is the new UI-only
// mapping seam, not engine time evaluation or scheduling.
const modules=import.meta.glob<{timePercent:(timeMs:number,durationMs:number)=>number}>('./geometry.ts',{eager:true});
it('B1 exposes one UI time-to-lane mapping used by ruler and diamonds',()=>{
 const geometry=modules['./geometry.ts'];expect(geometry).toBeDefined();
 for(const [time,duration,percent]of [[0,1000,0],[250,1000,25],[1000,1000,100],[0,0,0]])expect(geometry.timePercent(time,duration)).toBe(percent);
 expect(trackSource).toContain('timePercent(k.timeMs, durationMs)');
 expect(timelineSource).toContain('timePercent(scrub, segment.durationMs)');
});
