"""Evidence-only closed-source dump classifier; no frame capture/qualification.

Output initialization creates empty fill/key directories and indexes before the
start_after gate. Only those containers and validated epoch metadata are allowed.
Call only after the owned source and its process group have closed.
"""
import hashlib,json,os,re,stat
from contextlib import contextmanager
from pathlib import Path

EPOCH_LIMIT=1024
EPOCH_KEYS={'monoNs','utc100ns','rateNum','rateDen'}

class DumpRefused(ValueError):pass

def require(condition,reason):
    if not condition:raise DumpRefused(reason)

@contextmanager
def opened(name,flags,parent=None):
    fd=os.open(name,flags|os.O_NOFOLLOW|os.O_NONBLOCK,dir_fd=parent)
    try:yield fd
    finally:os.close(fd)

def epoch_pairs(pairs):
    value={}
    for key,item in pairs:
        require(key not in value,'duplicate epoch key refused');value[key]=item
    return value

def classify_dump(directory):
    """Return actual byte/hash inventory or refuse; never read raw/index data."""
    spelling=os.fspath(directory)
    require(isinstance(spelling,str) and spelling.startswith('/') and all(p not in ('','.','..') for p in spelling.split('/')[1:]),'noncanonical source path refused')
    directory=Path(spelling)
    # No symlink may hide in the source path, including a parent component.
    for path in reversed((directory,*directory.parents)):
        require(stat.S_ISDIR(path.lstat().st_mode),'source ancestor is not a real directory')
    rows=[];metadata=0;empty_indexes=0;present=False
    try:
        with opened(directory,os.O_RDONLY|os.O_DIRECTORY) as source:
            try:os.stat('capture-start',dir_fd=source,follow_symlinks=False)
            except FileNotFoundError:pass
            else:raise DumpRefused('capture-start present, including broken link')
            def scan(fd,parts,kind):
                nonlocal metadata,empty_indexes
                for name in sorted(os.listdir(fd)):
                    mode=os.stat(name,dir_fd=fd,follow_symlinks=False).st_mode
                    require(not stat.S_ISLNK(mode),'dump symlink refused')
                    relative=(*parts,name)
                    if stat.S_ISDIR(mode):
                        if kind=='plane':raise DumpRefused('unexpected plane subdirectory')
                        if name in ('fill','key'):child_kind='plane'
                        else:
                            require(kind=='root' and re.fullmatch(r'g[1-9][0-9]*',name) is not None and len(name)<=11 and int(name[1:])<=0xffffffff,'unknown or noncanonical generation directory')
                            child_kind='generation'
                        with opened(name,os.O_RDONLY|os.O_DIRECTORY,fd) as child:scan(child,relative,child_kind)
                        continue
                    require(stat.S_ISREG(mode),'nonregular dump entry refused')
                    require(kind!='plane' and name in ('epoch.json','fill.jsonl','key.jsonl'),'raw or unknown dump file refused, including empty raw')
                    with opened(name,os.O_RDONLY,fd) as file:
                        info=os.fstat(file)
                        require(stat.S_ISREG(info.st_mode),'nonregular opened file refused')
                        if name=='epoch.json':
                            require(info.st_size<=EPOCH_LIMIT,'epoch exceeds bounded metadata limit')
                            data=os.read(file,EPOCH_LIMIT+1)
                            require(len(data)<=EPOCH_LIMIT and len(data)==info.st_size,'epoch read size differs')
                            try:value=json.loads(data,object_pairs_hook=epoch_pairs)
                            except (ValueError,UnicodeError):raise DumpRefused('invalid epoch JSON') from None
                            require(isinstance(value,dict) and set(value)==EPOCH_KEYS,'exact epoch object keys required')
                            require(all(type(item) is int for item in value.values()),'integer-not-bool epoch values required')
                            require((value['rateNum'],value['rateDen'])==(60000,1001),'frozen epoch rate differs')
                            metadata+=len(data)
                        else:
                            require(info.st_size==0 and os.read(file,1)==b'','nonempty frame index refused')
                            data=b'';empty_indexes+=1
                        require(os.fstat(file).st_size==len(data),'file grew during metadata check')
                    rows.append(dict(path='/'.join(relative),bytes=len(data),sha256=hashlib.sha256(data).hexdigest()))
            try:mode=os.stat('dump',dir_fd=source,follow_symlinks=False).st_mode
            except FileNotFoundError:pass # Non-dumping reference has no dump root.
            else:
                require(stat.S_ISDIR(mode),'dump root must be a real directory')
                present=True
                with opened('dump',os.O_RDONLY|os.O_DIRECTORY,source) as dump:scan(dump,('dump',),'root')
    except OSError:raise DumpRefused('dump filesystem inspection refused') from None
    return dict(totalBytes=sum(row['bytes'] for row in rows),metadataBytes=metadata,
                rawFrameFiles=0,rawFrameBytes=0,emptyIndexFiles=empty_indexes,
                triggerAbsent=True,dumpPresent=present,files=rows,qualification=False,
                scope='setup metadata only; non-evidentiary, not capture or qualification')
