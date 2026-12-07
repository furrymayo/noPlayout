"""Real System Events keyboard adapter. No API mutations and no AXPress/clicks.

AX is read-only: it identifies the focused control and window bounds. Option+Tab
visits controls; Shift+Enter activates a focused native button without colliding
with Playout's reserved Enter (Take ID cue) or Space (TAKE). Mini proof is pending.
"""
import json
import os
from pathlib import Path
import subprocess
import time

APP_PID = None
DRY = False
SENT = []
ACCESSIBILITY = ("Allow Terminal once in System Settings > Privacy & Security > Accessibility, "
                 "then double-click RUN-SHOW-KEYS.command again.")


def apple(source):
    if DRY:
        return ""
    p = subprocess.run(["osascript", "-e", source], capture_output=True, text=True, timeout=2)
    if p.returncode:
        if any(code in p.stderr for code in ("1002", "1743", "1719", "25211")):
            raise RuntimeError("Keyboard control was refused. " + ACCESSIBILITY)
        raise RuntimeError("System Events could not reach the noPlayout window. " + ACCESSIBILITY)
    return p.stdout.strip()


def activate():
    if not APP_PID:
        raise RuntimeError("keyboard adapter has no owned app PID")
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
    apple('tell application "System Events"\n'
          f'if unix id of first application process whose frontmost is true is not {APP_PID} then error "focus lost"\n'
          + command + '\nend tell')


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
    if DRY:
        key(48, modifiers=("option",))
        return
    for _ in range(limit):
        value = focused()
        parts = value.split("|")
        if parts[0] == role and any(part.strip().casefold().startswith(label.casefold()) for part in parts[1:]):
            return
        # Option+Tab includes buttons even when macOS Keyboard navigation is off.
        key(48, modifiers=("option",))
    raise RuntimeError(f"Keyboard traversal could not find {label}; no API substitute was used")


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
        for digit in str(args[0]):
            key(text=digit)
        key(36)
    elif op == "take":
        key(49)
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
        raise RuntimeError("unmapped keyboard operation")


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
        raise RuntimeError("could not determine noPlayout window bounds")
    png = out / f"{label}-window.png"
    result = subprocess.run(["screencapture", "-x", "-R" + bounds, str(png)], capture_output=True, timeout=3)
    if result.returncode or not png.exists() or not png.stat().st_size:
        raise RuntimeError("Screenshot failed. Allow Terminal in Privacy & Security > Screen Recording and retry.")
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
