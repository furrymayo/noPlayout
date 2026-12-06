"""Tests for scripts/evidence-scan.py (ADR 0112): seeded fakes only, never a real value.

Run: python3 -m unittest discover -s scripts/tests -v
"""

import gzip
import io
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
SCANNER = HERE.parent / "evidence-scan.py"

# Obviously fake, seeded values. Shapes match what the scanner must catch; none is real.
FAKE_TOKEN = "FAKE-TOKEN-0123456789abcdef0123456789abcdef"
FAKE_TOKEN_2 = "FAKETOKEN0000000000000000000000ff"
FAKE_PAGE_TOKEN = "FAKE-PAGE-TOKEN-abcdefabcdefabcdefabcdef"
FAKE_HOST = "Testy-McTestfaces-Mac-mini"
FAKE_HOST_LOCAL = "testy-mctestface.local"
FAKE_HOST_2 = "Testys-MacBook-Pro"
FAKE_USER_PATH = "/Users/testymctestface/"
FAKE_PRIVATE_IP = "192.168.250.251"
FAKE_LINK_LOCAL = "169.254.3.4"
FAKE_MAC = "02:00:5e:ff:fe:01"
FAKE_EXTRA = "Studio-Nine-Venue-Label"


def run(args, env=None, cwd=None):
    e = dict(os.environ)
    e.pop("NOPLAYOUT_SCAN_EXTRA", None)
    if env:
        e.update(env)
    return subprocess.run(
        [sys.executable, str(SCANNER), *args],
        capture_output=True,
        text=True,
        env=e,
        cwd=cwd,
    )


def gz_bytes(data: bytes) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=buf, mtime=0) as g:
        g.write(data)
    return buf.getvalue()


class ScanFindings(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, name, data):
        p = self.dir / name
        p.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(data, str):
            data = data.encode()
        p.write_bytes(data)
        return p

    def assert_no_values(self, text):
        for v in (
            FAKE_TOKEN,
            FAKE_TOKEN_2,
            FAKE_PAGE_TOKEN,
            FAKE_HOST,
            FAKE_HOST_LOCAL,
            FAKE_HOST_2,
            "testymctestface",
            FAKE_PRIVATE_IP,
            FAKE_LINK_LOCAL,
            FAKE_MAC,
            FAKE_EXTRA,
        ):
            self.assertNotIn(v, text, "a seeded value leaked into the output")

    def test_clean_control_exits_zero_with_no_output(self):
        self.write(
            "clean.md",
            "# Fine\nThe M2 Mac mini (m2mini) sent 35,964 frames to /Users/Shared/noplayout-kit-m2/.\n"
            "`?token=` on the monitor WebSocket; token: \"<redacted-token>\"; host <host>; 127.0.0.1:8686\n"
            "NOPLAYOUT_UI_TOKEN=oracle x-noplayout-token: s31 version 6.3.2.0 at 17:28:36.763\n"
            "docs may describe the shape as `<Name>s-Mac-mini` or `<Name>-MacBook-Pro`: placeholders, not names\n",
        )
        self.write("clean.json", json.dumps({"host": "<host>", "pass": True, "ip": "8.8.8.8"}))
        self.write("clean.log.gz", gz_bytes(b"INFO engine starting; token: \"<redacted-token>\"\n"))
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(r.stdout, "")

    def test_tokens_in_every_shape_are_found_and_never_printed(self):
        self.write(
            "engine.log",
            "line one fine\n"
            f'hello kind="output process" hello=Output(OutputHello {{ token: "{FAKE_TOKEN}", pid: 1 }})\n'
            f"NOPLAYOUT_IPC_TOKEN={FAKE_TOKEN_2}\n"
            f"token={FAKE_TOKEN}\n"
            f'page_token: "{FAKE_PAGE_TOKEN}"\n',
        )
        self.write("report.json", json.dumps({"token": FAKE_TOKEN, "page_token": FAKE_PAGE_TOKEN}))
        self.write("notes.md", f"the child got token: \"{FAKE_TOKEN}\" and that is all\n")
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        lines = r.stdout.splitlines()
        self.assertEqual(len([l for l in lines if l.endswith(": token")]), 7, r.stdout)
        self.assertIn(f"{self.dir / 'engine.log'}:2: token", lines)
        self.assertIn(f"{self.dir / 'engine.log'}:5: token", lines)
        self.assertIn(f"{self.dir / 'report.json'}:1: token", lines)
        self.assert_no_values(r.stdout + r.stderr)

    def test_machine_identifiers_and_addresses_are_found(self):
        self.write(
            "results.json",
            json.dumps(
                {
                    "sourcesFound": [f"{FAKE_HOST} (NOPLAYOUT D043)"],
                    "path": f"{FAKE_USER_PATH}kit/results",
                    "shared": "/Users/Shared/noplayout-kit-m2/results",
                    "peer": FAKE_PRIVATE_IP,
                    "ll": FAKE_LINK_LOCAL,
                    "mac": FAKE_MAC,
                    "mdns": FAKE_HOST_LOCAL,
                    "other": FAKE_HOST_2,
                }
            ),
        )
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        kinds = sorted(l.rsplit(": ", 1)[1] for l in r.stdout.splitlines())
        self.assertEqual(kinds, ["addr", "addr", "addr", "host", "host", "host", "user"], r.stdout)
        self.assert_no_values(r.stdout + r.stderr)

    def test_host_names_with_collision_suffix_and_in_paths(self):
        self.write(
            "log.txt",
            f"results: /Users/Shared/kit/results/{FAKE_HOST}-2-20261205T161708Z-d043-sender/log.txt\n"
            f"folder {FAKE_HOST}-20261205T161708Z-trace and source \"{FAKE_HOST}-2 (NOPLAYOUT D043)\"\n"
            "the M2 Mac mini (m2mini) and m4mini are labels, not names\n",
        )
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertEqual(
            r.stdout.splitlines(),
            [f"{self.dir / 'log.txt'}:1: host", f"{self.dir / 'log.txt'}:2: host", f"{self.dir / 'log.txt'}:2: host"],
        )
        run(["--redact", str(self.dir)])
        self.assertEqual(
            (self.dir / "log.txt").read_text(),
            "results: /Users/Shared/kit/results/<host>-20261205T161708Z-d043-sender/log.txt\n"
            "folder <host>-20261205T161708Z-trace and source \"<host> (NOPLAYOUT D043)\"\n"
            "the M2 Mac mini (m2mini) and m4mini are labels, not names\n",
        )

    def test_ndi_upper_case_source_names_are_found_and_redacted_whole(self):
        # NDI upper-cases the machine name in source names; the 2026-12-05 formats log carried
        # them past the case-sensitive pattern.
        up = FAKE_HOST.upper()
        self.write(
            "receiver.log",
            f"oracle: receiving [\"{up}-4.LOCAL (NOPLAYOUT D043)\", \"{up}.LOCAL (NOPLAYOUT Main)\"]\n"
            f"peer {FAKE_HOST.lower()}.local and {up}\n",
        )
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertEqual(
            [l.rsplit(": ", 1)[1] for l in r.stdout.splitlines()], ["host", "host", "host", "host"], r.stdout
        )
        self.assert_no_values(r.stdout + r.stderr)
        run(["--redact", str(self.dir)])
        self.assertEqual(
            (self.dir / "receiver.log").read_text(),
            "oracle: receiving [\"<host> (NOPLAYOUT D043)\", \"<host> (NOPLAYOUT Main)\"]\n"
            "peer <host> and <host>\n",
        )
        self.assertEqual(run([str(self.dir)]).returncode, 0)

    def test_users_shared_is_allowed(self):
        self.write("a.txt", "/Users/Shared/noplayout-kit-m2/results/x\n")
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_gz_payloads_are_scanned_with_line_numbers(self):
        self.write(
            "engine.log.gz",
            gz_bytes(f"ok\nok\nhello Output(OutputHello {{ token: \"{FAKE_TOKEN}\" }})\n{FAKE_HOST} said hi\n".encode()),
        )
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn(f"{self.dir / 'engine.log.gz'}:3: token", r.stdout.splitlines())
        self.assertIn(f"{self.dir / 'engine.log.gz'}:4: host", r.stdout.splitlines())
        self.assert_no_values(r.stdout + r.stderr)

    def test_corrupt_gz_is_an_error_not_a_skip(self):
        self.write("broken.csv.gz", b"\x1f\x8b\x08\x00not really gzip data at all")
        r = run([str(self.dir)])
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        self.assertIn("broken.csv.gz", r.stderr)

    def test_missing_path_is_a_usage_error(self):
        r = run([str(self.dir / "nope")])
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)

    def test_extra_denylist_from_untracked_file(self):
        self.write("venue.md", f"recorded at {FAKE_EXTRA} on Tuesday\n")
        deny = self.write("deny.txt", f"# literals\n{FAKE_EXTRA}\n\n")
        r = run([str(self.dir / "venue.md")], env={"NOPLAYOUT_SCAN_EXTRA": str(deny)})
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertEqual(r.stdout.strip(), f"{self.dir / 'venue.md'}:1: denylist")
        self.assert_no_values(r.stdout + r.stderr)
        # Without the denylist the literal is not a finding (it has no known shape).
        r = run([str(self.dir / "venue.md")])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_redact_round_trip_leaves_zero_findings_and_keeps_other_bytes(self):
        before_plain = (
            "keep me \xe2\x80\x94 bytes intact\n"
            f'hello Output(OutputHello {{ token: "{FAKE_TOKEN}", pid: 7 }})\n'
            f"found {FAKE_HOST} (NOPLAYOUT D043) at {FAKE_PRIVATE_IP} via {FAKE_MAC}\n"
            f"kit at {FAKE_USER_PATH}kit and /Users/Shared/kit, mdns {FAKE_HOST_LOCAL}\n"
            "tail line stays\n"
        ).encode("utf-8")
        gz_payload = f"a\nNOPLAYOUT_IPC_TOKEN={FAKE_TOKEN_2}\n{FAKE_HOST_2}\nz\n".encode()
        plain = self.write("log.txt", before_plain)
        gz = self.write("engine.log.gz", gz_bytes(gz_payload))
        control = self.write("control.bin", b"\x00\x01\x02binary\xff\xfe no secrets here\n")
        r = run(["--redact", str(self.dir)])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assert_no_values(r.stdout + r.stderr)
        after = plain.read_bytes().decode("utf-8")
        self.assertEqual(
            after,
            "keep me \xe2\x80\x94 bytes intact\n"
            'hello Output(OutputHello { token: "<redacted-token>", pid: 7 })\n'
            "found <host> (NOPLAYOUT D043) at <addr> via <addr>\n"
            "kit at /Users/<user>/kit and /Users/Shared/kit, mdns <host>\n"
            "tail line stays\n",
        )
        with gzip.open(gz, "rb") as g:
            self.assertEqual(g.read(), b"a\nNOPLAYOUT_IPC_TOKEN=<redacted-token>\n<host>\nz\n")
        # Deterministic gz: no name, mtime 0, so a second redact is byte-identical.
        first = gz.read_bytes()
        self.assertEqual(first[4:8], b"\x00\x00\x00\x00", "gzip mtime must be 0")
        self.assertEqual(control.read_bytes(), b"\x00\x01\x02binary\xff\xfe no secrets here\n")
        r2 = run([str(self.dir)])
        self.assertEqual(r2.returncode, 0, r2.stdout + r2.stderr)
        self.assertEqual(r2.stdout, "")
        r3 = run(["--redact", str(self.dir)])
        self.assertEqual(r3.returncode, 0)
        self.assertEqual(gz.read_bytes(), first)

    def test_redact_reports_what_it_rewrote_by_kind_only(self):
        self.write("x.log", f'token: "{FAKE_TOKEN}"\n{FAKE_HOST}\n')
        r = run(["--redact", str(self.dir)])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("token", r.stderr)
        self.assertIn("host", r.stderr)
        self.assert_no_values(r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main()
