#!/usr/bin/env python3
"""M6-Mac soak kit: isolated engine/app, deterministic clocks, receiver and memory evidence."""
import argparse
import csv
import json
import math
import os
from pathlib import Path
import secrets
import shutil
import signal
import socket
import subprocess
import tempfile
import threading
import time

import s1_common as common
import soak

BUG = '019b0000-0000-7000-8000-00000000000a'

# The declared 1080p59.94 judge rate (PLAN 5.5 Mode A row) and the receiver's
# declared timeouts; the same values are passed to the oracle's CLI, so the
# harness and the receiver cannot drift apart.
RATE_NUM, RATE_DEN = 60000, 1001
WARMUP_FRAMES = 120
FIND_TIMEOUT = 30
LEAD_IN_TIMEOUT = 90
FRAME_TIMEOUT = 30
# Outer bound for the pre-epoch ready wait. The receiver's own find/lead-in/
# frame watchdogs fire first and end the process; the 60 s margin covers
# process start and stream setup.
READY_LIMIT = FIND_TIMEOUT + LEAD_IN_TIMEOUT + FRAME_TIMEOUT + 60
# Coverage alignment margin: ten frame periods (~167 ms at 60000/1001) absorbs
# the ready poll, the pre-epoch evidence save and one frame period at the
# interval's start; at its end the receiver's tail (below) keeps the capture
# running past the schedule. It is a harness margin, not a PLAN threshold, and
# cannot hide a meaningfully uncovered edge (60 s is 359x the margin).
COVERAGE_SLACK_FRAMES = 10
COVERAGE_SLACK_US = COVERAGE_SLACK_FRAMES * 1_000_000 * RATE_DEN // RATE_NUM
# The receiver judges a fixed frame count and exits once it has it, while the
# epoch starts only after the ready gate saw the warm-up (plus the ready poll
# and the evidence save). Requesting exactly the scripted interval's slots would
# end its capture just before the schedule's end on every healthy run. It is
# asked for this many extra seconds, so its capture outlasts the schedule's end
# and the closed window's suffix rule judges coverage instead of racing the
# drive loop's tick. The tail frames are judged under the same zero bar: the
# oracle judges slightly more than the scripted interval (stricter, not a
# threshold change).
RECEIVER_TAIL_SECONDS = 5
# Bounded wait, after the schedule's end, for the receiver to finish its tail,
# judge and write its report and sidecar.
RECEIVER_GRACE_SECONDS = 120
# Lines of the receiver's --stream log retained as ready evidence: the tail
# read just before the epoch, which holds the declared warm-up's fills.
READY_EVIDENCE_LINES = 400


def preflight(out):
    common.kit.check_paths(common.ROOT)
    common.refuse_foreign_processes()
    if shutil.disk_usage(out).free < 10 * 1024 ** 3:
        raise common.Failure('Soak requires at least 10 GiB free before starting')


def drive_event(api, drive, event):
    op = event['op']
    if op == 'ticker':
        return api.call('POST', '/api/v1/takeid/14/action/nextItem', {}, timeout=16)
    if drive == 'show-variable':
        return api.call('POST', '/api/v1/variables/game-clock/' + op,
                        {'value': event['value']} if op == 'set' else {}, timeout=16)
    action = {'start': 'startClock', 'stop': 'stopClock', 'set': 'setClock'}[op]
    return api.call('POST', '/api/v1/takeid/10/action/' + action,
                    {'gameClock': event['value']} if op == 'set' else {}, timeout=16)


def prepare(api, drive):
    common.setup(api, target_channel='1')
    if drive == 'api':
        # S1's clock links and hidden actions must not override the graphic's own clock.
        for field in ('gameClock', 'shotClock'):
            api.call('DELETE', '/api/v1/rundown/items/' + BUG + '/links/' + field)
        api.call('PUT', '/api/v1/rundown/items/' + BUG + '/hidden-actions', {'actionIds': []})
    for take in (10, 14):
        api.call('POST', '/api/v1/takeid/%d/take' % take, {}, timeout=16)
    imported = api.call('POST', '/api/v1/internal/ctl', {
        'op': 'import', 'path': str(common.ROOT / 'fixtures/frame-oracle')}, timeout=16)
    common.ctl(api, 'command', command={'cmd': 'load', 'layer': 10,
               'graphicUrl': imported['manifestUrl']})
    common.ctl(api, 'command', command={'cmd': 'play', 'target': {'layer': 10}})
    # This is fixture setup only, outside the measured window.
    time.sleep(3)
    return {'scorebugLayer': 1, 'tickerLayer': 5, 'oracleLayer': 10,
            'channels': 2, 'app': True}


def oracle_environment(sidecar):
    env = {k: v for k, v in os.environ.items() if not k.startswith('NOPLAYOUT_')}
    env['NOPLAYOUT_ORACLE_FRAMES_OUT'] = str(sidecar)
    return env


class Evidence:
    def __init__(self, out, raw):
        self.out = out
        self.scanner = common.load('soak_scanner', 'scripts/evidence-scan.py')
        self.deny = [socket.gethostname().encode(), str(common.ROOT).encode(),
                     str(Path.home()).encode(), str(raw).encode()]
        self.raw = raw

    def clean(self, value):
        common.kit.add_private_key(self.raw, self.deny)
        data, _ = self.scanner.redact(json.dumps(value).encode(), self.deny)
        if self.scanner.findings(data, self.deny):
            raise common.Failure('Evidence redaction failed; private raw evidence retained locally')
        return json.loads(data)

    def save(self, name, value):
        common.write_json(self.out / name, self.clean(value))

    def append(self, handle, value):
        handle.write(json.dumps(self.clean(value), sort_keys=True) + '\n')
        handle.flush()


def sample_loop(api, engine_pid, app_pid, start, stop, evidence, samples, errors):
    try:
        with (evidence.out / 'samples.jsonl').open('w') as stream, \
             (evidence.out / 'process-events.jsonl').open('w') as events:
            due = start
            while not stop.is_set():
                before = time.monotonic()
                value = soak.sample(api, engine_pid, app_pid, before - start)
                value['at'] = common.utc()
                value['sampleDurationSeconds'] = time.monotonic() - before
                if value['sampleDurationSeconds'] > 2:
                    value['errors'].append('sample acquisition exceeded 2 seconds')
                evidence.append(stream, value)
                if samples:
                    for event in soak.process_events(samples[-1], value):
                        evidence.append(events, event)
                samples.append(value)
                due += 1
                # Never synthesize catch-up samples for missed seconds.
                if time.monotonic() > due + 1:
                    due = time.monotonic() + 1
                stop.wait(max(0, due - time.monotonic()))
    except Exception as error:
        errors.append('sampler failed: ' + type(error).__name__)


def stop_receiver(child, errors):
    try:
        common.kit.stop_driver(child)
    except Exception as error:
        # Reaping races or cleanup errors must not bypass the partial verdict writer.
        errors.append('receiver cleanup: ' + type(error).__name__)


def coverage(path, start_ns, end_ns, requested):
    """Judge whether the receiver covered the scripted interval [start_ns, end_ns].

    The window closes at the schedule's end. A healthy receiver is asked for
    RECEIVER_TAIL_SECONDS of frames beyond the interval (receiver_frames), so
    its last judged arrival lands after the schedule's end: the tail frames are
    judged by the oracle but cannot extend the window or replace a missing
    beginning. A first judged arrival later than the epoch plus the bounded
    margin (an unobserved prefix) or a last judged arrival earlier than the
    schedule's end minus the margin (an unobserved tail, e.g. a capture that
    ended early) is never ok. `scheduleEndMinusLastArrivalUs` is negative when
    the capture outlasted the schedule, as it should.
    """
    first = last = None
    count = 0
    with path.open() as stream:
        for row in csv.DictReader(stream):
            arrival = int(row['arrivalUs'])
            if last is not None and arrival <= last:
                raise ValueError('non-monotone oracle arrival')
            if first is None:
                first = arrival
            last = arrival
            count += 1
    start_us, end_us = start_ns // 1000, end_ns // 1000
    return {'ok': bool(first is not None
                       and first <= start_us + COVERAGE_SLACK_US
                       and last >= end_us - COVERAGE_SLACK_US
                       and count >= math.ceil(requested * RATE_NUM / RATE_DEN)),
            'frames': count, 'firstArrivalUs': first, 'lastArrivalUs': last,
            'scheduleStartUs': start_us, 'scheduleEndUs': end_us,
            'firstArrivalMinusScheduleStartUs': None if first is None else first - start_us,
            'scheduleEndMinusLastArrivalUs': None if last is None else end_us - last,
            'slackUs': COVERAGE_SLACK_US}


def receiver_frames(seconds):
    """Judged frames requested from the receiver: the scripted interval plus
    RECEIVER_TAIL_SECONDS, so its capture outlasts the schedule's end."""
    return math.ceil((seconds + RECEIVER_TAIL_SECONDS) * RATE_NUM / RATE_DEN)


def receiver_command(binary, source, stream, seconds):
    """The strict receiver's argv: the declared judge rate, size, warm-up and
    timeouts, and the --stream log the ready gate reads."""
    return [str(binary),
            'receive', '--name', source, '--layout', 'fill-alpha', '--mode', 'A',
            '--rate', '%d/%d' % (RATE_NUM, RATE_DEN), '--size', '1920x1080',
            '--frames', str(receiver_frames(seconds)),
            '--warmup', str(WARMUP_FRAMES),
            '--find-timeout', str(FIND_TIMEOUT),
            '--lead-in-timeout', str(LEAD_IN_TIMEOUT),
            '--frame-timeout', str(FRAME_TIMEOUT), '--stream', str(stream)]


def wait_receiver_ready(rx, stream_path, interrupted):
    """Block, before the schedule's epoch, until the receiver has consumed its
    declared warm-up: WARMUP_FRAMES FILL arrivals on its `--stream` log,
    counted the receiver's way. Lead-in fills before the first readable one
    (`a` null) are skipped; from the first readable fill on, every fill counts,
    readable or not, as the receiver's warm-up does. The receiver's own
    find/lead-in/frame watchdogs bound the wait from below and end the process;
    READY_LIMIT is the outer bound.
    """
    began = time.monotonic()
    offset = 0
    warmup = 0
    started = False
    while True:
        if interrupted.is_set():
            raise common.Failure('Interrupted while aligning the receiver; partial evidence retained')
        code = rx.poll()
        if code is not None:
            raise common.Failure('Receiver exited before schedule finished (exit %d)' % code)
        try:
            with stream_path.open('rb') as stream:
                stream.seek(offset)
                data = stream.read()
        except FileNotFoundError:
            data = b''
        if data:
            if data.endswith(b'\n'):
                complete = data
            else:  # retry the in-flight final line on the next poll
                cut = data.rfind(b'\n')
                complete = data[:cut + 1]
            for line in complete.splitlines():
                if not line.strip():
                    continue
                event = json.loads(line)
                if event.get('plane') != 'fill':
                    continue
                started = started or event.get('a') is not None
                if started:
                    warmup += 1
            offset += len(complete)
        if warmup >= WARMUP_FRAMES:
            return time.monotonic() - began
        if time.monotonic() - began > READY_LIMIT:
            raise common.Failure('Receiver did not reach its declared warm-up within the bounded ready window')
        time.sleep(0.05)


def ready_evidence(stream_path):
    """The receiver's --stream tail, read before the epoch: the last
    READY_EVIDENCE_LINES complete lines (enough to hold the declared warm-up's
    fills after any lead-in) plus line counts. Only the kept lines are parsed;
    an in-flight final line without its newline is dropped."""
    with stream_path.open('rb') as stream:
        data = stream.read()
    lines = [line for line in data[:data.rfind(b'\n') + 1].splitlines() if line.strip()]
    kept = lines[-READY_EVIDENCE_LINES:]
    return {'note': 'receiver --stream tail read before the schedule epoch; raw stream discarded',
            'warmupFillsRequired': WARMUP_FRAMES, 'streamLines': len(lines),
            'keptLines': len(kept), 'events': [json.loads(line) for line in kept]}


def receiver_window_step(elapsed, seconds, rx, end_ns):
    """One drive-loop tick's receiver/window handling; returns (end_ns, done).

    The judged window closes at the first tick at or after the schedule's end.
    The run is done once the receiver has exited after that; an exit before it
    is an incomplete run. The receiver gets RECEIVER_GRACE_SECONDS after the
    end to finish its tail, judge and write its report.
    """
    if elapsed >= seconds:
        if end_ns is None:
            # Close the judged window at the schedule's end. The receiver's
            # tail frames arrive after it; they cannot extend the interval.
            end_ns = common.driver.watch_clock_ns()
        if rx is None or rx.poll() is not None:
            return end_ns, True
        if elapsed > seconds + RECEIVER_GRACE_SECONDS:
            raise common.Failure('Receiver did not finish within its bounded grace')
    elif rx is not None and rx.poll() is not None:
        raise common.Failure('Receiver exited before schedule finished')
    return end_ns, False


def run(args):
    out = args.out
    out.parent.mkdir(parents=True, exist_ok=True)
    preflight(out.parent)
    out.mkdir()  # never overwrite a previous attempt
    seed = secrets.randbits(64) if args.seed is None else args.seed
    seconds = args.minutes * 60
    schedule = soak.make_schedule(seed, seconds)
    # No timestamps, paths or clock-drive: identical seed+duration => identical file bytes.
    (out / 'schedule.json').write_bytes(soak.schedule_bytes(seed, seconds))
    print('Soak seed: %d; clock drive: %s; minutes: %g' % (seed, args.clock_drive, args.minutes), flush=True)
    print('Studio runs prove wiring only; reference qualification is a separate M2 run.', flush=True)
    raw = Path(tempfile.mkdtemp(prefix='m6-soak-'))
    evidence = Evidence(out, raw)
    engine = common.OwnedEngine(raw)
    engine.env['NOPLAYOUT_DRIVE_MODE'] = 'A'
    app, api, engine_pid, rx = None, None, None, None
    sampler, rx_log, rx_report = None, None, None
    samples, errors, oracle = [], [], None
    interrupted, sampler_stop = threading.Event(), threading.Event()
    signals = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)
    old_handlers = {sig: signal.signal(sig, lambda _s, _f: interrupted.set()) for sig in signals}
    # Headless background shells can inherit INT blocked; handler installation alone
    # does not unblock it. disk-guard uses INT so Python can retain partial evidence.
    old_mask = signal.pthread_sigmask(signal.SIG_UNBLOCK, signals)
    complete = False
    metadata = {'clockDrive': args.clock_drive, 'seed': seed, 'requestedSeconds': seconds,
                'format': '1080p59.94', 'mode': 'A', 'oracleBar': 'PLAN 5.5 zero (not D-038)',
                'samplingSeconds': 1, 'engineOnly': args.engine_only,
                'receiverRequested': not args.sampling_only, 'startedAt': common.utc()}
    try:
        if args.engine_only:
            api = engine.start()
            app, engine_pid = engine.child, engine.child.pid
        else:
            log = (raw / 'app.log').open('w')
            engine.logs.append(log)
            app = common.kit.launch_app([str(common.ROOT / 'bin/noPlayout.app/Contents/MacOS/noplayout-app')], engine.env, log)
            api, engine_pid = common.kit.discover(common.driver, engine.data, app)
        metadata.update(prepare(api, args.clock_drive))
        metadata['app'] = not args.engine_only
        if not args.sampling_only:
            # The receiver is launched before the measured schedule: its
            # discovery, lead-in and declared warm-up may not consume part of
            # the scripted interval. The epoch starts once the warm-up is
            # consumed, so the first judged frame covers the interval's start.
            health = api.call('GET', '/api/v1/health')
            source = next(c for c in health['channels'] if c['id'] == '1')['ndi']['senders'][0]['name']
            rx_report, rx_log = (raw / 'oracle.json').open('w'), (raw / 'receiver.log').open('w')
            rx_stream = raw / 'receiver-stream.jsonl'
            metadata.update(receiverFramesRequested=receiver_frames(seconds),
                            receiverTailSeconds=RECEIVER_TAIL_SECONDS)
            rx = subprocess.Popen(receiver_command(common.ROOT / 'bin/noplayout-oracle',
                                                   source, rx_stream, seconds),
                env=oracle_environment(out / 'frames.csv'), stdout=rx_report, stderr=rx_log,
                start_new_session=True)
            metadata['receiverReadyWaitSeconds'] = round(wait_receiver_ready(rx, rx_stream, interrupted), 3)
            # Retain the stream's tail through the ready gate as alignment
            # evidence; the raw stream is discarded with the temporary profile.
            evidence.save('receiver-ready.jsonl', ready_evidence(rx_stream))
        start_ns = common.driver.watch_clock_ns()
        start = time.monotonic()
        sampling_api = common.driver.Api(api.port, api.token)
        sampler = threading.Thread(target=sample_loop, args=(sampling_api, engine_pid,
            None if args.engine_only else app.pid, start, sampler_stop, evidence, samples, errors))
        sampler.start()
        with (out / 'drive-events.jsonl').open('w') as events:
            index, next_disk = 0, 0
            end_ns = None
            while not interrupted.is_set():
                elapsed = time.monotonic() - start
                if errors:
                    raise common.Failure('Sampler failed; partial evidence retained')
                if elapsed >= next_disk:
                    if shutil.disk_usage(out).free < 2 * 1024 ** 3:
                        raise common.Failure('Soak stopped at the 2 GiB free-disk floor')
                    next_disk += 30
                while index < len(schedule['events']) and schedule['events'][index]['at'] <= elapsed:
                    event = schedule['events'][index]
                    # Ownership is checked before every mutation, not inferred from a port.
                    if api.call('GET', '/api/v1/health')['engine']['pid'] != engine_pid:
                        raise common.Failure('Owned engine changed; refusing further commands')
                    response = drive_event(api, args.clock_drive, event)
                    actual = time.monotonic() - start
                    evidence.append(events, {'scheduled': event, 'elapsed': actual,
                                             'httpStatus': api.last_status, 'response': response})
                    if actual - event['at'] > 2:
                        errors.append('clock schedule delayed >2 seconds')
                    index += 1
                end_ns, complete = receiver_window_step(elapsed, seconds, rx, end_ns)
                if complete:
                    break
                interrupted.wait(.05)
        if interrupted.is_set():
            errors.append('interrupted; partial evidence retained')
        if rx is not None and rx.poll() is not None:
            metadata['receiverExit'] = rx.returncode
            rx_report.flush()
            try:
                oracle = json.loads((raw / 'oracle.json').read_text())
            except (OSError, ValueError):
                errors.append('receiver report unreadable')
            evidence.save('oracle.json', oracle or {'unavailable': True})
            try:
                cov = coverage(out / 'frames.csv', start_ns,
                               end_ns if end_ns is not None else common.driver.watch_clock_ns(),
                               seconds)
                evidence.save('oracle-coverage.json', cov)
                if not cov['ok']:
                    errors.append('oracle coverage gap')
            except (OSError, ValueError, KeyError):
                errors.append('oracle arrival sidecar unavailable')
    except Exception as error:
        errors.append(str(error) if isinstance(error, (common.Failure, common.kit.KitFailure)) else type(error).__name__)
    finally:
        sampler_stop.set()
        if sampler is not None:
            sampler.join(timeout=15)
            if sampler.is_alive():
                errors.append('sampler did not stop')
        if api is not None:
            try:
                if api.call('GET', '/api/v1/health')['engine']['pid'] == engine_pid:
                    drive_event(api, args.clock_drive, {'op': 'stop'})
            except Exception:
                errors.append('could not stop owned clock')
        if rx is not None:
            stop_receiver(rx, errors)
        for handle in (rx_report, rx_log):
            if handle:
                handle.close()
        try:
            if app is not None:
                common.kit.stop(app, api, engine_pid)
            engine.close()
            common.kit.copy_logs(raw, out, evidence.scanner, evidence.deny)
            common.kit.cleanup_profile(raw)
        except Exception as error:
            errors.append('cleanup: ' + type(error).__name__)
        if args.engine_only:
            errors.append('engine-only wiring scope omits desktop app')
        result = soak.verdict(samples, oracle, complete and not errors, seconds)
        result.update(clockDrive=args.clock_drive, seed=seed, runErrors=errors,
                      samplingOnly=args.sampling_only, engineOnly=args.engine_only)
        evidence.save('verdict.json', result)
        metadata.update(endedAt=common.utc(), complete=complete, errors=errors)
        evidence.save('run.json', metadata)
        for sig, handler in old_handlers.items():
            signal.signal(sig, handler)
        signal.pthread_sigmask(signal.SIG_SETMASK, old_mask)
    print('Soak verdict: ' + result['verdict'], flush=True)
    return 0 if result['verdict'] == 'PASS' else (130 if interrupted.is_set() else 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--clock-drive', choices=('api', 'show-variable'), default='api')
    parser.add_argument('--minutes', type=float, default=120)
    parser.add_argument('--seed', type=int)
    parser.add_argument('--out', type=Path)
    parser.add_argument('--sampling-only', action='store_true', help='explicitly omit NDI receiver; never PASS')
    parser.add_argument('--engine-only', action='store_true', help='omit desktop app for Studio wiring; never full qualification')
    args = parser.parse_args()
    if not math.isfinite(args.minutes) or args.minutes * 60 < 10:
        parser.error('--minutes must be finite and at least 1/6 (10 seconds)')
    if args.out is None:
        args.out = common.ROOT / 'results' / ('host-' + time.strftime('%Y%m%dT%H%M%SZ', time.gmtime()) + '-m6-soak')
    return run(args)


if __name__ == '__main__':
    try:
        raise SystemExit(main())
    except Exception as error:
        print('Soak startup stopped: ' + type(error).__name__, flush=True)
        raise SystemExit(1)
