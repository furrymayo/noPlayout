#!/usr/bin/env python3
"""Read-only ADR reservation inventory; write only an explicit new destination."""
import argparse
import json
from pathlib import Path
import re
import subprocess
from typing import Any

ROOT=Path(__file__).resolve().parents[2]

def inventory(root=ROOT)->dict[str,Any]:
    def git(*args):return subprocess.check_output(['git',*args],cwd=root,text=True)
    refs=git('for-each-ref','--format=%(refname)','refs/heads','refs/remotes').splitlines()
    used=set();inventories={};worktrees={}
    def reserve(files):
        used.update(int(match[1]) for name in files if (match:=re.search(r'docs/adr/(\d{4})-',name)))
    for ref in refs:
        files=git('ls-tree','-r','--name-only',ref,'--','docs/adr').splitlines()
        inventories[ref]=files;reserve(files)
    for line in git('worktree','list','--porcelain').splitlines():
        if not line.startswith('worktree '):continue
        path=line[len('worktree '):]
        if not Path(path).is_dir():continue
        files=subprocess.check_output(['git','-C',path,'ls-files','--cached','--others','--exclude-standard','--','docs/adr/'],text=True).splitlines()
        worktrees[path]=files;reserve(files)
    return dict(next=max(used,default=0)+1,refs=inventories,worktrees=worktrees)

def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output',type=Path,help='new inventory JSON destination (required; never overwritten)')
    args=parser.parse_args(argv)
    if args.output.exists() or args.output.is_symlink():parser.error('output already exists; choose a new destination')
    result=inventory()
    try:
        with args.output.open('x',encoding='utf-8') as stream:
            stream.write(json.dumps(result,indent=2)+'\n')
    except FileExistsError:parser.error('output already exists; choose a new destination')
    print(json.dumps(dict(next=result['next'],refsChecked=len(result['refs']))))
    return 0

if __name__=='__main__':raise SystemExit(main())
