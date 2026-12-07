#!/usr/bin/env python3
"""Fail-closed scan (and redaction) of publication evidence for launch tokens, machine
identifiers and addresses (ADR 0112). Python 3 standard library only.

    python3 scripts/evidence-scan.py                 # every git-tracked file under docs/ and scripts/
    python3 scripts/evidence-scan.py PATH…           # these files/directories only (recursive)
    python3 scripts/evidence-scan.py --tracked PATH… # the tracked set plus these paths
    python3 scripts/evidence-scan.py --redact PATH…  # rewrite in place, then re-scan

Output is `path:line: <kind>` per finding and NEVER the matched value. Exit 1 on any finding,
0 clean, 2 on a usage or I/O error; an unreadable or corrupt `.gz` is an error, not a skip.
`.gz` files are scanned decompressed and, with `--redact`, rewritten deterministically (no
name, mtime 0) so a redacted archive is reproducible byte for byte.

Kinds and markers:
  token    launch/page tokens: `NOPLAYOUT_IPC_TOKEN=<v>`, `token: "<v>"` (Rust Debug),
           `token=<v>`, `"token":"<v>"`, `page_token…`, values of 16+ `[A-Za-z0-9_-]`
           characters (a real token is 32 hex); markers like `<redacted-token>` and short test
           literals are not values            → `<redacted-token>`
  host     macOS default host names `<Name>s-Mac-mini`, `-Mac-Mini`, `-MacBook-Pro`,
           `-MacBook-Air`, `-iMac`, `-Mac-Studio`, `-Mac-Pro`, and `<host>.local`
                                               → `<host>`
  user     `/Users/<name>/` other than `/Users/Shared/`    → `/Users/<user>/`
  addr     RFC 1918 and link-local IPv4, MAC addresses     → `<addr>`
  denylist literals from the UNTRACKED file named by NOPLAYOUT_SCAN_EXTRA (one per line,
           `#` comments; never committed)        → `<redacted>`

Scope: by default this file, `scripts/tests/` (seeded fakes) and `.git/` are skipped; source
trees (`crates/`, `web/`, `tests/`) are not in the default set because their tests hold obvious
literals; evidence directories (`docs/spikes/results/`, `docs/**/results/`, kit results) are.
"""

from __future__ import annotations

import gzip
import io
import os
import pathlib
import re
import subprocess
import sys
import zlib

TOKEN_VALUE = rb"[A-Za-z0-9_-]{16,}"
HEX_RUN_RE = re.compile(rb"(?<![0-9A-Fa-f])[0-9A-Fa-f]{32,}(?![0-9A-Fa-f])")
# `token: "<v>"` / `"token": "<v>"` / `token=<v>` / `NOPLAYOUT_IPC_TOKEN=<v>` / `page_token…`;
# the value group is replaced, the field name kept.
TOKEN_RE = re.compile(
    rb"((?:NOPLAYOUT_[A-Z_]*TOKEN|\"?(?:page_)?token\"?)\s*[:=]\s*\"?)(" + TOKEN_VALUE + rb")(\"?)"
)
HOST_SUFFIX = rb"(?:Mac-mini|Mac-Mini|MacBook-Pro|MacBook-Air|iMac|Mac-Studio|Mac-Pro)"
# `<Name>-Mac-mini`, with macOS's collision suffix (`-2`) when present, so a results folder
# `<Name>-Mac-mini-2-<UTC>-d043-sender/` redacts to `<host>-<UTC>-d043-sender/`. A placeholder
# written as `<Name>s-Mac-mini` in a doc (the `>` right before the shape) is not a name.
# Case-insensitive: NDI source names carry the machine name upper-cased
# (`<NAME>-MAC-MINI-4.LOCAL (NOPLAYOUT D043)`). The `.local` form is tried first so an mDNS name
# redacts whole (`<host>`, not `<host>.LOCAL`).
HOST_RE = re.compile(
    rb"(?<![A-Za-z0-9<>_-])(?:[A-Za-z0-9][A-Za-z0-9-]*\.local"
    + rb"|[A-Za-z][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*-"
    + HOST_SUFFIX
    + rb"(?:-\d{1,2}(?![A-Za-z0-9]))?"
    + rb")(?![A-Za-z0-9_])",
    re.IGNORECASE,
)
USER_RE = re.compile(rb"/Users/(?!Shared/)([A-Za-z0-9._-]+)/")
ADDR_RE = re.compile(
    rb"(?<![0-9.])(?:10\.\d{1,3}\.\d{1,3}\.\d{1,3}|192\.168\.\d{1,3}\.\d{1,3}"
    rb"|172\.(?:1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3}|169\.254\.\d{1,3}\.\d{1,3})(?![0-9.])"
    rb"|(?<![0-9A-Fa-f:])(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}(?![0-9A-Fa-f:])"
)

MARKER_TOKEN = b"<redacted-token>"
MARKER_HOST = b"<host>"
MARKER_USER = b"/Users/<user>/"
MARKER_ADDR = b"<addr>"
MARKER_DENY = b"<redacted>"

SKIP_PARTS = {".git", "__pycache__", "node_modules"}
SELF = pathlib.Path(__file__).resolve()
SKIP_DIRS = {SELF.parent / "tests"}


class ScanError(Exception):
    pass


def denylist() -> list[bytes]:
    name = os.environ.get("NOPLAYOUT_SCAN_EXTRA")
    if not name:
        return []
    try:
        lines = pathlib.Path(name).read_bytes().splitlines()
    except OSError as e:
        raise ScanError(f"NOPLAYOUT_SCAN_EXTRA: {e}") from e
    out = []
    for raw in lines:
        s = raw.strip()
        if s and not s.startswith(b"#"):
            out.append(s)
    return out


def tracked_default(root: pathlib.Path) -> list[pathlib.Path]:
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z", "--", "docs", "scripts"],
            capture_output=True,
            check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError) as e:
        raise ScanError(f"git ls-files failed: {e}") from e
    return [root / p.decode() for p in out.split(b"\0") if p]


def walk(paths: list[str]) -> list[pathlib.Path]:
    files: list[pathlib.Path] = []
    for p in paths:
        path = pathlib.Path(p)
        if not path.exists():
            raise ScanError(f"{p}: no such file or directory")
        if path.is_dir():
            for dirpath, dirnames, filenames in os.walk(path):
                dirnames[:] = sorted(d for d in dirnames if d not in SKIP_PARTS)
                for f in sorted(filenames):
                    files.append(pathlib.Path(dirpath) / f)
        else:
            files.append(path)
    return files


def in_scope(path: pathlib.Path) -> bool:
    try:
        resolved = path.resolve()
    except OSError:
        resolved = path
    if resolved == SELF:
        return False
    if any(part in SKIP_PARTS for part in resolved.parts):
        return False
    return not any(d == resolved or d in resolved.parents for d in SKIP_DIRS)


def read(path: pathlib.Path) -> tuple[bytes, bool]:
    """The file's bytes (decompressed for `.gz`) and whether it was gzip."""
    try:
        raw = path.read_bytes()
    except OSError as e:
        raise ScanError(f"{path}: {e}") from e
    if path.suffix == ".gz":
        try:
            return gzip.decompress(raw), True
        except (OSError, EOFError, gzip.BadGzipFile, ValueError, zlib.error) as e:
            raise ScanError(f"{path}: corrupt or unreadable gzip ({e.__class__.__name__})") from e
    return raw, False


def write(path: pathlib.Path, data: bytes, was_gz: bool) -> None:
    if was_gz:
        buf = io.BytesIO()
        with gzip.GzipFile(filename="", mode="wb", fileobj=buf, mtime=0) as g:
            g.write(data)
        data = buf.getvalue()
    try:
        path.write_bytes(data)
    except OSError as e:
        raise ScanError(f"{path}: {e}") from e


def line_of(data: bytes, offset: int) -> int:
    return data.count(b"\n", 0, offset) + 1


def findings(data: bytes, deny: list[bytes]) -> list[tuple[int, str]]:
    """(line, kind) per match, in document order. Values are never returned."""
    out: list[tuple[int, str]] = []
    for m in TOKEN_RE.finditer(data):
        out.append((line_of(data, m.start(2)), "token"))
    # A bare engine.token has no key=value prefix. Do not flag arbitrary hashes;
    # only runs equal to a known private deny-list value are credentials.
    denied = set(deny)
    for m in HEX_RUN_RE.finditer(data):
        if m.group() in denied:
            out.append((line_of(data, m.start()), "token"))
    for m in HOST_RE.finditer(data):
        out.append((line_of(data, m.start()), "host"))
    for m in USER_RE.finditer(data):
        out.append((line_of(data, m.start()), "user"))
    for m in ADDR_RE.finditer(data):
        out.append((line_of(data, m.start()), "addr"))
    for literal in deny:
        start = 0
        while True:
            i = data.find(literal, start)
            if i < 0:
                break
            out.append((line_of(data, i), "denylist"))
            start = i + len(literal)
    out.sort(key=lambda t: (t[0], t[1]))
    return out


def redact(data: bytes, deny: list[bytes]) -> tuple[bytes, dict[str, int]]:
    counts: dict[str, int] = {}

    def bump(kind: str, n: int) -> None:
        if n:
            counts[kind] = counts.get(kind, 0) + n

    data, n = TOKEN_RE.subn(rb"\1" + MARKER_TOKEN + rb"\3", data)
    bump("token", n)
    data, n = HOST_RE.subn(MARKER_HOST, data)
    bump("host", n)
    data, n = USER_RE.subn(MARKER_USER, data)
    bump("user", n)
    data, n = ADDR_RE.subn(MARKER_ADDR, data)
    bump("addr", n)
    for literal in deny:
        n = data.count(literal)
        if n:
            data = data.replace(literal, MARKER_DENY)
            bump("denylist", n)
    return data, counts


def scan(files: list[pathlib.Path], deny: list[bytes]) -> int:
    total = 0
    for path in files:
        if not in_scope(path):
            continue
        data, _ = read(path)
        for line, kind in findings(data, deny):
            print(f"{path}:{line}: {kind}")
            total += 1
    return total


def do_redact(files: list[pathlib.Path], deny: list[bytes]) -> None:
    for path in files:
        if not in_scope(path):
            continue
        data, was_gz = read(path)
        new, counts = redact(data, deny)
        if counts:
            write(path, new, was_gz)
            summary = ", ".join(f"{k} {v}" for k, v in sorted(counts.items()))
            print(f"redacted {path}: {summary}", file=sys.stderr)


def main(argv: list[str]) -> int:
    args = list(argv)
    do_red = False
    tracked = False
    while args and args[0].startswith("--"):
        flag = args.pop(0)
        if flag == "--redact":
            do_red = True
        elif flag == "--tracked":
            tracked = True
        elif flag in ("-h", "--help"):
            print(__doc__)
            return 0
        else:
            print(f"evidence-scan: unknown option {flag}", file=sys.stderr)
            return 2
    try:
        deny = denylist()
        files: list[pathlib.Path] = []
        if tracked or not args:
            files += tracked_default(pathlib.Path.cwd())
        files += walk(args)
        if do_red:
            do_redact(files, deny)
        n = scan(files, deny)
    except ScanError as e:
        print(f"evidence-scan: {e}", file=sys.stderr)
        return 2
    if n:
        print(f"evidence-scan: {n} finding(s); nothing above may be published", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
