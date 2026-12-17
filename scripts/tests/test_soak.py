"""M6 soak arithmetic and wiring; synthetic data is never physical acceptance."""
import copy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'lib'))
import soak


def series(end=7200):
    return [{"elapsed": t, "errors": [], "health": {"channels": [{"id": "1", "frames": {
        "dropped": 0, "pair_partial": 0}}]}, "processes": [
        {"pid": 20, "role": "engine", "identity": "start-A", "rssKiB": 1000}],
        "swapUsedBytes": 100, "pressure": 1} for t in range(end + 1)]


def oracle():
    return {"pass": True, "mode": "A", "repeatBar": "zero", "frames": 431569,
            "repeats": 0, "skips": 0, "tears": 0, "keyMismatch": 0,
            "timecodeErrors": 0, "receiver": {"arrivalGaps": 0,
            "keyArrivalGaps": 0, "incomplete": False}}


class ScheduleTests(unittest.TestCase):
    def test_byte_deterministic_and_seed_matters(self):
        self.assertEqual(soak.schedule_bytes(4, 7200), soak.schedule_bytes(4, 7200))
        self.assertNotEqual(soak.schedule_bytes(4, 7200), soak.schedule_bytes(5, 7200))
        self.assertEqual(json.loads(soak.schedule_bytes(4, 7200))["seed"], 4)

    def test_bounds_and_period_resets(self):
        schedule = soak.make_schedule(9, 7200)
        events = schedule['events']
        self.assertEqual(events, sorted(events, key=lambda e: e['at']))
        self.assertEqual([e['at'] for e in events if e['op'] == 'set'], [0, 1200, 2400, 3600, 4800, 6000])
        for span in schedule['intervals']:
            lo, hi = (10, 180) if span['running'] else (5, 60)
            self.assertTrue(lo <= span['plannedSeconds'] <= hi)
            self.assertTrue(lo <= span['end'] - span['start'] <= hi, span)
            self.assertLessEqual(span['end'], 7200)
        self.assertTrue(any(e['op'] == 'ticker' for e in events))
        self.assertEqual(events[-1], {'at': 7200, 'op': 'stop'})

    def test_actual_intervals_keep_bounds_across_period_and_run_edges(self):
        for seed in range(100):
            for seconds in (10, 10.1, 20.9, 240, 240.5, 1205.5, 7200, 7205.75):
                spans = soak.make_schedule(seed, seconds)['intervals']
                for previous, current in zip(spans, spans[1:]):
                    self.assertNotEqual(previous['running'], current['running'], (seed, seconds, previous, current))
                    self.assertEqual(previous['end'], current['start'])
                for span in spans:
                    lo, hi = (10, 180) if span['running'] else (5, 60)
                    self.assertTrue(lo <= span['end'] - span['start'] <= hi, (seed, seconds, span))

    def test_bad_duration(self):
        for n in (0, 1, 9.9, -1, float('nan'), float('inf')):
            with self.assertRaises(ValueError):
                soak.make_schedule(1, n)


class ParseTests(unittest.TestCase):
    def test_ps_spaces_and_helpers(self):
        rows = soak.parse_ps(' 20 1 100 Wed Dec 16 20:00:00 2026 /kit/bin/noplayout-engine\n'
                             ' 21 20 300 Wed Dec 16 20:00:01 2026 /kit/bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer\n'
                             '22 21 400 Wed Dec 16 20:00:02 2026 /kit/bin/Helper (Renderer)\n')
        self.assertEqual(rows[22]['name'], 'Helper (Renderer)')
        selected = soak.process_tree(rows, {20: 'engine', 21: 'renderer:1:active'})
        self.assertEqual(len(selected), 3)
        self.assertEqual(selected[-1]['role'], 'renderer:1:active/helper:Helper (Renderer)')
        self.assertEqual(selected[0]['rssKiB'], 100)

    def test_swap_units_pressure_and_bad_output(self):
        self.assertEqual(soak.parse_swap('vm.swapusage: total = 1024.00M used = 1.50G free = 0.00M (encrypted)'), 1610612736)
        self.assertEqual(soak.parse_swap('used = 2.00K'), 2048)
        self.assertEqual(soak.parse_pressure('kern.memorystatus_vm_pressure_level: 2\n'), 2)
        for text in ('', 'used = ?', 'used = -1M'):
            with self.assertRaises(ValueError):
                soak.parse_swap(text)


class VerdictTests(unittest.TestCase):
    def judge(self, samples=None, report=None, **kwargs):
        return soak.verdict(samples if samples is not None else series(),
                            report if report is not None else oracle(),
                            complete=True, requested=7200, **kwargs)

    def test_pass_and_peak(self):
        data = series()
        data[700]['processes'][0]['rssKiB'] = 2000
        result = self.judge(data)
        self.assertEqual(result['verdict'], 'PASS')
        self.assertEqual(result['rss'][0]['baselineKiB'], 1000)
        self.assertEqual(result['rss'][0]['peakKiB'], 2000)

    def test_exact_five_percent_fails_less_passes(self):
        for size, expected in ((1049, 'PASS'), (1050, 'FAIL')):
            data = series()
            for sample in data[-61:]:
                sample['processes'][0]['rssKiB'] = size
            self.assertEqual(self.judge(data)['verdict'], expected)

    def test_swap_growth_and_pressure_two(self):
        for field, value in (('swapUsedBytes', 101), ('pressure', 2)):
            data = series()
            data[-1][field] = value
            self.assertEqual(self.judge(data)['verdict'], 'FAIL')

    def test_pid_change_even_if_later_reverts(self):
        data = series()
        data[900]['processes'][0]['pid'] = 21
        self.assertEqual(self.judge(data)['verdict'], 'needs review')

    def test_sample_gap_missing_field_process_or_edge_never_passes(self):
        for change in ('gap', 'rss', 'missing', 'head', 'tail', 'error'):
            data = series()
            if change == 'gap':
                del data[100:103]
            elif change == 'rss':
                data[700]['processes'][0]['rssKiB'] = None
            elif change == 'missing':
                data[700]['processes'] = []
            elif change == 'head':
                data = data[3:]
            elif change == 'tail':
                data = data[:-3]
            else:
                data[700]['errors'] = ['sysctl unavailable']
            self.assertEqual(self.judge(data)['verdict'], 'needs review', change)

    def test_no_short_or_missing_oracle_pass(self):
        self.assertEqual(self.judge(series(240))['verdict'], 'needs review')
        self.assertEqual(self.judge(report={})['verdict'], 'needs review')

    def test_oracle_gap_and_faults(self):
        report = oracle()
        report['receiver']['arrivalGaps'] = 1
        self.assertEqual(self.judge(report=report)['verdict'], 'needs review')
        for field in ('repeats', 'skips', 'tears', 'keyMismatch', 'timecodeErrors'):
            report = oracle()
            report[field] = 1
            self.assertEqual(self.judge(report=report)['verdict'], 'FAIL', field)

    def test_output_startup_baseline_is_excluded_but_counter_reset_is_review(self):
        data = series()
        for s in data:
            s['health']['channels'][0]['frames']['dropped'] = 5
        self.assertEqual(self.judge(data)['verdict'], 'PASS')
        data[-1]['health']['channels'][0]['frames']['dropped'] = 0
        self.assertEqual(self.judge(data)['verdict'], 'needs review')

    def test_output_counters_fail(self):
        for field in ('dropped', 'pair_partial'):
            data = series()
            data[-1]['health']['channels'][0]['frames'][field] = 1
            self.assertEqual(self.judge(data)['verdict'], 'FAIL')


if __name__ == '__main__':
    unittest.main()
