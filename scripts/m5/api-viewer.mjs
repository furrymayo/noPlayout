// Production editor-frame credit consumer, not a renderer or a simulated paint.
// Token is read only from this run's fresh private profile and is never logged.
import {readFileSync,appendFileSync} from 'node:fs';
const [port,profile,lease,revision,output]=process.argv.slice(2);
const token=readFileSync(profile+'/engine.token','utf8').trim();
const origin='http://127.0.0.1:'+port;
const path='/api/v1/editor/preview/leases/'+encodeURIComponent(lease);
const socket=new WebSocket(origin.replace('http:','ws:')+path+'/frames?token='+encodeURIComponent(token));
let pending=false;
const timer=setInterval(async()=>{
  if(pending)return;pending=true;
  try{
    const response=await fetch(origin+path+'/renew',{method:'POST',headers:{'content-type':'application/json','x-noplayout-token':token},body:JSON.stringify({kind:'renew',leaseId:lease,documentRevision:Number(revision),editSequence:1,requestId:'viewer-renew'}),signal:AbortSignal.timeout(5000)});
    if(!response.ok)throw new Error('renew failed');
  }catch{console.error('owned editor viewer renewal failed');process.exit(2);}finally{pending=false;}
},1000);
socket.addEventListener('open',()=>{console.log('READY');socket.send('next');});
socket.addEventListener('message',event=>{
  try{
    const frame=JSON.parse(String(event.data));
    appendFileSync(output,JSON.stringify(Object.fromEntries(['sourceKind','leaseId','documentRevision','requestId','editSequence','draftHash','frameSeq','segmentId','timeMs','raster'].map(k=>[k,frame[k]])))+'\n');
    socket.send('next');
  }catch{console.error('owned editor viewer rejected frame');process.exit(3);}
});
socket.addEventListener('error',()=>{console.error('owned editor viewer connection failed');process.exit(4);});
socket.addEventListener('close',()=>{clearInterval(timer);process.exit(0);});
