"""M6-Mac format/load plans. Python 3.9 stdlib; no product defaults changed."""
import copy
import math
import time
import json
import threading
import subprocess
import socket

import s1_common as common


class Receivers:
    """D-050 receiver machinery: real geometry, own codec reference, no D-038 exceptions."""
    def __init__(self, plan, raw, out):
        self.plan, self.raw, self.out = plan, raw, out
        self.children, self.handles = {}, []
        self.reference_path = None

    def reference(self, interrupted, evidence, environment):
        fmt = self.plan['format']
        rate = '%d/%d' % (fmt['rateNum'], fmt['rateDen'])
        size = '%dx%d' % (fmt['width'], fmt['height'])
        name = 'NOPLAYOUT M6 Reference'
        base = [str(common.ROOT / 'bin/noplayout-oracle')]
        identity = ['--name', name, '--layout', 'fill-alpha', '--fill', 'unshaped',
                    '--rate', rate, '--size', size]
        sender = receiver = None
        path = self.raw / 'alpha-reference.json'
        try:
            with (self.raw / 'reference.log').open('w') as log, path.open('w') as report_file:
                sender = subprocess.Popen(base + ['send-ref'] + identity + ['--frames', '0'],
                    stdin=subprocess.PIPE, stdout=log, stderr=log,
                    env=environment(self.raw / 'reference-frames.csv'), start_new_session=True)
                receiver = subprocess.Popen(base + ['receive'] + identity + ['--mode', 'A',
                    '--frames', '300', '--warmup', '120', '--find-timeout', '30',
                    '--lead-in-timeout', '30', '--frame-timeout', '15'],
                    stdout=report_file, stderr=log, env=environment(self.raw / 'reference-frames.csv'),
                    start_new_session=True)
                deadline = time.monotonic() + 120
                while receiver.poll() is None:
                    if interrupted.wait(.05) or time.monotonic() >= deadline:
                        raise common.Failure('Codec reference interrupted/timed out')
                if receiver.returncode not in (0, 1):
                    raise common.Failure('Codec reference unavailable (NDI runtime/receiver); no row pass')
            value = json.loads(path.read_text())
            fields = value.get('receiver', {})
            if (fields.get('width'), fields.get('height'), fields.get('rateNum'), fields.get('rateDen')) != (
                    fmt['width'], fmt['height'], fmt['rateNum'], fmt['rateDen']):
                raise common.Failure('Codec reference geometry/rate mismatch')
            # The receiver validates all ramp steps on --alpha-reference. Reference
            # timing failures are informational (same rule as RUN-FORMATS.command).
            evidence.save('alpha-reference.json', value)
            self.reference_path = path
        finally:
            cleanup_errors = []
            for child in (receiver, sender):
                if child is not None:
                    try:
                        if child is sender and child.stdin:
                            child.stdin.close()
                    except Exception as error:
                        cleanup_errors.append(type(error).__name__)
                    try:
                        common.kit.stop_driver(child)
                    except Exception as error:
                        cleanup_errors.append(type(error).__name__)
            if cleanup_errors:
                raise common.Failure('Codec reference cleanup incomplete: ' + ', '.join(cleanup_errors))

    def start(self, health, environment):
        if self.reference_path is None:
            raise common.Failure('Codec reference missing')
        for channel in health['channels']:
            cid = channel['id']
            report_file = (self.raw / ('oracle-' + cid + '.json')).open('w')
            log = (self.raw / ('receiver-' + cid + '.log')).open('w')
            self.handles.extend((report_file, log))
            source = channel['ndi']['senders'][0]['name']
            self.children[cid] = subprocess.Popen(receiver_command(self.plan, source) +
                ['--alpha-reference', str(self.reference_path)],
                env=environment(self.out / ('frames-' + cid + '.csv')),
                stdout=report_file, stderr=log, start_new_session=True)

    def done(self):
        return bool(self.children) and all(child.poll() is not None for child in self.children.values())

    def exited(self):
        return any(child.poll() is not None for child in self.children.values())

    def close(self, errors):
        for child in self.children.values():
            try:
                common.kit.stop_driver(child)
            except Exception as error:
                errors.append('receiver cleanup: ' + type(error).__name__)
        for handle in self.handles:
            handle.close()

    def collect(self, start_ns, end_ns, coverage, evidence, errors):
        results = {}
        for cid, child in self.children.items():
            value = {'mode': self.plan['mode'], 'exit': child.returncode}
            try:
                value['report'] = json.loads((self.raw / ('oracle-' + cid + '.json')).read_text())
                value['coverage'] = coverage(self.out / ('frames-' + cid + '.csv'), start_ns, end_ns,
                    self.plan['requestedSeconds'], self.plan['format']['rateNum'], self.plan['format']['rateDen'])
            except (OSError, ValueError, KeyError):
                errors.append('receiver report/arrival sidecar unavailable: ' + cid)
            results[cid] = value
            evidence.save('oracle-' + cid + '.json', value)
        return results


def prepare(api, plan, drive):
    common.setup(api, target_channel='1')
    original = api.call('GET', '/api/v1/rundown')['items']
    all_items = list(original)
    for n in range(2, plan['channels'] + 1):
        items = copy.deepcopy(original)
        for item in items:
            item['id'] = common.driver.stable_id(n * 256 + item['takeId'])
            item['takeId'] += 100 * (n - 1)
            item['target']['channelId'] = str(n)
        api.call('POST', '/api/v1/rundown/edits', {'op': 'insert', 'items': items,
                 'position': {'groupId': None, 'after': None}})
        all_items.extend(items)
    if drive == 'api':
        for item in all_items:
            if item['takeId'] % 100 != 10:
                continue
            for field in ('gameClock', 'shotClock'):
                api.call('DELETE', '/api/v1/rundown/items/' + item['id'] + '/links/' + field)
            api.call('PUT', '/api/v1/rundown/items/' + item['id'] + '/hidden-actions', {'actionIds': []})
    imported = api.call('POST', '/api/v1/internal/ctl', {
        'op': 'import', 'path': str(common.ROOT / 'fixtures/frame-oracle')}, timeout=16)
    for n in range(1, plan['channels'] + 1):
        offset = 100 * (n - 1)
        for take in (1, 10, 14):
            api.call('POST', '/api/v1/takeid/%d/take' % (take + offset), {}, timeout=16)
        api.call('POST', '/api/v1/takeid/%d/cue' % (11 + offset), {}, timeout=16)
        for command in ({'cmd': 'load', 'layer': 10, 'graphicUrl': imported['manifestUrl']},
                        {'cmd': 'play', 'target': {'layer': 10}}):
            api.call('POST', '/api/v1/internal/ctl', {'op': 'command', 'channel': str(n),
                     'command': command}, timeout=16)
    time.sleep(3)  # same fixture-settle interval as S, outside measured window
    return {'channels': plan['channels'], 'scorebugLayer': 1, 'sponsorLayer': 2,
            'tickerLayer': 5, 'oracleLayer': 10, 'previewTakeIds': [11 + 100*i for i in range(plan['channels'])]}


def drive_all(api, drive, event, plan, drive_event):
    if drive == 'show-variable' and event['op'] != 'ticker':
        return [drive_event(api, drive, event)]
    return [drive_event(api, drive, event, take_offset=100*i) for i in range(plan['channels'])]


def receiver_command(plan, source):
    fmt = plan['format']
    return [str(common.ROOT / 'bin/noplayout-oracle'), 'receive', '--name', source,
            '--layout', 'fill-alpha', '--mode', plan['mode'],
            '--rate', '%d/%d' % (fmt['rateNum'], fmt['rateDen']),
            '--size', '%dx%d' % (fmt['width'], fmt['height']), '--frames', str(plan['frames']),
            '--warmup', '120', '--find-timeout', '30', '--lead-in-timeout', '90', '--frame-timeout', '30']


def preview_loop(port, token, channel, stop, state, transports=None, seconds=1800):
    ws = None
    try:
        ws = common.driver.probe.WebSocket(port, '/ws/monitor/' + channel + '/preview', token)
        if transports is not None:
            transports[channel] = ws
        state['connected'] = True
        while not stop.is_set():
            # The preview relay waits for a changed image; a static cue may send
            # just one JPEG. Keep the viewer connected without inventing an fps
            # or image-freshness acceptance bar. Owner shutdown unblocks receive.
            kind, data = ws.receive(time.monotonic() + seconds + 120)
            if kind == 2:
                if not data.startswith(b'\xff\xd8'):
                    raise common.Failure('Preview frame is not JPEG')
                state['frames'] += 1
                state.setdefault('firstFrameAt', time.monotonic())
                state['lastFrameAt'] = time.monotonic()
                ws.send('next')
            elif kind == 1:
                state['state'] = json.loads(data)
    except Exception as error:
        if not stop.is_set():
            state['errors'].append(type(error).__name__)
    finally:
        if ws is not None:
            ws.close()


class PreviewClients:
    def __init__(self, api, plan):
        self.stop = threading.Event()
        self.states, self.threads, self.transports = {}, [], {}
        for n in range(1, plan['channels'] + 1):
            channel = str(n)
            state = self.states[channel] = dict(connected=False, frames=0, errors=[])
            thread = threading.Thread(target=preview_loop, args=(api.port, api.token, channel, self.stop, state,
                                      self.transports, plan['requestedSeconds']))
            thread.start()
            self.threads.append(thread)

    def ready(self, interrupted):
        end = time.monotonic() + 60
        while not all(s['frames'] >= 1 for s in self.states.values()):
            if interrupted.is_set() or any(s['errors'] for s in self.states.values()) or time.monotonic() >= end:
                raise common.Failure('Preview clients not ready; partial evidence retained')
            interrupted.wait(.1)

    def close(self, start, end):
        alive = {cid: thread.is_alive() for cid, thread in zip(self.states, self.threads)}
        self.stop.set()
        for ws in list(getattr(self, 'transports', {}).values()):
            try:
                ws.sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
        for thread in self.threads:
            thread.join(timeout=5)
        for cid, state in self.states.items():
            state['connectedThroughEnd'] = alive.get(cid, False) and state['connected'] and not state['errors']
            state['connectionEndElapsed'] = end - start
            first, last = state.get('firstFrameAt'), state.get('lastFrameAt')
            state['observedConnectedFps'] = ((state['frames'] - 1) / (last - first)
                if first is not None and last is not None and last > first else None)
            state['firstFrameElapsed'] = state.pop('firstFrameAt', start) - start
            state['lastFrameElapsed'] = state.pop('lastFrameAt', start) - start

        if any(thread.is_alive() for thread in self.threads):
            raise common.Failure('Preview client did not stop')
        return self.states


def owned(api, engine_pid):
    health = api.call('GET', '/api/v1/health')
    if health['engine']['pid'] != engine_pid:
        raise common.Failure('Owned engine changed; refusing format/load commands')
    return health


def configure(api, engine_pid, plan):
    owned(api, engine_pid)
    snapshot = api.call('GET', '/api/v1/settings')
    doc = copy.deepcopy(snapshot['document'])
    template = doc['channels'][0]
    existing = {c['id']: c for c in doc['channels']}
    doc['channels'] = []
    for n in range(1, plan['channels'] + 1):
        channel = copy.deepcopy(existing.get(str(n), template))
        channel.update(id=str(n), format=copy.deepcopy(plan['format']))
        if str(n) not in existing:
            channel['name'] = 'Load %d' % n
            channel['ndi']['sourceName'] = 'NOPLAYOUT M6 %d' % n
        channel['ndi'].update(enabled=True, mode='fillAlpha')
        channel['web']['enabled'] = False
        doc['channels'].append(channel)
    doc['ui']['previewMonitors'] = True  # D-058 requires an explicit opt-in on every host.
    owned(api, engine_pid)
    applied = api.call('PUT', '/api/v1/settings', doc, timeout=120,
                       headers={'If-Match': '"%d"' % snapshot['rev']})
    saved = api.call('GET', '/api/v1/settings')
    if (saved['document']['channels'] != doc['channels'] or
            saved['document']['ui']['previewMonitors'] is not True or
            saved['status'].get('degraded') or applied.get('warnings')):
        raise common.Failure('Format/load settings readback differs or is degraded')
    end = time.monotonic() + 60
    while True:
        health = owned(api, engine_pid)
        if health_matches(health, plan):
            break
        if time.monotonic() >= end:
            raise common.Failure('Format/load channel processes not ready within 60 seconds')
        time.sleep(.1)
    return {'channels': plan['channels'], 'format': plan['format'], 'previewMonitors': True,
            'settingsRev': saved['rev'], 'apiApplied': True}


def health_format(channel):
    fmt = channel.get('format') or {}
    return dict(width=fmt.get('width'), height=fmt.get('height'),
                rateNum=fmt.get('rate_num', fmt.get('rateNum')),
                rateDen=fmt.get('rate_den', fmt.get('rateDen')))


def health_matches(health, plan):
    channels = health['channels']
    return ({c['id'] for c in channels} == {str(i) for i in range(1, plan['channels'] + 1)}
            and all(health_format(c) == plan['format'] and c.get('recovery', {}).get('pages')
                    and all((c.get(k) or {}).get('pid') for k in ('renderer', 'standby', 'output'))
                    for c in channels))

ROWS = {
    '1080p50': (1920, 1080, 50, 1, 1),
    '2160p29.97': (3840, 2160, 30000, 1001, 1),
    '2160p25': (3840, 2160, 25, 1, 1),
    '2ch': (1920, 1080, 60000, 1001, 2),
    '4ch': (1920, 1080, 60000, 1001, 4),
}


def make_plan(row, mode='A', seconds=1800):
    if row not in ROWS or mode not in ('A', 'B'):
        raise ValueError('unknown row or mode')
    if not math.isfinite(seconds) or seconds < 10:
        raise ValueError('duration must be finite and at least 10 seconds')
    w, h, n, d, channels = ROWS[row]
    conversion = mode == 'B' and d == 1001
    return {'schemaVersion': 1, 'row': row, 'mode': mode,
            'format': dict(width=w, height=h, rateNum=n, rateDen=d),
            'channels': channels, 'previews': True, 'standbys': True,
            'requestedSeconds': seconds, 'frames': math.ceil(seconds * n / d),
            'oracleRow': ('PLAN 5.5 A, all eight formats (zero)' if mode == 'A' else
                          ('PLAN 5.5 B, 59.94 / 29.97 (1000:1001 conversion)' if conversion else
                           'PLAN 5.5 B, 50 / 25 (rates matched)')),
            'memoryGate': 'D-021; PLAN M6-Mac; ADR 0198 arithmetic (proposed)',
            'previewBehaviour': 'D-058 explicitly enabled; viewer connected per channel; '
                                'kit base does not include PR #25 pause-without-viewer / 10 fps cap'}


def report(plan, samples, receivers, viewers, complete, errors, engine_only, reference):
    import soak
    fail, partial, rss = soak.measurements(samples, complete and not errors,
                                           plan['requestedSeconds'])
    if plan['requestedSeconds'] < 1800:
        partial.append('short wiring row, not a 30-minute format/load run')
    if engine_only:
        partial.append('desktop app omitted (engine-only wiring)')
    if not reference:
        partial.append('Studio/non-reference wiring only; not an M2 timing gate')
    if errors:
        partial.extend(errors)
    ids = {str(i) for i in range(1, plan['channels'] + 1)}
    costs = {}
    for sample in samples:
        health = sample.get('health') or {}
        channels = health.get('channels', [])
        if {c['id'] for c in channels} != ids:
            partial.append('requested channel set not measured throughout')
        for channel in channels:
            if health_format(channel) != plan['format']:
                fail.append('Health geometry/rate differs: ' + channel['id'])
            # Whole Health is in samples.jsonl; summarize latest cost blocks without
            # inventing CPU/RSS budgets or interpreting product fields as thresholds.
            costs[channel['id']] = {k: v for k, v in channel.items() if k not in
                ('id', 'name', 'format', 'ndi', 'frames')}
    conversion = plan['mode'] == 'B' and plan['format']['rateDen'] == 1001
    if conversion:
        partial.append('mode B 1000:1001 conversion: partial zero-drop claim (D-015 Q3)')
    for channel in sorted(ids):
        rx = receivers.get(channel, {})
        oracle = rx.get('report') or {}
        if not oracle or not oracle.get('receiver') or oracle.get('repeatBar') != 'zero':
            partial.append('strict receiver oracle unavailable: ' + channel)
        else:
            receiver = oracle['receiver']
            if rx.get('exit') != 0 or oracle.get('pass') is not True:
                fail.append('receiver oracle failed PLAN 5.5: ' + channel)
            if (receiver.get('width'), receiver.get('height')) != (plan['format']['width'], plan['format']['height']):
                fail.append('receiver geometry mismatch: ' + channel)
            if ((receiver.get('rateNum'), receiver.get('rateDen')) !=
                    (plan['format']['rateNum'], plan['format']['rateDen'])):
                fail.append('receiver rate mismatch: ' + channel)
            if rx.get('mode') != plan['mode']:
                fail.append('receiver mode mismatch: ' + channel)
            if (oracle.get('frames', 0) < plan['frames'] or not rx.get('coverage', {}).get('ok') or
                    receiver.get('stoppedEarly') or any(receiver.get(k) != 0 for k in ('arrivalGaps', 'keyArrivalGaps'))):
                partial.append('receiver coverage incomplete: ' + channel)
            # Conversion skips are judged by the existing oracle, including exact
            # spacing/step/band bars. Never treat B conversion as A zero-drop.
            for key in ('repeats', 'tears', 'keyMismatch', 'timecodeErrors') + (() if conversion else ('skips',)):
                if key not in oracle:
                    partial.append('oracle counter unavailable: ' + channel + ':' + key)
                elif oracle[key] != 0:
                    fail.append('oracle counter nonzero: ' + channel + ':' + key)
        viewer = viewers.get(channel, {})
        if (not viewer.get('connected') or not viewer.get('connectedThroughEnd') or
                not viewer.get('frames') or viewer.get('errors')):
            partial.append('preview viewer missing/incomplete: ' + channel)
    swaps = [s['swapUsedBytes'] for s in samples if s.get('swapUsedBytes') is not None]
    baseline = next((s['swapUsedBytes'] for s in samples if 600 <= s['elapsed'] <= 602), None)
    pressures = [s['pressure'] for s in samples if s.get('pressure') is not None]
    tail = samples[-1].get('swapUsedBytes') if samples else None
    return {'schemaVersion': 1, 'verdict': 'fail' if fail else ('partial' if partial else 'pass'),
            'failures': sorted(set(fail)), 'partialReasons': sorted(set(partial)),
            'plan': plan, 'rss': rss, 'oracle': receivers, 'previewClients': viewers,
            'sampleCount': len(samples), 'healthCost': costs,
            'swap': {'minute10Bytes': baseline, 'endBytes': tail,
                     'growthBytes': tail - baseline if tail is not None and baseline is not None else None,
                     'peakBytes': max(swaps, default=None)},
            'pressure': {'peak': max(pressures, default=None), 'warningSamples': sum(v >= 2 for v in pressures)},
            'memoryArithmetic': 'proposed in ADR 0198; Caleb confirms at PR',
            'calebDecisionRequiredForRemoval': True,
            'disposition': 'Measurements only: no format removal, standby opt-out or deferral decision.'}


def markdown(result):
    plan = result['plan']
    lines = ['# M6-Mac format/load: ' + plan['row'], '',
             '**Verdict: ' + result['verdict'] + '**', '',
             plan['oracleRow'], '',
             'D-021 memory gate: ' + result['memoryArithmetic'] + '.', '',
             'Preview behaviour: ' + plan['previewBehaviour'] + '.', '',
             '## Failures', '']
    lines.extend('- ' + value for value in result['failures'])
    if not result['failures']:
        lines.append('- None established by available evidence (not proof of completeness).')
    lines.extend(['', '## Partial / unverified', ''])
    lines.extend('- ' + value for value in result['partialReasons'])
    lines.extend(['', '## Memory measurements', '',
                  'Swap (bytes): ' + json.dumps(result['swap'], sort_keys=True),
                  'Pressure: ' + json.dumps(result['pressure'], sort_keys=True), '',
                  '| Process role / PID | Minute-10 median KiB | Final minute median KiB | Growth | Peak KiB |',
                  '|---|---:|---:|---:|---:|'])
    for process in result['rss']:
        growth = process['growth']
        lines.append('| %s / %s | %s | %s | %s | %s |' % (
            process['role'], process['pid'], process['baselineKiB'], process['lastMinuteKiB'],
            ('%.3f%%' % (growth * 100) if growth is not None else 'unavailable'), process['peakKiB']))
    lines.extend(['', 'Full per-process RSS and all Health cost fields are retained each second in samples.jsonl.',
                  'Per-channel receiver rows and preview-client counts/state are in verdict.json.', '',
                  'Caleb alone decides R3/R14 / D-015 Q4 dispositions. No format or standby is removed by this report.', ''])
    return '\n'.join(lines)
