#!/usr/bin/env python3
"""Deterministic CC0 generic authoring inputs, NOT sampled/rendered evidence."""
from pathlib import Path
import struct
import zlib
ROOT=Path(__file__).resolve().parents[2]/'fixtures/designed/acceptance/inputs'
def png(width,height,colour):
    def chunk(kind,data):
        return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
    rows=b''.join(b'\0'+bytes(colour)*width for _ in range(height))
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',width,height,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(rows,9))+chunk(b'IEND',b'')
if __name__=='__main__':
    ROOT.mkdir(parents=True,exist_ok=True)
    for name,w,h,rgba in [('image-a.png',64,32,(32,96,224,255)),('image-b.png',32,64,(224,64,32,255))]:
        destination=ROOT/name
        if destination.exists():raise ValueError('input already exists; do not overwrite fixture bytes')
        destination.write_bytes(png(w,h,rgba))
