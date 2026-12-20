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
        addresses = [(kit.socket.AF_INET, kit.socket.SOCK_STREAM, 6, "", ("192.0.2.1", 443))]
        with patch.object(kit.subprocess, "run", side_effect=subprocess.TimeoutExpired("probe", 3)):
            self.assertEqual(kit.tcp_probe(addresses)["result"], "timeout-unknown")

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

    def test_offline_dry_run_never_prompts_or_accepts(self):
        prompt, poll = Mock(), Mock()
        record = {"tries": [], "accepted": False}
        self.assertEqual(kit.confirm_offline(True, prompt, poll, record, "example.com"), "skipped (dry run)")
        prompt.assert_not_called()
        poll.assert_not_called()
        self.assertFalse(record["accepted"])


class OfflineProbeTests(unittest.TestCase):
    def test_errno_classes_and_aggregate_fail_closed(self):
        import errno
        self.assertTrue(callable(getattr(kit, "connection_outcome", None)), "missing errno classifier")
        for name in ("ENETUNREACH", "EHOSTUNREACH", "ENETDOWN", "EHOSTDOWN", "EADDRNOTAVAIL"):
            self.assertEqual(kit.connection_outcome(getattr(errno, name)), "unreachable")
        for code in (None, errno.ECONNREFUSED, errno.ECONNRESET):
            self.assertEqual(kit.connection_outcome(code), "reachable")
        for code in (errno.ETIMEDOUT, errno.EACCES, -1):
            self.assertEqual(kit.connection_outcome(code), "timeout-unknown")
        for outcomes, expected in ((["unreachable"] * 2, "unreachable"),
                                   (["unreachable", "reachable"], "reachable"),
                                   (["timeout-unknown", "reachable"], "reachable"),
                                   (["unreachable", "timeout-unknown"], "timeout-unknown"),
                                   ([], "timeout-unknown")):
            self.assertEqual(kit.probe_outcome([{"outcome": x} for x in outcomes]), expected)

    def test_child_timeout_crash_and_bad_output_never_mean_offline(self):
        import subprocess
        from unittest.mock import patch
        addresses = [(kit.socket.AF_INET, kit.socket.SOCK_STREAM, 6, "", ("192.0.2.1", 443))]
        self.assertTrue(callable(getattr(kit, "tcp_probe", None)), "missing cached TCP probe")
        for failure in (subprocess.TimeoutExpired("probe", 3), OSError("private"),
                        Mock(returncode=1, stdout="private"), Mock(returncode=0, stdout="bad"),
                        Mock(returncode=0, stdout='["malformed-row"]')):
            with self.subTest(failure=type(failure).__name__), patch.object(kit.subprocess, "run") as run:
                if isinstance(failure, Exception):
                    run.side_effect = failure
                else:
                    run.return_value = failure
                result = kit.tcp_probe(addresses)
                self.assertEqual(result["result"], "timeout-unknown")
                self.assertEqual(run.call_args.kwargs["timeout"], 3)
                self.assertNotIn("192.0.2.1", str(result))

    def test_children_record_errno_not_addresses_and_dns_error_name(self):
        import errno
        import socket
        from unittest.mock import patch
        addresses = [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("192.0.2.1", 443))]
        for code in (None, errno.ENETUNREACH, errno.ETIMEDOUT, errno.ECONNREFUSED, errno.ECONNRESET):
            sock = Mock()
            sock.__enter__ = Mock(return_value=sock)
            sock.__exit__ = Mock(return_value=False)
            if code is not None:
                sock.connect.side_effect = OSError(code, "private address detail")
            with patch.object(kit.socket, "socket", return_value=sock):
                rows = kit.tcp_probe_child(addresses)
            self.assertEqual(rows[0]["outcome"], kit.connection_outcome(code))
            self.assertEqual(rows[0]["errno"], errno.errorcode[code] if code is not None else None)
            self.assertNotIn("192.0.2", str(rows))
            self.assertNotIn("private", str(rows))
        with patch.object(kit.socket, "getaddrinfo", side_effect=socket.gaierror(socket.EAI_AGAIN, "private")):
            self.assertEqual(kit.resolve_child("example.com", 443), {"addresses": [], "dns": "failed:EAI_AGAIN"})
        with patch.object(kit.socket, "getaddrinfo", return_value=addresses * 2):
            self.assertEqual(kit.resolve_child("example.com", 443), {"addresses": addresses, "dns": "resolved"})

    def test_resolution_is_bounded_and_addresses_stay_only_in_memory(self):
        import json
        import subprocess
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "resolve_addresses", None)), "missing bounded address cache")
        address = [2, 1, 6, "", ["192.0.2.1", 443]]
        with patch.object(kit.subprocess, "run", return_value=Mock(returncode=0, stdout=json.dumps({"addresses": [address], "dns": "resolved"}))) as run:
            cached, dns = kit.resolve_addresses("example.com", 443)
            self.assertEqual(cached, [address])
            self.assertEqual(dns, "resolved")
            self.assertEqual(run.call_args.kwargs["timeout"], 3)
        with patch.object(kit.subprocess, "run", side_effect=subprocess.TimeoutExpired("dns", 3)):
            self.assertEqual(kit.resolve_addresses("example.com", 443), ([], "timeout"))
        with patch.object(kit.subprocess, "run", return_value=Mock(returncode=0, stdout='{"addresses": [], "dns": "failed:EAI_AGAIN"}')):
            self.assertEqual(kit.resolve_addresses("example.com", 443), ([], "failed:EAI_AGAIN"))


class InterfaceTests(unittest.TestCase):
    IFCONFIG = """lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384
    inet 192.0.2.2 netmask 0xff000000
    inet6 2001:db8::2 prefixlen 64
    ether 02:00:00:00:00:02
en0: flags=8863<UP,BROADCAST,RUNNING,SIMPLEX,MULTICAST> mtu 1500
    status: active
en1: flags=8863<UP,BROADCAST,RUNNING,SIMPLEX,MULTICAST> mtu 1500
    status: active
en11: flags=8863<UP,BROADCAST,RUNNING,SIMPLEX,MULTICAST> mtu 1500
    status: active
utun1: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1380
"""
    ROUTES4 = """Routing tables

Internet:
Destination        Gateway            Flags        Netif Expire
default            192.0.2.1           UGScg        en0
default            192.0.2.1           UGScIg       en1
default            link#7             UCSIg        utun1
192.0.2/24         link#4             UCS          en0
"""
    ROUTES6 = """Routing tables

Internet6:
Destination        Gateway            Flags        Netif Expire
default            2001:db8::1%utun1  UGcIg        utun1
"""
    PORTS = """Hardware Port: Ethernet
Device: en0
Ethernet Address: 02:00:00:00:00:02

Hardware Port: Wi-Fi
Device: en1
Ethernet Address: 02:00:00:00:00:03

Hardware Port: Pro
Device: en11
Ethernet Address: 02:00:00:00:00:04

VLAN Configurations
===================
"""

    def snapshot(self, ifconfig=None, routes4=None, routes6=None, errors=None):
        self.assertTrue(callable(getattr(kit, "interface_state", None)), "missing pure interface snapshot")
        return kit.interface_state(self.IFCONFIG if ifconfig is None else ifconfig,
                                   self.ROUTES4 if routes4 is None else routes4,
                                   self.ROUTES6 if routes6 is None else routes6,
                                   self.PORTS, {"en1": "On"}, errors or [])

    def test_mini_shaped_active_and_scoped_defaults_are_paths_not_pro_or_utun(self):
        snap = self.snapshot()
        self.assertEqual(snap["signal"], "online")
        self.assertEqual(snap["onlinePaths"], ["en0", "en1"])
        rows = {r["name"]: r for r in snap["interfaces"]}
        self.assertEqual(rows["en1"]["port"], "Wi-Fi")
        self.assertEqual(rows["en11"]["defaultRoute"], {"v4": False, "v6": False})
        self.assertTrue(rows["utun1"]["defaultRoute"]["v6"])

    def test_utun_only_and_inactive_stale_defaults_are_offline(self):
        inactive = self.IFCONFIG.replace("status: active", "status: inactive")
        self.assertEqual(self.snapshot(ifconfig=inactive)["signal"], "offline")
        v4 = self.ROUTES4.replace("UGScg        en0", "UGScg        utun1").replace("UGScIg       en1", "UGScIg       utun1")
        self.assertEqual(self.snapshot(routes4=v4)["signal"], "offline")

    def test_statusless_requires_both_up_and_running(self):
        text = self.IFCONFIG.replace("    status: active\n", "")
        self.assertEqual(self.snapshot(ifconfig=text)["onlinePaths"], ["en0", "en1"])
        self.assertEqual(self.snapshot(ifconfig=text.replace("UP,BROADCAST,RUNNING", "UP,BROADCAST"))["signal"], "offline")

    def test_command_errors_or_unparseable_output_are_unknown_even_with_a_path(self):
        self.assertEqual(self.snapshot(errors=["netstat inet6: timeout"])["signal"], "unknown")
        for key in ("ifconfig", "routes4", "routes6"):
            with self.subTest(key=key):
                self.assertEqual(self.snapshot(**{key: "bad private output"})["signal"], "unknown")
        self.assertEqual(kit.interface_state(self.IFCONFIG, self.ROUTES4, self.ROUTES6,
                                            "bad", {}, [])["signal"], "unknown")

    def test_partial_route_table_corruption_cannot_be_treated_as_offline(self):
        inactive = self.IFCONFIG.replace("status: active", "status: inactive")
        malformed = self.ROUTES4 + "truncated-private-route-row\n"
        self.assertEqual(self.snapshot(ifconfig=inactive, routes4=malformed)["signal"], "unknown")

    def test_collector_only_runs_read_only_commands_and_records_each_failure(self):
        import subprocess
        from unittest.mock import patch
        fixtures = {("/sbin/ifconfig", "-a"): self.IFCONFIG,
                    ("/usr/sbin/netstat", "-rn", "-f", "inet"): self.ROUTES4,
                    ("/usr/sbin/netstat", "-rn", "-f", "inet6"): self.ROUTES6,
                    ("/usr/sbin/networksetup", "-listallhardwareports"): self.PORTS,
                    ("/usr/sbin/networksetup", "-getairportpower", "en1"): "Wi-Fi Power (en1): On\n"}
        for broken in (None,) + tuple(fixtures):
            def run(argv, **kwargs):
                self.assertEqual(kwargs["timeout"], 3)
                self.assertEqual(kwargs["env"]["LC_ALL"], "C")
                key = tuple(argv)
                self.assertIn(key, fixtures)
                if key == broken:
                    raise subprocess.TimeoutExpired("private argv", 3)
                return Mock(returncode=0, stdout=fixtures[key])
            with self.subTest(broken=broken), patch.object(kit.subprocess, "run", side_effect=run):
                snap = kit.interface_snapshot()
            self.assertEqual(snap["signal"], "online" if broken is None else "unknown")
            self.assertNotIn("private argv", str(snap))
            self.assertNotIn("192.0.2", str(snap))

    def test_snapshot_has_no_addresses_and_existing_evidence_scan_accepts_it(self):
        import json
        import tempfile
        snap = self.snapshot()
        text = json.dumps(snap)
        for token in ("192.0.2", "2001:db8", "02:00:00", "link#"):
            self.assertNotIn(token, text)
        self.assertEqual(kit.scanner.findings(text.encode(), []), [])
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "d064.json"
            kit.write_result(path, {"offlineCheck": {"baseline": {"interfaces": snap}}}, [])
            self.assertEqual(json.loads(path.read_text())["offlineCheck"]["baseline"]["interfaces"], snap)


class OfflineConfirmationTests(unittest.TestCase):
    class Clock:
        now = 0.0

        def sleep(self, seconds):
            self.now += seconds

    @staticmethod
    def poll(probe="unreachable", signal="offline", wifi=False):
        return {"atUtcMs": 123, "probe": {"result": probe, "perAddress": [], "dns": "timeout", "elapsedMs": 1},
                "interfaces": {"signal": signal, "onlinePaths": ["en1"] if wifi else [],
                               "wifiPower": {"en1": "On" if wifi else "Off"},
                               "interfaces": [{"name": "en1", "port": "Wi-Fi"}],
                               "errors": ["ifconfig: timeout"] if signal == "unknown" else []}}

    def confirm(self, poll, record, prompt=None, emit=None):
        clock = self.Clock()
        return kit.confirm_offline(False, prompt or Mock(), poll, record, "example.com",
                                   emit=emit or Mock(), clock=lambda: clock.now, sleep=clock.sleep)

    def test_accepts_only_both_signals_and_stops_polling_early(self):
        record = {"tries": [], "accepted": False}
        poll = Mock(side_effect=[self.poll("reachable", "online"), self.poll()])
        self.assertIs(self.confirm(poll, record), True)
        self.assertTrue(record["accepted"])
        self.assertEqual(len(record["tries"]), 1)
        self.assertEqual(len(record["tries"][0]["polls"]), 2)
        self.assertEqual(poll.call_count, 2)
        record = {"tries": [], "accepted": False}
        poll = Mock(return_value=self.poll())
        self.assertIs(self.confirm(poll, record), True)
        self.assertEqual(poll.call_count, 1)

    def test_wifi_on_first_try_then_off_second_names_port_and_allows_retry(self):
        record, prompt, emit = {"tries": [], "accepted": False}, Mock(), Mock()
        poll = Mock(side_effect=[self.poll("reachable", "online", True)] * 10 + [self.poll()])
        self.assertIs(self.confirm(poll, record, prompt, emit), True)
        self.assertEqual(len(record["tries"]), 2)
        self.assertEqual(len(record["tries"][0]["polls"]), 10)
        self.assertIn("try 2 of 3", prompt.call_args_list[1].args[0])
        self.assertTrue(any("Wi-Fi (en1)" in c.args[0] and "Turn Wi-Fi off" in c.args[0] for c in emit.call_args_list))
        self.assertFalse(record["tries"][0]["accepted"])
        self.assertTrue(record["tries"][1]["accepted"])

    def test_unknown_probe_or_interface_fails_three_tries_with_saved_diagnosis(self):
        for poll in (self.poll("timeout-unknown"), self.poll(signal="unknown"), self.poll("reachable", "online")):
            record, prompt, emit = {"tries": [], "accepted": False}, Mock(), Mock()
            with self.subTest(poll=poll), self.assertRaisesRegex(kit.Failure, "offline not confirmed after 3 tries.*setup failure, not a product failure"):
                self.confirm(Mock(return_value=poll), record, prompt, emit)
            self.assertFalse(record["accepted"])
            self.assertEqual(prompt.call_count, 3)
            self.assertEqual(len(record["tries"]), 3)
            self.assertTrue(all(len(t["polls"]) == 10 for t in record["tries"]))
            lines = " ".join(c.args[0] for c in emit.call_args_list)
            self.assertIn("VPN" if poll["probe"]["result"] == "timeout-unknown" else
                          "Couldn't read" if poll["interfaces"]["signal"] == "unknown" else "still works", lines)

    def test_baseline_is_required_online_reachable_and_zero_cache_is_setup_failure(self):
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "prepare_offline_check", None)), "missing baseline check")
        cached = [(kit.socket.AF_INET, 1, 6, "", ("192.0.2.1", 443))]
        for baseline in (self.poll("reachable"), self.poll("unreachable", "online"), self.poll("timeout-unknown", "unknown")):
            doc = {}
            with patch.object(kit, "resolve_addresses", return_value=(cached, "resolved")), \
                    patch.object(kit, "network_poll", return_value=baseline), \
                    self.assertRaisesRegex(kit.Failure, "offline detector self-check failed"):
                kit.prepare_offline_check("example.com", 443, doc)
            self.assertEqual(doc["offlineCheck"]["baseline"], baseline)
            self.assertEqual(doc["offlineCheck"]["cachedAddressCount"], 1)
        with patch.object(kit, "resolve_addresses", return_value=([], "timeout")), \
                self.assertRaisesRegex(kit.Failure, "no cached addresses.*setup failure"):
            kit.prepare_offline_check("example.com", 443, {})

    def test_dns_timeout_does_not_override_the_tcp_or_interface_signal(self):
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "network_poll", None)), "missing combined poll")
        tcp = {"result": "unreachable", "perAddress": [{"family": "inet", "errno": "ENETUNREACH", "outcome": "unreachable", "ms": 1}], "elapsedMs": 1}
        with patch.object(kit, "tcp_probe", return_value=tcp), \
                patch.object(kit, "resolve_addresses", return_value=([], "timeout")), \
                patch.object(kit, "interface_snapshot", return_value=self.poll()["interfaces"]):
            poll = kit.network_poll("example.com", 443, [])
        self.assertEqual(poll["probe"]["dns"], "timeout")
        record = {"tries": [], "accepted": False}
        self.assertTrue(self.confirm(lambda: poll, record))
        import json
        self.assertEqual(kit.scanner.findings(json.dumps(poll).encode(), []), [])


class OfflineIntegrationTests(unittest.TestCase):
    def test_bad_baseline_stops_real_row_before_cue_even_in_dry_run(self):
        from unittest.mock import patch
        pin = {"state": "saved", "sha256": "a" * 64, "bytes": 12}
        cached = [(kit.socket.AF_INET, 1, 6, "", ("192.0.2.1", 443))]
        for dry in (False, True):
            result, measured = {"setup": {}}, {}
            with patch.object(kit, "setup_item", return_value="1"), \
                    patch.object(kit, "get_media", return_value=pin), \
                    patch.object(kit, "resolve_addresses", return_value=(cached, "resolved")), \
                    patch.object(kit, "network_poll", return_value=OfflineConfirmationTests.poll("reachable", "offline")), \
                    patch.object(kit.driver, "execute_api") as cue, \
                    self.assertRaisesRegex(kit.Failure, "offline detector self-check failed"):
                kit.run_row(Mock(), Mock(), Mock(), Mock(), "https://example.com/logo", "example.com", dry, result, measured)
            cue.assert_not_called()
            self.assertNotIn("cue", measured)
            self.assertIn("offlineCheck", result)

    def test_three_try_failure_survives_actual_main_writer_and_replug(self):
        import contextlib
        import io
        import json
        import tempfile
        from unittest.mock import patch
        cached = [(kit.socket.AF_INET, 1, 6, "", ("192.0.2.1", 443))]
        online = OfflineConfirmationTests.poll("reachable", "online")
        timeout = OfflineConfirmationTests.poll("timeout-unknown", "offline")
        clock = OfflineConfirmationTests.Clock()
        confirm = kit.confirm_offline
        def failed_confirm(*args):
            return confirm(*args, emit=Mock(), clock=lambda: clock.now, sleep=clock.sleep)
        pin = {"state": "saved", "sha256": "a" * 64, "bytes": 12}
        api, app, pictures, observation, common = Mock(), Mock(), Mock(), Mock(), Mock()
        api.token = "only-unit-token"
        observation.thread.ident = None
        pictures.latest.return_value = (0, b"jpeg")
        common.co_load.return_value = []
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "VERSION").write_text("unit")
            with contextlib.ExitStack() as stack:
                for obj, name, kwargs in ((kit, "ROOT", {"new": root}),
                         (kit.sys, "argv", {"new": ["d064-kit.py", "--offline-mode", "cable"]}),
                         (kit, "check_paths", {}), (kit, "validate_url", {"return_value": ("example.com", 443)}),
                         (kit, "load", {"return_value": common}),
                         (kit.show_kit, "launch_app", {"return_value": app}),
                         (kit, "discover", {"return_value": (api, 111)}),
                         (kit, "setup_item", {"return_value": "1"}), (kit, "get_media", {"return_value": pin}),
                         (kit, "resolve_addresses", {"return_value": (cached, "resolved")}),
                         (kit, "network_poll", {"side_effect": [online] + [timeout] * 31}),
                         (kit, "confirm_offline", {"side_effect": failed_confirm}),
                         (kit, "Pictures", {"return_value": pictures}), (kit, "Observation", {"return_value": observation}),
                         (kit, "decode_picture", {"return_value": []}),
                         (kit.driver, "check_ndi", {}), (kit.driver, "execute_api", {}),
                         (kit.driver, "stop_ndi_watch", {}), (kit.show_kit, "stop", {}),
                         (kit.show_kit, "add_private_key", {}), (kit.show_kit, "keep_logs_default", {"return_value": False}),
                         (kit.show_kit, "cleanup_profile", {})):
                    stack.enter_context(patch.object(obj, name, **kwargs))
                stack.enter_context(patch("builtins.input", return_value=""))
                stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
                self.assertEqual(kit.main(), 1)
            paths = list(root.glob("results/*/d064.json"))
            self.assertEqual(len(paths), 1)
            result = json.loads(paths[0].read_text())
            self.assertEqual(len(result["offlineCheck"]["tries"]), 3)
            self.assertTrue(all(len(t["polls"]) == 10 for t in result["offlineCheck"]["tries"]))
            self.assertFalse(result["offlineConfirmed"])
            self.assertFalse(result["offlineCheck"]["accepted"])
            self.assertIn("setup failure, not a product failure", result["failure"])
            self.assertEqual(result["replugCheck"]["probe"]["result"], "timeout-unknown")
            self.assertTrue(result["checks"]["replug"])
            self.assertTrue(result["checks"]["evidenceScan"])
            self.assertEqual(result["verdict"]["overall"], "FAIL")

    def test_network_snapshot_cli_is_json_read_only_and_does_not_need_kit_paths(self):
        import contextlib
        import io
        import json
        from unittest.mock import patch
        poll = OfflineConfirmationTests.poll("reachable", "online", True)
        out = io.StringIO()
        with patch.object(kit.sys, "argv", ["d064-kit.py", "--network-snapshot"]), \
                patch.object(kit, "resolve_addresses", return_value=([], "timeout")), \
                patch.object(kit, "network_poll", return_value=poll), \
                patch.object(kit, "check_paths") as paths, \
                patch.object(kit.show_kit, "launch_app") as launch, contextlib.redirect_stdout(out):
            self.assertEqual(kit.main(), 0)
        value = json.loads(out.getvalue())
        self.assertEqual(value["interfaces"]["signal"], "online")
        self.assertIn("Wi-Fi (en1)", " ".join(value["operatorLines"]))
        launch.assert_not_called()
        paths.assert_not_called()


class FakePf:
    def __init__(self, before="Disabled"):
        self.before, self.enabled, self.rule, self.table = before, before, "", ""
        self.calls, self.packets = [], 0
        self.refuse_sudo = self.no_anchor = self.bad_status = False

    def __call__(self, argv, **kwargs):
        import subprocess
        self.calls.append((argv, kwargs))
        text, rc = "", 0
        args = argv[2:] if argv[:2] == ["/usr/bin/sudo", "-n"] else argv
        if argv == ["/usr/bin/sudo", "-v"]:
            rc = int(self.refuse_sudo)
        elif args[:1] == ["/bin/sh"]:
            # Model the new single root transaction at its runner boundary.
            self(["/usr/bin/sudo", "-n", "/sbin/pfctl", "-a", kit.PF_ANCHOR, "-f", "-"], **kwargs)
            text = self(["/usr/bin/sudo", "-n", "/sbin/pfctl", "-E"]).stdout
        elif args[:1] == ["/sbin/pfctl"]:
            args = args[1:]
            if args == ["-s", "info"]:
                text = "Status: " + ("Enabled" if self.bad_status else self.enabled) + "\n"
            elif args == ["-sr"]:
                text = '' if self.no_anchor else 'anchor "com.apple/*" all\n'
            elif args == ["-E"]:
                self.enabled, text = "Enabled", "pf enabled\nToken : 12345\n"
            elif args == ["-X", "12345"]:
                self.enabled = self.before
            elif "-f" in args:
                text_in = kwargs["input"]
                self.table = text_in.split("{", 1)[1].split("}", 1)[0].replace(",", "\n")
                self.rule = text_in.splitlines()[1] + "\n"
            elif "-F" in args:
                self.rule, self.table = "", ""
            elif "-T" in args:
                text = self.table
            elif "-vsr" in args:
                text = self.rule + "  [ Evaluations: 1 Packets: %d Bytes: 40 States: 0 ]\n" % self.packets
            elif "-sr" in args:
                text = self.rule
        return subprocess.CompletedProcess(argv, rc, text, "")


class PfTests(unittest.TestCase):
    addresses = [(kit.socket.AF_INET, 1, 6, "", ("192.0.2.1", 443)),
                 (kit.socket.AF_INET6, 1, 6, "", ("2001:db8::1", 443, 0, 0))]

    def block(self, fake=None, **kwargs):
        self.assertTrue(callable(getattr(kit, "PfBlock", None)), "missing kit-owned pf lifecycle")
        fake = fake or FakePf()
        result, measured = {}, {}
        block = kit.PfBlock("test", result, measured, runner=fake, admin=lambda: True, **kwargs)
        return block, fake, result, measured

    def test_load_readback_release_is_private_scoped_and_idempotent(self):
        import json
        block, fake, result, measured = self.block()
        block.authorize()
        block.load(self.addresses)
        self.assertEqual(result["pfBlock"]["anchor"], "com.apple/noplayout.d064")
        self.assertEqual(result["pfBlock"]["readback"], {"rules": 1, "tableCount": 2})
        self.assertTrue(result["pfBlock"]["tokenObtained"])
        self.assertEqual(result["pfBlock"]["watchdog"], {"armed": True, "seconds": 600})
        block.cleanup()
        calls = len(fake.calls)
        block.cleanup()
        self.assertEqual(len(fake.calls), calls)
        self.assertEqual(result["pfBlock"]["statusAfter"], "Disabled")
        self.assertTrue(result["pfBlock"]["restored"])
        self.assertEqual(result["pfBlock"]["anchorRulesAfter"], 0)
        self.assertTrue(result["pfBlock"]["tokenReleased"])
        self.assertTrue(measured["pfCleanup"])
        self.assertIn((["/usr/bin/sudo", "-n", "/sbin/pfctl", "-X", "12345"]), [c[0] for c in fake.calls])
        for argv, opts in fake.calls:
            self.assertNotIn("start_new_session", opts)
            for address in ("192.0.2.1", "2001:db8::1"):
                self.assertNotIn(address, str(argv))
                self.assertNotIn(address, json.dumps(result))
        self.assertEqual(kit.scanner.findings(json.dumps(result).encode(), []), [])
        self.assertEqual(sum(argv == ["/usr/bin/sudo", "-v"] for argv, _ in fake.calls), 1)

    def test_enabled_pf_kills_only_cached_destination_states_and_restores_enabled(self):
        self.assertTrue(callable(getattr(kit, "PfBlock", None)), "missing state cleanup")
        fake = FakePf("Enabled")
        original = fake.__call__
        def runner(argv, **kwargs):
            child = original(argv, **kwargs)
            if argv[-1:] == ["-ss"]:
                child.stdout = "all tcp 192.0.2.1:443 <- 192.0.2.2:50000 ESTABLISHED:ESTABLISHED\n"
            return child
        block = kit.PfBlock("states", {}, {}, runner=runner, admin=lambda: True, emit=Mock())
        block.authorize()
        block.load(self.addresses)
        kills = [a for a, _ in fake.calls if "-k" in a]
        self.assertEqual(len(kills), 2)
        self.assertEqual(kills[0][-4:], ["-k", "0.0.0.0/0", "-k", "192.0.2.1"])
        self.assertEqual(kills[1][-4:], ["-k", "::/0", "-k", "2001:db8::1"])
        block.cleanup()
        self.assertEqual(block.record["statusAfter"], "Enabled")
        self.assertTrue(block.record["restored"])

    def test_readback_and_enable_parse_errors_unload_and_release_when_token_known(self):
        self.assertTrue(callable(getattr(kit, "PfBlock", None)), "missing fail-closed loading")
        for problem in ("token", "table", "rule", "counter"):
            fake = FakePf()
            def runner(argv, **kwargs):
                child = fake(argv, **kwargs)
                if (problem == "token" and "/bin/sh" in argv or
                    problem == "table" and argv[-1:] == ["show"] or
                    problem == "rule" and fake.rule and argv[-1:] == ["-sr"] or
                    problem == "counter" and argv[-1:] == ["-vsr"]):
                    child.stdout = "unparseable private diagnostic"
                return child
            block = kit.PfBlock("parse", {}, {}, runner=runner, admin=lambda: True, emit=Mock())
            block.authorize()
            with self.subTest(problem=problem), self.assertRaises(kit.Failure):
                block.load(self.addresses)
                block.packets()
            block.cleanup()
            self.assertTrue(any("-F" in a for a, _ in fake.calls))
            if problem != "token":
                self.assertTrue(any("-X" in a for a, _ in fake.calls))

    def test_signal_during_enable_records_token_before_interrupt_and_undo(self):
        import os
        import signal
        import time
        self.assertTrue(callable(getattr(kit, "pf_guard", None)), "missing deferred signal handling")
        fake, result, measured = FakePf(), {}, {}
        def runner(argv, **kwargs):
            child = fake(argv, **kwargs)
            if "/bin/sh" in argv:
                os.kill(os.getpid(), signal.SIGTERM)
                time.sleep(.05)  # another unmasked kit thread can receive it
            return child
        block = kit.PfBlock("signal", result, measured, runner=runner, admin=lambda: True, emit=Mock())
        with self.assertRaises(KeyboardInterrupt), kit.pf_guard(block):
            block.authorize()
            block.load(self.addresses)
        self.assertTrue(result["pfBlock"]["tokenObtained"])
        self.assertTrue(result["pfBlock"]["tokenReleased"])
        self.assertTrue(result["pfBlock"]["restored"])

    def test_unknown_enable_token_cannot_report_clean_hygiene_when_pf_was_enabled(self):
        fake, result, measured = FakePf("Enabled"), {}, {}
        def runner(argv, **kwargs):
            child = fake(argv, **kwargs)
            if "/bin/sh" in argv:
                child.stdout = "Token : unreadable"
            return child
        block = kit.PfBlock("unknown", result, measured, runner=runner, admin=lambda: True, emit=Mock())
        block.authorize()
        with self.assertRaises(kit.Failure):
            block.load(self.addresses)
        self.assertFalse(measured["pfCleanup"])
        self.assertFalse(result["pfBlock"]["tokenReleased"])

    def test_nonadmin_refusal_and_missing_system_anchor_never_load_rules(self):
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "PfBlock", None)), "missing privilege preflight")
        for problem in ("admin", "sudo", "anchor"):
            fake, result, measured = FakePf(), {}, {}
            fake.refuse_sudo, fake.no_anchor = problem == "sudo", problem == "anchor"
            block = kit.PfBlock("test", result, measured, runner=fake, admin=lambda: problem != "admin")
            with self.subTest(problem=problem), self.assertRaises(kit.Failure):
                block.authorize()
                block.load(self.addresses)
            block.cleanup()
            self.assertFalse(any("-f" in argv for argv, _ in fake.calls))
            if problem == "admin":
                self.assertEqual(fake.calls, [])
            if problem == "sudo":
                self.assertEqual(len(fake.calls), 1)

    def test_cleanup_status_mismatch_fails_hygiene_and_prints_exact_fix(self):
        block, fake, result, measured = self.block()
        block.authorize()
        block.load(self.addresses)
        fake.bad_status = True
        emit = Mock()
        block.emit = emit
        block.cleanup()
        self.assertFalse(measured["pfCleanup"])
        self.assertFalse(result["pfBlock"]["restored"])
        self.assertIn("sudo /sbin/pfctl -X 12345", " ".join(c.args[0] for c in emit.call_args_list))
        self.assertEqual(kit.verdicts(dict(pfCleanup=False), True)["pfCleanup"], "FAIL")

    def test_pf_preparation_unions_three_dns_passes_and_requires_a_real_connection(self):
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "prepare_pf_check", None)), "missing pf baseline")
        online = OfflineConfirmationTests.poll("reachable", "online")
        online["probe"]["perAddress"] = [{"errno": None}, {"errno": "ENETUNREACH"}]
        online["interfaces"]["onlinePaths"] = ["en0"]
        api = Mock()
        api.call.return_value = {"ndi": {"runtime": {"state": "ok"}}}
        for connected in (True, False):
            doc = {}
            online["probe"]["perAddress"][0]["errno"] = None if connected else "ECONNREFUSED"
            with patch.object(kit, "resolve_addresses", side_effect=[([self.addresses[0]], "resolved"), (self.addresses, "resolved"), ([self.addresses[1]], "resolved")]) as dns, \
                    patch.object(kit, "network_poll", return_value=online), patch.object(kit.time, "sleep") as sleep:
                if connected:
                    self.assertEqual(len(kit.prepare_pf_check("example.com", 443, doc, api)), 2)
                    self.assertEqual(dns.call_count, 3)
                    self.assertEqual(sleep.call_count, 2)
                    self.assertEqual(doc["offlineCheck"]["baseline"]["ndiRuntimeState"], "ok")
                else:
                    with self.assertRaisesRegex(kit.Failure, "self-check failed"):
                        kit.prepare_pf_check("example.com", 443, doc, api)

    def test_probe_payload_is_on_stdin_not_in_process_arguments(self):
        from unittest.mock import patch
        import json
        import subprocess
        with patch.object(kit.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, '[{"outcome":"reachable","errno":null}]', '')) as run:
            kit.tcp_probe(self.addresses[:1])
        self.assertNotIn("192.0.2.1", str(run.call_args.args))
        self.assertEqual(json.loads(run.call_args.kwargs["input"]), json.loads(json.dumps(self.addresses[:1])))

    def test_pf_acceptance_requires_counter_network_health_and_unchanged_ndi(self):
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "pf_poll", None)), "missing firewall acceptance poll")
        block, fake, doc, measured = self.block()
        block.authorize()
        block.load(self.addresses)
        interfaces = {"signal": "online", "onlinePaths": ["en0"], "errors": []}
        api = Mock()
        api.call.return_value = {"ndi": {"runtime": {"state": "ok"}}}
        for problem in (None, "connected", "counter", "network", "ndi", "health", "child"):
            rows = [{"family": "inet", "errno": "ECONNREFUSED", "outcome": "reachable"},
                    {"family": "inet6", "errno": "ETIMEDOUT", "outcome": "timeout-unknown"}]
            if problem == "connected":
                rows[0]["errno"] = None
            if problem == "child":
                rows[0]["errno"] = "CHILD_TIMEOUT"
            def tcp(_):
                fake.packets += 0 if problem == "counter" else 2
                return {"perAddress": rows}
            snap = dict(interfaces, onlinePaths=[] if problem == "network" else ["en0"])
            api.call.side_effect = RuntimeError("private") if problem == "health" else None
            api.call.return_value = {"ndi": {"runtime": {"state": "missing" if problem == "ndi" else "ok"}}}
            with self.subTest(problem=problem), patch.object(kit, "tcp_probe", side_effect=tcp), \
                    patch.object(kit, "interface_snapshot", return_value=snap):
                poll = kit.pf_poll(block, api, self.addresses, "ok")
            self.assertEqual(poll["accepted"], problem is None)
            self.assertEqual(poll["counterDelta"], 0 if problem == "counter" else 2)
            if problem:
                self.assertTrue(kit.pf_operator_lines(poll))
        block.cleanup()

    def test_refresh_must_fail_for_network_reason_and_keep_copy_sha(self):
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "confirm_pf_refresh", None)), "missing engine refetch check")
        pin = dict(sha256="a" * 64, checkedAt=123, fetchedAt=123, state="saved", blanked=False)
        api = Mock()
        api.call.return_value = {"queued": ["https://example.com/logo"]}
        for problem in (None, "success", "sha", "category", "pending", "checkedTime", "fetchedTime"):
            clock, row = OfflineConfirmationTests.Clock(), {}
            final = dict(pin, state="unreachableUsingCopy", category="unreachable")
            if problem == "success":
                final["state"] = "saved"
                final["checkedAt"] = 124
            elif problem == "sha":
                final["sha256"] = "b" * 64
            elif problem == "category":
                final["category"] = "invalidImage"
            elif problem == "pending":
                final["state"] = "fetching"
            elif problem == "checkedTime":
                final["checkedAt"] = 124
            elif problem == "fetchedTime":
                final["fetchedAt"] = 124
            with self.subTest(problem=problem), patch.object(kit, "get_media", return_value=final):
                if problem is None:
                    got = kit.confirm_pf_refresh(api, "https://example.com/logo", pin, row,
                        clock=lambda: clock.now, sleep=clock.sleep)
                    self.assertEqual(got, final)
                    self.assertEqual(row["reasonCode"], "unreachable")
                    self.assertTrue(row["failedWithSameSha"])
                else:
                    with self.assertRaisesRegex(kit.Failure, "block didn't stop the engine's own fetch"):
                        kit.confirm_pf_refresh(api, "https://example.com/logo", pin, row,
                            clock=lambda: clock.now, sleep=clock.sleep)
                    self.assertFalse(row["failedWithSameSha"])

    def test_saved_state_with_unchanged_timestamps_can_be_an_inflight_refresh(self):
        from unittest.mock import patch
        pin = dict(sha256="a" * 64, checkedAt=123, fetchedAt=123, state="saved", blanked=False)
        failed = dict(pin, state="unreachableUsingCopy", category="unreachable")
        api = Mock()
        api.call.return_value = {"queued": ["https://example.com/logo"]}
        clock, record = OfflineConfirmationTests.Clock(), {}
        with patch.object(kit, "get_media", side_effect=[pin, pin, failed]):
            got = kit.confirm_pf_refresh(api, "https://example.com/logo", pin, record,
                clock=lambda: clock.now, sleep=clock.sleep)
        self.assertEqual(got, failed)
        self.assertTrue(record["failedWithSameSha"])
        self.assertGreater(clock.now, 0)

    def test_three_pf_tries_keep_polls_and_unload_on_failure(self):
        self.assertTrue(callable(getattr(kit, "confirm_pf_offline", None)), "missing pf retry flow")
        for success in (True, False):
            block, fake, doc, measured = self.block()
            block.authorize()
            block.load(self.addresses)
            record = doc["offlineCheck"] = {"tries": [], "accepted": False}
            clock = OfflineConfirmationTests.Clock()
            poll = {"anchorActive": True, "counterDelta": 0, "probe": {"blocked": success},
                    "showNetwork": {"ok": True}, "accepted": success, "refresh": {}}
            prompt = Mock()
            if success:
                self.assertTrue(kit.confirm_pf_offline(block, lambda: dict(poll), record, prompt=prompt,
                    emit=Mock(), clock=lambda: clock.now, sleep=clock.sleep))
                self.assertEqual(len(record["tries"]), 1)
            else:
                with self.assertRaisesRegex(kit.Failure, "3 tries.*setup failure, not a product failure"):
                    kit.confirm_pf_offline(block, lambda: dict(poll), record, prompt=prompt,
                        emit=Mock(), clock=lambda: clock.now, sleep=clock.sleep)
                self.assertEqual(len(record["tries"]), 3)
                self.assertTrue(all(len(r["polls"]) == 10 for r in record["tries"]))
                self.assertTrue(doc["pfBlock"]["restored"])
                self.assertTrue(measured["pfCleanup"])
            block.cleanup()

    def test_parsers_fail_closed_and_count_only_the_labelled_rule(self):
        self.assertTrue(callable(getattr(kit, "pf_status", None)), "missing pf parsers")
        self.assertEqual(kit.pf_status("No ALTQ support\nStatus: Enabled for 0 days\n"), "Enabled")
        self.assertEqual(kit.pf_status("Status: Disabled\n"), "Disabled")
        self.assertEqual(kit.pf_packets('@0 block return out quick to <d064logo> label "d064-test"\n  [ Evaluations: 2 Packets: 7 Bytes: 420 States: 0 ]\n', "d064-test"), 7)
        self.assertEqual(kit.pf_table_count("   192.0.2.1\n   2001:db8::1\n"), 2)
        for fn, args in ((kit.pf_status, ("private garbage",)),
                         (kit.pf_packets, ('block out label "other"\n Packets: 100', "d064-test")),
                         (kit.pf_packets, ('block out label "d064-test"\n Packets: huh', "d064-test")),
                         (kit.pf_table_count, ("private garbage",))):
            with self.subTest(fn=fn), self.assertRaises(kit.Failure):
                fn(*args)


class PfIntegrationTests(unittest.TestCase):
    def test_default_main_uses_pf_and_cable_option_avoids_privilege(self):
        import contextlib
        import io
        import tempfile
        import json
        from unittest.mock import patch
        self.assertTrue(callable(getattr(kit, "pf_guard", None)), "missing signal-aware pf scope")
        for mode in ([], ["--offline-mode", "cable"]):
            common, pf = Mock(), Mock()
            common.co_load.return_value = []
            seen = []
            def row(*args, **kwargs):
                seen.append(kwargs.get("pf"))
                raise kit.Failure("unit stop")
            with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as stack:
                root = Path(temp)
                (root / "VERSION").write_text("unit")
                for obj, name, kwargs in ((kit, "ROOT", {"new": root}),
                    (kit.sys, "argv", {"new": ["d064-kit.py"] + mode}),
                    (kit, "check_paths", {}), (kit, "validate_url", {"return_value": ("example.com", 443)}),
                    (kit, "load", {"return_value": common}), (kit, "PfBlock", {"return_value": pf}),
                    (kit, "pf_guard", {"side_effect": lambda b: contextlib.nullcontext()}),
                    (kit.show_kit, "launch_app", {}), (kit, "discover", {"return_value": (Mock(token="unit-token"), 111)}),
                    (kit, "run_row", {"side_effect": row}), (kit.driver, "stop_ndi_watch", {}),
                    (kit.show_kit, "stop", {}), (kit.show_kit, "add_private_key", {}),
                    (kit.show_kit, "keep_logs_default", {"return_value": False}), (kit.show_kit, "cleanup_profile", {})):
                    stack.enter_context(patch.object(obj, name, **kwargs))
                stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
                self.assertEqual(kit.main(), 1)
                result = json.loads(next(root.glob("results/*/d064.json")).read_text())
                self.assertEqual(result["offlineMode"], "cable" if mode else "pf")
                self.assertEqual(seen, [None if mode else pf])
                if mode:
                    pf.authorize.assert_not_called()
                else:
                    pf.authorize.assert_called_once()
                    pf.cleanup.assert_called_once()

    def test_three_try_pf_failure_survives_main_writer_and_unloads(self):
        import contextlib
        import io
        import json
        import tempfile
        from unittest.mock import patch
        pin = dict(state="saved", sha256="a" * 64, bytes=12, blanked=False, checkedAt=123, fetchedAt=123)
        api, app, pictures, observation, common = Mock(), Mock(), Mock(), Mock(), Mock()
        api.token = "only-unit-token"
        api.call.return_value = {"ndi": {"runtime": {"state": "ok"}}}
        observation.thread.ident = None
        pictures.latest.return_value = (0, b"jpeg")
        common.co_load.return_value = []
        baseline = OfflineConfirmationTests.poll("reachable", "online")
        baseline["probe"]["perAddress"] = [{"errno": None}] * 2
        baseline["interfaces"]["onlinePaths"] = ["en0"]
        clock, fake = OfflineConfirmationTests.Clock(), FakePf()
        confirm, constructor = kit.confirm_pf_offline, kit.PfBlock
        def factory(run_id, result, measured, **kwargs):
            return constructor(run_id, result, measured, runner=fake, admin=lambda: True, emit=Mock())
        def failed_confirm(*args):
            return confirm(*args, prompt=Mock(), emit=Mock(), clock=lambda: clock.now, sleep=clock.sleep)
        with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as stack:
            root = Path(temp)
            (root / "VERSION").write_text("unit")
            patches: list = [(kit, "ROOT", {"new": root}), (kit.sys, "argv", {"new": ["d064-kit.py"]}),
                (kit, "check_paths", {}), (kit, "validate_url", {"return_value": ("example.com", 443)}),
                (kit, "load", {"return_value": common}), (kit, "PfBlock", {"side_effect": factory}),
                (kit.show_kit, "launch_app", {"return_value": app}), (kit, "discover", {"return_value": (api, 111)}),
                (kit, "setup_item", {"return_value": "1"}), (kit, "get_media", {"return_value": pin}),
                (kit, "resolve_addresses", {"return_value": (PfTests.addresses, "resolved")}),
                (kit, "network_poll", {"return_value": baseline}),
                (kit, "pf_poll", {"return_value": {"anchorActive": True, "counterDelta": 0,
                    "probe": {"blocked": False}, "showNetwork": {"ok": True}, "accepted": False, "refresh": {}}}),
                (kit, "confirm_pf_offline", {"side_effect": failed_confirm}),
                (kit, "Pictures", {"return_value": pictures}), (kit, "Observation", {"return_value": observation}),
                (kit, "decode_picture", {"return_value": []}), (kit.time, "sleep", {}),
                (kit.driver, "check_ndi", {}), (kit.driver, "execute_api", {}), (kit.driver, "stop_ndi_watch", {}),
                (kit.show_kit, "stop", {}), (kit.show_kit, "add_private_key", {}),
                (kit.show_kit, "keep_logs_default", {"return_value": False}), (kit.show_kit, "cleanup_profile", {})]
            for obj, name, kwargs in patches:
                stack.enter_context(patch.object(obj, name, **kwargs))
            stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
            self.assertEqual(kit.main(), 1)
            result = json.loads(next(root.glob("results/*/d064.json")).read_text())
            self.assertEqual(len(result["offlineCheck"]["tries"]), 3)
            self.assertTrue(all(len(r["polls"]) == 10 for r in result["offlineCheck"]["tries"]))
            self.assertFalse(result["offlineCheck"]["accepted"])
            self.assertFalse(result["offlineConfirmed"])
            self.assertTrue(result["pfBlock"]["restored"])
            self.assertTrue(result["pfBlock"]["tokenReleased"])
            self.assertEqual(result["pfBlock"]["anchorRulesAfter"], 0)
            self.assertEqual(result["verdict"]["pfCleanup"], "PASS")
            self.assertEqual(result["verdict"]["overall"], "FAIL")
            self.assertTrue(result["checks"]["evidenceScan"])

    def test_failed_refresh_baseline_keeps_no_fetch_rule_strict(self):
        self.assertTrue(callable(getattr(kit, "pf_guard", None)), "missing pf integration")
        pin = dict(state="unreachableUsingCopy", sha256="a" * 64, blanked=False, checkedAt=123, fetchedAt=123)
        self.assertTrue(kit.copy_checks(pin, [pin])["noFetch"])
        self.assertFalse(kit.copy_checks(pin, [dict(pin, state="saved")])["noFetch"])
        self.assertFalse(kit.copy_checks(pin, [dict(pin, checkedAt=124)])["noFetch"])
        self.assertFalse(kit.copy_checks(pin, [dict(pin, state="fetching")])["noFetch"])


def make_pf_tools(directory, enable_token=True):
    """Unprivileged fake executables; used by process tests and kit rehearsals.

    Only the private state file contains documentation addresses. The call log
    never stores rule stdin, tokens, local paths, or addresses. enable_token=False
    models output drift: -E takes a reference but prints no Token line.
    """
    directory.mkdir(parents=True, exist_ok=True)
    sudo = directory / "sudo"
    sudo.write_text('''#!/usr/bin/python3
import os, sys
from pathlib import Path
root = Path(__file__).resolve().parent
args = sys.argv[1:]
with (root / "calls.log").open("a") as log:
    log.write("startup-transaction\\n" if "/bin/sh" in args else "sudo-auth\\n" if args[-1:] == ["-v"] else "sudo-noninteractive\\n")
if args[-1:] == ["-v"]:
    sys.exit(0)
if args[:1] != ["-n"] or args[1] not in (str(root / "pfctl"), "/bin/sh"):
    sys.exit(77)
os.execv(args[1], args[1:])
''')
    fake = directory / "pfctl"
    fake.write_text('''#!/usr/bin/python3
import ipaddress, json, sys
from pathlib import Path
root = Path(__file__).resolve().parent
path = root / "state.json"
s = json.loads(path.read_text()) if path.exists() else {"before":"Disabled", "rule":"", "table":[], "tokens":[], "packets":0}
a = sys.argv[1:]
with (root / "calls.log").open("a") as log:
    log.write("pfctl " + ("-X <enable-reference>" if a[:1] == ["-X"] else "-k <logo-address>" if "-k" in a else " ".join(a)) + "\\n")
text, rc = "", 0
if a == ["-s", "info"]:
    text = "Status: " + ("Enabled" if s["tokens"] or s["before"] == "Enabled" else "Disabled") + " for 0 days\\n"
elif a == ["-sr"]:
    text = 'anchor "com.apple/*" all\\n'
elif a == ["-ss"]:
    text = ''
elif a == ["-E"]:
    token = str(12345 + len(s["tokens"]))
    s["tokens"].append(token)
    text = "pf enabled\\nToken : " + token + "\\n" if ENABLE_TOKEN else "pf enabled\\n"
elif a[:1] == ["-X"]:
    if a[1] in s["tokens"]:
        s["tokens"].remove(a[1])
    else:
        rc = 1
elif a[:2] == ["-a", "com.apple/noplayout.d064"]:
    if a[2:] == ["-f", "-"]:
        rules = sys.stdin.read()
        s["rule"] = rules.splitlines()[1] + "\\n"
        s["table"] = [v.strip() for v in rules.split("{", 1)[1].split("}", 1)[0].split(",")]
    elif a[2:] == ["-sr"]:
        text = s["rule"]
    elif a[2:] == ["-vsr"]:
        text = s["rule"] + " [ Evaluations: 1 Packets: %d Bytes: 40 States: 0 ]\\n" % s["packets"]
    elif a[2:] == ["-t", "d064logo", "-T", "show"]:
        text = "\\n".join(s["table"]) + "\\n"
    elif a[2:] == ["-F", "all"]:
        s["rule"], s["table"] = "", []
    else:
        rc = 78
elif a == ["--d064-simulated-probe"]:
    s["packets"] += len(s["table"])
    text = json.dumps({"perAddress": [{"family": "inet6" if ipaddress.ip_address(v).version == 6 else "inet", "errno":"EACCES", "outcome":"timeout-unknown", "ms":0} for v in s["table"]], "elapsedMs":0, "result":"simulated-block"})
elif a == ["--d064-simulated-refresh"]:
    text = json.dumps({"failedWithSameSha":True, "reasonCode":"unreachable"})
elif "-k" not in a:
    rc = 79
path.write_text(json.dumps(s))
sys.stdout.write(text)
sys.exit(rc)
'''.replace("ENABLE_TOKEN", repr(bool(enable_token))))
    sudo.chmod(0o700)
    fake.chmod(0o700)
    return directory


def _tools_running(tools):
    """True while any process for this fake tool directory is alive: the startup
    shell and its worker or watchdog (their script names the fake pfctl), or a
    fake sudo/pfctl. Linux reads /proc; macOS asks ps."""
    import subprocess
    needle = str(Path(tools).resolve()).encode()
    proc = Path("/proc")
    if (proc / "self").is_dir():
        for entry in proc.iterdir():
            try:
                if entry.name.isdigit() and needle in (entry / "cmdline").read_bytes():
                    return True
            except OSError:
                pass
        return False
    return needle in subprocess.run(["ps", "axww", "-o", "args="], capture_output=True, check=True).stdout


def _pf_settled(tools, tokens=None):
    """Nothing for this fake tool directory can still change pf state and, when
    tokens is given, the anchor is empty with exactly those references left."""
    import json
    if tokens is not None:
        try:
            state = json.loads((tools / "state.json").read_text())
        except (OSError, ValueError):  # a fake pfctl may be mid-write
            return False
        if state["rule"] or state["table"] or state["tokens"] != list(tokens):
            return False
    return not _tools_running(tools)


def _poll_until(predicate, bound=7.0, since=None):
    """Poll every 50 ms until predicate() holds or bound seconds have passed since
    since (CLOCK_MONOTONIC, default now); return the elapsed seconds either way.
    Callers then make their usual assertions."""
    import time
    def now():
        return time.clock_gettime(time.CLOCK_MONOTONIC)
    since = now() if since is None else since
    while not predicate() and now() - since < bound:
        time.sleep(.05)
    return now() - since


class PfProcessTests(unittest.TestCase):
    def test_system_shell_delivers_exact_rules_stdin_before_arming_undo(self):
        import hashlib
        import json
        import tempfile
        # Use the real /bin/sh transaction (macOS sh or Linux dash), never sudo/pf.
        # Receipt fields prove payload delivery, not merely a successful startup rc.
        for before in ("Disabled", "Enabled"):
            with self.subTest(before=before), tempfile.TemporaryDirectory() as temp:
                tools = make_pf_tools(Path(temp) / "tools")
                state_path = tools / "state.json"
                state_path.write_text(json.dumps({"before": before, "rule": "", "table": [], "tokens": [], "packets": 0}))
                fake = tools / "pfctl"
                source = fake.read_text().replace("import ipaddress, json, sys", "import hashlib, ipaddress, json, sys")
                source = source.replace('        rules = sys.stdin.read()\n',
                    '        rules = sys.stdin.read()\n'
                    '        (root / "stdin-receipt.json").write_text(json.dumps({"bytes": len(rules.encode()), "sha256": hashlib.sha256(rules.encode()).hexdigest()}))\n')
                fake.write_text(source)
                result, measured = {}, {}
                block = kit.PfBlock("stdin", result, measured, dry_run=True, tools=tools, watchdog_seconds=2, emit=Mock())
                try:
                    block.authorize()
                    try:
                        block.load(PfTests.addresses)
                    finally:
                        receipt = json.loads((tools / "stdin-receipt.json").read_text())
                        expected = ('table <d064logo> { 192.0.2.1, 2001:db8::1 }\n'
                                    'block return out quick to <d064logo> label "d064-stdin"\n')
                        self.assertEqual(receipt, {"bytes": len(expected.encode()), "sha256": hashlib.sha256(expected.encode()).hexdigest()},
                                         "system shell lost or changed the rules on stdin")
                    state = json.loads(state_path.read_text())
                    self.assertEqual(state["table"], ["192.0.2.1", "2001:db8::1"])
                    self.assertEqual(state["rule"], expected.splitlines()[1] + "\n")
                    self.assertEqual(len(state["tokens"]), 1)
                    self.assertEqual(result["pfBlock"]["watchdog"], {"armed": True, "seconds": 2})
                    # Immediate undo owns only its reference, even with another owner.
                    state["tokens"].append("98765")
                    state_path.write_text(json.dumps(state))
                    block.cleanup()
                    elapsed = _poll_until(lambda: _pf_settled(tools, ["98765"]))
                    print("Immediate undo: prior=%s settledSeconds=%.3f" % (before, elapsed), flush=True)
                    state = json.loads(state_path.read_text())
                    self.assertEqual(state["rule"], "")
                    self.assertEqual(state["table"], [])
                    self.assertEqual(state["tokens"], ["98765"])
                    self.assertEqual(state["before"], before)
                    calls = (tools / "calls.log").read_text()
                    self.assertEqual(calls.count("-F all"), 1)
                    self.assertEqual(calls.count("-X <enable-reference>"), 2)  # cleanup and expired timer, same reference
                    self.assertEqual(kit.scanner.findings(calls.encode(), []), [])
                finally:
                    block.cleanup()
                    # Also drain a started timer if any assertion above failed.
                    _poll_until(lambda: _pf_settled(tools))

    def test_startup_exit_trap_and_caller_timeout_leave_no_rules_or_reference(self):
        import json
        import subprocess
        import tempfile
        import time
        for before in ("Disabled", "Enabled"):
            for fault in ("load-refused", "enable-refused", "caller-timeout"):
                with self.subTest(before=before, fault=fault), tempfile.TemporaryDirectory() as temp:
                    root = Path(temp)
                    tools = make_pf_tools(root / "tools")
                    (tools / "state.json").write_text(json.dumps({"before": before, "rule": "", "table": [], "tokens": [], "packets": 0}))
                    fake = tools / "pfctl"
                    source = fake.read_text().replace("import ipaddress, json, sys", "import ipaddress, json, sys, time")
                    if fault == "caller-timeout":
                        source = source.replace('elif a == ["-E"]:\n', 'elif a == ["-E"]:\n    time.sleep(.6)\n    s = json.loads(path.read_text())\n')
                    else:
                        condition = '"-f" in a' if fault == "load-refused" else 'a == ["-E"]'
                        source = source.replace('sys.exit(rc)', 'sys.exit(1 if ' + condition + ' else rc)')
                    fake.write_text(source)
                    def runner(argv, **kwargs):
                        if fault == "caller-timeout" and "/bin/sh" in argv:
                            kwargs["timeout"] = .25
                        return subprocess.run(argv, **kwargs)
                    block = kit.PfBlock("abort", {}, {}, runner=runner, dry_run=True, tools=tools, watchdog_seconds=2, emit=Mock())
                    try:
                        block.authorize()
                        with self.assertRaises(kit.Failure):
                            block.load(PfTests.addresses)
                        elapsed = _poll_until(lambda: _pf_settled(tools, []))
                        print("Startup abort: prior=%s fault=%s settledSeconds=%.3f" % (before, fault, elapsed), flush=True)
                        state = json.loads((tools / "state.json").read_text())
                        self.assertEqual(state["rule"], "")
                        self.assertEqual(state["table"], [])
                        self.assertEqual(state["tokens"], [])
                        self.assertEqual(state["before"], before)
                    finally:
                        block.cleanup()

    def test_enable_without_token_flushes_and_prints_a_complete_fix_line(self):
        import json
        import tempfile
        for before in ("Disabled", "Enabled"):
            with self.subTest(before=before), tempfile.TemporaryDirectory() as temp:
                tools = make_pf_tools(Path(temp) / "tools", enable_token=False)
                (tools / "state.json").write_text(json.dumps({"before": before, "rule": "", "table": [], "tokens": [], "packets": 0}))
                result, measured, emit = {}, {}, Mock()
                block = kit.PfBlock("notoken", result, measured, dry_run=True, tools=tools, watchdog_seconds=2, emit=emit)
                try:
                    block.authorize()
                    with self.assertRaisesRegex(kit.Failure, "switched on but its release reference couldn't be read"):
                        block.load(PfTests.addresses)
                finally:
                    block.cleanup()
                self.assertIs(result["pfBlock"]["enableReferenceUnknown"], True)
                self.assertFalse(result["pfBlock"]["tokenObtained"])
                self.assertIs(measured["pfCleanup"], False)
                state = json.loads((tools / "state.json").read_text())
                self.assertEqual(state["rule"], "")
                self.assertEqual(state["table"], [])
                lines = [c.args[0] for c in emit.call_args_list if "FIREWALL CLEANUP FAILED" in c.args[0]]
                self.assertEqual(len(lines), 1)
                self.assertNotIn("\n", lines[0])
                self.assertIn("sudo /sbin/pfctl -a com.apple/noplayout.d064 -F all", lines[0])
                self.assertIn("sudo /sbin/pfctl -s info", lines[0])
                if before == "Disabled":
                    self.assertIn("sudo /sbin/pfctl -d", lines[0])
                else:
                    self.assertNotIn("pfctl -d", lines[0])
                self.assertEqual(kit.scanner.findings(lines[0].encode(), []), [])
                calls = (tools / "calls.log").read_text()
                self.assertIn("startup-transaction", calls)
                self.assertIn("-F all", calls)
                self.assertFalse(any("-d" in line.split()[1:] for line in calls.splitlines()), "the kit must never run pfctl -d")

    def test_sigkill_sweep_restores_both_prior_states_at_every_boundary(self):
        import json
        import subprocess
        import tempfile
        import time
        stages = ("before-arm", "after-arm", "before-load", "mid-load", "after-load",
                  "mid-enable", "after-enable", "active", "before-flush", "after-flush")
        for before in ("Disabled", "Enabled"):
            for stage in stages:
                with self.subTest(before=before, stage=stage), tempfile.TemporaryDirectory() as temp:
                    root = Path(temp)
                    tools = make_pf_tools(root / "tools")
                    initial = {"before": before, "rule": "", "table": [], "tokens": [], "packets": 0}
                    (tools / "state.json").write_text(json.dumps(initial))
                    # Instrument only fake pfctl, never the production transaction.
                    fake = tools / "pfctl"
                    source = fake.read_text().replace("import ipaddress, json, sys", "import ipaddress, json, os, signal, sys, time")
                    hook = ('\ndef kill_at(point):\n'
                        '    config = json.loads((root / "kill.json").read_text())\n'
                        '    if point == config["stage"] and not (root / "killed").exists():\n'
                        '        (root / "killed").write_text(str(time.clock_gettime(time.CLOCK_MONOTONIC)))\n'
                        '        os.kill(config["pid"], signal.SIGKILL)\n'
                        '        time.sleep(.15)\n')
                    source = source.replace('a = sys.argv[1:]\n', 'a = sys.argv[1:]\n' + hook +
                        'if "-f" in a: kill_at("before-load")\n'
                        'if a == ["-E"]: kill_at("mid-enable")\n'
                        'if "-F" in a: kill_at("before-flush")\n')
                    source = source.replace('path.write_text(json.dumps(s))',
                        'if "-f" in a: kill_at("mid-load")\n'
                        'path.write_text(json.dumps(s))\n'
                        'if "-f" in a: kill_at("after-load")\n'
                        'if a == ["-E"]: kill_at("after-enable")\n'
                        'if "-F" in a: kill_at("after-flush")')
                    fake.write_text(source)
                    child_file = root / "child.py"
                    child_file.write_text('import importlib.util, json, os, signal, subprocess, sys, time\nfrom pathlib import Path\n'
                        'spec = importlib.util.spec_from_file_location("kit", ' + repr(str(ROOT / "scripts/lib/d064-kit.py")) + ')\n'
                        'kit = importlib.util.module_from_spec(spec); spec.loader.exec_module(kit)\n'
                        'root = Path(__file__).parent; stage = sys.argv[1]\n'
                        '(root / "tools/kill.json").write_text(json.dumps({"stage":stage,"pid":os.getpid()}))\n'
                        'def kill_at(point):\n'
                        '    if stage == point:\n'
                        '        (root / "tools/killed").write_text(str(time.clock_gettime(time.CLOCK_MONOTONIC)))\n'
                        '        os.kill(os.getpid(), signal.SIGKILL)\n'
                        'def runner(argv, **kwargs):\n'
                        '    if "/bin/sh" in argv: kill_at("before-arm")\n'
                        '    child = subprocess.run(argv, **kwargs)\n'
                        '    if "/bin/sh" in argv: kill_at("after-arm")\n'
                        '    return child\n'
                        'block = kit.PfBlock("sweep", {}, {}, runner=runner, dry_run=True, tools=root / "tools", watchdog_seconds=2)\n'
                        'with kit.pf_guard(block):\n'
                        '    block.authorize()\n'
                        '    block.load(json.loads(' + repr(json.dumps(PfTests.addresses)) + '))\n'
                        '    kill_at("active")\n'
                        '    block.cleanup()\n')
                    child = subprocess.Popen(["/usr/bin/python3", str(child_file), stage], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                    try:
                        _, err = child.communicate(timeout=10)
                        self.assertEqual(child.returncode, -9, err.decode())
                        self.assertTrue((tools / "killed").exists(), "kill boundary not reached")
                        killed = float((tools / "killed").read_text())
                        # Observe until no process for these tools is left, not just
                        # an initially empty state before a late orphan loads.
                        _poll_until(lambda: _pf_settled(tools, []), since=killed)
                        state = json.loads((tools / "state.json").read_text())
                        self.assertEqual(state["rule"], "", "stranded logo block")
                        self.assertEqual(state["table"], [])
                        self.assertEqual(state["tokens"], [], "stranded enable reference")
                        actual = "Enabled" if state["tokens"] or state["before"] == "Enabled" else "Disabled"
                        self.assertEqual(actual, before)
                        # Python 3.9 macOS monotonic() has a process-relative epoch;
                        # CLOCK_MONOTONIC is the shared clock for this cross-PID bound.
                        elapsed = time.clock_gettime(time.CLOCK_MONOTONIC) - killed
                        self.assertLess(elapsed, 7)
                        print("SIGKILL sweep: prior=%s boundary=%s rules=0 tokens=0 restored=true observedSeconds=%.3f" % (before, stage, elapsed), flush=True)
                    finally:
                        if child.poll() is None:
                            child.kill()
                            child.wait()

    def test_real_process_exit_paths_release_once_and_sigkill_watchdog_survives(self):
        import json
        import os
        import signal
        import subprocess
        import tempfile
        import time
        self.assertTrue(callable(getattr(kit, "pf_guard", None)), "missing protected firewall scope")
        for mode in ("normal", "failure", "exception", "atexit", "SIGINT", "SIGTERM", "SIGHUP", "SIGKILL", "new-label", "other-reference"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                tools = make_pf_tools(root / "tools")
                child_file = root / "child.py"
                child_file.write_text('import importlib.util, json, sys, time\nfrom pathlib import Path\n'
                    'spec = importlib.util.spec_from_file_location("kit", ' + repr(str(ROOT / "scripts/lib/d064-kit.py")) + ')\n'
                    'kit = importlib.util.module_from_spec(spec); spec.loader.exec_module(kit)\n'
                    'root = Path(__file__).parent\nresult, measured = {}, {}\n'
                    'block = kit.PfBlock("process", result, measured, dry_run=True, tools=root / "tools", watchdog_seconds=2)\n'
                    'def work():\n    block.authorize()\n    block.load(json.loads(' + repr(json.dumps(PfTests.addresses)) + '))\n'
                    '    (root / "ready").touch()\n'
                    '    if sys.argv[1] == "failure": raise kit.Failure("expected")\n'
                    '    if sys.argv[1] == "exception": raise RuntimeError("expected")\n'
                    '    if sys.argv[1] not in ("normal", "atexit"): time.sleep(60)\n'
                    'try:\n    if sys.argv[1] == "atexit": work()\n'
                    '    else:\n        with kit.pf_guard(block): work()\n'
                    'except (Exception, KeyboardInterrupt): pass\n')
                child = subprocess.Popen(["/usr/bin/python3", str(child_file), mode], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                try:
                    end = time.monotonic() + 10
                    while not (root / "ready").exists() and child.poll() is None and time.monotonic() < end:
                        time.sleep(.02)
                    self.assertTrue((root / "ready").exists(), child.communicate(timeout=2)[1] if child.poll() is not None else "load timed out")
                    if mode in ("new-label", "other-reference"):
                        state = json.loads((tools / "state.json").read_text())
                        if mode == "new-label":
                            state["rule"] = state["rule"].replace("d064-process", "d064-newer")
                        state["tokens"].append("98765")
                        (tools / "state.json").write_text(json.dumps(state))
                        child.kill()
                    elif mode.startswith("SIG"):
                        os.kill(child.pid, getattr(signal, mode))
                    child.communicate(timeout=10)
                    if mode in ("SIGKILL", "new-label", "other-reference"):
                        expected = None if mode == "new-label" else ["98765"] if mode == "other-reference" else []
                        elapsed = _poll_until(lambda: _pf_settled(tools, expected))
                        print("Exit path: mode=%s settledSeconds=%.3f" % (mode, elapsed), flush=True)
                    state = json.loads((tools / "state.json").read_text())
                    calls = (tools / "calls.log").read_text()
                    if mode == "new-label":
                        self.assertIn('label "d064-newer"', state["rule"])
                        self.assertEqual(state["tokens"], ["98765"])
                        self.assertNotIn("-F all", calls)
                    else:
                        self.assertEqual(state["rule"], "")
                        self.assertEqual(state["tokens"], ["98765"] if mode == "other-reference" else [])
                        self.assertEqual(calls.count("-F all"), 1)
                        self.assertEqual(calls.count("-X <enable-reference>"), 1)
                    self.assertIn("startup-transaction", calls)
                    self.assertEqual(kit.scanner.findings(calls.encode(), []), [])
                finally:
                    if child.poll() is None:
                        child.kill()
                        child.wait()
                    # Let every fake watchdog finish before its temp dir disappears.
                    _poll_until(lambda: _pf_settled(tools))


if __name__ == "__main__":
    unittest.main()
