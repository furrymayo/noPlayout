#!/usr/bin/env python3
"""Program-monitor JPEG probe. Python stdlib + macOS sips; never logs the URL/token."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time

# Measured constants are loaded from the committed calibration, not guessed rectangles.
class Failure(RuntimeError):
    """Only curated, non-private probe errors may be shown to an operator."""


REGION_FILE = Path(__file__).resolve().parents[2] / "fixtures/test-shows/basketball-regions.json"


def regions():
    """Boxes only: assertion regions are calculated from actual air at each checkpoint."""
    document = json.loads(REGION_FILE.read_text())
    if document["monitorSize"] != [480, 270]:
        raise Failure("calibration must use 480x270 coordinates")
    return {name: tuple(value["changedBox"]) for name, value in document["graphics"].items()}


def close(a, b, tolerance=12):
    return max(abs(x - y) for x, y in zip(a, b)) <= tolerance


def baseline_fraction(image, baseline, rect):
    return sum(close(a, b) for a, b in zip(pixels(image, rect), pixels(baseline, rect))) / len(pixels(image, rect))


def color_fraction(image, rect, color):
    rgb = tuple(bytes.fromhex(color.lstrip("#")))
    values = pixels(image, rect)
    return sum(close(p, rgb, 35) for p in values) / len(values)


def largest_rectangle(mask):
    """Largest all-true axis-aligned rectangle, with deterministic top/left tie-breaking."""
    heights = [0] * len(mask[0])
    best, area = None, 0
    for y, row in enumerate(mask):
        heights = [h + 1 if value else 0 for h, value in zip(heights, row)]
        stack = []
        for x, h in enumerate(heights + [0]):
            start = x
            while stack and stack[-1][1] > h:
                left, height = stack.pop()
                rect = (left, y + 1 - height, x, y + 1)
                size = (x - left) * height
                if size > area or (size == area and (best is None or rect < best)):
                    best, area = rect, size
                start = left
            if not stack or stack[-1][1] < h:
                stack.append((start, h))
    if not best or not area:
        raise Failure("calibration has no usable rectangle")
    return best


def bounding_box(image, baseline):
    points = [(x, y) for y in range(270) for x in range(480) if not close(image[y][x], baseline[y][x])]
    if not points:
        raise Failure("calibration graphic drew no changed pixels")
    return (min(x for x, _ in points), min(y for _, y in points),
            max(x for x, _ in points) + 1, max(y for _, y in points) + 1)


def exclusive_region(box, others):
    x0, y0, x1, y1 = box
    # Erode the entire exclusive mask by four pixels before selecting its largest rectangle.
    # This keeps a 4 px margin around both the outer box and every competing graphic's box.
    mask = [[x0 + 4 <= x < x1 - 4 and y0 + 4 <= y < y1 - 4
             and not any(a - 4 <= x < c + 4 and b - 4 <= y < d + 4 for a, b, c, d in others)
             for x in range(480)] for y in range(270)]
    try:
        return largest_rectangle(mask)
    except RuntimeError:
        return None  # Fully covered: API-only assertion, never a fabricated rectangle.


class WebSocket:
    """Bounded RFC6455 client: buffered upgrade, masking, control and fragmented frames."""
    def __init__(self, port, path, token):
        self.sock = socket.create_connection(("localhost", port), timeout=3)
        self.buf = bytearray()
        key = base64.b64encode(os.urandom(16)).decode()
        # Token is an HTTP header rather than a query string (never in error URLs).
        request = (f"GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\n"
                   f"Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n"
                   f"Sec-WebSocket-Version: 13\r\nx-noplayout-token: {token}\r\n\r\n")
        self.sock.sendall(request.encode())
        deadline = time.monotonic() + 3
        while b"\r\n\r\n" not in self.buf:
            self.sock.settimeout(max(.01, deadline - time.monotonic()))
            part = self.sock.recv(4096)
            if not part:
                raise Failure("monitor upgrade closed")
            self.buf.extend(part)
            if len(self.buf) > 32768 or time.monotonic() >= deadline:
                raise Failure("monitor upgrade too large or late")
        header, rest = bytes(self.buf).split(b"\r\n\r\n", 1)
        self.buf = bytearray(rest)
        expected = base64.b64encode(hashlib.sha1(
            (key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        fields = dict(line.decode().split(":", 1) for line in header.split(b"\r\n")[1:] if b":" in line)
        fields = {k.lower(): v.strip() for k, v in fields.items()}
        if b" 101 " not in header.split(b"\r\n")[0] or fields.get("sec-websocket-accept") != expected:
            self.sock.close()
            raise Failure("monitor upgrade refused (check engine readiness/access key)")

    def read(self, n):
        while len(self.buf) < n:
            part = self.sock.recv(min(65536, n - len(self.buf)))
            if not part:
                raise Failure("monitor closed")
            self.buf.extend(part)
        data = bytes(self.buf[:n])
        del self.buf[:n]
        return data

    def send(self, data, opcode=1):
        if isinstance(data, str):
            data = data.encode()
        mask = os.urandom(4)
        n = len(data)
        head = bytes([0x80 | opcode, 0x80 | n]) if n < 126 else bytes([0x80 | opcode, 0xfe]) + struct.pack("!H", n)
        self.sock.sendall(head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def receive(self, deadline):
        parts = bytearray()
        kind = None
        while time.monotonic() < deadline:
            self.sock.settimeout(max(.01, deadline - time.monotonic()))
            a, b = self.read(2)
            n = b & 127
            if n == 126:
                n = struct.unpack("!H", self.read(2))[0]
            elif n == 127:
                n = struct.unpack("!Q", self.read(8))[0]
            if n > 8 * 1024 * 1024 or b & 128 or a & 0x70:
                raise Failure("invalid monitor frame")
            data = self.read(n)
            op = a & 15
            if op == 8:
                raise Failure("monitor closed")
            if op == 9:
                self.send(data, 10)
                continue
            if op == 10:
                continue
            if op in (1, 2):
                if kind is not None:
                    raise Failure("invalid monitor fragmentation")
                kind = op
            elif op != 0 or kind is None:
                raise Failure("invalid monitor opcode")
            parts.extend(data)
            if len(parts) > 8 * 1024 * 1024:
                raise Failure("monitor message too large")
            if a & 128:
                return kind, bytes(parts)
        raise Failure("monitor frame deadline")

    def close(self):
        self.sock.close()


def program_frames(port, token, channel, deadline):
    """Distinct relay frames under credits; the first may predate the HTTP state."""
    ws = WebSocket(port, f"/ws/monitor/{channel}/program", token)
    try:
        while time.monotonic() < deadline:
            kind, data = ws.receive(deadline)
            if kind != 2:
                continue
            if not data.startswith(b"\xff\xd8"):
                raise Failure("monitor did not send JPEG")
            yield data
            ws.send("next")
    finally:
        ws.close()


def capture(port, token, channel, path):
    frames = program_frames(port, token, channel, time.monotonic() + 5)
    try:
        next(frames)  # The initial relay cache is not a fresh observation.
        Path(path).write_bytes(next(frames))
    finally:
        frames.close()


def bmp(path, size=(480, 270)):
    data = Path(path).read_bytes()
    if data[:2] != b"BM":
        raise Failure("sips did not produce BMP")
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bits, compression = struct.unpack_from("<HI", data, 28)
    if (width, abs(height)) != tuple(size) or bits not in (24, 32) or compression != 0:
        raise Failure("unsupported monitor/reference BMP dimensions or format")
    stride = ((width * bits + 31) // 32) * 4
    rows = []
    for y in range(abs(height)):
        sy = abs(height) - 1 - y if height > 0 else y
        row = data[offset + sy * stride:offset + (sy + 1) * stride]
        if len(row) != stride:
            raise Failure("truncated BMP")
        rows.append([tuple(reversed(row[x * (bits // 8):x * (bits // 8) + 3])) for x in range(width)])
    return rows


def decode(path, size=(480, 270)):
    with tempfile.TemporaryDirectory(prefix="monitor-probe-") as tmp:
        out = Path(tmp) / "frame.bmp"
        result = subprocess.run(["sips", "-s", "format", "bmp", str(path), "--out", str(out)],
                                capture_output=True, timeout=10)
        if result.returncode:
            raise Failure("sips JPEG conversion failed")
        return bmp(out, size)


def area(rect):
    return (rect[2] - rect[0]) * (rect[3] - rect[1])


def changed_fraction(image, previous, rect):
    before, after = pixels(previous, rect), pixels(image, rect)
    return sum(not close(a, b, 20) for a, b in zip(before, after)) / len(after)


def pixels(image, rect):
    x0, y0, x1, y1 = rect
    return [image[y][x] for y in range(y0, y1) for x in range(x0, x1)]


def judge(image, baseline, rules, boxes, previous=None):
    measurements = {}
    for name, rule in rules.items():
        ratio = baseline_fraction(image, baseline, boxes[name])
        measurements[name] = round(ratio, 6)
        if rule == "transparent" and ratio < .95:
            raise Failure(f"{name} not transparent ({ratio:.1%} baseline match)")
        if rule == "drawn" and ratio >= .60:
            raise Failure(f"{name} not drawn ({ratio:.1%} baseline match)")
    if previous is not None:
        before = pixels(previous, boxes["lowerThird"])
        after = pixels(image, boxes["lowerThird"])
        fraction = sum(not close(a, b, 20) for a, b in zip(before, after)) / len(after)
        measurements["lowerThirdChanged"] = round(fraction, 6)
        if fraction <= .10:
            raise Failure("lower thirds did not change more than 10%")
    return measurements


def make_bmp(path, image):
    payload = b"".join(bytes((b, g, r)) for row in reversed(image) for r, g, b in row)
    header = b"BM" + struct.pack("<IHHI", 54 + len(payload), 0, 0, 54)
    header += struct.pack("<IiiHHIIiiII", 40, 480, 270, 1, 24, 0, len(payload), 0, 0, 0, 0)
    Path(path).write_bytes(header + payload)


def self_test():
    with tempfile.TemporaryDirectory(prefix="monitor-self-test-") as tmp:
        src, jpg = Path(tmp) / "input.bmp", Path(tmp) / "checker.jpg"
        image = [[(102 if ((x // 4 + y // 4) % 2 == 0) else 153,) * 3 for x in range(480)] for y in range(270)]
        make_bmp(src, image)
        subprocess.run(["sips", "-s", "format", "jpeg", "-s", "formatOptions", "80", str(src), "--out", str(jpg)],
                       check=True, capture_output=True, timeout=10)
        decoded = decode(jpg)
        boxes = {"scorebug": (40, 30, 200, 80), "lowerThird": (20, 140, 200, 200)}
        judge(decoded, decoded, {name: "transparent" for name in boxes}, boxes)
        drawn = [[(20, 100, 200)] * 480 for _ in range(270)]
        judge(drawn, decoded, {name: "drawn" for name in boxes}, boxes, decoded)
        assert color_fraction(drawn, boxes["scorebug"], "#1464c8") == 1
        assert color_fraction(drawn, boxes["scorebug"], "#ff0000") == 0
        # A different arbitrary baseline proves the oracle does not model fixed greys.
        assert baseline_fraction(drawn, drawn, boxes["scorebug"]) == 1
        # Small geometry table: partial overlap, interior containment, full cover, disjoint.
        table = [
            ((0, 0, 30, 30), [(15, 0, 30, 30)], (4, 4, 11, 26)),
            ((0, 0, 50, 50), [(20, 20, 30, 30)], (4, 4, 16, 46)),
            ((10, 10, 40, 40), [(0, 0, 480, 270)], None),
            ((10, 10, 40, 40), [(100, 100, 120, 120)], (14, 14, 36, 36)),
        ]
        for box, others, want in table:
            assert exclusive_region(box, others) == want, (box, others)
        assert largest_rectangle([[True, False], [True, True]]) == (0, 0, 1, 2)
        for image, rule, previous in [(decoded, "drawn", None), (drawn, "transparent", None),
                                      (drawn, "drawn", drawn)]:
            try:
                judge(image, decoded, {"scorebug": rule}, boxes, previous)
            except RuntimeError:
                pass
            else:
                raise AssertionError("negative pixel control accepted")
        print("PASS monitor-probe self-test (synthetic JPEG; baseline/drawn/color/change/exclusive controls)")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--self-test", action="store_true")
    p.add_argument("--port", type=int)
    p.add_argument("--token-file", type=Path)
    p.add_argument("--channel", default="1", choices=("1", "2"))
    p.add_argument("--output", type=Path)
    a = p.parse_args()
    if a.self_test:
        self_test()
    elif a.port and a.token_file and a.output:
        capture(a.port, a.token_file.read_text().strip(), a.channel, a.output)
        decode(a.output)
        print("PASS monitor JPEG captured")
    else:
        p.error("need --port, --token-file and --output")


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, ValueError, subprocess.SubprocessError) as e:
        print(f"FAIL {type(e).__name__}: monitor probe failed" if not isinstance(e, RuntimeError) else f"FAIL {e}")
        raise SystemExit(1)
