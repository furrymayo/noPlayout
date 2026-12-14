// Test-only download observation. The normal UI still prepares/downloads the real artifact;
// only its final anchor navigation is retained in the owned sandbox instead of Downloads.
export function captureDownload(store:(base64:string)=>Promise<void>){
  const blobs=new Map<string,Blob>();
  const create=URL.createObjectURL, revoke=URL.revokeObjectURL;
  let resolve!:()=>void,reject!:(error:Error)=>void;
  const result=new Promise<void>((yes,no)=>{resolve=yes;reject=no;});void result.catch(()=>{});
  URL.createObjectURL=(blob:Blob)=>{const url=create.call(URL,blob);blobs.set(url,blob);return url;};
  URL.revokeObjectURL=(url:string)=>{blobs.delete(url);revoke.call(URL,url);};
  const observe=(event:MouseEvent)=>{
    const anchor=event.target instanceof Element?event.target.closest('a[download]'):null;
    if(!(anchor instanceof HTMLAnchorElement))return;
    event.preventDefault();
    const blob=blobs.get(anchor.href);
    void(async()=>{
      if(!blob||blob.type!=='application/zip'||blob.size>2*1024*1024)throw new Error('download is not a bounded real export ZIP');
      const bytes=new Uint8Array(await blob.arrayBuffer());let raw='';
      for(let at=0;at<bytes.length;at+=16384)raw+=String.fromCharCode(...bytes.subarray(at,at+16384));
      await store(btoa(raw));resolve();
    })().catch(error=>reject(error instanceof Error?error:new Error('export retention failed')));
  };
  document.addEventListener('click',observe,true);
  return {
    async wait(){let timer:ReturnType<typeof setTimeout>|undefined;try{await Promise.race([result,new Promise<never>((_,no)=>{timer=setTimeout(()=>no(new Error('no real export download observed')),15000);})]);}finally{clearTimeout(timer);}},
    dispose(){document.removeEventListener('click',observe,true);URL.createObjectURL=create;URL.revokeObjectURL=revoke;blobs.clear();},
  };
}
