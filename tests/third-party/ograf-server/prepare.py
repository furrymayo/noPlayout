#!/usr/bin/env python3
"""Materialize Robin's pinned third-party source recipe. No image runs/deploys.
Network occurs ONLY for the explicit prepare invocation; no CI integration.
"""
import argparse
import hashlib
import json
from pathlib import Path,PurePosixPath
import subprocess
import zipfile

COMMIT='7a5bc8876d434df1cc3d05624c865aa8dfab39d2'
BASE='node:24-alpine@sha256:c20202e30389495313c0525dea9595a486ff2b09dda6bdf40bf95706e2498a54'

def validate_export(source):
    with zipfile.ZipFile(source) as archive:
        names=archive.namelist()
        if len(names)>10000 or sum(i.file_size for i in archive.infolist())>256*1024*1024:raise ValueError('oversized export')
        if len(names)!=len(set(names)):raise ValueError('duplicate export entry')
        for name in names:
            path=PurePosixPath(name)
            if path.is_absolute() or '..' in path.parts or '\\' in name or ':' in name:raise ValueError('unsafe export entry')
        if sum(n.endswith('.ograf.json') for n in names)!=1:raise ValueError('F7 needs exactly one *.ograf.json manifest')
        return names

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('destination',type=Path)
    args=parser.parse_args();destination=args.destination
    if destination.exists():raise ValueError('source destination must not exist')
    subprocess.run(['git','clone','--no-checkout','https://github.com/SuperFlyTV/ograf-server.git',str(destination)],check=True)
    subprocess.run(['git','-C',str(destination),'checkout','--detach',COMMIT],check=True)
    actual=subprocess.check_output(['git','-C',str(destination),'rev-parse','HEAD'],text=True).strip()
    if actual!=COMMIT:raise ValueError('source identity mismatch')
    archive=destination.parent/(destination.name+'-source.tar')
    subprocess.run(['git','-C',str(destination),'archive','--format=tar','--output',str(archive.resolve()),COMMIT],check=True)
    lock=destination/'yarn.lock';licence=destination/'LICENSE'
    if not lock.is_file() or not licence.is_file():raise ValueError('missing upstream licence or lockfile')
    manifest=dict(commit=actual,sourceArchiveSha256=hashlib.sha256(archive.read_bytes()).hexdigest(),
                  lockSha256=hashlib.sha256(lock.read_bytes()).hexdigest(),licence='LICENSE',
                  licenceSha256=hashlib.sha256(licence.read_bytes()).hexdigest(),base=BASE,
                  evidence='source-only; not F7 playback or offline CI')
    (destination.parent/(destination.name+'-identity.json')).write_text(json.dumps(manifest,indent=2)+'\n')
    print(json.dumps(manifest))
if __name__=='__main__':main()
