"""M5-only disk policy, atomic receipts and verified closed-dump compaction (r20)."""
import hashlib,json,os,shutil,subprocess,tarfile,tempfile,uuid
from pathlib import Path,PurePosixPath
SERIES_MIN_FREE=60*1024**3
STEP_MIN_FREE=20*1024**3
class DiskStop(RuntimeError):
    verdict='INFRA_STOP_DISK'
    def __init__(self,available,minimum):
        self.details=dict(verdict=self.verdict,availableBytes=available,minimumBytes=minimum)
        super().__init__(self.verdict+': free evidence-volume bytes below required minimum')
def check_disk(path,minimum=STEP_MIN_FREE):
    available=shutil.disk_usage(path).free
    if available<minimum:raise DiskStop(available,minimum)
    return dict(availableBytes=available,minimumBytes=minimum)
def atomic_bytes(path,data):
    path=Path(path);temporary=None
    try:
        with tempfile.NamedTemporaryFile(mode='wb',dir=path.parent,prefix='.'+path.name+'.',suffix='.tmp',delete=False) as stream:
            temporary=Path(stream.name);stream.write(data);stream.flush();os.fsync(stream.fileno())
        os.replace(temporary,path)
    finally:
        if temporary is not None:temporary.unlink(missing_ok=True)
def atomic_json(path,value):
    path=Path(path);temporary=None
    try:
        with tempfile.NamedTemporaryFile(mode='w',encoding='utf8',dir=path.parent,prefix='.'+path.name+'.',suffix='.tmp',delete=False) as stream:
            temporary=Path(stream.name);json.dump(value,stream,indent=2);stream.write('\n');stream.flush();os.fsync(stream.fileno())
        os.replace(temporary,path)
    finally:
        if temporary is not None:temporary.unlink(missing_ok=True)
def digest(stream):
    h=hashlib.sha256()
    for block in iter(lambda:stream.read(1<<20),b''):h.update(block)
    return h.hexdigest()
def verify_archive(archive,expected):
    seen={};child=subprocess.Popen(['zstd','-dc','-q',str(archive)],stdout=subprocess.PIPE)
    try:
        with tarfile.open(fileobj=child.stdout,mode='r|') as tar:
            for member in tar:
                name=PurePosixPath(member.name)
                if name.is_absolute() or '..' in name.parts or not name.parts or name.parts[0]!='dump':raise ValueError('unsafe dump archive member')
                if member.isdir():continue
                if not member.isfile() or member.name in seen:raise ValueError('nonregular or duplicate dump member')
                stream=tar.extractfile(member)
                if stream is None:raise ValueError('unreadable dump member')
                seen[member.name]=digest(stream)
        if child.wait()!=0 or seen!=expected:raise ValueError('dump archive stream re-hash differs from manifest')
        return seen
    finally:
        if child.stdout is not None:child.stdout.close()
        if child.poll() is None:child.terminate();child.wait()
def compact_dump(directory):
    directory=Path(directory)
    if directory.name!='dump' or directory.is_symlink() or not directory.is_dir():raise ValueError('owned closed dump directory required')
    archive=directory.with_suffix('.tar.zst');manifest=directory.with_suffix('.sha256')
    if archive.exists() or manifest.exists():raise ValueError('existing dump archive/manifest; no overwrite')
    files=[]
    for path in sorted(directory.rglob('*')):
        if path.is_symlink() or (not path.is_file() and not path.is_dir()):raise ValueError('nonregular dump entry')
        if path.is_file():files.append(path)
    hashes={};before=sum(p.stat().st_size for p in files)
    for path in files:
        with path.open('rb') as stream:hashes[path.relative_to(directory.parent).as_posix()]=digest(stream)
    atomic_bytes(manifest,''.join(h+'  '+n+'\n' for n,h in sorted(hashes.items())).encode())
    pending=archive.with_name(archive.name+'.pending-'+uuid.uuid4().hex)
    env=dict(os.environ,COPYFILE_DISABLE='1')
    with pending.open('xb') as output:
        tar=subprocess.Popen(['tar','-cf','-','-C',str(directory.parent),'dump'],stdout=subprocess.PIPE,env=env)
        try:result=subprocess.run(['zstd','-3','-T4','-q','-c'],stdin=tar.stdout,stdout=output,env=env)
        finally:
            if tar.stdout is not None:tar.stdout.close()
            tar_exit=tar.wait()
        if tar_exit!=0 or result.returncode!=0:raise ValueError('closed dump archive command failed; original retained')
        output.flush();os.fsync(output.fileno())
    verify_archive(pending,hashes)
    os.replace(pending,archive)
    after=archive.stat().st_size+manifest.stat().st_size
    shutil.rmtree(directory) # explicit r20 authorization, ONLY after full stream re-hash
    return dict(verdict='PASS',bytesBefore=before,bytesAfter=after,fileCount=len(hashes),manifest=hashes,archive=archive.name,manifestFile=manifest.name,verified=True,rawRemoved=True)
