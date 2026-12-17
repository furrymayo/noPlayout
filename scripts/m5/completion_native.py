#!/usr/bin/env python3
"""Real-engine/CEF natural Designed play/stop receipts for ADR0144 r12/r13. No remote hosts.
Uses the existing owned disposable-profile and real Edit authoring helpers; never stamps frames.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import time

from api_author import build_document
from identity_native import author, engine, quiet, write


def qualify(receipt, duration_ms, elapsed):
    dispatched = receipt['dispatched']
    result = receipt['result']
    # Dispatched is an identity receipt, not the full Action; do not infer extra fields.
    assert result.get('replay', False) is False
    assert result['seq'] == dispatched['seq']
    assert result['instanceId'] == dispatched['instanceId']
    assert result['generation'] == dispatched['generation']
    assert result['statusCode'] == 200 and result['currentStep'] == 0
    if duration_ms > 4000:
        assert elapsed < 1.0, ('long natural action did not complete within 1s', elapsed)
    else:
        assert 1.8 <= elapsed <= 3.0, ('2s natural action no longer waits about 2s', elapsed)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    out = args.output
    out.mkdir(parents=True, exist_ok=False)
    binary = Path(os.environ['NOPLAYOUT_ORDINARY_ENGINE']).resolve(strict=True)
    cases: list[dict[str, object]] = []
    summary = dict(engineSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), cases=cases)
    # One ordinary engine and one renderer, no instrumented identity/recovery build.
    with engine(binary, out/'profile', out/'unused-registry.json', out/'unused-dump', out/'never-open') as (client, ctl, _origin):
        for duration in (65000, 2000):
            case = out/('segment-'+str(duration))
            case.mkdir()
            doc = build_document('F1', None, [])
            doc['name'] = 'Completion-'+str(duration)
            doc['segments'][0]['durationMs'] = duration
            if duration == 65000:
                next(segment for segment in doc['segments'] if segment['kind'] == 'out')['durationMs'] = duration
            archive, manifest, authored = author(client, doc, case/'authoring')
            assert authored['segments'][0]['durationMs'] == duration
            imported = ctl('import', case/'authoring/export.zip')
            quiet()  # A fresh graphic may allocate a CEF browser even in an existing renderer.
            loaded = ctl('load', '10', imported['manifestUrl'])
            write(case/'load-receipt.json', loaded)
            assert loaded['result']['statusCode'] == 200
            command = ['play', '10', '--goto', '0']  # No --skip, hence natural bus command.
            started = time.monotonic()
            played = ctl(*command)  # Real Host Result, not admission ACK.
            elapsed = time.monotonic() - started
            receipt = dict(durationMs=duration, wallSeconds=elapsed, command=command, play=played,
                           documentId=manifest['v_noplayout_designed']['documentId'],
                           documentRevision=manifest['v_noplayout_designed']['documentRevision'],
                           exportedSha256=hashlib.sha256(archive).hexdigest())
            write(case/'play-receipt.json', receipt)  # Retain failures before asserting.
            qualify(played, duration, elapsed)
            checkpoint = ctl('custom', '10', 'v_noplayout_checkpoint', '{}')
            write(case/'checkpoint-receipt.json', checkpoint)
            assert checkpoint['result']['statusCode'] == 200
            state = checkpoint['result']['payload']
            assert state['currentSegment']['explicitCut'] is False
            assert state['currentSegment']['segmentId'] == authored['segments'][0]['id']
            cases.append(dict(operation='play', durationMs=duration, wallSeconds=elapsed,
                                         seq=played['dispatched']['seq'], statusCode=200,
                                         currentStep=played['result']['currentStep'], explicitCut=False))
            if duration == 65000:
                out_segment = next(segment for segment in authored['segments'] if segment['kind'] == 'out')
                assert out_segment['durationMs'] == 65000
                command = ['stop', '10']  # Natural stop, no --skip; waits the real Host Result.
                started = time.monotonic()
                stopped = ctl(*command)
                stop_elapsed = time.monotonic() - started
                write(case/'stop-receipt.json', dict(durationMs=65000, wallSeconds=stop_elapsed,
                                                    command=command, stop=stopped))
                result, dispatched = stopped['result'], stopped['dispatched']
                assert result['statusCode'] == 200 and result.get('replay', False) is False
                assert all(result[key] == dispatched[key] for key in ('seq', 'instanceId', 'generation'))
                assert 3.8 <= stop_elapsed < 4.8, ('long OUT must remain visible until the 4s stop cap', stop_elapsed)
                after_stop = ctl('custom', '10', 'v_noplayout_checkpoint', '{}')
                write(case/'stop-checkpoint-receipt.json', after_stop)
                assert after_stop['result']['statusCode'] == 200
                stop_state = after_stop['result']['payload']
                assert stop_state['currentSegment']['segmentId'] == out_segment['id']
                assert stop_state['currentSegment']['explicitCut'] is False
                cases.append(dict(operation='stop', durationMs=65000, wallSeconds=stop_elapsed,
                                  seq=dispatched['seq'], statusCode=result['statusCode'], explicitCut=False))
            # The next real Load replaces this layer; the owned engine context cleans up at exit.
    assert len(cases) == 3
    write(out/'receipt.json', summary)
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
