"""Descriptive receiver/observer slot coverage; no timing/pixel gate or cause inference."""
import json
from pathlib import Path
from capture_storage import atomic_json

def summarize(indices):
    for plane in ('fill','key'):
        previous=None
        for row in indices[plane]:
            k=row.get('k')
            if type(k) is not int or k<0 or (previous is not None and k<=previous):raise ValueError('coverage slots must be nonnegative and strictly increasing')
            previous=k
    slots=[r['k'] for rows in indices.values() for r in rows]
    low=min(slots) if slots else None;high=max(slots) if slots else None;expected=max(slots)-min(slots)+1 if slots else None
    planes={}
    for plane in ('fill','key'):
        planes[plane]=dict(observedSlots=len(indices[plane]),expectedSlots=expected,coverageFraction=len(indices[plane])/expected if expected else None,receiverDroppedFrames=None,receiverDroppedFramesStatus='not exposed by raw observer transport; SDK performance availability is documented separately, never inferred from absent slots')
    return dict(status='RECORDED' if slots else 'NOT_YET_EXERCISED',gate=False,causeAttributed=False,firstEnvelopeSlot=low,lastEnvelopeSlot=high,expectedDefinition='inclusive union-plane observed slot envelope; unobserved leading/trailing capture slots are unknown',planes=planes)

def record(case):
    try:
        paths=list((case/'dump').rglob('fill.jsonl'))
        if len(paths)!=1:raise ValueError('owned coverage index missing or ambiguous')
        indices={}
        for plane in ('fill','key'):
            data=paths[0].with_name(plane+'.jsonl').read_text();last=data.rfind('\n')
            indices[plane]=[json.loads(line) for line in data[:last].splitlines() if line] if last>=0 else []
        result=summarize(indices)
    except (OSError,ValueError,KeyError,TypeError) as error:result=dict(status='UNAVAILABLE',reason=str(error),gate=False,causeAttributed=False)
    atomic_json(case/'receiver-coverage.json',result)
    return result
