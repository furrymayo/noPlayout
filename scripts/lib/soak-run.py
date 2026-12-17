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
import format_load

BUG = '019b0000-0000-7000-8000-00000000000a'


def preflight(out):
    common.kit.check_paths(common.ROOT)
    common.refuse_foreign_processes()
    if shutil.disk_usage(out).free < 10 * 1024 ** 3:
        raise common.Failure('Soak requires at least 10 GiB free before starting')


def drive_event(api, drive, event, take_offset=0):
    op = event['op']
    if op == 'ticker':
        return api.call('POST', '/api/v1/takeid/%d/action/nextItem' % (14 + take_offset), {}, timeout=16)
    if drive == 'show-variable':
        return api.call('POST', '/api/v1/variables/game-clock/' + op,
                        {'value': event['value']} if op == 'set' else {}, timeout=16)
    action = {'start': 'startClock', 'stop': 'stopClock', 'set': 'setClock'}[op]
    return api.call('POST', '/api/v1/takeid/%d/action/%s' % (10 + take_offset, action),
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


def coverage(path, start_ns, end_ns, requested, num=60000, den=1001):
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
    return {'ok': bool(first is not None and start_ns // 1000 <= first <= last <= end_ns // 1000
                       and count >= math.ceil(requested * num / den)),
            'frames': count, 'firstArrivalUs': first, 'lastArrivalUs': last,
            'sampleStartUs': start_ns // 1000, 'sampleEndUs': end_ns // 1000}


def run(args, format_plan=None):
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
    engine.env['NOPLAYOUT_DRIVE_MODE'] = format_plan['mode'] if format_plan else 'A'
    group = format_load.Receivers(format_plan, raw, out) if format_plan else None
    viewers, viewer_states, receiver_results = None, {}, {}
    start, start_ns = time.monotonic(), common.driver.watch_clock_ns()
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
    if format_plan:
        metadata.update(plan=format_plan, format=format_plan['row'], mode=format_plan['mode'],
                        oracleBar=format_plan['oracleRow'], referenceM2Declared=args.reference_m2)
        evidence.save('plan.json', format_plan)
    try:
        if group is not None and not args.sampling_only:
            group.reference(interrupted, evidence, oracle_environment)
        if args.engine_only:
            api = engine.start()
            app, engine_pid = engine.child, engine.child.pid
        else:
            log = (raw / 'app.log').open('w')
            engine.logs.append(log)
            app = common.kit.launch_app([str(common.ROOT / 'bin/noPlayout.app/Contents/MacOS/noplayout-app')], engine.env, log)
            api, engine_pid = common.kit.discover(common.driver, engine.data, app)
        if format_plan:
            version_file = common.ROOT / 'VERSION'
            metadata['kitVersion'] = version_file.read_text().strip() if version_file.exists() else 'unavailable'
            metadata['configuration'] = format_load.configure(api, engine_pid, format_plan)
            metadata.update(format_load.prepare(api, format_plan, args.clock_drive))
            viewers = format_load.PreviewClients(api, format_plan)
            viewers.ready(interrupted)
        else:
            metadata.update(prepare(api, args.clock_drive))
        metadata['app'] = not args.engine_only
        start_ns = common.driver.watch_clock_ns()
        start = time.monotonic()
        sampling_api = common.driver.Api(api.port, api.token)
        sampler = threading.Thread(target=sample_loop, args=(sampling_api, engine_pid,
            None if args.engine_only else app.pid, start, sampler_stop, evidence, samples, errors))
        sampler.start()
        if group is not None and not args.sampling_only:
            group.start(api.call('GET', '/api/v1/health'), oracle_environment)
        elif not args.sampling_only:
            health = api.call('GET', '/api/v1/health')
            source = next(c for c in health['channels'] if c['id'] == '1')['ndi']['senders'][0]['name']
            rx_report, rx_log = (raw / 'oracle.json').open('w'), (raw / 'receiver.log').open('w')
            rx = subprocess.Popen([str(common.ROOT / 'bin/noplayout-oracle'),
                'receive', '--name', source, '--layout', 'fill-alpha', '--mode', 'A',
                '--rate', '60000/1001', '--size', '1920x1080',
                '--frames', str(math.ceil(seconds * 60000 / 1001)), '--warmup', '120',
                '--find-timeout', '30', '--lead-in-timeout', '90', '--frame-timeout', '30'],
                env=oracle_environment(out / 'frames.csv'), stdout=rx_report, stderr=rx_log,
                start_new_session=True)
        with (out / 'drive-events.jsonl').open('w') as events:
            index, next_disk = 0, 0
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
                    response = (format_load.drive_all(api, args.clock_drive, event, format_plan, drive_event)
                                if format_plan else drive_event(api, args.clock_drive, event))
                    actual = time.monotonic() - start
                    evidence.append(events, {'scheduled': event, 'elapsed': actual,
                                             'httpStatus': api.last_status, 'response': response})
                    if actual - event['at'] > 2:
                        errors.append('clock schedule delayed >2 seconds')
                    index += 1
                if elapsed >= seconds:
                    if (group is not None and (args.sampling_only or group.done())) or (group is None and (rx is None or rx.poll() is not None)):
                        complete = True
                        break
                    if elapsed > seconds + 120:
                        raise common.Failure('Receiver did not finish within its bounded grace')
                elif (rx is not None and rx.poll() is not None) or (group is not None and group.exited()):
                    raise common.Failure('Receiver exited before schedule finished')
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
                cov = coverage(out / 'frames.csv', start_ns, common.driver.watch_clock_ns(), seconds)
                evidence.save('oracle-coverage.json', cov)
                if not cov['ok']:
                    errors.append('oracle coverage gap')
            except (OSError, ValueError, KeyError):
                errors.append('oracle arrival sidecar unavailable')
    except Exception as error:
        errors.append(str(error) if isinstance(error, (common.Failure, common.kit.KitFailure)) else type(error).__name__)
    finally:
        end, end_ns = time.monotonic(), common.driver.watch_clock_ns()
        sampler_stop.set()
        if sampler is not None:
            sampler.join(timeout=15)
            if sampler.is_alive():
                errors.append('sampler did not stop')
        if api is not None:
            try:
                if api.call('GET', '/api/v1/health')['engine']['pid'] == engine_pid:
                    if format_plan:
                        format_load.drive_all(api, args.clock_drive, {'op': 'stop'}, format_plan, drive_event)
                    else:
                        drive_event(api, args.clock_drive, {'op': 'stop'})
            except Exception:
                errors.append('could not stop owned clock')
        if rx is not None:
            stop_receiver(rx, errors)
        if group is not None:
            group.close(errors)
            receiver_results = group.collect(start_ns, end_ns, coverage, evidence, errors)
        if viewers is not None:
            try:
                viewer_states = viewers.close(start, end)
            except Exception as error:
                errors.append('preview cleanup: ' + type(error).__name__)
                viewer_states = viewers.states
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
        result = (format_load.report(format_plan, samples, receiver_results, viewer_states,
                  complete, errors, args.engine_only, args.reference_m2) if format_plan else
                  soak.verdict(samples, oracle, complete and not errors, seconds))
        result.update(clockDrive=args.clock_drive, seed=seed, runErrors=errors,
                      samplingOnly=args.sampling_only, engineOnly=args.engine_only)
        evidence.save('verdict.json', result)
        if format_plan:
            (out / 'REPORT.md').write_text(format_load.markdown(evidence.clean(result)))
        metadata.update(endedAt=common.utc(), complete=complete, errors=errors)
        evidence.save('run.json', metadata)
        for sig, handler in old_handlers.items():
            signal.signal(sig, handler)
        signal.pthread_sigmask(signal.SIG_SETMASK, old_mask)
    print('Soak verdict: ' + result['verdict'], flush=True)
    return 0 if result['verdict'] in ('PASS', 'pass') else (130 if interrupted.is_set() else 1)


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
