// @vitest-environment happy-dom
import {describe,expect,it} from 'vitest';
import {captureDownload} from './downloads.ts';
describe('owned export download capture (logic only)',()=>{
  it('observes the ordinary anchor and preserves actual bytes without writing Downloads',async()=>{
    let saved='';const original=URL.createObjectURL;
    const capture=captureDownload(async bytes=>{saved=bytes;});
    const url=URL.createObjectURL(new Blob(['PK\x03\x04'],{type:'application/zip'}));
    const anchor=document.createElement('a');anchor.href=url;anchor.download='graphic.zip';document.body.append(anchor);
    const allowed=anchor.dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true}));
    await capture.wait();expect(allowed).toBe(false);expect(atob(saved)).toBe('PK\x03\x04');
    capture.dispose();expect(URL.createObjectURL).toBe(original);anchor.remove();URL.revokeObjectURL(url);
  });
  it('rejects a non-export download rather than manufacturing an artifact',async()=>{
    const capture=captureDownload(async()=>{throw new Error('must not store');});
    const anchor=document.createElement('a');anchor.href=URL.createObjectURL(new Blob(['not zip'],{type:'text/plain'}));anchor.download='bad.zip';document.body.append(anchor);
    anchor.dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true}));
    await expect(capture.wait()).rejects.toThrow('real export ZIP');capture.dispose();anchor.remove();
  });
});
