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
                         (kit.sys, "argv", {"new": ["d064-kit.py"]}),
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


if __name__ == "__main__":
    unittest.main()
