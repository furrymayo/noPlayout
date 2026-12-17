// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { validateReference, validateFontFile, referenceMetadata } from './media';
describe('U1 reference/font edge bounds',()=>{
  it('accepts image or video still input but not SVG, HTML, arbitrary URLs or unbounded files',()=>{
    expect(validateReference(new File(['x'],'ref.png',{type:'image/png'}))).toBe('image');
    expect(validateReference(new File(['x'],'ref.mp4',{type:'video/mp4'}))).toBe('video');
    expect(()=>validateReference(new File(['<svg/>'],'x.svg',{type:'image/svg+xml'}))).toThrow();
    expect(()=>validateReference({size:129*1024*1024,type:'video/mp4'})).toThrow();
  });
  it('reference metadata is fixed 50%, separate from assets and rejects decoded pixel bombs',()=>{
    expect(referenceMetadata('a'.repeat(64),1920,1080)).toEqual({hash:'a'.repeat(64),mediaType:'image/png',extension:'png',opacity:0.5});
    expect(()=>referenceMetadata('a'.repeat(64),8192,8192)).toThrow();
  });
  it('only separately imported TTF/OTF files with explicit licence confirmation are uploaded',()=>{
    expect(()=>validateFontFile(new File(['x'],'font.woff2'),true)).toThrow();
    expect(()=>validateFontFile(new File(['x'],'font.ttc'),true)).toThrow();
    expect(()=>validateFontFile(new File(['x'],'font.ttf'),false)).toThrow();
    expect(()=>validateFontFile(new File(['x'],'font.ttf'),true)).not.toThrow();
  });
});
