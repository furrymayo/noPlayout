import type { EditorState } from '../../../shared/designed';
export function validateReference(file: Pick<File,'size'|'type'>): 'image'|'video' {
  if (file.size <= 0) throw new Error('Empty reference');
  if (['image/png','image/jpeg','image/webp'].includes(file.type) && file.size <= 16*1024*1024) return 'image';
  if (['video/mp4','video/quicktime','video/webm'].includes(file.type) && file.size <= 128*1024*1024) return 'video';
  throw new Error('Unsupported reference');
}
export function referenceMetadata(hash:string,width:number,height:number): NonNullable<EditorState['referenceImage']> {
  checkPixels(width,height); if(!/^[0-9a-f]{64}$/.test(hash))throw new Error('Invalid reference identity');
  return {hash,mediaType:'image/png',extension:'png',opacity:0.5};
}
export function checkPixels(width:number,height:number):void {
  if(!Number.isSafeInteger(width)||!Number.isSafeInteger(height)||width<=0||height<=0||width>8192||height>8192||width*height>16777216)throw new Error('Reference raster exceeds bounds');
}
export function validateFontFile(file: Pick<File,'name'|'size'>, confirmed:boolean):void {
  if(!confirmed || !/\.(ttf|otf)$/i.test(file.name) || file.size<=0 || file.size>16*1024*1024)throw new Error('Unsupported or unconfirmed font');
}
/** Only source-media conversion uses WebKit canvas. Graphic pixels always come from CEF. */
export function stillPng(source: CanvasImageSource, width:number,height:number):Promise<Blob> {
  checkPixels(width,height);const canvas=document.createElement('canvas');canvas.width=width;canvas.height=height;
  const context=canvas.getContext('2d');if(!context)throw new Error('Reference conversion unavailable');
  context.drawImage(source,0,0,width,height);
  return new Promise((resolve,reject)=>canvas.toBlob(blob=>{canvas.width=canvas.height=0;if(blob && blob.size<=16*1024*1024)resolve(blob);else reject(new Error('Reference conversion failed'));},'image/png'));
}
export async function imageReference(file:File,signal:AbortSignal):Promise<{blob:Blob;width:number;height:number}> {
  if(validateReference(file)!=='image')throw new Error('Image required');
  const url=URL.createObjectURL(file),image=new Image();
  try {
    await new Promise<void>((resolve,reject)=>{
      const done=(ok:boolean)=>{clearTimeout(timer);signal.removeEventListener('abort',abort);image.onload=image.onerror=null;if(ok)resolve();else reject(new Error('Reference decode failed'));};
      const abort=()=>done(false),timer=setTimeout(()=>done(false),5000);image.onload=()=>done(true);image.onerror=()=>done(false);signal.addEventListener('abort',abort,{once:true});image.src=url;if(signal.aborted)abort();
    });
    const width=image.naturalWidth,height=image.naturalHeight;const blob=await stillPng(image,width,height);return {blob,width,height};
  } finally {image.src='';URL.revokeObjectURL(url);}
}
