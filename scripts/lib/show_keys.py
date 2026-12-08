"""Real System Events keyboard adapter. No API mutations and no AXPress/clicks.

AX is read-only: it identifies the focused control and window bounds. Tab visits
controls (the app's own order, web/ui/lib/tab-order.ts); Shift+Enter presses the
focused button (also the app's), without colliding with Playout's reserved Enter
(Take ID cue) or Space (TAKE).
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

APP_PID = None
DRY = False
SENT = []
FIRST_CALL = True
# The show driver sets this: raw osascript failures go to its stderr, which the kit keeps as the
# redacted logs/driver.log. Never shown to the operator, never in an OperatorFailure message.
DIAG_STDERR = False
# Kit wording spot: keep permission instructions together and plain.
RESTART = "quit Terminal completely (Cmd-Q), reopen it, then double-click RUN-SHOW-KEYS.command again."
AUTOMATION = ("Keyboard control is not yet allowed. Allow Terminal in System Settings > Privacy & Security > "
              "Automation > Terminal > System Events, then " + RESTART)
ACCESSIBILITY = ("Keyboard control is not yet allowed. In System Settings > Privacy & Security > Accessibility, "
                 "click + and choose Applications > Utilities > Terminal (use + to add Terminal if it is not listed), "
                 "switch it on, then " + RESTART)
SCREEN_RECORDING = ("Screenshots are not yet allowed. Allow Terminal in System Settings > Privacy & Security > "
                    "Screen Recording; choose Quit & Reopen if macOS offers it, then double-click again.")
NOT_PICKED_UP = ("Keyboard control does not work yet. In System Settings > Privacy & Security > Accessibility, make "
                 "sure Terminal is listed and switched on (if not: click +, choose Applications > Utilities > "
                 "Terminal), then " + RESTART)
LOST_FOCUS = "The noPlayout window lost focus; keep hands off and run again."
WINDOW_UNREACHABLE = ("System Events could not see the noPlayout app within 30 s. If you just allowed a permission, "
                      + RESTART)
WINDOW_MISSING = "The noPlayout app is running but its window did not open within 30 s; run again."
WINDOW_NOT_FRONT = "The noPlayout window would not come to the front within 30 s; close anything over it and run again."


class OperatorFailure(RuntimeError):
    """Curated keyboard/screenshot failures; never AppleScript stderr."""
    def __init__(self, message, *, outcome=None):
        super().__init__(message)
        self.outcome = outcome


def apple(source):
    global FIRST_CALL
    if DRY:
        return ""
    first, FIRST_CALL = FIRST_CALL, False
    try:
        p = subprocess.run(["osascript", "-e", source], capture_output=True, text=True, timeout=30 if first else 5)
    except subprocess.TimeoutExpired:
        diagnose(f"osascript timed out after {30 if first else 5} s: {source.splitlines()[-2:]}")
        if first:
            raise OperatorFailure("Keyboard control timed out; answer the macOS permission prompt, then run again.") from None
        raise OperatorFailure("System Events timed out; keep the noPlayout window in front and run again.") from None
    if p.returncode:
        diagnose(f"osascript exit {p.returncode}: {p.stderr.strip()[:400]}")
        if "(-1743)" in p.stderr:
            raise OperatorFailure(AUTOMATION)
        if any(code in p.stderr for code in ("(1002)", "(-1719)", "(-25211)")):
            raise OperatorFailure(ACCESSIBILITY)
        if "focus lost" in p.stderr:
            raise OperatorFailure(LOST_FOCUS)
        raise OperatorFailure("System Events could not reach the noPlayout window; keep it in front and run again. "
                              f"(macOS said: {macos_error(p.stderr)})")
    return p.stdout.strip()


def macos_error(stderr):
    """The AppleScript error text without the script offsets, for the FAIL line (no paths or keys in it)."""
    text = stderr.strip().splitlines()[-1] if stderr.strip() else "no error text"
    text = text.split("execution error:", 1)[-1].strip()
    return text[:200]


def diagnose(line):
    if DIAG_STDERR:
        print("show_keys: " + line, file=sys.stderr, flush=True)


# The app's own trace of what its UI did with each key (NOPLAYOUT_UI_TRACE=1, lines
# "noplayout-ui: …" in the app log). Read incrementally; the last TAKE line is the key's state.
UI_LOG = {"offset": 0, "take": None}


def ui_lines():
    path = os.environ.get("NOPLAYOUT_SHOW_APP_LOG")
    if DRY or not path or not Path(path).exists():
        return []
    with open(path, "rb") as f:
        f.seek(UI_LOG["offset"])
        data = f.read()
    end = data.rfind(b"\n") + 1
    UI_LOG["offset"] += end
    lines = [x.split("noplayout-ui: ", 1)[1] for x in data[:end].decode("utf-8", "replace").splitlines()
             if "noplayout-ui: " in x]
    for line in lines:
        diagnose("app UI: " + line)
        if " TAKE enabled" in line or " TAKE disabled" in line:
            UI_LOG["take"] = line
    return lines


def wait_cue_shown(number, timeout=3):
    """An operator presses TAKE once the app shows the cue: wait for the UI's own answer.

    Mini keys runs 2026-12-07: the engine had the cue, yet Space took nothing. Pressing TAKE
    only after the app shows the cue as ready separates "the app did not show it" from
    "TAKE did nothing" in the FAIL line.
    """
    if DRY or not os.environ.get("NOPLAYOUT_SHOW_APP_LOG"):
        return
    start = time.monotonic()
    seen, answer = [], None
    while time.monotonic() - start < timeout:
        for line in ui_lines():
            seen.append(line)
            if f" cue {number}: " in line:
                answer = line.split(f" cue {number}: ", 1)[1]
        take = UI_LOG["take"] or ""
        # The TAKE key's sub-line is "Cued · <Take ID> <name>" (wording/playout.ts).
        if answer and answer.startswith("ok") and f" TAKE enabled: Cued · {number} " in take:
            diagnose(f"app UI shows cue {number} ready after {(time.monotonic() - start) * 1000:.0f} ms")
            return
        time.sleep(.05)
    if not seen and UI_LOG["take"] is None:
        # No trace at all (an app without the trace command): keep the old behaviour.
        diagnose("no app UI trace lines; pressing TAKE without the UI check")
        return
    if answer is None:
        why = "the app's UI logged no cue for it" + ("" if seen else " and no keys")
    elif not answer.startswith("ok"):
        why = f"the app's cue answer was {answer}"
    else:
        why = f"the TAKE key still shows: {(UI_LOG['take'] or 'nothing').split(' ms ', 1)[-1]}"
    raise OperatorFailure(f"The app did not show cue {number} ready to take within {timeout} s ({why}).")


def wait_for_window(timeout=30):
    """Before step 1: the owned app must be visible to System Events, have a window and be in front."""
    if DRY:
        return
    if not APP_PID:
        raise OperatorFailure("keyboard adapter has no owned app PID")
    end, last = time.monotonic() + timeout, WINDOW_UNREACHABLE
    while True:
        try:
            count = apple('tell application "System Events"\n'
                          f'tell first application process whose unix id is {APP_PID}\n'
                          'set frontmost to true\nreturn count of windows\nend tell\nend tell')
            if count.isdigit() and int(count) > 0:
                front = apple('tell application "System Events" to return unix id of '
                              'first application process whose frontmost is true')
                if front == str(APP_PID):
                    print("PASS noPlayout window is open and in front", flush=True)
                    return
                last = WINDOW_NOT_FRONT
                diagnose(f"frontmost pid {front!r}, not the owned app")
            else:
                last = WINDOW_MISSING
                diagnose(f"owned app has {count!r} windows")
        except OperatorFailure as error:
            if str(error) in (AUTOMATION, ACCESSIBILITY):
                raise
            last = WINDOW_UNREACHABLE
        if time.monotonic() >= end:
            raise OperatorFailure(last)
        time.sleep(.5)


def activate():
    if not APP_PID:
        raise OperatorFailure("keyboard adapter has no owned app PID")
    apple('tell application "System Events"\n'
          f'set p to first application process whose unix id is {APP_PID}\n'
          'set frontmost of p to true\nend tell')


def key(code=None, text=None, modifiers=()):
    if (code is None) == (text is None):
        raise ValueError("one physical key per call")
    if text is not None and len(text) != 1:
        raise ValueError("one character per keystroke")
    command = f"key code {code}" if code is not None else f"keystroke {json.dumps(text)}"
    if modifiers:
        command += " using {" + ", ".join(m + " down" for m in modifiers) + "}"
    SENT.append(command)
    # Parenthesised: without them AppleScript reads `whose frontmost is (true is not PID)`
    # and fails with -1700 (mini keys run 2026-12-07).
    apple('tell application "System Events"\n'
          'set frontPid to unix id of (first application process whose frontmost is true)\n'
          f'if frontPid is not {APP_PID} then error "focus lost"\n'
          + command + '\nend tell')
    # Per keystroke, so a step that times out shows exactly what reached the app window
    # (mini keys run 2026-12-07: the keys landed; the engine refused the app's request).
    diagnose(f"key sent to pid {APP_PID}: {command}")


def focused():
    return apple('tell application "System Events"\n'
                 f'tell first application process whose unix id is {APP_PID}\n'
                 'set e to value of attribute "AXFocusedUIElement"\n'
                 'set answer to ""\n'
                 'repeat with k in {"AXRole", "AXTitle", "AXDescription"}\n'
                 'try\nset answer to answer & (value of attribute k of e as text) & "|"\nend try\n'
                 'end repeat\n'
                 'try\nset t to value of attribute "AXTitleUIElement" of e\n'
                 'set answer to answer & (value of attribute "AXValue" of t as text)\nend try\n'
                 'return answer\nend tell\nend tell')


def focus(label, role, limit=100):
    """Tab through the window's controls until `label` (role `role`) has focus.

    Plain Tab, as an operator presses it: the app cycles every control itself
    (web/ui/lib/tab-order.ts), whatever the macOS Keyboard navigation setting. Mini keys
    run m1-501: Option+Tab under WebKit's own order cycled BODY, DIV and inputs only.
    """
    if DRY:
        key(48)
        return
    for _ in range(limit):
        value = focused()
        parts = value.split("|")
        if parts[0] == role and any(part.strip().casefold().startswith(label.casefold()) for part in parts[1:]):
            return
        key(48)
    raise OperatorFailure(f"Keyboard traversal could not find {label}; no API substitute was used")


def button(label):
    focus(label, "AXButton")
    key(36, modifiers=("shift",))


def field(label, value):
    focus(label, "AXTextField")
    key(text="a", modifiers=("command",))
    for char in value:
        key(text=char)


def leave_field():
    # One Escape blurs a field, not OUT; U0/U1's focusRundown hook restores transport focus.
    key(53)


def execute(operation):
    activate()
    op, *args = operation
    if op == "cue":
        # Remove a button focus without firing it; Tab is never a transport command.
        # Transport digits resolve globally unless a text field is focused.
        if not DRY and focused().startswith(("AXTextField|", "AXTextArea|", "AXComboBox|")):
            leave_field()
        ui_lines()  # Skip what the UI logged before these keys.
        for digit in str(args[0]):
            key(text=digit)
        key(36)
        wait_cue_shown(args[0])
    elif op == "take":
        key(49)
        ui_lines()
    elif op == "next-step":
        key(124)
    elif op == "out":
        key(53)
    elif op == "clear-all":
        key(53, modifiers=("shift",))
    elif op == "clear-layer":
        button("CLEAR LAYER")
    elif op == "action":
        action = args[1]
        labels = {"startClock": "Start clock", "stopClock": "Stop clock", "setClock": "Set clock",
                  "addPoints": "Add points", "nextItem": "Next item"}
        button(labels[action])
        if action == "addPoints":
            # Form receives focus on Team; enum uses the graphic's literal values.
            focus("Team", "AXPopUpButton")
            key(text="h")
            key(48)  # Leave the enum via Tab; bare Enter is reserved by the shell.
            field("Points", "2")
            button("Add")  # ActionForm's send label is the first verb + Enter hint.
        elif action == "setClock":
            field("Game clock", "7:43")
            button("Set")
    else:
        raise OperatorFailure("unmapped keyboard operation")


def process_tree(roots):
    p = subprocess.run(["ps", "-axo", "pid=,ppid=,rss=,%cpu="], capture_output=True, text=True, check=True, timeout=2)
    rows = []
    for line in p.stdout.splitlines():
        pid, parent, rss, cpu = line.split()
        rows.append({"pid": int(pid), "parent": int(parent), "rssKiB": int(rss), "cpuPercent": float(cpu)})
    owned = set(roots)
    while True:
        expanded = owned | {r["pid"] for r in rows if r["parent"] in owned}
        if expanded == owned:
            break
        owned = expanded
    return [r for r in rows if r["pid"] in owned]


def screenshot_result(source, timeout=5):
    outcome = "error"
    try:
        result = subprocess.run(["osascript", "-l", "JavaScript", "-e", source],
                                capture_output=True, text=True, timeout=timeout)
        if result.returncode:
            raise ValueError("JXA error")
        info = json.loads(result.stdout)
        if info["outcome"] in ("ok", "permission", "window", "error"):
            outcome = info["outcome"]
        if outcome == "permission":
            raise OperatorFailure(SCREEN_RECORDING, outcome=outcome)
        if outcome != "ok":
            raise ValueError("window or bridge error")
        return info
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        raise OperatorFailure("The screenshot check failed; keep the noPlayout window visible and run again.",
                              outcome=outcome) from None


def window_capture_info(bounds):
    # Explicit binding and CF bridging: neither is automatic in JXA on current macOS.
    # No window (including PID 1) is a window failure even without permission;
    # a real matching window still requires permission before returning success.
    x, y, width, height = (int(v) for v in bounds.split(","))
    source = ('ObjC.import("CoreGraphics");\n'
              'function check() { try {\n'
              'ObjC.bindFunction("CGPreflightScreenCaptureAccess", ["bool", []]);\n'
              'const permitted = $.CGPreflightScreenCaptureAccess();\n'
              'const windows = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(17, 0)));\n'
              f'const w = windows.find(w => w.kCGWindowOwnerPID === {APP_PID} && '
              f'w.kCGWindowLayer === 0 && Math.abs(w.kCGWindowBounds.X - {x}) <= 2 && '
              f'Math.abs(w.kCGWindowBounds.Y - {y}) <= 2 && '
              f'Math.abs(w.kCGWindowBounds.Width - {width}) <= 2 && '
              f'Math.abs(w.kCGWindowBounds.Height - {height}) <= 2);\n'
              'if (!w) return {outcome:"window"};\n'
              'if (!permitted) return {outcome:"permission"};\n'
              'return {outcome:"ok",id:w.kCGWindowNumber,width:w.kCGWindowBounds.Width,height:w.kCGWindowBounds.Height};\n'
              '} catch (_) { return {outcome:"error"}; } }\nJSON.stringify(check());')
    info = screenshot_result(source)
    try:
        if info["id"] <= 0 or info["width"] <= 0 or info["height"] <= 0:
            raise ValueError("no window")
    except (ValueError, KeyError, TypeError):
        raise OperatorFailure("The screenshot check failed; no valid noPlayout window was found.") from None
    return info


def preflight_permissions():
    # Do not send keys or launch the show. Check each grant even if an earlier one failed.
    failures = []
    try:
        apple('tell application "System Events" to get name')
    except OperatorFailure as error:
        failures.append(str(error))
    # Query this client's Accessibility trust independently of System Events;
    # an Automation refusal must not hide a second missing grant.
    accessibility_source = ('ObjC.import("ApplicationServices");\n'
                            'JSON.stringify($.AXIsProcessTrustedWithOptions($({AXTrustedCheckOptionPrompt:true})));')
    try:
        result = subprocess.run(["osascript", "-l", "JavaScript", "-e", accessibility_source],
                                capture_output=True, text=True, timeout=5)
        if result.returncode or result.stdout.strip() not in ("true", "false"):
            failures.append("Accessibility preflight failed; run the kit again from Terminal.")
        elif result.stdout.strip() == "false":
            failures.append(ACCESSIBILITY)
    except (OSError, subprocess.SubprocessError):
        failures.append("Accessibility preflight failed; run the kit again from Terminal.")
    source = ('ObjC.import("CoreGraphics");\n'
              'function check() { try {\n'
              'ObjC.bindFunction("CGPreflightScreenCaptureAccess", ["bool", []]);\n'
              'ObjC.bindFunction("CGRequestScreenCaptureAccess", ["bool", []]);\n'
              'if ($.CGPreflightScreenCaptureAccess()) return {outcome:"ok"};\n'
              '$.CGRequestScreenCaptureAccess();\n'
              'return {outcome:$.CGPreflightScreenCaptureAccess() ? "ok" : "permission"};\n'
              '} catch (_) { return {outcome:"error"}; } }\nJSON.stringify(check());')
    try:
        screenshot_result(source, timeout=30)
    except OperatorFailure as error:
        failures.append(str(error))
    if failures:
        raise OperatorFailure("\n".join(dict.fromkeys(failures)))
    # A grant made seconds ago can read as allowed while this Terminal session still cannot use
    # it. Harmless UI-element read through System Events (no keys): proves the grant is live.
    try:
        apple('tell application "System Events" to tell (first application process whose frontmost is true) '
              'to return count of windows')
    except OperatorFailure as error:
        raise OperatorFailure(str(error) if str(error) == AUTOMATION else NOT_PICKED_UP) from None
    print("PASS permissions: Automation, Accessibility and Screen Recording are allowed and live", flush=True)


def verify_window_capture(png, info):
    import struct
    try:
        data = png.read_bytes()
        if info["id"] <= 0 or data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR":
            raise ValueError("no window PNG")
        size = struct.unpack_from(">II", data, 16)
        if not any(size == (round(info["width"] * scale), round(info["height"] * scale)) for scale in (1, 2)):
            raise ValueError("wrong window size")
        return size
    except (OSError, ValueError, KeyError, TypeError, struct.error):
        raise OperatorFailure("The screenshot check failed window identity/size verification.") from None


def evidence(out, label, data_dir):
    activate()
    # Crop to the app's window without recording desktop names or unrelated windows.
    bounds = apple('tell application "System Events"\n'
                   f'tell first application process whose unix id is {APP_PID}\n'
                   'set p to position of front window\nset s to size of front window\n'
                   'return (item 1 of p as text) & "," & (item 2 of p as text) & "," & (item 1 of s as text) & "," & (item 2 of s as text)\n'
                   'end tell\nend tell')
    import re
    if not re.fullmatch(r"-?\d+,-?\d+,\d+,\d+", bounds):
        raise OperatorFailure("could not determine noPlayout window bounds")
    try:
        info = window_capture_info(bounds)
    except OperatorFailure as error:
        (out / f"{label}-window.json").write_text(json.dumps({"outcome": error.outcome or "error"}) + "\n")
        raise
    png = out / f"{label}-window.png"
    result = subprocess.run(["screencapture", "-x", "-o", "-l" + str(info["id"]), str(png)],
                            capture_output=True, timeout=5)
    if result.returncode:
        raise OperatorFailure("The screenshot check failed during window capture; keep the app visible and run again.")
    size = verify_window_capture(png, info)
    (out / f"{label}-window.json").write_text(json.dumps({"outcome": "ok", "verifiedWindowId": info["id"],
        "windowSize": [info["width"], info["height"]], "captureSize": size,
        "screenRecordingPreflight": True, "humanReview": "pending Usopp and privacy review"}, indent=2) + "\n")
    holder = (Path(data_dir) / "engine.holder").read_text().split()
    metrics = process_tree({APP_PID, int(holder[1])})
    (out / f"{label}-resources.json").write_text(json.dumps({"processes": metrics,
        "rssKiB": sum(r["rssKiB"] for r in metrics), "cpuPercent": sum(r["cpuPercent"] for r in metrics),
        "cpuMeaning": "ps lifetime average, not a per-frame timing measurement"}, indent=2) + "\n")


def self_test(steps):
    global DRY, APP_PID
    DRY, APP_PID = True, 1
    try:
        for _, operations in steps:
            for op in operations:
                execute(op)
        assert SENT and all("AXPress" not in s for s in SENT)
        try:
            key(text="12")
        except ValueError:
            pass
        else:
            raise AssertionError("multi-key call accepted")
        assert process_tree({os.getpid()})
    finally:
        DRY, APP_PID = False, None
        SENT.clear()
    print("PASS keyboard dry-run: all operations mapped; one key per call; no keys sent")
