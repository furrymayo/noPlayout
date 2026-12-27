"""M6 format/load contracts; generated series below are unit data only."""
import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'lib'))
import s1_common as common


class PlanTests(unittest.TestCase):
    def test_launcher_prints_plan_without_launching_and_packaging_contains_helpers(self):
        import subprocess
        import json
        command = common.ROOT / 'scripts/kit/RUN-M6-FORMATS-LOAD.command'
        result = subprocess.run(['bash', str(command), '2ch', '--plan'], capture_output=True, text=True, timeout=5)
        self.assertEqual(result.returncode, 0, result.stderr)
        plan = json.loads(result.stdout)
        self.assertEqual(plan['row'], '2ch')
        self.assertEqual(plan['requestedSeconds'], 1800)
        self.assertEqual(plan['channels'], 2)
        for file in ('lib/format_load.py', 'lib/format-load-run.py'):
            self.assertIn('"' + file + '"', (common.ROOT / 'crates/xtask/src/main.rs').read_text())
            self.assertIn('scripts/' + file, common.kit.PATHS)

    def test_five_real_geometry_rows_and_exact_30_minute_counts(self):
        module = common.load('format_load_test', 'scripts/lib/format_load.py')
        expected = [('1080p50', 1920, 1080, 50, 1, 1, 90000),
                    ('2160p29.97', 3840, 2160, 30000, 1001, 1, 53947),
                    ('2160p25', 3840, 2160, 25, 1, 1, 45000),
                    ('2ch', 1920, 1080, 60000, 1001, 2, 107893),
                    ('4ch', 1920, 1080, 60000, 1001, 4, 107893)]
        self.assertEqual(tuple(module.ROWS), tuple(e[0] for e in expected))
        for row, w, h, n, d, channels, frames in expected:
            plan = module.make_plan(row)
            self.assertEqual(plan['format'], dict(width=w, height=h, rateNum=n, rateDen=d))
            self.assertEqual(plan['channels'], channels)
            self.assertEqual(plan['requestedSeconds'], 1800)
            self.assertEqual(plan['frames'], frames)
            self.assertTrue(plan['previews'])
            self.assertTrue(plan['standbys'])
            self.assertEqual(plan['mode'], 'A')
            self.assertEqual(plan['oracleRow'], 'PLAN 5.5 A, all eight formats (zero)')
        with self.assertRaises(ValueError):
            module.make_plan('3ch')
        with self.assertRaises(ValueError):
            module.make_plan('1080p50', seconds=float('nan'))


class SettingsApi:
    """Unit double; never used as real run evidence."""
    def __init__(self, pid=123):
        self.pid = pid
        self.doc = common.kit.settings(19876)
        self.rev = 7
        self.calls = []

    def call(self, method, path, body=None, **kwargs):
        self.calls.append((method, path, copy.deepcopy(body), kwargs))
        if path == '/api/v1/health':
            return {'engine': {'pid': self.pid}, 'channels': [
                dict(id=c['id'], format=dict(width=c['format']['width'], height=c['format']['height'],
                     rate_num=c['format']['rateNum'], rate_den=c['format']['rateDen'], label='unit'), recovery={'pages': [1]},
                     renderer={'pid': 200}, standby={'pid': 201}, output={'pid': 202})
                for c in self.doc['channels']]}
        if method == 'PUT':
            self.doc = body
            self.rev += 1
            return {'rev': self.rev, 'warnings': []}
        return dict(document=copy.deepcopy(self.doc), rev=self.rev, status={'degraded': []})


class ConfigurationTests(unittest.TestCase):
    def test_two_channel_row_keeps_existing_ndi_identity_no_rename_reconfigure(self):
        import format_load as module
        api = SettingsApi()
        before = copy.deepcopy(api.doc['channels'])
        module.configure(api, 123, module.make_plan('2ch'))
        self.assertEqual(api.doc['channels'], before)

    def test_health_uses_its_real_snake_case_format_with_label(self):
        import format_load as module
        api = SettingsApi()
        plan = module.make_plan('2ch')
        self.assertTrue(module.health_matches(api.call('GET', '/api/v1/health'), plan))

    def test_api_configures_each_row_preserves_server_and_reads_back(self):
        import format_load as module
        for row in module.ROWS:
            api = SettingsApi()
            original = copy.deepcopy(api.doc)
            plan = module.make_plan(row)
            result = module.configure(api, 123, plan)
            self.assertEqual(len(api.doc['channels']), plan['channels'])
            self.assertEqual(api.doc['server'], original['server'])
            self.assertTrue(api.doc['ui']['previewMonitors'])
            for channel in api.doc['channels']:
                self.assertEqual(channel['format'], plan['format'])
                self.assertTrue(channel['ndi']['enabled'])
                self.assertEqual(channel['ndi']['mode'], 'fillAlpha')
            puts = [c for c in api.calls if c[0] == 'PUT']
            self.assertEqual(len(puts), 1)
            self.assertEqual(puts[0][3]['headers'], {'If-Match': '"7"'})
            self.assertEqual(api.calls[-1][1], '/api/v1/health')
            self.assertEqual(result['channels'], plan['channels'])
            self.assertNotIn('server', result)

    def test_settings_revision_header_reaches_curl_without_changing_credentials(self):
        from unittest.mock import patch
        from types import SimpleNamespace
        api = common.driver.Api(19876, 'unit-token')
        with patch.object(common.driver.subprocess, 'run', return_value=SimpleNamespace(
                returncode=0, stdout='{}\n200')) as run:
            api.call('PUT', '/api/v1/settings', {}, headers={'If-Match': '"7"'})
        self.assertIn('If-Match: "7"', run.call_args[0][0])
        self.assertNotIn('unit-token', ' '.join(run.call_args[0][0]))

    def test_foreign_engine_is_refused_before_any_write(self):
        import format_load as module
        api = SettingsApi(pid=999)
        with self.assertRaises(common.Failure):
            module.configure(api, 123, module.make_plan('2ch'))
        self.assertFalse(any(c[0] == 'PUT' for c in api.calls))


class ReportTests(unittest.TestCase):
    def inputs(self, row='1080p50', mode='A'):
        import format_load as module
        from test_soak import series, oracle
        plan = module.make_plan(row, mode)
        data = series(1800)
        for sample in data:
            sample['health']['channels'] = [dict(id=str(n), format=plan['format'],
                frames={'dropped': 0, 'pair_partial': 0}, cost={'preview': 123})
                for n in range(1, plan['channels'] + 1)]
        reports = {}
        for n in range(1, plan['channels'] + 1):
            report = oracle()
            report.update(frames=plan['frames'])
            report['receiver'].update(width=plan['format']['width'], height=plan['format']['height'],
                rateNum=plan['format']['rateNum'], rateDen=plan['format']['rateDen'],
                stoppedEarly=None, resolutionOk=True, frameRateOk=True)
            reports[str(n)] = {'report': report, 'coverage': {'ok': True}, 'exit': 0, 'mode': mode}
        viewers = {str(n): {'frames': 100, 'errors': [], 'connected': True, 'connectedThroughEnd': True}
                   for n in range(1, plan['channels'] + 1)}
        return module, plan, data, reports, viewers

    def test_report_reuses_memory_and_keeps_all_channels_and_costs(self):
        module, plan, data, reports, viewers = self.inputs('4ch')
        result = module.report(plan, data, reports, viewers, True, [], False, True)
        self.assertEqual(result['verdict'], 'pass')
        self.assertEqual(len(result['oracle']), 4)
        self.assertEqual(result['rss'][0]['baselineKiB'], 1000)
        self.assertEqual(result['swap']['growthBytes'], 0)
        self.assertEqual(result['pressure']['peak'], 1)
        self.assertEqual(result['healthCost']['1']['cost']['preview'], 123)
        self.assertTrue(result['calebDecisionRequiredForRemoval'])
        self.assertEqual(result['memoryArithmetic'], 'proposed in ADR 0198; Caleb confirms at PR')

    def test_markdown_report_lists_scope_memory_and_pending_reference_rows(self):
        module, plan, data, reports, viewers = self.inputs('2160p25')
        result = module.report(plan, data[:31], {}, viewers, True, [], True, False)
        text = module.markdown(result)
        self.assertIn('partial', text)
        self.assertIn('D-021', text)
        self.assertIn('not an M2 timing gate', text)
        self.assertIn('proposed in ADR 0198', text)
        self.assertIn('Swap', text)
        self.assertIn('engine', text)
        self.assertIn('Caleb', text)

    def test_known_failure_is_never_hidden_by_partial_and_geometry_is_real(self):
        module, plan, data, reports, viewers = self.inputs('2160p25')
        reports['1']['report']['receiver']['width'] = 1920
        data[-1]['pressure'] = 2
        result = module.report(plan, data, reports, viewers, False, ['interrupted'], True, False)
        self.assertEqual(result['verdict'], 'fail')
        self.assertTrue(any('geometry' in x for x in result['failures']))
        self.assertIn('memory pressure warning (>=2)', result['failures'])
        self.assertTrue(result['partialReasons'])

    def test_missing_receiver_preview_or_short_run_never_passes(self):
        for missing in ('oracle', 'preview', 'closed', 'short', 'app', 'reference', 'channel'):
            module, plan, data, reports, viewers = self.inputs('2ch')
            if missing == 'oracle':
                reports.pop('2')
            elif missing == 'preview':
                viewers['2']['frames'] = 0
            elif missing == 'closed':
                viewers['2']['connectedThroughEnd'] = False
            elif missing == 'short':
                plan['requestedSeconds'] = 30
                data = data[:31]
            elif missing == 'channel':
                data[-1]['health']['channels'].pop()
            result = module.report(plan, data, reports, viewers, True, [], missing == 'app', missing != 'reference')
            self.assertEqual(result['verdict'], 'partial', missing)

    def test_mode_b_conversion_is_partial_not_zero_drop_and_oracle_failure_stays_fail(self):
        module, plan, data, reports, viewers = self.inputs('2160p29.97', 'B')
        reports['1']['report']['skips'] = 50
        result = module.report(plan, data, reports, viewers, True, [], False, True)
        self.assertEqual(result['verdict'], 'partial')
        self.assertIn('1000:1001', result['plan']['oracleRow'])
        reports['1']['report']['pass'] = False
        self.assertEqual(module.report(plan, data, reports, viewers, True, [], False, True)['verdict'], 'fail')


class WiringTests(unittest.TestCase):
    def test_prepare_mirrors_real_show_on_every_channel_and_cues_preview(self):
        import format_load as module
        import json
        from unittest.mock import patch
        fixture = json.loads((common.ROOT / 'fixtures/test-shows/basketball-s1.show.json').read_text())
        calls = []
        class Api:
            def call(self, method, path, body=None, **kwargs):
                calls.append((method, path, body))
                if path == '/api/v1/rundown':
                    return fixture
                if body and body.get('op') == 'import':
                    return {'manifestUrl': '/library/unit/manifest.json'}
                return {}
        with patch.object(common, 'setup'), patch.object(module.time, 'sleep'):
            module.prepare(Api(), module.make_plan('4ch'), 'show-variable')
        inserts = [b['items'] for m, p, b in calls if p == '/api/v1/rundown/edits']
        self.assertEqual(len(inserts), 3)
        original_ids = {i['id'] for i in fixture['items']}
        for n, items in enumerate(inserts, 2):
            self.assertEqual({i['target']['channelId'] for i in items}, {str(n)})
            self.assertFalse(original_ids.intersection(i['id'] for i in items))
            original_ids.update(i['id'] for i in items)
            self.assertEqual({i['takeId'] for i in items}, {i['takeId'] + 100*(n-1) for i in fixture['items']})
        paths = [p for _, p, _ in calls]
        for offset in (0, 100, 200, 300):
            for take in (1, 10, 14):
                self.assertIn('/api/v1/takeid/%d/take' % (take + offset), paths)
            self.assertIn('/api/v1/takeid/%d/cue' % (11 + offset), paths)
        oracle_loads = [b for _, _, b in calls if b and b.get('command', {}).get('cmd') == 'load']
        self.assertEqual({b['channel'] for b in oracle_loads}, {'1', '2', '3', '4'})

    def test_all_channel_drives_share_s_schedule_routes(self):
        import format_load as module
        runner = common.load('format_drive_test', 'scripts/lib/soak-run.py')
        calls = []
        class Api:
            def call(self, method, path, body=None, **kwargs):
                calls.append(path)
                return {}
        api = Api()
        plan = module.make_plan('4ch')
        module.drive_all(api, 'api', {'op': 'start'}, plan, runner.drive_event)
        self.assertEqual(calls, ['/api/v1/takeid/%d/action/startClock' % n for n in (10, 110, 210, 310)])
        calls.clear()
        module.drive_all(api, 'show-variable', {'op': 'start'}, plan, runner.drive_event)
        self.assertEqual(calls, ['/api/v1/variables/game-clock/start'])
        calls.clear()
        module.drive_all(api, 'show-variable', {'op': 'ticker'}, plan, runner.drive_event)
        self.assertEqual(calls, ['/api/v1/takeid/%d/action/nextItem' % n for n in (14, 114, 214, 314)])

    def test_reference_cleanup_continues_after_one_child_reaping_race(self):
        import format_load as module
        import tempfile
        import threading
        from unittest.mock import patch, Mock
        runner = common.load('format_reference_test', 'scripts/lib/soak-run.py')
        first, second = Mock(), Mock()
        first.poll.return_value = 0
        second.poll.return_value = 3  # unavailable NDI runtime
        second.returncode = 3
        with tempfile.TemporaryDirectory() as directory:
            raw = Path(directory)
            group = module.Receivers(module.make_plan('1080p50'), raw, raw)
            with patch.object(module.subprocess, 'Popen', side_effect=[first, second]), \
                 patch.object(common.kit, 'stop_driver', side_effect=[ProcessLookupError, None]) as stop:
                with self.assertRaises(common.Failure):
                    group.reference(threading.Event(), Mock(), runner.oracle_environment)
                self.assertEqual(stop.call_count, 2)

    def test_receivers_are_one_per_channel_and_all_owned_children_are_stopped(self):
        import format_load as module
        import tempfile
        from unittest.mock import patch, Mock
        runner = common.load('format_receiver_test', 'scripts/lib/soak-run.py')
        plan = module.make_plan('2ch')
        children = []
        def launch(cmd, **kwargs):
            child = Mock()
            child.poll.return_value = 0
            child.returncode = 0
            children.append((child, cmd, kwargs))
            return child
        health = {'channels': [{'id': str(n), 'ndi': {'senders': [{'name': 'unit %d' % n}]}} for n in (1, 2)]}
        with tempfile.TemporaryDirectory() as directory:
            raw = Path(directory)
            group = module.Receivers(plan, raw, raw)
            group.reference_path = raw / 'alpha-reference.json'
            with patch.object(module.subprocess, 'Popen', side_effect=launch), \
                 patch.object(common.kit, 'stop_driver') as stop:
                group.start(health, runner.oracle_environment)
                self.assertEqual(len(children), 2)
                self.assertTrue(group.done())
                for child, cmd, kwargs in children:
                    self.assertIn('--alpha-reference', cmd)
                    self.assertNotIn('NOPLAYOUT_ORACLE_FIRST_AIR', kwargs['env'])
                group.close([])
                self.assertEqual(stop.call_count, 2)
                self.assertTrue(all(h.closed for h in group.handles))

    def test_receiver_coverage_uses_row_rate_not_the_soak_5994_count(self):
        import tempfile
        runner = common.load('format_coverage_test', 'scripts/lib/soak-run.py')
        with tempfile.TemporaryDirectory() as directory:
            csv = Path(directory) / 'frames.csv'
            csv.write_text('arrivalUs\n100\n200\n300\n400\n500\n')
            self.assertTrue(runner.coverage(csv, 100000, 500000, .1, 50, 1)['ok'])
            self.assertFalse(runner.coverage(csv, 100000, 500000, .1)['ok'])

    def test_receiver_commands_use_every_channel_real_geometry_and_no_d038(self):
        import format_load as module
        for row in module.ROWS:
            plan = module.make_plan(row)
            cmd = module.receiver_command(plan, 'unit-source')
            self.assertEqual(cmd[cmd.index('--size')+1], '%dx%d' % (plan['format']['width'], plan['format']['height']))
            self.assertEqual(cmd[cmd.index('--frames')+1], str(plan['frames']))
            self.assertEqual(cmd[cmd.index('--rate')+1], '%d/%d' % (plan['format']['rateNum'], plan['format']['rateDen']))
            self.assertEqual(cmd[cmd.index('--mode')+1], 'A')
            self.assertNotIn('--first-air', cmd)

    def test_static_preview_one_jpeg_is_ready_and_waits_for_change_not_a_new_fps_bar(self):
        import format_load as module
        import threading
        from unittest.mock import Mock
        clients = module.PreviewClients.__new__(module.PreviewClients)
        clients.stop, clients.threads = threading.Event(), []
        clients.states = {'1': dict(connected=True, frames=1, errors=[])}
        interrupted = Mock()
        interrupted.is_set.return_value = False
        interrupted.wait.side_effect = AssertionError('a valid static JPEG must already be ready')
        clients.ready(interrupted)

    def test_preview_connection_is_closed_to_unblock_static_receive(self):
        import format_load as module
        import threading
        from unittest.mock import patch, Mock
        from types import SimpleNamespace
        import time
        released = threading.Event()
        class Ws:
            def __init__(self, *args):
                self.calls = 0
                self.sock = Mock()
                self.sock.shutdown.side_effect = lambda how: released.set()
            def receive(self, deadline):
                self.calls += 1
                if self.calls == 1:
                    return 2, b'\xff\xd8unit-jpeg'
                released.wait(5)
                raise OSError('closed by owner')
            def send(self, data):
                pass
            def close(self):
                pass
        with patch.object(common.driver.probe, 'WebSocket', Ws):
            clients = module.PreviewClients(SimpleNamespace(port=19876, token='unit-token'), module.make_plan('1080p50'))
            deadline = time.monotonic() + 1
            while not clients.states['1']['frames'] and time.monotonic() < deadline:
                time.sleep(.001)
            states = clients.close(time.monotonic() - 30, time.monotonic())
        self.assertTrue(released.is_set())
        self.assertEqual(states['1']['errors'], [])
        self.assertTrue(states['1']['connectedThroughEnd'])

    def test_preview_client_summary_reports_observed_rate_not_assumed_cap(self):
        import format_load as module
        import threading
        clients = module.PreviewClients.__new__(module.PreviewClients)
        clients.stop, clients.threads = threading.Event(), []
        clients.states = {'1': dict(connected=True, frames=31, errors=[], firstFrameAt=10, lastFrameAt=12)}
        result = clients.close(10, 12)
        self.assertEqual(result['1']['observedConnectedFps'], 15)
        self.assertEqual(result['1']['lastFrameElapsed'], 2)

    def test_preview_client_consumes_jpeg_and_sends_credits_without_writing_frames(self):
        import format_load as module
        from unittest.mock import patch
        import threading
        stop = threading.Event()
        sent = []
        class Ws:
            def __init__(self, port, path, token):
                self.path = path
            def receive(self, deadline):
                stop.set()
                return 2, b'\xff\xd8unit-jpeg'
            def send(self, value):
                sent.append(value)
            def close(self):
                sent.append('closed')
        state = dict(connected=False, frames=0, errors=[])
        with patch.object(common.driver.probe, 'WebSocket', Ws):
            module.preview_loop(19876, 'unit-token', '2', stop, state)
        self.assertTrue(state['connected'])
        self.assertEqual(state['frames'], 1)
        self.assertEqual(sent, ['next', 'closed'])
        self.assertEqual(state['errors'], [])


if __name__ == '__main__':
    unittest.main()
