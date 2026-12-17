"""Acceptance-only cadence diagnostics. Observed changes are NOT a timing gate or cause."""
KEYS=('fixture','revision','action','segment')
METHODS=dict(hook='matching identity trace; distinct (inc,paintSeq); first output-slot timecode per observed paint',ordinary='raw FILL SHA-256 content-change proxy per output slot; identical content can hide paints',rate='(distinct observations - 1) / first-to-last distinct output timecode span',timecodeUnit='100 ns',gate=False,causeAttributed=False)

def _stats(rows,token):
    changes=[];last=None;seen=set()
    for row in rows:
        if type(row.get('k')) is not int or type(row.get('tc')) is not int:raise ValueError('cadence needs real integer output slot/timecode')
        if last is not None and (row['k']<=last['k'] or row['tc']<=last['tc']):raise ValueError('cadence slots/timecodes must strictly increase; gaps are allowed')
        value=token(row)
        if value not in seen:changes.append(row);seen.add(value)
        last=row
    gaps=[(b['tc']-a['tc'])/10 for a,b in zip(changes,changes[1:])]
    span=(changes[-1]['tc']-changes[0]['tc'])/10 if len(changes)>1 else None
    return dict(status='RECORDED' if rows else 'NOT_YET_EXERCISED',observedSlots=len(rows),distinctCount=len(changes),observedSpanUs=span,
                changesPerSecond=(len(changes)-1)*1000000/span if span else None,maxGapUs=max(gaps) if gaps else None,
                firstSlot=rows[0]['k'] if rows else None,lastSlot=rows[-1]['k'] if rows else None,
                gate=False,causeAttributed=False,rateDefinition=METHODS['rate'],timecodeUnit=METHODS['timecodeUnit'])

def identity_cadence(rows,identity):
    matched=[r for r in rows if 'decoded' in r and all(r['decoded'].get(k)==identity[k] for k in KEYS)]
    def paint(row):
        if type(row.get('inc')) is not int or type(row.get('paintSeq')) is not int:raise ValueError('cadence needs actual paint metadata, not an inferred paint sequence')
        return row['inc'],row['paintSeq']
    result=_stats(matched,paint)
    result.update(method=METHODS['hook'],identity=identity,distinctPaintCount=result['distinctCount'],distinctPaintsPerSecond=result['changesPerSecond'],maxInterPaintGapUs=result['maxGapUs'])
    return result

def fill_cadence(rows):
    # Count CHANGES, not unique global image values: an A->B->A animation has 3.
    # Retain repeated output slots for span/validation, but give each contiguous
    # equal-image run the same token. It is not a renderer paint counter.
    sequence=[];change=-1;previous=None
    for row in rows:
        if not isinstance(row.get('fillSha256'),str) or not row['fillSha256']:raise ValueError('ordinary cadence requires actual raw FILL hashes')
        if row['fillSha256']!=previous:change+=1;previous=row['fillSha256']
        sequence.append(dict(row,changeId=change))
    result=_stats(sequence,lambda r:r['changeId'])
    result.update(method=METHODS['ordinary'],distinctFillCount=result['distinctCount'],distinctFillChangesPerSecond=result['changesPerSecond'],maxInterFillChangeGapUs=result['maxGapUs'])
    return result
