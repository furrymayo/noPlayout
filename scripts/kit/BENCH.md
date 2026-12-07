# noPlayout M2 bench items (Caleb's desk)

Two hands-on checks from PLAN M2 (task 10 and the done-when), both with `RUN-BENCH.command` on
the mini, and one measured row, C, on a second Mac (D-043). A and B are not timing measurements;
run them at any time, with or without a show on.
Write what you saw as a comment on the Kanban card (or tell Rayleigh) — a photo of the switcher's
program output on the fringe test is worth more than words.

## Setup

1. Double-click `RUN-BENCH.command`. It starts the engine with the kit's renderer and output
   process on channel "Main" and shows a menu. It comes up in **Separate Fill & Key, Shaped**
   (D-010's default). The NDI sources are advertised on the mini's network interfaces:
   - fill-key: `NOPLAYOUT Main FILL` and `NOPLAYOUT Main KEY` (KEY = the alpha as grey)
   - fill-alpha: `NOPLAYOUT Main` (one BGRA source with alpha)
2. `g` plays the alpha ramp (16 cells, white at alpha 17·i, plus the counter cells),
   `l` the Basketball lower third (antialiased text, soft edges), `m` the matchup. `s` stops them.
   `t`/`T` is the test pattern. `i` prints the NDI runtime state and the channel's sender rows
   (state, rate, **receivers**).
3. Switching layout or fill type (`1`–`4`) restarts the engine (a few seconds); play the graphic
   again afterwards. `q` quits and stops everything. Logs: `results/bench-<UTC>/`.

## A. D-010: Shaped vs Unshaped on the switcher (Separate Fill & Key)

Question: with the switcher's **normal CG key setting** (the way the house CG is keyed today),
does the default **Shaped** FILL key cleanly, or does **Unshaped** look right instead?

1. Feed `NOPLAYOUT Main FILL` and `NOPLAYOUT Main KEY` to the switcher the same way the house CG
   fill/key arrives (NDI→SDI converters or the switcher's NDI inputs), as an auto-select /
   external key, with whatever key mode the CG normally uses. Don't change that mode for the
   first look — the point is the default that just works.
2. Menu `1` (Shaped, the default). `g` for the ramp, then `l` for the lower third. Key each over a
   mid-grey or a busy camera background. Look at the ramp's cell edges and the text's antialiased
   edges at 100 % on a monitor: **dark fringe** (edges darker than the fill) = fill is
   premultiplied twice; **bright/light fringe or halo** = the key is being applied to an
   un-premultiplied fill by a shaped-key setting.
3. Menu `2` (Unshaped). `g`, `l` again. Same look.
4. Record, per mode: clean / dark fringe / bright fringe, and the switcher's key mode name
   (e.g. "Auto Select, Shaped on/off", "Additive/Linear"). If both look clean, Shaped stays the
   default. If only Unshaped looks right at the normal setting, say so: the default flips before
   M2 closes and the result goes into the E-009 ADR (PLAN M2 done-when).
5. Optional: the test pattern (`t`) has hard edges only — a quick check that fill and key line up
   (no 1-px offset between FILL and KEY).

## B. Interop matrix on a second machine (PLAN task 10)

Second machine with NDI Tools (Studio Monitor) and OBS + DistroAV on the same network.

1. Menu `3` (Fill + Alpha, Unshaped — the default for that layout). `l` for the lower third.
   - **Studio Monitor**: open `NOPLAYOUT Main`. Enable its alpha/checkerboard view or key it over
     its background option; the text should sit cleanly on the background with no fringe. Note
     what Studio Monitor says about the format (BGRA) and frame rate (59.94).
   - **OBS + DistroAV**: add an NDI Source, pick `NOPLAYOUT Main`, put it over a colour or image
     source. Clean edges = pass. If edges look wrong, try the source's premultiplied/straight
     alpha toggle if DistroAV exposes one, and note which setting looked right.
   - Back on the mini, `i`: each sender's `receivers` count should rise while a receiver is
     connected and fall when it disconnects (PLAN done-when: the Health block's receiver count).
2. Menu `1` (Separate Fill & Key, Shaped). `l`. In Studio Monitor open `NOPLAYOUT Main FILL` and
   `NOPLAYOUT Main KEY` side by side: FILL = graphic over black, KEY = white text on black with
   soft grey edges, both at 59.94, both moving together. In OBS, if DistroAV offers an external
   key / fill+key pairing, key FILL with KEY and look for fringe; otherwise note "no fill+key
   pairing in DistroAV" and move on.
3. Record: receiver app and version, what rendered cleanly, any setting you had to change, and
   the `i` receiver counts you saw.

## C. D-043: the first-air row judged from a second Mac (arrival gaps)

Why: the 10-minute first-air row (1080p59.94, mode A) now passes on the M2 mini, except that its
receiver ran on the same mini, so a late arrival there could be the mini's own scheduling as
much as the sender's. Caleb ruled (D-043): the row's arrival-gap verdict comes from a receiver on
a second machine, where a gap can only be the sender's or the network's. This is that row: the M2
mini sends, the second Mac mini receives and judges. About 15 minutes, between shows (the sender
side is a timing measurement: nothing else heavy on the M2 mini while it runs).

What you need: the second Mac mini (Apple silicon; the NDI runtime at `/usr/local/lib/libndi.dylib`,
the one OBS's NDI plugin uses, is enough) on the same network as the M2 mini. No build: the kit's
own programs run there.

1. **Copy the kit folder to the second mini.** AirDrop works (the M2 mini's Remote Login only
   admits the `noplayout` account, so `rsync`/`scp` from your account will not): on the M2 mini,
   in Finder, open `/Users/Shared`, right-click `noplayout-kit-m2` → Share → AirDrop → the second
   mini (about 700 MB with the `results/` folder; a few minutes on Wi-Fi). It lands in that mini's
   Downloads (if it arrives as `noplayout-kit-m2.zip`, double-click it once to unpack). Then, in
   Terminal on the second mini (the three commands move it to the usual place,
   clear the "downloaded" mark macOS puts on every copied file, and make the scripts runnable
   again; without them Finder refuses the `.command` files and Gatekeeper kills the programs):

       mv ~/Downloads/noplayout-kit-m2 /Users/Shared/
       xattr -cr /Users/Shared/noplayout-kit-m2
       chmod +x /Users/Shared/noplayout-kit-m2/*.command

   `RUN-D043-RECEIVER.command` also clears the mark and the execute bit on the one program it runs
   itself, so a copy that skipped the `xattr`/`chmod` step still works once Finder opens the
   `.command`. Run the three commands **before** double-clicking anything: a copied program opened
   while still marked gets a "cannot be opened / Apple could not verify" dialog, and macOS holds
   every later start of that same file until the dialog is answered. If you see one, click Done,
   run the commands, double-click again. Nothing the receiver does reads the copied `results/`
   folder; it writes its own folder there (and creates `results/` if the copy left it out). A USB
   stick or Finder file sharing works the same way; the folder can also sit anywhere else with any
   name (the scripts find their own folder).

2. **On the second mini, double-click `RUN-D043-RECEIVER.command` first.** It checks the NDI runtime,
   then prints `reference: waiting … for "NOPLAYOUT D043 Reference"`. Leave it.
3. **On the M2 mini, double-click `RUN-D043-SENDER.command`** (`RUN-D043-SENDER-LEAD125.command` is
   the same row: the begin-frame lead is 1.25 periods by default since ADR 0107 / D-047, and D-043
   run 3 passed at that lead on 2026-12-05). It sends the alpha reference for a
   minute, then starts the engine and plays the test page for 13 minutes under the first-air
   profile (`tc-pacer`, compositor pin on: D-049, ADR 0113). At the end, after the receiver is done, it
   plays the Basketball scorebug on the same engine and prints `real graphic: PASS` or `FAIL`; a
   FAIL means the row is not first-air evidence whatever the receiver says (the pin-1 runs of
   2026-12-05, before ADR 0113, could not play real graphics, and the test page cannot show that). Nothing to do on either
   machine until both windows print `DONE`. Don't open the `NOPLAYOUT D043` source in OBS or Studio
   Monitor while it runs (the oracle should be its only receiver; OBS receiving other sources is
   fine). The receiver picks its source by exact name, so OBS's own output and a bench engine's
   `NOPLAYOUT Main` are never mistaken for it. If you started the sender first by mistake, the
   receiver notices, skips the reference and still judges the row (it says so).

   **Hands off both Macs for the 15 minutes, the M2 mini's screen included.** Run 1 (2026-12-04)
   put 48 of its 51 repeats in the sender's first two minutes, in bursts 16.7 s apart — the beat of
   a 60.00 Hz clock against the 59.94 Hz programme, and the only 60.00 Hz clock on a Mac mini is
   its display — then three single misses in the following eight minutes, while the renderer itself
   stayed on time all along. The reading that fits is the screen being redrawn during those two minutes (an AirDrop or
   Finder copy in progress and its progress bar, Screen Sharing into the mini, the mouse moving,
   windows updating) contending with the renderer's frame on the GPU; the sender's log now
   measures each miss (`late paint:` lines, `paint margin min` every second), so run 2 settles it.
   So: copy and AirDrop the kit **before** starting (and give Spotlight a few minutes to finish
   indexing a fresh copy), start the sender, then leave the M2 mini alone — screen, mouse and
   keyboard — until its window prints `DONE`. The receiver's `DONE` comes first (about 1½ minutes
   before the sender's); leave the sender window open until it prints its own `DONE`, then close
   it. A wired (Ethernet) second mini is preferred: run 1's receiver lost the stream for 14 s at
   t+611 s while the sender kept sending the whole time (its own receiver count dropped
   1 → 0 → 1), which only a receiver-side or network cause can do.
4. **Read the receiver window**: `verdict: pass …; failures […]`, then `arrivalGaps N, max arrival
   gap … ms, at […]`. `arrivalGaps 0` is the D-043 verdict the row still owes; a gap there is real and
   its time is listed. Pass on that window means the first-air row is passed, D-043 included.
5. **Send the results back.** The receiver leaves everything in one folder,
   `/Users/Shared/noplayout-kit-m2/results/<second-mini>-<UTC>-d043-receiver/` on the second mini
   (log.txt, report.json, frames.csv, receiver.log, ref.json, results.json, about 5 MB), and shows
   it in Finder at `DONE`. Right-click that folder → Share → AirDrop → the M2 mini. On the M2 mini
   it lands in Downloads; move it into the kit's results folder so it is pulled with the sender's
   folder (`…-d043-sender/`, already there). In Terminal on the M2 mini:

       mv ~/Downloads/*-d043-receiver /Users/Shared/noplayout-kit-m2/results/

   Then tell Rayleigh both are there.

If the receiver prints `source "NOPLAYOUT D043" not found within 600s`: both machines on the same
subnet (mDNS)? NDI Access Manager on the second mini can pin the M2 mini's address as a manual
source. If the sender window says `no NDI runtime`, the runtime moved; tell Rayleigh.

## D. The eight-format matrix (`RUN-FORMATS.command`, ADR 0111)

Why: PLAN §6.2 wants every one of the eight formats (1080p and 2160p × 59.94, 50, 29.97, 25) judged
at the receiver for 10 minutes on the reference Mac. Until this kit the "2160p" rows ran at 1080p
geometry and said so; they were rate rows, never a 2160p pass. Now each row sets the engine's
geometry (`NOPLAYOUT_SIZE`) and tells the receiver what to expect (`--size`), and a row that does not
arrive at the requested geometry is `pass:false` with `invalid:"geometry mismatch"`, whatever else it
measured.

1. Double-click `RUN-FORMATS.command` on the M2 mini, Aqua session, between shows; hands off the
   mini (screen, mouse, keyboard) until the window prints `DONE`. About 1 h 40 min: the D-036 alpha
   references at both geometries first (a few minutes), then the eight 10-minute rows in mode A
   under the engine's own first-air timing profile (ADR 0109; the row records the engine log's
   `timing profile:` line rather than assuming it). Leave noComms running (D-053: production runs
   both on one M2); each row records it as `coLoad` (nocommsd up or not, its CPU time and the
   load average at the row's start and end).
2. Read `results/<host>-<UTC>/results.json`: `s1b[]` has one row per format with `label`,
   `requestedSize`, `receivedSize`, `pass`, `invalid`, `timingProfile`, `ndiRuntime`, `kit`,
   `session` and the receiver's `report`. `pass:true` with `receivedSize` equal to `requestedSize`
   is the row's pass; anything else is not, and a failing rate goes to Caleb under PLAN §6.1 (a
   `TODO` is not a deferral).
3. Nothing in this run touches D-038's exception: it is the 1080p59.94 A row's alone (ADR 0104); the
   2160 rows are judged with the written thresholds.

## E. Native M2 evidence (`RUN-M2-NATIVE.command`, ADR 0112 §4)

Why: STATUS says the noPlayout window was never opened on M2's revision. The M2 done-when wants it
seen natively: the red NDI light with the searched list and the install link when the runtime is
missing, "Check again" doing nothing worse than staying red, the app and the Program monitor still
working, nothing crashing, and the receiver count rising and falling as a receiver connects. This
run does that with the kit's own app (`bin/noplayout-app`, this revision) and writes the evidence.

1. Quit any running noPlayout (the app is fixed on port 8686; the script refuses to run if an
   engine already answers there). Double-click `RUN-M2-NATIVE.command`, Aqua session. The noPlayout
   window opens by itself; leave it alone. About 2 minutes.
2. **First run only:** macOS asks whether Terminal may record the screen (System Settings →
   Privacy & Security → Screen Recording). If the run finishes with screenshots marked failed or
   the PNGs show only the wallpaper, allow Terminal there and run it again. The script never waits
   on that dialog; it records the failed step and goes on.
3. The window prints each step as `step N: <name>: pass|fail|skipped (…)` and `DONE`. The folder
   `results/host-<UTC>-native/` holds `native.json` (every step with a health excerpt), six PNGs
   (`01-program-test-pattern` … `06-still-working`), the app and engine logs and the receiver's
   report. Without an NDI runtime on the Mac the receiver steps say `skipped: no runtime`; that is
   not a pass.
4. The missing-runtime half does not touch the Mac's runtime: the relaunched app's output process
   is told (`NOPLAYOUT_NDI_LIBRARY`) to look for the library at a path that does not exist, so only
   that process sees it missing. `/usr/local/lib/libndi.dylib` stays where it is.
5. The script ends by running the evidence scanner over its own folder (`scan.txt`); if it reports
   findings (the engine logs carry the children's launch tokens), run the `--redact` line it prints
   before the folder leaves the Mac. Send the folder back the usual way (AirDrop / the results
   folder); it is committed only after the scan is clean.

## Before committing any kit result (ADR 0112)

Kit results carry the machine's name (NDI advertises every source as `<host> (<name>)`, the results
folder is named after the host) and engine logs carry each child's launch token. Run the repo's
scanner over the folder and let it rewrite what it finds before anything is committed:

    python3 scripts/evidence-scan.py --redact <the results folder>
    python3 scripts/evidence-scan.py <the results folder>      # must print nothing and exit 0

It looks inside `.gz` too. The CI linux lane runs the same scanner over the tracked `docs/` and
`scripts/` trees and fails on any finding. Rename result files to the `m2mini`/`m4mini` style labels
the existing results use, never the real host name.

## If something refuses to start

- `i` shows `"runtime":{"state":"missing"}` → the NDI runtime isn't where the output looks
  (`/usr/local/lib/libndi.dylib` on this mini, 6.3.2 as of 2026-12-01). Tell Rayleigh.
- The sources don't show up on the second machine → both machines on the same subnet (mDNS)? NDI
  Access Manager on the receiving side can also pin the mini's address as a manual source.
- The Terminal window closed → the engine is gone with it; just double-click again.
