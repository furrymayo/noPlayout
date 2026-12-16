"""D-064 kit judges: stdlib only, including macOS Python 3.9."""
import importlib.util
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, call

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lib"))
spec = importlib.util.spec_from_file_location("d064_kit_test", ROOT / "scripts/lib/d064-kit.py")
kit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(kit)


class D064Tests(unittest.TestCase):
    def test_crop_uses_existing_reference_rule_and_rejects_blank(self):
        baseline = [[(102, 102, 102)] * 20 for _ in range(20)]
        painted = [[(180, 30, 40)] * 20 for _ in range(20)]
        rect = (0, 0, 10, 10)
        self.assertTrue(kit.logo_painted(painted, baseline, rect))
        self.assertFalse(kit.logo_painted(baseline, baseline, rect))
        panel = [[(244, 245, 247)] * 20 for _ in range(20)]
        self.assertFalse(kit.logo_painted(panel, baseline, rect))
        after = [list(row) for row in painted]
        # Exactly 95% within 20 per component passes; one more pixel fails.
        for x in range(5):
            after[0][x] = (201, 30, 40)
        self.assertEqual(kit.crop_compare(painted, after, rect), {"matchFraction": .95, "ok": True})
        after[0][5] = (201, 30, 40)
        self.assertFalse(kit.crop_compare(painted, after, rect)["ok"])
        with self.assertRaises(ValueError):
            kit.crop_compare(painted, after, (0, 0, 0, 10))

    def test_verdict_requires_every_measured_field_not_log_words(self):
        good = dict(setup=True, pin=True, cue=True, offlineConfirmed=True,
                    take=dict(painted=True, sameSha=True, savedCopy=True, noFetch=True),
                    recoveryK3=dict(k3Detected=True, healthy=True, cropMatch=True, sameSha=True, noFetch=True),
                    recoveryK1=dict(healthyNewPid=True, cropMatch=True, sameSha=True, noFetch=True),
                    replug=True, cleanup=True, evidenceScan=True, execution=True)
        self.assertEqual(kit.verdicts(good, False)["overall"], "PASS")
        import copy
        for section, keys in (("take", good["take"]), ("recoveryK3", good["recoveryK3"]),
                              ("recoveryK1", good["recoveryK1"])):
            missing = copy.deepcopy(good)
            del missing[section]
            self.assertEqual(kit.verdicts(missing, False)["overall"], "FAIL")
            for key in keys:
                bad = copy.deepcopy(good)
                bad[section][key] = False
                self.assertEqual(kit.verdicts(bad, False)["overall"], "FAIL")
                del bad[section][key]
                self.assertEqual(kit.verdicts(bad, False)["overall"], "FAIL")
        for key in ("setup", "pin", "cue", "offlineConfirmed", "replug", "cleanup", "evidenceScan"):
            bad = copy.deepcopy(good)
            bad[key] = None
            self.assertEqual(kit.verdicts(bad, False)["overall"], "FAIL")
        good["log"] = "FAIL K2g PaintStall"
        self.assertEqual(kit.verdicts(good, False)["overall"], "PASS")
        self.assertEqual(kit.verdicts(good, True)["overall"], "DRY_RUN_NOT_ACCEPTANCE")
        self.assertEqual(kit.verdicts({}, True)["overall"], "FAIL")

    def test_k3_matcher_uses_new_correlated_structured_health_record(self):
        def health(kind, at=1001, detected=1001):
            return {"recovery": {"lastFailover": {"atUtcMs": at, "kind": "warm",
                                                 "reason": "no heartbeat"}},
                    "supervisor": {"records": [{"kind": kind, "detectedUtcMs": detected}]}}
        self.assertTrue(callable(getattr(kit, "k3_detected", None)), "missing K3 Health matcher")
        for kind in ("K3a", "K3b"):
            self.assertTrue(kit.k3_detected(health(kind), 1000))
        for kind in ("K1", "K2g", None, "K3", "K3a extra"):
            self.assertFalse(kit.k3_detected(health(kind), 1000))
        for ch in ({}, {"recovery": {"lastFailover": None}},
                   {"recovery": health("K3a")["recovery"]},
                   health("K3a", at=1000, detected=1000),
                   health("K3a", at=999, detected=999),
                   health("K3a", detected=999)):
            self.assertFalse(kit.k3_detected(ch, 1000))
        # A newer K1 cannot borrow an older K3, even if its free text says K3.
        ch = health("K1")
        ch["supervisor"]["records"].insert(0, {"kind": "K3a", "detectedUtcMs": 1000})
        ch["events"] = [{"text": "K3a no heartbeat"}]
        self.assertFalse(kit.k3_detected(ch, 1000))

    def test_recovery_requires_k3_record_even_if_the_page_is_healthy_again(self):
        self.assertTrue(callable(getattr(kit, "recover_copy", None)), "missing real recovery step")
        import copy
        import tempfile
        from unittest.mock import patch

        class Clock:
            now = 10.0

            def sleep(self, seconds):
                self.now += seconds

        before = {"renderer": {"pid": 101, "state": "ok"},
                  "recovery": {"restarts": 2}}
        after = {"renderer": {"pid": 101, "state": "ok"},
                 "recovery": {"restarts": 2, "restoring": False, "cantDraw": False,
                              "pages": [{"page": "program-active", "sinceLastMs": 10}],
                              "lastFailover": {"atUtcMs": 1001, "kind": "warm", "reason": "no heartbeat"}},
                 "supervisor": {"records": [{"detectedUtcMs": 1001, "kind": "K3a"}]}}
        cases = [(kind, None) for kind in ("K3a", "K3b", "K1", "K2g", None)]
        cases += [("K3a", problem) for problem in ("restoring", "cantDraw", "state", "beat", "page", "picture")]
        cases += [("K1", "kill"), ("K1", "kill-no-new-pid"), ("K1", "kill-no-restart")]
        for kind, problem in cases:
            clock, doc, measured = Clock(), {}, {}
            ch = copy.deepcopy(after)
            ch["supervisor"]["records"][0]["kind"] = kind
            if problem in ("restoring", "cantDraw"):
                ch["recovery"][problem] = True
            elif problem == "state":
                ch["renderer"]["state"] = "starting"
            elif problem == "beat":
                ch["recovery"]["pages"][0]["sinceLastMs"] = 500
            elif problem == "page":
                ch["recovery"]["pages"][0]["page"] = "preview"
            is_kill = problem is not None and problem.startswith("kill")
            if is_kill:
                # Models the fresh K1 baseline after K3 changed PID/restarts.
                ch["renderer"]["pid"] = 202 if problem != "kill-no-new-pid" else 101
                ch["recovery"]["restarts"] = 3 if problem != "kill-no-restart" else 2
                ch["recovery"]["lastRecovered"] = {"atUtcMs": 1002}
            api = Mock()
            api.call.side_effect = lambda method, path, *args: ({"channels": [dict(before, id="1")]} if api.call.call_count == 1
                                                               else {"channels": [dict(ch, id="1")]})
            pictures = Mock()
            pictures.latest.side_effect = lambda: (10.0 if problem == "picture" else clock.now, b"jpeg")
            observation = Mock()
            observation.checks.return_value = dict(sameSha=True, savedCopy=True, noFetch=True)
            painted = [[(180, 30, 40)] * 10 for _ in range(10)]
            with self.subTest(kind=kind, problem=problem), tempfile.TemporaryDirectory() as temp, \
                    patch.object(kit.time, "monotonic", side_effect=lambda: clock.now), \
                    patch.object(kit.time, "time", return_value=1), \
                    patch.object(kit.time, "sleep", side_effect=clock.sleep), \
                    patch.object(kit, "decode_picture", return_value=painted), \
                    patch.object(kit, "LOGO_RECT", (0, 0, 10, 10)):
                args = (api, pictures, observation, {}, 0, painted, Path(temp), Path(temp), doc, measured, "K1" if is_kill else "K3")
                if problem == "kill":
                    kit.recover_copy(*args)
                    self.assertTrue(measured["recoveryK1"]["healthyNewPid"])
                    self.assertEqual(doc["recoveryK1"]["oldPid"], 101)
                    self.assertEqual(doc["recoveryK1"]["newPid"], 202)
                elif kind in ("K3a", "K3b") and problem is None:
                    kit.recover_copy(*args)
                    self.assertTrue(measured["recoveryK3"]["k3Detected"])
                    self.assertTrue(measured["recoveryK3"]["healthy"])
                    self.assertEqual(doc["recoveryK3"]["oldPid"], doc["recoveryK3"]["newPid"])
                    self.assertTrue(doc["recoveryK3"]["crop"]["ok"])
                elif problem is None:
                    with self.assertRaisesRegex(kit.Failure, "no K3-class failover"):
                        kit.recover_copy(*args)
                    self.assertFalse(measured["recoveryK3"]["k3Detected"])
                else:
                    with self.assertRaisesRegex(kit.Failure, "fresh post-recovery" if problem == "picture" else "within 45 s"):
                        kit.recover_copy(*args)
                    self.assertFalse(measured["recoveryK1" if is_kill else "recoveryK3"]["cropMatch"])
                payload = {"op": "kill-renderer", "channel": "1"} if is_kill else {"op": "hang", "channel": "1", "ms": 3000}
                self.assertIn(call("POST", "/api/v1/internal/ctl", payload), api.call.call_args_list)

    def test_url_validation_refuses_private_literals_and_resolved_hosts(self):
        public = lambda host, port: [(None, None, None, None, ("8.8.8.8", port))]
        private = lambda host, port: [(None, None, None, None, ("192.168.1.1", port))]
        self.assertEqual(kit.validate_url("https://example.com/logo?q=private", public), ("example.com", 443))
        for url in ("http://example.com/a", "https://localhost/a", "https://printer.local/a",
                    "https://192.168.1.1/a", "https://127.1/a", "https://[::1]/a",
                    "https://user:pass@example.com/a", "https://example.com:8443/a"):
            with self.subTest(url=url), self.assertRaises(kit.Failure):
                kit.validate_url(url, private)
        with self.assertRaises(kit.Failure):
            kit.validate_url("https://public-looking.example/a", private)

    def test_no_fetch_requires_unchanged_check_time_even_for_same_bytes(self):
        original = {"state": "saved", "blanked": False, "checkedAt": 123,
                    "copy": {"src": "/media/" + "a" * 64 + ".svg", "bytes": 482,
                             "fetchedAt": 123, "mediaType": "svg"}}
        snap = kit.media_snapshot(original)
        self.assertEqual(snap["sha256"], "a" * 64)
        missing = dict(snap)
        del missing["checkedAt"]
        self.assertFalse(kit.copy_checks(missing, [missing])["noFetch"])
        self.assertTrue(kit.copy_checks(snap, [snap])["noFetch"])
        import copy
        changed = copy.deepcopy(snap)
        changed["checkedAt"] += 1
        self.assertFalse(kit.copy_checks(snap, [changed])["noFetch"])
        changed = copy.deepcopy(snap)
        changed["state"] = "fetching"
        self.assertFalse(kit.copy_checks(snap, [changed])["noFetch"])
        changed = copy.deepcopy(snap)
        changed["state"] = "unreachableUsingCopy"
        self.assertFalse(kit.copy_checks(snap, [changed])["noFetch"])
        self.assertTrue(kit.copy_checks(snap, [changed])["savedCopy"])
        self.assertFalse(kit.copy_checks(snap, [None])["noFetch"])
        self.assertFalse(kit.copy_checks(snap, [None])["sameSha"])
        changed = copy.deepcopy(snap)
        changed["sha256"] = "b" * 64
        self.assertFalse(kit.copy_checks(snap, [changed])["sameSha"])
        self.assertFalse(kit.copy_checks(snap, [changed])["noFetch"])

    def test_result_serialization_redacts_all_url_paths_queries_and_keys(self):
        import json
        import tempfile
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "d064.json"
            doc = {"urlHost": "example.com", "diagnostic": "https://example.com/secret/path?token=private-value#frag",
                   "nested": ["http://other.test/query?q=private-value", "private-value"],
                   "quoted": 'https://example.com/path?x="secret" trailing'}
            kit.write_result(path, doc, [b"private-value"])
            text = path.read_text()
            self.assertEqual(json.loads(text)["urlHost"], "example.com")
            for forbidden in ("https://", "http://", "secret/path", "?token=", "?q=", "private-value"):
                self.assertNotIn(forbidden, text)

    def test_logo_region_excludes_sponsor_accent_and_empty_panel(self):
        baseline = [[(102, 102, 102)] * 480 for _ in range(270)]
        frame = [list(row) for row in baseline]
        # Actual border-box sponsor panel x400..455 and accent x400.
        for y in range(14, 36):
            for x in range(400, 455):
                frame[y][x] = (244, 245, 247)
            frame[y][400] = (245, 183, 0)
        self.assertFalse(kit.logo_painted(frame, baseline, kit.LOGO_RECT))
        for y in range(20, 30):
            for x in range(408, 418):
                frame[y][x] = (180, 30, 40)
        self.assertTrue(kit.logo_painted(frame, baseline, kit.LOGO_RECT))

    def test_log_window_records_late_paints_without_using_them_for_verdict(self):
        text = "before: late paint\nnow: late paint slot 5\nnow: K2g\n"
        offset = text.index("now:")
        diagnostic = kit.log_diagnostics(text.encode()[offset:])
        self.assertEqual(diagnostic["latePaintLines"], ["now: late paint slot 5"])
        self.assertEqual(diagnostic["k2gPaintStallK3Lines"], ["now: K2g"])

    def test_log_redaction_removes_loopback_public_addresses_and_urls(self):
        raw = b'peer [::1]:1234 remote 8.8.8.8 https://example.com/secret?q=private token: "12345678901234567890"'
        data = kit.redacted_bytes(raw, [])
        for forbidden in (b"::1", b"8.8.8.8", b"https://", b"secret", b"?q=", b"12345678901234567890"):
            self.assertNotIn(forbidden, data)

    def test_offline_probe_timeout_is_unknown_not_confirmed(self):
        from unittest.mock import patch
        import subprocess
        for code, expected in ((0, True), (10, False), (11, False), (2, None)):
            with patch.object(kit.subprocess, "run", return_value=Mock(returncode=code)) as run:
                self.assertIs(kit.reachable("example.com", 443), expected)
                self.assertEqual(run.call_args.kwargs["timeout"], 3)
        with patch.object(kit.subprocess, "run", side_effect=subprocess.TimeoutExpired("probe", 3)):
            self.assertIsNone(kit.reachable("example.com", 443))

    def test_health_diagnostics_exclude_pre_cue_records(self):
        rows = [{"mono": 12, "events": [{"atUtcMs": 999, "text": "old K2g"},
                                           {"atUtcMs": 1200, "text": "K2g"}],
                 "supervisor": {"records": [{"detectedUtcMs": 900, "kind": "K3a"},
                                               {"detectedUtcMs": 1100, "kind": "K2g"}]}}]
        result = kit.diagnostic_events(rows, 10, 1000)
        self.assertEqual(len(result["records"]), 1)
        self.assertEqual(result["records"][0]["detectedSinceCueMs"], 100)
        self.assertEqual(len(result["k2gPaintStallK3"]), 2)

    def test_completed_checks_cannot_hide_an_interrupted_execution(self):
        measured: dict = {k: True for k in ("setup", "pin", "cue", "offlineConfirmed", "replug", "cleanup", "evidenceScan", "execution")}
        measured["take"] = {k: True for k in ("painted", "sameSha", "savedCopy", "noFetch")}
        measured["recoveryK3"] = {k: True for k in ("k3Detected", "healthy", "cropMatch", "sameSha", "noFetch")}
        measured["recoveryK1"] = {k: True for k in ("healthyNewPid", "cropMatch", "sameSha", "noFetch")}
        measured["execution"] = False
        self.assertEqual(kit.verdicts(measured, False)["overall"], "FAIL")

    def test_single_channel_settings_preserve_preview_default(self):
        settings = kit.settings(12345)
        self.assertEqual(len(settings["channels"]), 1)
        self.assertEqual(settings["channels"][0]["ndi"]["sourceName"], "NOPLAYOUT D064 Web Image")
        self.assertTrue(settings["channels"][0]["ndi"]["enabled"])
        self.assertNotIn("preview", settings)

    def test_real_row_entrypoint_and_packaging_exist(self):
        self.assertTrue(callable(kit.main))
        self.assertTrue(callable(kit.run_row))
        for file in ("RUN-D064-WEBIMAGE.command", "D064.md"):
            self.assertTrue((ROOT / "scripts/kit" / file).is_file())
        xtask = (ROOT / "crates/xtask/src/main.rs").read_text()
        self.assertIn('"lib/d064-kit.py"', xtask)

    def test_offline_retries_once_and_never_accepts_unknown(self):
        for observations, expected, calls in [([False], True, 1),
                                               ([True, False], True, 2),
                                               ([True, True], False, 2),
                                               ([None, None], False, 2)]:
            prompt, check = Mock(), Mock(side_effect=observations)
            result = kit.confirm_offline(False, prompt, check)
            self.assertIs(result, expected)
            self.assertEqual(check.call_count, calls)
            self.assertEqual(prompt.call_count, calls)
        prompt, check = Mock(), Mock()
        self.assertEqual(kit.confirm_offline(True, prompt, check), "skipped (dry run)")
        prompt.assert_not_called()
        check.assert_not_called()


if __name__ == "__main__":
    unittest.main()
