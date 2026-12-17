// UI lane geometry only. This never evaluates Designed time or issues commands.
export function timePercent(timeMs:number,durationMs:number):number {
  if(!Number.isFinite(timeMs)||!Number.isFinite(durationMs)||durationMs<=0)return 0;
  return Math.min(100,Math.max(0,timeMs/durationMs*100));
}
