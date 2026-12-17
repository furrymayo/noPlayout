"""Soak driver contracts. Doubles below are unit-only, not engine evidence."""
from pathlib import Path
import sys
import unittest
from unittest.mock import patch
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'lib'))
import s1_common as common
runner = common.load('test_soak_runner', 'scripts/lib/soak-run.py')


class Api:
    def __init__(self):
        self.calls = []

    def call(self, method, path, body=None, **kwargs):
        self.calls.append((method, path, body))
        return {'renderer': 'active'}


class DriveTests(unittest.TestCase):
    def test_identical_schedule_uses_distinct_real_routes(self):
        for drive in ('api', 'show-variable'):
            api = Api()
            for event in ({'op': 'set', 'value': '20:00'}, {'op': 'start'}, {'op': 'stop'}, {'op': 'ticker'}):
                runner.drive_event(api, drive, event)
            paths = [call[1] for call in api.calls]
            if drive == 'api':
                self.assertEqual(paths[:3], ['/api/v1/takeid/10/action/' + op for op in ('setClock', 'startClock', 'stopClock')])
                self.assertEqual(api.calls[0][2], {'gameClock': '20:00'})
            else:
                self.assertEqual(paths[:3], ['/api/v1/variables/game-clock/' + op for op in ('set', 'start', 'stop')])
                self.assertEqual(api.calls[0][2], {'value': '20:00'})
            self.assertEqual(paths[-1], '/api/v1/takeid/14/action/nextItem')

    def test_api_prepare_unlinks_clock_and_uses_frozen_hidden_actions_shape(self):
        api = Api()
        original = api.call
        def call(method, path, body=None, **kwargs):
            result = original(method, path, body, **kwargs)
            if path.endswith('/hidden-actions'):
                self.assertEqual(body, {'actionIds': []})
            if body and body.get('op') == 'import':
                return {'manifestUrl': '/library/unit/manifest.json'}
            return result
        api.call = call
        with patch.object(runner.common, 'setup'), patch.object(runner.time, 'sleep'):
            runner.prepare(api, 'api')
        deletes = [p for method, p, _ in api.calls if method == 'DELETE']
        self.assertEqual(len(deletes), 2)

    def test_receiver_stop_race_preserves_verdict_path(self):
        errors = []
        with patch.object(runner.common.kit, 'stop_driver', side_effect=ProcessLookupError):
            runner.stop_receiver(object(), errors)
        self.assertEqual(errors, ['receiver cleanup: ProcessLookupError'])

    def test_preflight_requires_disk_and_kit_paths(self):
        with patch.object(runner.common.kit, 'check_paths'), \
             patch.object(runner.common, 'refuse_foreign_processes'), \
             patch.object(runner.shutil, 'disk_usage', return_value=SimpleNamespace(free=1)):
            with self.assertRaises(common.Failure):
                runner.preflight(Path.cwd())

    def test_oracle_strict_environment_no_first_air_exceptions(self):
        with patch.dict(runner.os.environ, {'NOPLAYOUT_ORACLE_FIRST_AIR': '1', 'NOPLAYOUT_DRIVE_MODE': 'B'}):
            env = runner.oracle_environment(Path('frames.csv'))
            self.assertNotIn('NOPLAYOUT_ORACLE_FIRST_AIR', env)
            self.assertEqual(env['NOPLAYOUT_ORACLE_FRAMES_OUT'], 'frames.csv')

    def test_sampler_missing_health_or_sysctl_is_not_synthesized(self):
        import soak
        with patch.object(soak, 'command', side_effect=OSError), \
             patch.object(Api, 'call', side_effect=OSError):
            value = soak.sample(Api(), 12, None, 0)
        self.assertEqual(value['processes'], [])
        self.assertIsNone(value['swapUsedBytes'])
        self.assertEqual(len(value['errors']), 3)


if __name__ == '__main__':
    unittest.main()
