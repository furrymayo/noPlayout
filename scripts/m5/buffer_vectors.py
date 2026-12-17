"""UNIT boundary vectors computed by the existing acquisition predicate, never pixels."""
import json
from receiver_adapter import acquisition_eligible


def vectors():
    rows=[]
    for duration,targets in [(65000000,[0,10000000,65000000]),(1000000,[0,250000,500000,750000,1000000])]:
        for num,den in [(60000,1001),(60,1),(25,1)]:
            nominal=(1000000*den)//num
            for i,target in enumerate(targets):
                next_target=targets[i+1] if i+1<len(targets) else None
                points={0,250000,250001,duration,duration+1,target}
                for edge in (target-nominal,target+nominal,target+250000,(next_target-nominal) if next_target else duration):
                    points.update(max(0,edge+d) for d in (-2,-1,0,1,2))
                for time in sorted(points):
                    patch=dict(fixture=1,revision=1,action=2,segment=1,timeUs=time)
                    rows.append(dict(time=time,target=target,duration=duration,num=num,den=den,next=next_target,eligible=acquisition_eligible(patch,1,1,1,target,duration,num,den,action=2,next_target=next_target)))
    return rows

if __name__=='__main__':print(json.dumps(vectors()))
