"""M6 soak pure schedule, macOS samplers and strict verdict (Python 3.9 stdlib).

Memory arithmetic is proposed in ADR 0198; PLAN's thresholds are unchanged.
"""
import json
import math
from pathlib import Path
import random
import re
import statistics
import subprocess


def make_schedule(seed, seconds=7200):
    if not math.isfinite(seconds) or seconds < 10:
        raise ValueError('duration must be finite and at least 10 seconds')
    rng = random.Random(seed)
    events, intervals = [], []
    start, period = 0, 1
    while start < seconds:
        end = min(seconds, start + 1200)
        # Fold a <10 s tail into this period instead of creating a sub-minimum run.
        if 0 < seconds - end < 10:
            end = seconds
        events.extend([{'at': start, 'op': 'stop'},
                       {'at': start, 'op': 'set', 'value': '20:00', 'period': period}])
        t, running = start, True
        while t < end:
            final_period = end == seconds
            lo, hi = (10, 180) if running else (5, 60)
            # Internal periods end stopped: otherwise two adjoining runs would
            # become one overlong run across stop/set/start at the same instant.
            next_lo = 5 if running else (10 if final_period else 15)
            can_finish = not running or final_period
            remaining = end - t
            # Choose only durations which leave either no tail or a valid next span.
            # The final span may be fractional for fractional-minute CLI durations.
            choices = [d for d in range(lo, min(hi, math.floor(remaining)) + 1)
                       if (can_finish and remaining - d == 0) or remaining - d >= next_lo]
            if can_finish and lo <= remaining <= hi and remaining not in choices:
                choices.append(remaining)
            duration = rng.choice(choices)
            stop = end if duration == remaining else t + duration
            intervals.append({'start': t, 'end': stop, 'running': running,
                              'plannedSeconds': duration})
            events.append({'at': t, 'op': 'start' if running else 'stop'})
            t, running = stop, not running
        start, period = end, period + 1
    events.extend({'at': t, 'op': 'ticker'} for t in range(30, math.ceil(seconds), 30))
    events.append({'at': seconds, 'op': 'stop'})
    events.sort(key=lambda event: event['at'])  # stable: stop/set/start at the period edge
    return {'schemaVersion': 1, 'seed': seed, 'durationSeconds': seconds,
            'periodSeconds': 1200, 'tickerSeconds': 30,
            'intervals': intervals, 'events': events}


def schedule_bytes(seed, seconds=7200):
    return (json.dumps(make_schedule(seed, seconds), sort_keys=True, indent=2) + '\n').encode('utf-8')


def parse_ps(text):
    """ps comm only, never arguments. lstart disambiguates PID reuse."""
    rows = {}
    for line in text.splitlines():
        fields = line.split(None, 8)
        if len(fields) != 9:
            raise ValueError('malformed ps row')
        pid, ppid, rss = map(int, fields[:3])
        if pid <= 0 or ppid < 0 or rss < 0 or pid in rows:
            raise ValueError('invalid ps identity or RSS')
        rows[pid] = {'pid': pid, 'ppid': ppid, 'rssKiB': rss,
                     'identity': ' '.join(fields[3:8]), 'name': Path(fields[8]).name}
    return rows


def process_tree(rows, roots):
    roles = dict(roots)
    changed = True
    while changed:
        changed = False
        for pid, row in rows.items():
            if pid not in roles and row['ppid'] in roles:
                roles[pid] = roles[row['ppid']] + '/helper:' + row['name']
                changed = True
    return [dict(rows[pid], role=role) for pid, role in sorted(roles.items()) if pid in rows]


def parse_swap(text):
    match = re.search(r'\bused\s*=\s*([0-9]+(?:\.[0-9]+)?)\s*([KMGTB])\b', text)
    if not match:
        raise ValueError('unreadable swap usage')
    return round(float(match[1]) * 1024 ** {'B': 0, 'K': 1, 'M': 2, 'G': 3, 'T': 4}[match[2]])


def parse_pressure(text):
    return int(text.strip().rsplit(':', 1)[-1].strip())


def command(args):
    return subprocess.run(args, check=True, capture_output=True, text=True, timeout=2).stdout


def health_roots(health, app_pid=None):
    roots = {health['engine']['pid']: 'engine'}
    if app_pid is not None:
        roots[app_pid] = 'app'
    for channel in health['channels']:
        for key, role in (('renderer', 'active'), ('standby', 'standby'), ('output', 'output')):
            child = channel.get(key) or {}
            pid = child.get('pid')
            if not pid:
                raise ValueError('missing channel process')
            roots[pid] = ('output:' if key == 'output' else 'renderer:') + channel['id']
            if key != 'output':
                roots[pid] += ':' + role
    return roots


def sample(api, engine_pid, app_pid, elapsed):
    value = {'elapsed': elapsed, 'health': None, 'processes': [],
             'swapUsedBytes': None, 'pressure': None, 'errors': []}
    try:
        value['health'] = api.call('GET', '/api/v1/health', timeout=2)
        if value['health']['engine']['pid'] != engine_pid:
            raise ValueError('owned engine identity changed')
        roots = health_roots(value['health'], app_pid)
        rows = parse_ps(command(['ps', '-A', '-o', 'pid=,ppid=,rss=,lstart=,comm=']))
        value['processes'] = process_tree(rows, roots)
        if not set(roots).issubset(rows):
            raise ValueError('owned process missing from ps')
    except Exception as error:
        value['errors'].append('health/process sample: ' + type(error).__name__)
    for key, args, parse in (
            ('swapUsedBytes', ['sysctl', 'vm.swapusage'], parse_swap),
            ('pressure', ['sysctl', 'kern.memorystatus_vm_pressure_level'], parse_pressure)):
        try:
            value[key] = parse(command(args))
        except Exception as error:
            value['errors'].append(key + ': ' + type(error).__name__)
    return value


def incarnations(sample):
    return {(p['role'], p['pid'], p['identity']) for p in sample['processes']}


def process_events(previous, current):
    before, after = incarnations(previous), incarnations(current)
    if before == after:
        return []
    return [{'kind': 'process-change', 'elapsed': current['elapsed'],
             'removed': [list(i) for i in sorted(before - after)],
             'added': [list(i) for i in sorted(after - before)]}]


def measurements(samples, complete, requested):
    """Shared memory/counter evidence, independent of soak length or oracle rate."""
    fail, review, rss = [], [], []
    if not complete:
        review.append('run interrupted or setup/drive/cleanup incomplete')
    if not samples:
        review.append('no samples')
    else:
        times = [s['elapsed'] for s in samples]
        end = times[-1]
        if times[0] > 2 or end < requested - 2 or any(
                b - a > 2 or b <= a for a, b in zip(times, times[1:])):
            review.append('sample gap (>2 s), unordered samples or missing run edge')
        if any(s.get('errors') or s.get('health') is None or
               s.get('swapUsedBytes') is None or s.get('pressure') is None for s in samples):
            review.append('missing sampler value')
        ids = set().union(*(incarnations(s) for s in samples))
        if not ids or any(incarnations(s) != ids for s in samples):
            review.append('process restart/change or missing process sample')
        for role, pid, identity in sorted(ids):
            points = [(s['elapsed'], p.get('rssKiB')) for s in samples for p in s['processes']
                      if (p['role'], p['pid'], p['identity']) == (role, pid, identity)]
            valid = [(t, v) for t, v in points if isinstance(v, (int, float)) and v > 0]
            base = [v for t, v in valid if 600 <= t < 660]
            last = [v for t, v in valid if end - 60 <= t <= end]
            # A complete minute at both ends: the series gap check covers sparse interiors.
            if len(valid) != len(points) or len(base) < 59 or len(last) < 59 or end < 660:
                review.append('RSS window unavailable: ' + role)
                baseline = growth = tail = None
            else:
                baseline, tail = statistics.median(base), statistics.median(last)
                growth = (tail - baseline) / baseline
                if tail * 100 >= baseline * 105:  # exactly 5% is NOT under 5%
                    fail.append('RSS growth >=5%: ' + role)
            rss.append({'role': role, 'pid': pid, 'identity': identity,
                        'baselineKiB': baseline, 'lastMinuteKiB': tail, 'growth': growth,
                        'peakKiB': max((v for _, v in valid), default=None)})
        baseline_swap = next((s['swapUsedBytes'] for s in samples if 600 <= s['elapsed'] <= 602), None)
        if baseline_swap is None or end < 660 or samples[-1]['swapUsedBytes'] is None:
            review.append('swap baseline/end unavailable')
        elif samples[-1]['swapUsedBytes'] > baseline_swap:
            fail.append('swap growth since minute 10')
        if any(s['pressure'] is not None and s['pressure'] >= 2 for s in samples):
            fail.append('memory pressure warning (>=2)')
        channels, counters = None, {}
        for s in samples:
            hs = s.get('health')
            if not hs:
                continue
            current = {c['id'] for c in hs['channels']}
            if channels is not None and current != channels:
                review.append('channel set changed')
            channels = current
            for c in hs['channels']:
                for counter in ('dropped', 'pair_partial'):
                    n = c.get('frames', {}).get(counter)
                    if n is None:
                        review.append('output counter unavailable')
                    else:
                        key = (c['id'], counter)
                        baseline, previous = counters.get(key, (n, n))
                        if n < previous:
                            review.append('output counter reset: ' + c['id'])
                        if n > baseline:
                            fail.append('output ' + counter + ' nonzero delta: ' + c['id'])
                        counters[key] = (baseline, n)
    return fail, review, rss


def verdict(samples, oracle, complete, requested=7200):
    fail, review, rss = measurements(samples, complete, requested)
    if requested < 7200:
        review.append('short wiring run, not the two-hour soak')
    if not oracle or oracle.get('repeatBar') != 'zero' or not oracle.get('receiver'):
        review.append('strict receiver oracle unavailable')
    else:
        receiver = oracle['receiver']
        if receiver.get('incomplete') or any(receiver.get(k) != 0 for k in ('arrivalGaps', 'keyArrivalGaps')):
            review.append('oracle incomplete or arrival gap')
        if oracle.get('frames', 0) < math.ceil(requested * 60000 / 1001):
            review.append('oracle frame coverage incomplete')
        if not oracle.get('pass'):
            fail.append('receiver oracle failed PLAN 5.5')
        for key in ('repeats', 'skips', 'tears', 'keyMismatch', 'timecodeErrors'):
            if key not in oracle:
                review.append('oracle counter unavailable: ' + key)
            elif oracle[key] != 0:
                fail.append('oracle ' + key + ' nonzero')
    return {'schemaVersion': 1, 'verdict': 'needs review' if review else ('FAIL' if fail else 'PASS'),
            'failures': sorted(set(fail)), 'reviewReasons': sorted(set(review)), 'rss': rss,
            'requestedSeconds': requested, 'sampleCount': len(samples),
            'memoryArithmetic': 'proposed in ADR 0198; Caleb confirms at PR'}
