# M6-Mac non-Edit error-text audit

Audited against **UI.md rev 5.1 (2026-12-13)** and main **6a95ee6**. This is an audit, not approval to change copy.
All words in production wording tables remain byte-for-byte unchanged in this slice.

## Scope and method

Includes warning/error/status text from §0, §1, §2, §4, §5.6 and §6, including S1 Show variables and linked fields.
Excludes §3 Edit/import-export/editor-preview (M5), web-output text (M3), feed/manual/quiet/lost states in §2.8 and
§5.1–5.5 (S2/S4), and §5.7 files (S3). Import text in §3 is excluded even when reused by Playout. Ordinary labels,
healthy state-only text and repeated historical changelog/deviation/question quotations are not separate errors.
Recovery warnings about Designed graphics in §2.9/§6 are included: they are Playout/Health, not Edit-mode text.
Glyphs drawn by components are not part of string comparisons unless present in a wording key.

A row is a separately rendered message/fragment or a specified singular/plural variant. Full paragraphs composed from
several keys have several rows. Dynamic names/times/counts use the spec's examples. Exact punctuation is deliberate.
`tested` means the literal sample is asserted by `web/ui/wording/m6-error-texts.test.ts`; it is **not** a claim of a
native dialog/air test. `mismatched` samples also lock main's actual text so no silent correction can pass review.
`untested` marks a defined key that is **not wired into the live screen as the spec describes**. The guard checks its
key/text, but cannot make it a tested rendered flow. `missing` has no matching key and is explicitly unprotected.

Behavioral tests: `settings/m6-ports.mount.test.ts` (API/RossTalk fields and repair actions),
`health/m6-diagnostics.mount.test.ts` (clipboard success and both failure paths), existing `wording/s1-fixes.test.ts`,
`playout/variables/S1.mount.test.ts`, `health/recovery.test.ts`, `playout/strip/recovery.test.ts`,
`settings/Settings.mount.test.ts`, `shell/banners/Banners.mount.test.ts` and `health.test.ts`.
Engine wording is rendered verbatim by OutcomeBar/Banners/Health; Rust locators name the exact literal in the producer.
The guard protects those literals too; it does not execute Rust from a web test.

The table is the human view of the **checked JSON corpus** below. The web test requires one table row per JSON ID,
correct counts, valid files/exports, and exact actual text. Do not regenerate actual text from live code to bless drift.

Rows total / tested / untested / mismatched / missing: **162 / 143 / 4 / 9 / 6**.

| ID | UI.md | Required sample | Wording key / producer | Renderer | Assertion | Status |
|---|---|---|---|---|---|---|
| E001 | §1.1 | Interlaced formats are not supported | wording/setup.ts#setup.FORMAT_INTERLACED | web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E002 | §1.1 | needs a strong GPU | wording/setup.ts#setup.FORMAT_GPU_TAG | web/ui/setup/formats.ts | m6-error-texts.test.ts | tested |
| E003 | §1.2 | Up to 4 channels | wording/setup.ts#setup.UP_TO_FOUR | web/ui/settings/validate.ts; web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E004 | §1.3 | ▲ Waits for the NDI Runtime · settings below are kept | wording/setup.ts#setup.WAITS_FOR_RUNTIME | web/ui/setup/OutputsCard.svelte | m6-error-texts.test.ts | tested |
| E005 | §1.3 | Choose Shaped only if your receiver expects premultiplied NDI. | wording/setup.ts#setup.FILL_SHAPED_HINT | web/ui/setup/OutputsCard.svelte | m6-error-texts.test.ts | tested |
| E006 | §1.3 | Confirm on your switcher: if the graphic's edges look dark or haloed, pick Unshaped. | wording/setup.ts#setup.FILL_CONFIRM_SWITCHER | web/ui/setup/OutputsCard.svelte | m6-error-texts.test.ts | tested |
| E007 | §1.3 | Turn on at least one output for Main | wording/setup.ts#setup.NO_OUTPUT | web/ui/setup/wizard.ts | m6-error-texts.test.ts | tested |
| E008 | §1.5 | Another channel already uses this name. | wording/setup.ts#setup.SOURCE_NAME_TAKEN | web/ui/settings/validate.ts | m6-error-texts.test.ts | tested |
| E009 | §1.5 | The NDI® Runtime isn't installed, so your channels have no output yet. Graphics still play in noPlayout; nothing leaves this computer until it's installed. noPlayout doesn't include it. | health.ts#RUNTIME_MISSING_TEXT | web/ui/HealthPanel.svelte; web/ui/setup/RuntimeBox.svelte | m6-error-texts.test.ts | tested |
| E010 | §1.5 actions | Get NDI Runtime from ndi.video ↗ | health.ts#GET_RUNTIME_BUTTON | web/ui/HealthPanel.svelte; web/ui/setup/RuntimeBox.svelte | m6-error-texts.test.ts | tested |
| E011 | §1.5 actions | Check again | health.ts#CHECK_AGAIN_BUTTON | web/ui/HealthPanel.svelte; web/ui/setup/RuntimeBox.svelte | m6-error-texts.test.ts | tested |
| E012 | §1.4 | Nothing to test until the NDI Runtime is installed. | wording/setup.ts#setup.TEST_NOTHING_TITLE | web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E013 | §1.4 | The pattern below is drawn by noPlayout, so you can see the graphics engine works. It reaches your switcher once the runtime is installed. | wording/setup.ts#setup.TEST_NOTHING_HELP | web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E014 | §1.4 | Finish is always available. Channels start sending when Check again finds the runtime, or at the next start. | wording/setup.ts#setup.TEST_FOOTER_NO_RUNTIME | web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E015 | §1.5 | NDI® Runtime found. Main and Video Board will send when you finish. | wording/setup.ts#setup.RUNTIME_FOUND_WIZARD | web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E016 | §1.5 fallback | NDI® Runtime found. Main and Video Board will send after noPlayout restarts. [ Restart now ] | - | missing | missing | missing |
| E017 | §2.5 | NDI Runtime not installed | wording/shell.ts#shell.LIGHT_RUNTIME_MISSING | web/ui/shell/TopBar.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E018 | §2.2 | Connecting to Main's renderer… | health.ts#monitorConnecting | web/ui/playout/monitors/ProgramMonitor.svelte; web/ui/setup/TestThumbnail.svelte | m6-error-texts.test.ts | tested |
| E019 | §2.2 | No picture from Main's renderer | health.ts#monitorNoPicture | web/ui/playout/monitors/ProgramMonitor.svelte; web/ui/setup/TestThumbnail.svelte | m6-error-texts.test.ts | tested |
| E020 | §2.2 | This is the monitor only. Health shows whether Main's outputs are sending. | health.ts#monitorNoPictureNote | web/ui/playout/monitors/ProgramMonitor.svelte; web/ui/setup/TestThumbnail.svelte | m6-error-texts.test.ts | tested |
| E021 | §2.5 | This graphic is no longer in the library. | wording/data.ts#data.MISSING | web/ui/playout/data/DataPanel.svelte | m6-error-texts.test.ts | tested |
| E022 | §2.5 | Find in library | wording/data.ts#data.MISSING_FIND | web/ui/playout/data/DataPanel.svelte | m6-error-texts.test.ts | tested |
| E023 | §2.2/§2.5 | ❄ Updates frozen | wording/data.ts#data.FROZEN_CHIP | web/ui/playout/data/DataPanel.svelte | m6-error-texts.test.ts | tested |
| E024 | §2.5 | 2 changes not sent | wording/data.ts#data.PENDING | web/ui/playout/Playout.svelte; web/ui/playout/data/data.ts | m6-error-texts.test.ts | tested |
| E025 | §2.5 singular | 1 change not sent | wording/data.ts#data.PENDING | web/ui/playout/Playout.svelte; web/ui/playout/data/data.ts | m6-error-texts.test.ts | tested |
| E026 | §2.2/§0.6 | Hotkeys paused while typing | wording/playout.ts#playout.HOTKEYS_PAUSED | web/ui/playout/transport/Transport.svelte | m6-error-texts.test.ts | tested |
| E027 | §2.6 | Some settings couldn't be used, so noPlayout loaded your last good settings (saved 26 Nov 14:02). Rejected: Video Board → NDI source name was empty. | wording/shell.ts#shell.BANNER_REJECTED | web/ui/shell/banners/banners.ts | m6-error-texts.test.ts | tested |
| E028 | §2.6 | Settings updated for noPlayout 1.1. A backup of the old file was kept. | wording/shell.ts#shell.TOAST_MIGRATED | web/ui/shell/banners/Banners.svelte | m6-error-texts.test.ts | tested |
| E029 | §2.7 opening sentence | Press Enter to cue 12 first | wording/takeid.ts#takeid.SPACE_IGNORED | web/ui/playout/transport/takeid-entry.ts | m6-error-texts.test.ts | mismatched |
| E030 | §2.7 key table | Space ignored: Enter first | wording/takeid.ts#takeid.SPACE_IGNORED | web/ui/playout/transport/takeid-entry.ts | m6-error-texts.test.ts | tested |
| E031 | §2.7 unknown (composed line 1) | No item 47 | wording/takeid.ts#takeid.UNKNOWN | web/ui/playout/transport/takeid-entry.ts | m6-error-texts.test.ts | tested |
| E032 | §2.7 unknown (line 2) | Nothing was cued | wording/takeid.ts#takeid.UNKNOWN_NAME | web/ui/playout/transport/takeid-entry.ts | m6-error-texts.test.ts | tested |
| E033 | §2.7 unknown (line 3) | Esc clears | wording/takeid.ts#takeid.UNKNOWN_HINT | web/ui/playout/transport/takeid-entry.ts | m6-error-texts.test.ts | tested |
| E034 | §2.7 duplicate actions | Use 16 (next free) | wording/playout.ts#playout.USE_NEXT_FREE | web/ui/playout/rundown/RundownRow.svelte | m6-error-texts.test.ts | tested |
| E035 | §2.7 duplicate actions | Swap with Scorebug | wording/playout.ts#playout.SWAP_WITH | web/ui/playout/rundown/RundownRow.svelte | m6-error-texts.test.ts | tested |
| E036 | §2.7 paste/import | 3 pasted items got new Take IDs: 2 → 16, 3 → 17, 10 → 18 | - | missing | missing | missing |
| E037 | §2.7 renumber | Stream Deck buttons that call these numbers will call the new items. | wording/playout.ts#playout.RENUMBER_WARNING | web/ui/playout/rundown/RenumberDialog.svelte | m6-error-texts.test.ts | tested |
| E038 | §2.7 missing hotkey target | no item 47 in this show | wording/settings.ts#settings.NO_ITEM | web/ui/settings/Hotkeys.svelte | m6-error-texts.test.ts | tested |
| E039 | §2.9 standby | Standby ready · Scorebug clock not exact | wording/recovery.ts#recovery.STANDBY_READY_INEXACT_ONE | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E040 | §2.9 standby | Standby ready · Scorebug timed message not exact | wording/recovery.ts#recovery.STANDBY_READY_INEXACT_ONE | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E041 | §2.9 standby | Standby ready · 2 not exact | wording/recovery.ts#recovery.STANDBY_READY_INEXACT_MANY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E042 | §2.9 standby | Standby rebuilding… | wording/recovery.ts#recovery.STANDBY_REBUILDING | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E043 | §2.9 standby | Standby not ready · restarting it | wording/recovery.ts#recovery.STANDBY_NOT_READY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E044 | §2.9 optional off | Standby off | wording/recovery.ts#recovery.STANDBY_OFF | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E045 | §2.9 inexact hover title | ▲ Standby ready, but Scorebug's clock isn't exact in it | wording/recovery.ts#recovery.STANDBY_HOVER_INEXACT_TITLE | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E046 | §2.9 inexact hover | If Main's renderer fails again, air comes back within 2 s with the same scores, steps and data. | wording/recovery.ts#recovery.STANDBY_HOVER_INEXACT_LEAD | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E047 | §2.9 inexact hover | Scorebug's own clock may come back up to 8 min 2 s behind. | wording/recovery.ts#recovery.STANDBY_HOVER_CLOCK_LINE | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E048 | §2.9 other timer hover | Scorebug's timed message may differ (it may show again, or be gone). | wording/recovery.ts#recovery.STANDBY_HOVER_TIMER_LINE | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E049 | §2.9 inexact hover | Why: Main switched to this standby at 14:41:00. The new standby was rebuilt from the show's record, and a graphic's own running clock can't be copied. | wording/recovery.ts#recovery.STANDBY_HOVER_WHY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E050 | §2.9 inexact hover | To make it exact: in a break, take Scorebug out and back in (OUT, then TAKE), then set the clock. | wording/recovery.ts#recovery.STANDBY_HOVER_FIX | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E051 | §2.9 editor reassurance | Clocks built in noPlayout's editor are always exact. | wording/recovery.ts#recovery.STANDBY_HOVER_EDITOR | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E052 | §2.9 rebuilding hover | Main switched to its standby at 14:52:30 and is building a new one. If air fails before it's ready, noPlayout rebuilds air from scratch; the output holds its last frame meanwhile. | wording/recovery.ts#recovery.STANDBY_HOVER_REBUILDING | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E053 | §2.9 not beating hover | Main's spare renderer stopped responding, so noPlayout is restarting it. | wording/recovery.ts#recovery.STANDBY_HOVER_NOT_READY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E054 | §2.9 diverged hover | Main's spare renderer drew something different from air (Ticker), so noPlayout is rebuilding it. | wording/recovery.ts#recovery.STANDBY_HOVER_NOT_READY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | mismatched |
| E055 | §2.9 optional off hover | Main has no spare renderer (Settings → Outputs → Advanced). A renderer failure rebuilds air from scratch, usually 1–3 s. | wording/recovery.ts#recovery.STANDBY_HOVER_OFF | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E056 | §2.9 failover | Main switched to its standby at 14:52:30 (0.2 s). | wording/recovery.ts#recovery.FAILOVER_TOAST | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E057 | §2.9 failover exposed | Scores, steps and data are exact. | wording/recovery.ts#recovery.FAILOVER_EXACT | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E058 | §2.9 failover exact | Everything is as it was. | wording/recovery.ts#recovery.FAILOVER_ALL_EXACT | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E059 | §2.9 failover clock | ▲ Scorebug clock may be up to 8 min 2 s behind: set it now. | wording/recovery.ts#recovery.FAILOVER_CLOCK_LINE | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E060 | §2.9 failover other | ▲ Ticker may show a different item. | wording/recovery.ts#recovery.FAILOVER_TIMER_LINE | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E061 | §2.9 failover tail | Details stay on the On-air strip · Health has the log | wording/recovery.ts#recovery.FAILOVER_TAIL | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E062 | §2.9 preview | ⟳ Preview restarting… | wording/recovery.ts#recovery.PREVIEW_RESTARTING | web/ui/playout/monitors/PreviewMonitor.svelte | m6-error-texts.test.ts | tested |
| E063 | §2.9 preview | Usually a few seconds. Air is not affected; TAKE still works. | wording/recovery.ts#recovery.PREVIEW_RESTARTING_NOTE | web/ui/playout/monitors/PreviewMonitor.svelte | m6-error-texts.test.ts | tested |
| E064 | §2.5 cold restore | Renderer restarted, restoring graphics… | wording/recovery.ts#recovery.COLD_RESTORE | web/ui/playout/monitors/ProgramMonitor.svelte | m6-error-texts.test.ts | tested |
| E065 | §2.5 cold recovered | Main recovered at 14:31:02. Graphics are back on their last step. | wording/recovery.ts#recovery.RECOVERED_TOAST | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E066 | §2.9 clock tag | ▲ clock may be up to 8 min 2 s behind | wording/recovery.ts#recovery.NOTE_CLOCK | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E067 | §2.9 clock title | ▲ Scorebug clock may be up to 8 min 2 s behind | wording/recovery.ts#recovery.NOTE_TITLE_CLOCK | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E068 | §2.9 clock body | Main switched to its standby at 14:52:30. | wording/recovery.ts#recovery.NOTE_SWITCHED | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E069 | §2.9 clock body | Scorebug was rebuilt from the show's record; its own clock can't be copied, so it may show up to 8 min 2 s more time left than the real clock. Scores, steps and data are exact. | wording/recovery.ts#recovery.NOTE_CLOCK_BODY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E070 | §2.9 clock action | Now: set the clock to the arena clock. | wording/recovery.ts#recovery.NOTE_CLOCK_NOW | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E071 | §2.9 clock action | In a break: take Scorebug out and back in to clear this note, then set the clock. | wording/recovery.ts#recovery.NOTE_CLOCK_BREAK | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E072 | §2.9 clock persistent note | Setting the clock fixes what's on air, but this note stays until Scorebug is taken again: noPlayout can't read the graphic's own clock to check it. | wording/recovery.ts#recovery.NOTE_CLOCK_BOX | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E073 | §2.9 other tag | ▲ timed message may differ | wording/recovery.ts#recovery.NOTE_TIMER | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E074 | §2.9 ticker tag | ▲ item may differ | wording/recovery.ts#recovery.NOTE_TIMER | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E075 | §2.9 other body | Its timed message may show again or be gone until it's taken again. | wording/recovery.ts#recovery.NOTE_TIMER_BODY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | mismatched |
| E076 | §2.9 undeclared tag | ▲ may differ (own timing) | wording/recovery.ts#recovery.NOTE_UNDECLARED | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E077 | §2.9 undeclared body | noPlayout doesn't know what this graphic times by itself. It was rebuilt 6 min 10 s after it was taken. | wording/recovery.ts#recovery.NOTE_UNDECLARED_BODY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E078 | §2.9 quarantine tag | ▲ "Show message" froze this graphic and was skipped | wording/recovery.ts#recovery.NOTE_QUARANTINED | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E079 | §2.9 quarantine body | Both copies froze while running Show message, so noPlayout brought Scorebug back without it. Check the graphic before using that action again. | wording/recovery.ts#recovery.NOTE_QUARANTINED_BODY | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E080 | §2.9 strip NDI restart | ▲ NDI output restarted at 14:58:12: a sender stopped responding. Receivers reconnect on their own. | wording/recovery.ts#recovery.NDI_RESTARTED | web/ui/playout/strip/recovery.ts | m6-error-texts.test.ts | tested |
| E081 | §2.9 Program overlay | Main's renderer can't draw. The output is holding its last frame; noPlayout keeps trying. | wording/recovery.ts#recovery.CANT_DRAW | web/ui/playout/monitors/ProgramMonitor.svelte | m6-error-texts.test.ts | tested |
| E082 | §2.9 top bar | renderer can't draw | wording/recovery.ts#recovery.CANT_DRAW_LIGHT | defined but no live consumer found | m6-error-texts.test.ts | untested |
| E083 | §4.1 row 1 | Couldn't apply. Nothing changed: your previous settings are still running. Failed at: Video Board, starting the NDI sender. Reason: the name is in use on the network. | rust:crates/noplayout-core/src/settings/store.rs#Couldn't apply. Nothing changed: your previous settings are still running. Failed at: {label}. Reason: {} | web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E084 | §4.1 row 2 | Settings couldn't be saved, so nothing changed. Check free disk space and that the settings folder can be written. | rust:crates/noplayout-core/src/settings/store.rs#Settings couldn't be saved, so nothing changed. Check free disk space and that the settings folder can be written. | web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E085 | §4.1 row 3 | The new settings worked but couldn't be saved, so noPlayout undid them. Your previous settings are running. | rust:crates/noplayout-core/src/settings/store.rs#The new settings worked but couldn't be saved, so noPlayout undid them. Your previous settings are running. | web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E086 | §4.1 row 4 | Settings applied. The disk didn't confirm the save: after a power cut the previous settings may come back. noPlayout keeps retrying. | rust:crates/noplayout-core/src/settings/store.rs#Settings applied. The disk didn't confirm the save: after a power cut the previous settings may come back. noPlayout keeps retrying. | web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E087 | §4.1 row 5 | Settings applied. The backup copy (last good settings) couldn't be updated; noPlayout tries again next time. | rust:crates/noplayout-core/src/settings/store.rs#Settings applied. The backup copy (last good settings) couldn't be updated; noPlayout tries again next time. | web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E088 | §4.1 row 6 | These settings were changed somewhere else while you edited (another window or remote control). | rust:crates/noplayout-core/src/settings/store.rs#These settings were changed somewhere else while you edited (another window or remote control). | web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E089 | §4.1 row 6 action | Reload and keep my 2 changes | wording/settings.ts#settings.OUTCOME_RELOAD_KEEP | web/ui/settings/OutcomeBar.svelte; web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E090 | §4.1 row 6 action | Discard mine | wording/settings.ts#settings.OUTCOME_DISCARD_MINE | web/ui/settings/OutcomeBar.svelte; web/ui/setup/Setup.svelte | m6-error-texts.test.ts | tested |
| E091 | §4.1 row 7 | These settings were written by a newer noPlayout. This version won't change them; it's running your last good settings (26 Nov 14:02). Changes you make aren't saved until you choose to replace them. | wording/shell.ts#shell.BANNER_NEWER | web/ui/shell/banners/banners.ts | m6-error-texts.test.ts | tested |
| E092 | §4.1 row 7 confirm | Replace settings written by a newer noPlayout? | wording/shell.ts#shell.NEWER_CONFIRM_TITLE | web/ui/shell/banners/Banners.svelte | m6-error-texts.test.ts | tested |
| E093 | §4.1 row 7 confirm | A copy is kept in Backups. | wording/shell.ts#shell.NEWER_CONFIRM_BODY | web/ui/shell/banners/Banners.svelte | m6-error-texts.test.ts | tested |
| E094 | §4.1 row 8 title | Settings not fully applied. | wording/shell.ts#shell.BANNER_DEGRADED_TITLE | web/ui/shell/banners/banners.ts | m6-error-texts.test.ts | tested |
| E095 | §4.1 row 8 saved | Your saved settings didn't change. | wording/shell.ts#shell.BANNER_DEGRADED_SAVED | web/ui/shell/banners/banners.ts | m6-error-texts.test.ts | tested |
| E096 | §4.1 row 8 light | Settings not fully applied | wording/shell.ts#shell.LIGHT_DEGRADED | web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E097 | §4.1 row 8 resource summary | Running now: Main as saved · Video Board with no NDI output · Remote control as saved | wording/settings.ts#settings.RUNNING_NOW | web/ui/settings/draft.ts | m6-error-texts.test.ts | tested |
| E098 | §4.1 row 8 detailed reason | Changing Video Board's NDI mode failed, and noPlayout couldn't put the old setting back: the source name NOPLAYOUT Video Board is in use on the network. Main is running normally. Video Board is running with no NDI output. | - | missing | missing | missing |
| E099 | §4 restart | Main has 2 graphics on air. Applying restarts Main's renderer: its outputs go blank briefly, then the graphics come back on their current step. | wording/settings.ts#settings.RESTART_BODY | web/ui/settings/draft.ts | m6-error-texts.test.ts | tested |
| E100 | §4 restart | Video Board is not affected. | wording/settings.ts#settings.NOT_AFFECTED | web/ui/settings/draft.ts | m6-error-texts.test.ts | tested |
| E101 | §4 error bar | Fix 1 error to apply | wording/settings.ts#settings.FIX_ERRORS | web/ui/settings/ApplyBar.svelte | m6-error-texts.test.ts | tested |
| E102 | §4 hotkey conflict | → is already NEXT STEP | wording/settings.ts#settings.CONFLICT | web/ui/settings/validate.ts | m6-error-texts.test.ts | tested |
| E103 | §0.6 OS grab | Pressed a key and nothing showed? The system kept it. | wording/settings.ts#settings.TEST_BOX_NOTE | web/ui/settings/Hotkeys.svelte | m6-error-texts.test.ts | tested |
| E104 | §4 API port conflict | Port 8686 is already used by another program. | rust:crates/noplayout-core/src/http/rebind.rs#Port {} is already used by another program. | web/ui/settings/Remote.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E105 | §4 port action | Use 8687 | wording/settings.ts#settings.PORT_IN_USE_USE | web/ui/settings/Remote.svelte | m6-error-texts.test.ts | tested |
| E106 | §4 port action | Choose another | wording/settings.ts#settings.PORT_IN_USE_CHOOSE | web/ui/settings/Remote.svelte | m6-error-texts.test.ts | tested |
| E107 | §4 RossTalk counterpart (card scope) | Port 7788 is already used by another program. | rust:crates/noplayout-core/src/rosstalk/listener.rs#Port {n} is in use by another program. | web/ui/settings/Remote.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | mismatched |
| E108 | §1.4 NDI port example | Error: port in use … | health.ts#senderStatus | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts | m6-error-texts.test.ts | mismatched |
| E109 | §2.11 lowest hover | Away score is at its lowest (0) | wording/variables.ts#variablesW.LOWEST | web/ui/playout/variables/VariableRow.svelte | m6-error-texts.test.ts | tested |
| E110 | §2.11 out of range | Highest is 999 | wording/variables.ts#variablesW.HIGH_ERROR | web/ui/playout/variables/VariableRow.svelte | m6-error-texts.test.ts | tested |
| E111 | §2.12 incompatible | A clock can't feed a Yes/No field | wording/variables.ts#variablesW.INCOMPATIBLE | web/ui/lib/variable-format.ts | m6-error-texts.test.ts | mismatched |
| E112 | §2.12 linked clock warning | noPlayout sends it as the clock changes. If the graphic has its own clock switch (Scorebug: Clock running), leave it off. | wording/variables.ts#variablesW.CLOCK_NOTE | web/ui/playout/data/link/LinkPicker.svelte | m6-error-texts.test.ts | tested |
| E113 | §2.12 editing a shared variable | Changes Home score everywhere: 3 fields use it | wording/variables.ts#variablesW.CHANGES | web/ui/playout/data/link/LinkedField.svelte | m6-error-texts.test.ts | tested |
| E114 | §2.12 deleted variable notice | Was linked to Home score (deleted at 14:52). Now typed. | wording/variables.ts#variablesW.DELETED_NOTICE | web/ui/playout/data/link/notices.svelte.ts | m6-error-texts.test.ts | tested |
| E115 | §2.12 B3 deletion toast | Home score deleted. 3 fields are now typed: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home. | wording/datasources.ts#datasourcesW.DELETED_FIELDS | web/ui/datasources/DataSources.svelte; web/ui/playout/data/link/notices.svelte.ts | m6-error-texts.test.ts | tested |
| E116 | §2.12 B3 singular | Home score deleted. 10 Scorebug · Home score is now typed. | wording/datasources.ts#datasourcesW.DELETED_FIELDS | web/ui/datasources/DataSources.svelte; web/ui/playout/data/link/notices.svelte.ts | m6-error-texts.test.ts | tested |
| E117 | §2.13 actions conflict title | Scorebug has its own actions. | wording/variables.ts#variablesW.OWN_ACTIONS | web/ui/playout/data/link/HiddenActions.svelte | m6-error-texts.test.ts | tested |
| E118 | §2.13 actions conflict body | They change only the copy on air, so a linked field puts its value back at the next update. Hide the ones your variables now do? | wording/variables.ts#variablesW.OWN_HELP | web/ui/playout/data/link/HiddenActions.svelte | m6-error-texts.test.ts | tested |
| E119 | §5.6 name conflict | Show variables already has Home score. | wording/variables.ts#variablesW.NAME_USED | web/ui/lib/variable-errors.ts | m6-error-texts.test.ts | tested |
| E120 | §5.6 B1 type locked | Fields are linked to this variable, so its type can't change. Make a new variable instead. | wording/datasources.ts#datasourcesW.TYPE_LOCKED | web/ui/datasources/VariableDialog.svelte | m6-error-texts.test.ts | tested |
| E121 | §5.6 B2 delete title | Delete Home score? | wording/datasources.ts#datasourcesW.DELETE_TITLE | web/ui/datasources/DataSources.svelte | m6-error-texts.test.ts | tested |
| E122 | §5.6 B2 delete plural | 3 fields are linked to it. They become typed fields and keep 44: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home. Companion buttons that change Home score will stop working. | wording/datasources.ts#datasourcesW.DELETE_BODY | web/ui/datasources/DataSources.svelte | m6-error-texts.test.ts | tested |
| E123 | §5.6 B2 delete singular | 1 field is linked to it. It becomes a typed field and keeps 44: 10 Scorebug · Home score. Companion buttons that change Home score will stop working. | wording/datasources.ts#datasourcesW.DELETE_BODY | web/ui/datasources/DataSources.svelte | m6-error-texts.test.ts | tested |
| E124 | §5.6 B2 delete none | Nothing is linked to it. Companion buttons that change Home score will stop working. | wording/datasources.ts#datasourcesW.DELETE_BODY | web/ui/datasources/DataSources.svelte | m6-error-texts.test.ts | tested |
| E125 | §5.6 new game | Every show variable goes back to its start value and clocks stop: | wording/datasources.ts#datasourcesW.RESET_BODY | web/ui/datasources/DataSources.svelte | m6-error-texts.test.ts | tested |
| E126 | §5.6 new game on air | Linked fields follow at once, including 10 Scorebug on air. | wording/datasources.ts#datasourcesW.RESET_FOLLOW | web/ui/datasources/DataSources.svelte | m6-error-texts.test.ts | tested |
| E127 | §6 error summary | 1 output has an error | health.ts#channelSummary->text | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E128 | §6 error summary | 2 outputs have an error | health.ts#channelSummary->text | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E129 | §6 late summary | 1 output sending late frames | health.ts#channelSummary->text | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E130 | §6 waiting summary | 1 output waiting for a receiver | health.ts#channelSummary->text | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E131 | §6 waiting summary | 2 outputs waiting for receivers | health.ts#channelSummary->text | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E132 | §6 starting summary | Outputs starting… | health.ts#channelSummary->text | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E133 | §6 no outputs | No outputs turned on | health.ts#channelSummary->text | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E134 | §1.4/§6 waiting cell | Waiting for a receiver | health.ts#senderStatus | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E135 | §6 late cell | Sending · late frames | health.ts#senderStatus | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E136 | §1.4/§6 error cell | Not sending: NDI Runtime not installed | health.ts#senderStatus | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E137 | §6 starting cell | Starting… | health.ts#senderStatus | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts | m6-error-texts.test.ts | tested |
| E138 | §6 off cell | Off | wording/health.ts#health.OFF | web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E139 | §6 late hover | (limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link. | health.ts#LATE_FRAMES_HOVER_TAIL | web/ui/health.ts; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E140 | §6 runtime found | NDI® Runtime found. Outputs are starting. | health.ts#RUNTIME_FOUND_TEXT | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte | m6-error-texts.test.ts | tested |
| E141 | §6 restart-needed fallback | NDI® Runtime found. Outputs start after noPlayout restarts. [ Restart now ] | - | missing | missing | missing |
| E142 | §6 copy rebuilt clock | Rebuilt 14:52:30 · clock up to 8 min 2 s behind | wording/health.ts#health.COPY_REBUILT_CLOCK | web/ui/health/recovery.ts | m6-error-texts.test.ts | tested |
| E143 | §6 copy rebuilt other | Rebuilt · item may differ | wording/health.ts#health.COPY_REBUILT_TIMER | web/ui/health/recovery.ts | m6-error-texts.test.ts | mismatched |
| E144 | §6 recovery fix | Fix: take the graphic out and back in during a break. | wording/health.ts#health.FIX_LINE | web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |
| E145 | §6 estimated restore cell | 1,284 actions · ≈ 0.4 s | wording/health.ts#health.RESTORE_CELL | web/ui/health/recovery.ts | m6-error-texts.test.ts | untested |
| E146 | §6 slow journal note | ▲ Restoring Ticker after a crash would take about 9 s (52,310 actions kept). Nothing is dropped; re-taking Ticker in a break resets this. | wording/health.ts#health.JOURNAL_NOTE | web/ui/health/recovery.ts | m6-error-texts.test.ts | untested |
| E147 | §6 discarded checkpoint | ▲ Game clock · Designed: 1 checkpoint discarded at 14:20:11 and restored from its start instead; air not affected. This is a bug in the graphic or in noPlayout: please send Copy diagnostics. | wording/health.ts#health.CHECKPOINT_DISCARDED | web/ui/health/recovery.ts | m6-error-texts.test.ts | tested |
| E148 | §6 overdue checkpoint | ▲ Game clock · Designed: no checkpoint for 45 s (it's busy); restore would replay more. | wording/health.ts#health.CHECKPOINT_OVERDUE | web/ui/health/recovery.ts | m6-error-texts.test.ts | tested |
| E149 | §6 nondeterministic graphic | ▲ Ticker drew differently in two copies twice; it's treated as 'may differ' after a failover. | - | missing | missing | missing |
| E150 | §6 standby event | Main standby ready, not exact: Scorebug clock (8 min 2 s), Ticker item | wording/health.ts#health.EVENT_STANDBY_INEXACT | web/ui/health/events.ts | m6-error-texts.test.ts | tested |
| E151 | §6 failover event | Main switched to standby in 0.2 s: renderer stopped responding | wording/health.ts#health.EVENT_FAILOVER | web/ui/health/events.ts | m6-error-texts.test.ts | tested |
| E152 | §6 NDI event | NDI output restarted: a sender stopped responding | wording/health.ts#health.EVENT_OUTPUT_RESTARTED | web/ui/health/events.ts | m6-error-texts.test.ts | tested |
| E153 | §6 cant-draw event | Renderer can't draw (3 tries) | wording/health.ts#health.EVENT_CANT_DRAW | web/ui/health/events.ts | m6-error-texts.test.ts | mismatched |
| E154 | §6 unknown Take ID event | Remote: Take ID 47 not found (nothing taken) | wording/health.ts#health.EVENT_UNKNOWN_TAKE_ID | web/ui/health/events.ts | m6-error-texts.test.ts | tested |
| E155 | §6 runtime event | NDI Runtime found (Check again); outputs starting | wording/health.ts#health.EVENT_RUNTIME_FOUND | web/ui/health/events.ts | m6-error-texts.test.ts | tested |
| E156 | §6 remote clock action event | Set clock on 10 Scorebug (game 7:43). Air set; note stays until re-take | - | missing | missing | missing |
| E157 | §6 renderer restarted event | Main renderer restarted (no heartbeat for 2 s); graphics restored | wording/health.ts#health.EVENT_RENDERER_RESTARTED | web/ui/health/events.ts | m6-error-texts.test.ts | mismatched |
| E158 | §2.7 duplicate Take ID | 10 is already Scorebug. | rust:crates/noplayout-core/src/show/model.rs#{number} is already {holder_name}. | web/ui/playout/rundown/InlineEdit.svelte; web/ui/playout/rundown/Rundown.svelte | m6-error-texts.test.ts | tested |
| E159 | §2.10 remote missing item | No item 47 in this show | rust:crates/noplayout-core/src/playout/error.rs#No item {n} in this show | web/ui/settings/Remote.svelte; web/ui/playout/actions.ts | m6-error-texts.test.ts | tested |
| E160 | §2.10 remote off-air item | 10 Scorebug isn't on air | rust:crates/noplayout-core/src/playout/error.rs#{item} isn't on air | web/ui/settings/Remote.svelte; web/ui/playout/actions.ts | m6-error-texts.test.ts | tested |
| E161 | §0.2 output reason | Video Board · NDI Runtime not installed | wording/shell.ts#shell.LIGHT_REASON | web/ui/shell/TopBar.svelte | m6-error-texts.test.ts | untested |
| E162 | §6 full late-frame hover | A frame took 300 ms to send at 14:31:02 (limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link. | health.ts#senderHover | web/ui/HealthPanel.svelte; web/ui/health/Health.svelte | m6-error-texts.test.ts | tested |

## For Usopp (no operator wording edited)

- **E016 (§1.5 fallback, missing):** Conditional fallback only if runtime cannot be loaded live; not a new unconditional requirement.
- **E029 (§2.7 opening sentence, mismatched):** UI.md itself conflicts: the detailed key table later prescribes Space ignored: Enter first. Preserve main; Usopp to reconcile. Required: Press Enter to cue 12 first Actual on main: Space ignored: Enter first
- **E036 (§2.7 paste/import, missing):** No matching paste/import reassignment toast on audited main; not an authorization to invent it.
- **E044 (§2.9 optional off, tested):** D-033: no operator off switch at first air; text exists as a status fallback, not a promised control.
- **E054 (§2.9 diverged hover, mismatched):** The same generic stopped-responding hover is used; the divergence-specific sentence is not rendered. Required: Main's spare renderer drew something different from air (Ticker), so noPlayout is rebuilding it. Actual on main: Main's spare renderer stopped responding, so noPlayout is restarting it.
- **E055 (§2.9 optional off hover, tested):** Conditional only; D-033 omits the switch.
- **E075 (§2.9 other body, mismatched):** UI.md supplies a shorter continuation; main adds a preface and exact-data sentence. No copy edits here. Required: Its timed message may show again or be gone until it's taken again. Actual on main: Scorebug was rebuilt from the show's record; its timed message can't be copied. Its timed message may show again or be gone until it's taken again. Scores, steps and data are exact.
- **E082 (§2.9 top bar, untested):** Defined key has no live consumer on main. Program overlay is wired; the requested cant-draw top-bar reason is not proved by this unused constant.
- **E097 (§4.1 row 8 resource summary, tested):** Sample checks formatter only; the actual resource descriptions still come from the engine.
- **E098 (§4.1 row 8 detailed reason, missing):** No exact contextual engine paragraph found; UI composes actual failed/undo messages instead. Needs Usopp/engineering disposition, not a fabricated NDI clash.
- **E103 (§0.6 OS grab, tested):** UI.md prescribes a warning/Test box but no exact sentence; this existing auxiliary is included for context.
- **E107 (§4 RossTalk counterpart (card scope), mismatched):** Existing RossTalk literal differs from the API-port sentence; unchanged for Usopp. Required: Port 7788 is already used by another program. Actual on main: Port 7788 is in use by another program.
- **E108 (§1.4 NDI port example, mismatched):** Illustrative error-detail sample, not a fabricated NDI bind: main uses the later §6 Not sending prefix rather than this §1.4 Error prefix. No NDI port-picker flow is designed. Required: Error: port in use … Actual on main: Not sending: port in use …
- **E111 (§2.12 incompatible, mismatched):** Trailing full stop differs from the example in UI.md; preserve it for Usopp. Required: A clock can't feed a Yes/No field Actual on main: A clock can't feed a Yes/No field.
- **E141 (§6 restart-needed fallback, missing):** Conditional branch only; no restart-needed flag/renderer in audited main.
- **E143 (§6 copy rebuilt other, mismatched):** Main includes the rebuild time while the example omits it; no rewording. Required: Rebuilt · item may differ Actual on main: Rebuilt 14:52:30 · item may differ
- **E145 (§6 estimated restore cell, untested):** UNTESTED live rendering: key exists, but Health renders RESTORE_ACTIONS because no calibrated estimate exists on the wire.
- **E146 (§6 slow journal note, untested):** UNTESTED live rendering: key exists, but Health passes allowEstimate=false and renders JOURNAL_COUNT_NOTE.
- **E149 (§6 nondeterministic graphic, missing):** No exact wording key/renderer found. Engine fidelity may still degrade; this sentence is missing.
- **E153 (§6 cant-draw event, mismatched):** Example and main differ in channel prefix/case. Required: Renderer can't draw (3 tries) Actual on main: Main: renderer can't draw (3 tries)
- **E156 (§6 remote clock action event, missing):** Current RemoteStats stores request/action text, not this contextual explanatory sentence.
- **E157 (§6 renderer restarted event, mismatched):** Generic event omits the reason; no new 2 s assertion or fabricated reason is added. Required: Main renderer restarted (no heartbeat for 2 s); graphics restored Actual on main: Main renderer restarted; graphics restored
- **E161 (§0.2 output reason, untested):** TopBar renders name · reason inline rather than consuming this formatter. The unused key is protected, but not claimed as a tested key-to-screen path.

Additional non-copy audit findings:
- PLAN §2.11 asks for GPU from CEF. The current Hello/Health schema carries CEF/Chromium but no GPU identity. The UI
  diagnostics helper promises GPU; this is an engine/schema gap, not permission to invent a version field or reword it.
- The API port has the exact UI.md sentence. RossTalk has the older `is in use` sentence and `Not listening:` wrapper;
  this slice exposes the existing line and reuses approved Use/Choose controls, without changing those words.
- RossTalk suggestions are advisory `port+1` in the existing UI, not an engine-confirmed free TCP+UDP pair. At 65535 the
  existing formatter offers 65535. No suggestion span/retry/attempt change is made. Usopp/engineering should specify the
  unavailable/no-next-port case before changing that behavior. A startup fallback can leave RossTalk off; port repair
  does not silently enable it: the operator still uses its existing enable switch before Apply.
- UI.md §1.4's NDI `Error: port in use …` is an illustrative row, not a documented NDI port-picker flow. NDI names and
  transport errors are surfaced by the sender; no second API-style bind control is invented.
- Rust app/output/renderer code does not install independent rotating appenders; their stderr follows the launcher.
  CEF is configured at WARNING with default `log_file`. The pinned CEF binding documents an implicit macOS
  `~/Library/Logs/[app name]_debug.log` (Windows/Linux: executable-directory `debug.log`). No daily/14-file appender
  is configured for that path; its native creation/retention was not exercised here. Treat this as an open logging
  gap, not a same-retention pass. No retention numbers were changed.

## Checked sample corpus

These samples preserve audit-time main wording, including mismatches. Review both spec and actual when changing a row.

```json
[
  {
    "id": "E001",
    "ref": "§1.1",
    "spec": "Interlaced formats are not supported",
    "key": "wording/setup.ts#setup.FORMAT_INTERLACED",
    "args": [],
    "actual": "Interlaced formats are not supported",
    "renderer": "web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E002",
    "ref": "§1.1",
    "spec": "needs a strong GPU",
    "key": "wording/setup.ts#setup.FORMAT_GPU_TAG",
    "args": [],
    "actual": "needs a strong GPU",
    "renderer": "web/ui/setup/formats.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E003",
    "ref": "§1.2",
    "spec": "Up to 4 channels",
    "key": "wording/setup.ts#setup.UP_TO_FOUR",
    "args": [],
    "actual": "Up to 4 channels",
    "renderer": "web/ui/settings/validate.ts; web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E004",
    "ref": "§1.3",
    "spec": "▲ Waits for the NDI Runtime · settings below are kept",
    "key": "wording/setup.ts#setup.WAITS_FOR_RUNTIME",
    "args": [],
    "actual": "▲ Waits for the NDI Runtime · settings below are kept",
    "renderer": "web/ui/setup/OutputsCard.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E005",
    "ref": "§1.3",
    "spec": "Choose Shaped only if your receiver expects premultiplied NDI.",
    "key": "wording/setup.ts#setup.FILL_SHAPED_HINT",
    "args": [],
    "actual": "Choose Shaped only if your receiver expects premultiplied NDI.",
    "renderer": "web/ui/setup/OutputsCard.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E006",
    "ref": "§1.3",
    "spec": "Confirm on your switcher: if the graphic's edges look dark or haloed, pick Unshaped.",
    "key": "wording/setup.ts#setup.FILL_CONFIRM_SWITCHER",
    "args": [],
    "actual": "Confirm on your switcher: if the graphic's edges look dark or haloed, pick Unshaped.",
    "renderer": "web/ui/setup/OutputsCard.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E007",
    "ref": "§1.3",
    "spec": "Turn on at least one output for Main",
    "key": "wording/setup.ts#setup.NO_OUTPUT",
    "args": [
      "Main"
    ],
    "actual": "Turn on at least one output for Main",
    "renderer": "web/ui/setup/wizard.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E008",
    "ref": "§1.5",
    "spec": "Another channel already uses this name.",
    "key": "wording/setup.ts#setup.SOURCE_NAME_TAKEN",
    "args": [],
    "actual": "Another channel already uses this name.",
    "renderer": "web/ui/settings/validate.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E009",
    "ref": "§1.5",
    "spec": "The NDI® Runtime isn't installed, so your channels have no output yet. Graphics still play in noPlayout; nothing leaves this computer until it's installed. noPlayout doesn't include it.",
    "key": "health.ts#RUNTIME_MISSING_TEXT",
    "args": [],
    "actual": "The NDI® Runtime isn't installed, so your channels have no output yet. Graphics still play in noPlayout; nothing leaves this computer until it's installed. noPlayout doesn't include it.",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/setup/RuntimeBox.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E010",
    "ref": "§1.5 actions",
    "spec": "Get NDI Runtime from ndi.video ↗",
    "key": "health.ts#GET_RUNTIME_BUTTON",
    "args": [],
    "actual": "Get NDI Runtime from ndi.video ↗",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/setup/RuntimeBox.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E011",
    "ref": "§1.5 actions",
    "spec": "Check again",
    "key": "health.ts#CHECK_AGAIN_BUTTON",
    "args": [],
    "actual": "Check again",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/setup/RuntimeBox.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E012",
    "ref": "§1.4",
    "spec": "Nothing to test until the NDI Runtime is installed.",
    "key": "wording/setup.ts#setup.TEST_NOTHING_TITLE",
    "args": [],
    "actual": "Nothing to test until the NDI Runtime is installed.",
    "renderer": "web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E013",
    "ref": "§1.4",
    "spec": "The pattern below is drawn by noPlayout, so you can see the graphics engine works. It reaches your switcher once the runtime is installed.",
    "key": "wording/setup.ts#setup.TEST_NOTHING_HELP",
    "args": [],
    "actual": "The pattern below is drawn by noPlayout, so you can see the graphics engine works. It reaches your switcher once the runtime is installed.",
    "renderer": "web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E014",
    "ref": "§1.4",
    "spec": "Finish is always available. Channels start sending when Check again finds the runtime, or at the next start.",
    "key": "wording/setup.ts#setup.TEST_FOOTER_NO_RUNTIME",
    "args": [],
    "actual": "Finish is always available. Channels start sending when Check again finds the runtime, or at the next start.",
    "renderer": "web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E015",
    "ref": "§1.5",
    "spec": "NDI® Runtime found. Main and Video Board will send when you finish.",
    "key": "wording/setup.ts#setup.RUNTIME_FOUND_WIZARD",
    "args": [
      "Main and Video Board"
    ],
    "actual": "NDI® Runtime found. Main and Video Board will send when you finish.",
    "renderer": "web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E016",
    "ref": "§1.5 fallback",
    "spec": "NDI® Runtime found. Main and Video Board will send after noPlayout restarts. [ Restart now ]",
    "key": "-",
    "args": [],
    "actual": null,
    "renderer": "missing",
    "status": "missing",
    "note": "Conditional fallback only if runtime cannot be loaded live; not a new unconditional requirement."
  },
  {
    "id": "E017",
    "ref": "§2.5",
    "spec": "NDI Runtime not installed",
    "key": "wording/shell.ts#shell.LIGHT_RUNTIME_MISSING",
    "args": [],
    "actual": "NDI Runtime not installed",
    "renderer": "web/ui/shell/TopBar.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E018",
    "ref": "§2.2",
    "spec": "Connecting to Main's renderer…",
    "key": "health.ts#monitorConnecting",
    "args": [
      "Main"
    ],
    "actual": "Connecting to Main's renderer…",
    "renderer": "web/ui/playout/monitors/ProgramMonitor.svelte; web/ui/setup/TestThumbnail.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E019",
    "ref": "§2.2",
    "spec": "No picture from Main's renderer",
    "key": "health.ts#monitorNoPicture",
    "args": [
      "Main"
    ],
    "actual": "No picture from Main's renderer",
    "renderer": "web/ui/playout/monitors/ProgramMonitor.svelte; web/ui/setup/TestThumbnail.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E020",
    "ref": "§2.2",
    "spec": "This is the monitor only. Health shows whether Main's outputs are sending.",
    "key": "health.ts#monitorNoPictureNote",
    "args": [
      "Main"
    ],
    "actual": "This is the monitor only. Health shows whether Main's outputs are sending.",
    "renderer": "web/ui/playout/monitors/ProgramMonitor.svelte; web/ui/setup/TestThumbnail.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E021",
    "ref": "§2.5",
    "spec": "This graphic is no longer in the library.",
    "key": "wording/data.ts#data.MISSING",
    "args": [],
    "actual": "This graphic is no longer in the library.",
    "renderer": "web/ui/playout/data/DataPanel.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E022",
    "ref": "§2.5",
    "spec": "Find in library",
    "key": "wording/data.ts#data.MISSING_FIND",
    "args": [],
    "actual": "Find in library",
    "renderer": "web/ui/playout/data/DataPanel.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E023",
    "ref": "§2.2/§2.5",
    "spec": "❄ Updates frozen",
    "key": "wording/data.ts#data.FROZEN_CHIP",
    "args": [],
    "actual": "❄ Updates frozen",
    "renderer": "web/ui/playout/data/DataPanel.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E024",
    "ref": "§2.5",
    "spec": "2 changes not sent",
    "key": "wording/data.ts#data.PENDING",
    "args": [
      2
    ],
    "actual": "2 changes not sent",
    "renderer": "web/ui/playout/Playout.svelte; web/ui/playout/data/data.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E025",
    "ref": "§2.5 singular",
    "spec": "1 change not sent",
    "key": "wording/data.ts#data.PENDING",
    "args": [
      1
    ],
    "actual": "1 change not sent",
    "renderer": "web/ui/playout/Playout.svelte; web/ui/playout/data/data.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E026",
    "ref": "§2.2/§0.6",
    "spec": "Hotkeys paused while typing",
    "key": "wording/playout.ts#playout.HOTKEYS_PAUSED",
    "args": [],
    "actual": "Hotkeys paused while typing",
    "renderer": "web/ui/playout/transport/Transport.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E027",
    "ref": "§2.6",
    "spec": "Some settings couldn't be used, so noPlayout loaded your last good settings (saved 26 Nov 14:02). Rejected: Video Board → NDI source name was empty.",
    "key": "wording/shell.ts#shell.BANNER_REJECTED",
    "args": [
      "26 Nov 14:02",
      "Video Board → NDI source name was empty"
    ],
    "actual": "Some settings couldn't be used, so noPlayout loaded your last good settings (saved 26 Nov 14:02). Rejected: Video Board → NDI source name was empty.",
    "renderer": "web/ui/shell/banners/banners.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E028",
    "ref": "§2.6",
    "spec": "Settings updated for noPlayout 1.1. A backup of the old file was kept.",
    "key": "wording/shell.ts#shell.TOAST_MIGRATED",
    "args": [
      "1.1"
    ],
    "actual": "Settings updated for noPlayout 1.1. A backup of the old file was kept.",
    "renderer": "web/ui/shell/banners/Banners.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E029",
    "ref": "§2.7 opening sentence",
    "spec": "Press Enter to cue 12 first",
    "key": "wording/takeid.ts#takeid.SPACE_IGNORED",
    "args": [],
    "actual": "Space ignored: Enter first",
    "renderer": "web/ui/playout/transport/takeid-entry.ts",
    "status": "mismatched",
    "note": "UI.md itself conflicts: the detailed key table later prescribes Space ignored: Enter first. Preserve main; Usopp to reconcile."
  },
  {
    "id": "E030",
    "ref": "§2.7 key table",
    "spec": "Space ignored: Enter first",
    "key": "wording/takeid.ts#takeid.SPACE_IGNORED",
    "args": [],
    "actual": "Space ignored: Enter first",
    "renderer": "web/ui/playout/transport/takeid-entry.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E031",
    "ref": "§2.7 unknown (composed line 1)",
    "spec": "No item 47",
    "key": "wording/takeid.ts#takeid.UNKNOWN",
    "args": [
      "47"
    ],
    "actual": "No item 47",
    "renderer": "web/ui/playout/transport/takeid-entry.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E032",
    "ref": "§2.7 unknown (line 2)",
    "spec": "Nothing was cued",
    "key": "wording/takeid.ts#takeid.UNKNOWN_NAME",
    "args": [],
    "actual": "Nothing was cued",
    "renderer": "web/ui/playout/transport/takeid-entry.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E033",
    "ref": "§2.7 unknown (line 3)",
    "spec": "Esc clears",
    "key": "wording/takeid.ts#takeid.UNKNOWN_HINT",
    "args": [],
    "actual": "Esc clears",
    "renderer": "web/ui/playout/transport/takeid-entry.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E034",
    "ref": "§2.7 duplicate actions",
    "spec": "Use 16 (next free)",
    "key": "wording/playout.ts#playout.USE_NEXT_FREE",
    "args": [
      16
    ],
    "actual": "Use 16 (next free)",
    "renderer": "web/ui/playout/rundown/RundownRow.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E035",
    "ref": "§2.7 duplicate actions",
    "spec": "Swap with Scorebug",
    "key": "wording/playout.ts#playout.SWAP_WITH",
    "args": [
      "Scorebug"
    ],
    "actual": "Swap with Scorebug",
    "renderer": "web/ui/playout/rundown/RundownRow.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E036",
    "ref": "§2.7 paste/import",
    "spec": "3 pasted items got new Take IDs: 2 → 16, 3 → 17, 10 → 18",
    "key": "-",
    "args": [],
    "actual": null,
    "renderer": "missing",
    "status": "missing",
    "note": "No matching paste/import reassignment toast on audited main; not an authorization to invent it."
  },
  {
    "id": "E037",
    "ref": "§2.7 renumber",
    "spec": "Stream Deck buttons that call these numbers will call the new items.",
    "key": "wording/playout.ts#playout.RENUMBER_WARNING",
    "args": [],
    "actual": "Stream Deck buttons that call these numbers will call the new items.",
    "renderer": "web/ui/playout/rundown/RenumberDialog.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E038",
    "ref": "§2.7 missing hotkey target",
    "spec": "no item 47 in this show",
    "key": "wording/settings.ts#settings.NO_ITEM",
    "args": [
      47
    ],
    "actual": "no item 47 in this show",
    "renderer": "web/ui/settings/Hotkeys.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E039",
    "ref": "§2.9 standby",
    "spec": "Standby ready · Scorebug clock not exact",
    "key": "wording/recovery.ts#recovery.STANDBY_READY_INEXACT_ONE",
    "args": [
      "Scorebug",
      "clock"
    ],
    "actual": "Standby ready · Scorebug clock not exact",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E040",
    "ref": "§2.9 standby",
    "spec": "Standby ready · Scorebug timed message not exact",
    "key": "wording/recovery.ts#recovery.STANDBY_READY_INEXACT_ONE",
    "args": [
      "Scorebug",
      "timed message"
    ],
    "actual": "Standby ready · Scorebug timed message not exact",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E041",
    "ref": "§2.9 standby",
    "spec": "Standby ready · 2 not exact",
    "key": "wording/recovery.ts#recovery.STANDBY_READY_INEXACT_MANY",
    "args": [
      2
    ],
    "actual": "Standby ready · 2 not exact",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E042",
    "ref": "§2.9 standby",
    "spec": "Standby rebuilding…",
    "key": "wording/recovery.ts#recovery.STANDBY_REBUILDING",
    "args": [],
    "actual": "Standby rebuilding…",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E043",
    "ref": "§2.9 standby",
    "spec": "Standby not ready · restarting it",
    "key": "wording/recovery.ts#recovery.STANDBY_NOT_READY",
    "args": [],
    "actual": "Standby not ready · restarting it",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E044",
    "ref": "§2.9 optional off",
    "spec": "Standby off",
    "key": "wording/recovery.ts#recovery.STANDBY_OFF",
    "args": [],
    "actual": "Standby off",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": "D-033: no operator off switch at first air; text exists as a status fallback, not a promised control."
  },
  {
    "id": "E045",
    "ref": "§2.9 inexact hover title",
    "spec": "▲ Standby ready, but Scorebug's clock isn't exact in it",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_INEXACT_TITLE",
    "args": [
      "Scorebug",
      "clock"
    ],
    "actual": "▲ Standby ready, but Scorebug's clock isn't exact in it",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E046",
    "ref": "§2.9 inexact hover",
    "spec": "If Main's renderer fails again, air comes back within 2 s with the same scores, steps and data.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_INEXACT_LEAD",
    "args": [
      "Main"
    ],
    "actual": "If Main's renderer fails again, air comes back within 2 s with the same scores, steps and data.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E047",
    "ref": "§2.9 inexact hover",
    "spec": "Scorebug's own clock may come back up to 8 min 2 s behind.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_CLOCK_LINE",
    "args": [
      "Scorebug",
      "8 min 2 s"
    ],
    "actual": "Scorebug's own clock may come back up to 8 min 2 s behind.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E048",
    "ref": "§2.9 other timer hover",
    "spec": "Scorebug's timed message may differ (it may show again, or be gone).",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_TIMER_LINE",
    "args": [
      "Scorebug",
      "timed message"
    ],
    "actual": "Scorebug's timed message may differ (it may show again, or be gone).",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E049",
    "ref": "§2.9 inexact hover",
    "spec": "Why: Main switched to this standby at 14:41:00. The new standby was rebuilt from the show's record, and a graphic's own running clock can't be copied.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_WHY",
    "args": [
      "Main",
      "14:41:00"
    ],
    "actual": "Why: Main switched to this standby at 14:41:00. The new standby was rebuilt from the show's record, and a graphic's own running clock can't be copied.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E050",
    "ref": "§2.9 inexact hover",
    "spec": "To make it exact: in a break, take Scorebug out and back in (OUT, then TAKE), then set the clock.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_FIX",
    "args": [
      "Scorebug"
    ],
    "actual": "To make it exact: in a break, take Scorebug out and back in (OUT, then TAKE), then set the clock.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E051",
    "ref": "§2.9 editor reassurance",
    "spec": "Clocks built in noPlayout's editor are always exact.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_EDITOR",
    "args": [],
    "actual": "Clocks built in noPlayout's editor are always exact.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E052",
    "ref": "§2.9 rebuilding hover",
    "spec": "Main switched to its standby at 14:52:30 and is building a new one. If air fails before it's ready, noPlayout rebuilds air from scratch; the output holds its last frame meanwhile.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_REBUILDING",
    "args": [
      "Main",
      "14:52:30"
    ],
    "actual": "Main switched to its standby at 14:52:30 and is building a new one. If air fails before it's ready, noPlayout rebuilds air from scratch; the output holds its last frame meanwhile.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E053",
    "ref": "§2.9 not beating hover",
    "spec": "Main's spare renderer stopped responding, so noPlayout is restarting it.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_NOT_READY",
    "args": [
      "Main"
    ],
    "actual": "Main's spare renderer stopped responding, so noPlayout is restarting it.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E054",
    "ref": "§2.9 diverged hover",
    "spec": "Main's spare renderer drew something different from air (Ticker), so noPlayout is rebuilding it.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_NOT_READY",
    "args": [
      "Main"
    ],
    "actual": "Main's spare renderer stopped responding, so noPlayout is restarting it.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "mismatched",
    "note": "The same generic stopped-responding hover is used; the divergence-specific sentence is not rendered."
  },
  {
    "id": "E055",
    "ref": "§2.9 optional off hover",
    "spec": "Main has no spare renderer (Settings → Outputs → Advanced). A renderer failure rebuilds air from scratch, usually 1–3 s.",
    "key": "wording/recovery.ts#recovery.STANDBY_HOVER_OFF",
    "args": [
      "Main"
    ],
    "actual": "Main has no spare renderer (Settings → Outputs → Advanced). A renderer failure rebuilds air from scratch, usually 1–3 s.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": "Conditional only; D-033 omits the switch."
  },
  {
    "id": "E056",
    "ref": "§2.9 failover",
    "spec": "Main switched to its standby at 14:52:30 (0.2 s).",
    "key": "wording/recovery.ts#recovery.FAILOVER_TOAST",
    "args": [
      "Main",
      "14:52:30",
      "0.2 s"
    ],
    "actual": "Main switched to its standby at 14:52:30 (0.2 s).",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E057",
    "ref": "§2.9 failover exposed",
    "spec": "Scores, steps and data are exact.",
    "key": "wording/recovery.ts#recovery.FAILOVER_EXACT",
    "args": [],
    "actual": "Scores, steps and data are exact.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E058",
    "ref": "§2.9 failover exact",
    "spec": "Everything is as it was.",
    "key": "wording/recovery.ts#recovery.FAILOVER_ALL_EXACT",
    "args": [],
    "actual": "Everything is as it was.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E059",
    "ref": "§2.9 failover clock",
    "spec": "▲ Scorebug clock may be up to 8 min 2 s behind: set it now.",
    "key": "wording/recovery.ts#recovery.FAILOVER_CLOCK_LINE",
    "args": [
      "Scorebug",
      "clock",
      "8 min 2 s"
    ],
    "actual": "▲ Scorebug clock may be up to 8 min 2 s behind: set it now.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E060",
    "ref": "§2.9 failover other",
    "spec": "▲ Ticker may show a different item.",
    "key": "wording/recovery.ts#recovery.FAILOVER_TIMER_LINE",
    "args": [
      "Ticker",
      "item"
    ],
    "actual": "▲ Ticker may show a different item.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E061",
    "ref": "§2.9 failover tail",
    "spec": "Details stay on the On-air strip · Health has the log",
    "key": "wording/recovery.ts#recovery.FAILOVER_TAIL",
    "args": [],
    "actual": "Details stay on the On-air strip · Health has the log",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E062",
    "ref": "§2.9 preview",
    "spec": "⟳ Preview restarting…",
    "key": "wording/recovery.ts#recovery.PREVIEW_RESTARTING",
    "args": [],
    "actual": "⟳ Preview restarting…",
    "renderer": "web/ui/playout/monitors/PreviewMonitor.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E063",
    "ref": "§2.9 preview",
    "spec": "Usually a few seconds. Air is not affected; TAKE still works.",
    "key": "wording/recovery.ts#recovery.PREVIEW_RESTARTING_NOTE",
    "args": [],
    "actual": "Usually a few seconds. Air is not affected; TAKE still works.",
    "renderer": "web/ui/playout/monitors/PreviewMonitor.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E064",
    "ref": "§2.5 cold restore",
    "spec": "Renderer restarted, restoring graphics…",
    "key": "wording/recovery.ts#recovery.COLD_RESTORE",
    "args": [],
    "actual": "Renderer restarted, restoring graphics…",
    "renderer": "web/ui/playout/monitors/ProgramMonitor.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E065",
    "ref": "§2.5 cold recovered",
    "spec": "Main recovered at 14:31:02. Graphics are back on their last step.",
    "key": "wording/recovery.ts#recovery.RECOVERED_TOAST",
    "args": [
      "Main",
      "14:31:02"
    ],
    "actual": "Main recovered at 14:31:02. Graphics are back on their last step.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E066",
    "ref": "§2.9 clock tag",
    "spec": "▲ clock may be up to 8 min 2 s behind",
    "key": "wording/recovery.ts#recovery.NOTE_CLOCK",
    "args": [
      "clock",
      "8 min 2 s"
    ],
    "actual": "▲ clock may be up to 8 min 2 s behind",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E067",
    "ref": "§2.9 clock title",
    "spec": "▲ Scorebug clock may be up to 8 min 2 s behind",
    "key": "wording/recovery.ts#recovery.NOTE_TITLE_CLOCK",
    "args": [
      "Scorebug",
      "clock",
      "8 min 2 s"
    ],
    "actual": "▲ Scorebug clock may be up to 8 min 2 s behind",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E068",
    "ref": "§2.9 clock body",
    "spec": "Main switched to its standby at 14:52:30.",
    "key": "wording/recovery.ts#recovery.NOTE_SWITCHED",
    "args": [
      "Main",
      "14:52:30"
    ],
    "actual": "Main switched to its standby at 14:52:30.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E069",
    "ref": "§2.9 clock body",
    "spec": "Scorebug was rebuilt from the show's record; its own clock can't be copied, so it may show up to 8 min 2 s more time left than the real clock. Scores, steps and data are exact.",
    "key": "wording/recovery.ts#recovery.NOTE_CLOCK_BODY",
    "args": [
      "Scorebug",
      "8 min 2 s"
    ],
    "actual": "Scorebug was rebuilt from the show's record; its own clock can't be copied, so it may show up to 8 min 2 s more time left than the real clock. Scores, steps and data are exact.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E070",
    "ref": "§2.9 clock action",
    "spec": "Now: set the clock to the arena clock.",
    "key": "wording/recovery.ts#recovery.NOTE_CLOCK_NOW",
    "args": [],
    "actual": "Now: set the clock to the arena clock.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E071",
    "ref": "§2.9 clock action",
    "spec": "In a break: take Scorebug out and back in to clear this note, then set the clock.",
    "key": "wording/recovery.ts#recovery.NOTE_CLOCK_BREAK",
    "args": [
      "Scorebug"
    ],
    "actual": "In a break: take Scorebug out and back in to clear this note, then set the clock.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E072",
    "ref": "§2.9 clock persistent note",
    "spec": "Setting the clock fixes what's on air, but this note stays until Scorebug is taken again: noPlayout can't read the graphic's own clock to check it.",
    "key": "wording/recovery.ts#recovery.NOTE_CLOCK_BOX",
    "args": [
      "Scorebug"
    ],
    "actual": "Setting the clock fixes what's on air, but this note stays until Scorebug is taken again: noPlayout can't read the graphic's own clock to check it.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E073",
    "ref": "§2.9 other tag",
    "spec": "▲ timed message may differ",
    "key": "wording/recovery.ts#recovery.NOTE_TIMER",
    "args": [
      "timed message"
    ],
    "actual": "▲ timed message may differ",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E074",
    "ref": "§2.9 ticker tag",
    "spec": "▲ item may differ",
    "key": "wording/recovery.ts#recovery.NOTE_TIMER",
    "args": [
      "item"
    ],
    "actual": "▲ item may differ",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E075",
    "ref": "§2.9 other body",
    "spec": "Its timed message may show again or be gone until it's taken again.",
    "key": "wording/recovery.ts#recovery.NOTE_TIMER_BODY",
    "args": [
      "Scorebug",
      "timed message"
    ],
    "actual": "Scorebug was rebuilt from the show's record; its timed message can't be copied. Its timed message may show again or be gone until it's taken again. Scores, steps and data are exact.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "mismatched",
    "note": "UI.md supplies a shorter continuation; main adds a preface and exact-data sentence. No copy edits here."
  },
  {
    "id": "E076",
    "ref": "§2.9 undeclared tag",
    "spec": "▲ may differ (own timing)",
    "key": "wording/recovery.ts#recovery.NOTE_UNDECLARED",
    "args": [],
    "actual": "▲ may differ (own timing)",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E077",
    "ref": "§2.9 undeclared body",
    "spec": "noPlayout doesn't know what this graphic times by itself. It was rebuilt 6 min 10 s after it was taken.",
    "key": "wording/recovery.ts#recovery.NOTE_UNDECLARED_BODY",
    "args": [
      "Promo",
      "6 min 10 s"
    ],
    "actual": "noPlayout doesn't know what this graphic times by itself. It was rebuilt 6 min 10 s after it was taken.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E078",
    "ref": "§2.9 quarantine tag",
    "spec": "▲ \"Show message\" froze this graphic and was skipped",
    "key": "wording/recovery.ts#recovery.NOTE_QUARANTINED",
    "args": [
      "Show message"
    ],
    "actual": "▲ \"Show message\" froze this graphic and was skipped",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E079",
    "ref": "§2.9 quarantine body",
    "spec": "Both copies froze while running Show message, so noPlayout brought Scorebug back without it. Check the graphic before using that action again.",
    "key": "wording/recovery.ts#recovery.NOTE_QUARANTINED_BODY",
    "args": [
      "Scorebug",
      "Show message"
    ],
    "actual": "Both copies froze while running Show message, so noPlayout brought Scorebug back without it. Check the graphic before using that action again.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E080",
    "ref": "§2.9 strip NDI restart",
    "spec": "▲ NDI output restarted at 14:58:12: a sender stopped responding. Receivers reconnect on their own.",
    "key": "wording/recovery.ts#recovery.NDI_RESTARTED",
    "args": [
      "14:58:12"
    ],
    "actual": "▲ NDI output restarted at 14:58:12: a sender stopped responding. Receivers reconnect on their own.",
    "renderer": "web/ui/playout/strip/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E081",
    "ref": "§2.9 Program overlay",
    "spec": "Main's renderer can't draw. The output is holding its last frame; noPlayout keeps trying.",
    "key": "wording/recovery.ts#recovery.CANT_DRAW",
    "args": [
      "Main"
    ],
    "actual": "Main's renderer can't draw. The output is holding its last frame; noPlayout keeps trying.",
    "renderer": "web/ui/playout/monitors/ProgramMonitor.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E082",
    "ref": "§2.9 top bar",
    "spec": "renderer can't draw",
    "key": "wording/recovery.ts#recovery.CANT_DRAW_LIGHT",
    "args": [],
    "actual": "renderer can't draw",
    "renderer": "defined but no live consumer found",
    "status": "untested",
    "note": "Defined key has no live consumer on main. Program overlay is wired; the requested cant-draw top-bar reason is not proved by this unused constant."
  },
  {
    "id": "E083",
    "ref": "§4.1 row 1",
    "spec": "Couldn't apply. Nothing changed: your previous settings are still running. Failed at: Video Board, starting the NDI sender. Reason: the name is in use on the network.",
    "key": "rust:crates/noplayout-core/src/settings/store.rs#Couldn't apply. Nothing changed: your previous settings are still running. Failed at: {label}. Reason: {}",
    "args": [
      "Video Board, starting the NDI sender",
      "the name is in use on the network."
    ],
    "actual": "Couldn't apply. Nothing changed: your previous settings are still running. Failed at: Video Board, starting the NDI sender. Reason: the name is in use on the network.",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E084",
    "ref": "§4.1 row 2",
    "spec": "Settings couldn't be saved, so nothing changed. Check free disk space and that the settings folder can be written.",
    "key": "rust:crates/noplayout-core/src/settings/store.rs#Settings couldn't be saved, so nothing changed. Check free disk space and that the settings folder can be written.",
    "args": [],
    "actual": "Settings couldn't be saved, so nothing changed. Check free disk space and that the settings folder can be written.",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E085",
    "ref": "§4.1 row 3",
    "spec": "The new settings worked but couldn't be saved, so noPlayout undid them. Your previous settings are running.",
    "key": "rust:crates/noplayout-core/src/settings/store.rs#The new settings worked but couldn't be saved, so noPlayout undid them. Your previous settings are running.",
    "args": [],
    "actual": "The new settings worked but couldn't be saved, so noPlayout undid them. Your previous settings are running.",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E086",
    "ref": "§4.1 row 4",
    "spec": "Settings applied. The disk didn't confirm the save: after a power cut the previous settings may come back. noPlayout keeps retrying.",
    "key": "rust:crates/noplayout-core/src/settings/store.rs#Settings applied. The disk didn't confirm the save: after a power cut the previous settings may come back. noPlayout keeps retrying.",
    "args": [],
    "actual": "Settings applied. The disk didn't confirm the save: after a power cut the previous settings may come back. noPlayout keeps retrying.",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E087",
    "ref": "§4.1 row 5",
    "spec": "Settings applied. The backup copy (last good settings) couldn't be updated; noPlayout tries again next time.",
    "key": "rust:crates/noplayout-core/src/settings/store.rs#Settings applied. The backup copy (last good settings) couldn't be updated; noPlayout tries again next time.",
    "args": [],
    "actual": "Settings applied. The backup copy (last good settings) couldn't be updated; noPlayout tries again next time.",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E088",
    "ref": "§4.1 row 6",
    "spec": "These settings were changed somewhere else while you edited (another window or remote control).",
    "key": "rust:crates/noplayout-core/src/settings/store.rs#These settings were changed somewhere else while you edited (another window or remote control).",
    "args": [],
    "actual": "These settings were changed somewhere else while you edited (another window or remote control).",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/shell/banners/Banners.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E089",
    "ref": "§4.1 row 6 action",
    "spec": "Reload and keep my 2 changes",
    "key": "wording/settings.ts#settings.OUTCOME_RELOAD_KEEP",
    "args": [
      2
    ],
    "actual": "Reload and keep my 2 changes",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E090",
    "ref": "§4.1 row 6 action",
    "spec": "Discard mine",
    "key": "wording/settings.ts#settings.OUTCOME_DISCARD_MINE",
    "args": [],
    "actual": "Discard mine",
    "renderer": "web/ui/settings/OutcomeBar.svelte; web/ui/setup/Setup.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E091",
    "ref": "§4.1 row 7",
    "spec": "These settings were written by a newer noPlayout. This version won't change them; it's running your last good settings (26 Nov 14:02). Changes you make aren't saved until you choose to replace them.",
    "key": "wording/shell.ts#shell.BANNER_NEWER",
    "args": [
      "26 Nov 14:02"
    ],
    "actual": "These settings were written by a newer noPlayout. This version won't change them; it's running your last good settings (26 Nov 14:02). Changes you make aren't saved until you choose to replace them.",
    "renderer": "web/ui/shell/banners/banners.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E092",
    "ref": "§4.1 row 7 confirm",
    "spec": "Replace settings written by a newer noPlayout?",
    "key": "wording/shell.ts#shell.NEWER_CONFIRM_TITLE",
    "args": [],
    "actual": "Replace settings written by a newer noPlayout?",
    "renderer": "web/ui/shell/banners/Banners.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E093",
    "ref": "§4.1 row 7 confirm",
    "spec": "A copy is kept in Backups.",
    "key": "wording/shell.ts#shell.NEWER_CONFIRM_BODY",
    "args": [],
    "actual": "A copy is kept in Backups.",
    "renderer": "web/ui/shell/banners/Banners.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E094",
    "ref": "§4.1 row 8 title",
    "spec": "Settings not fully applied.",
    "key": "wording/shell.ts#shell.BANNER_DEGRADED_TITLE",
    "args": [],
    "actual": "Settings not fully applied.",
    "renderer": "web/ui/shell/banners/banners.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E095",
    "ref": "§4.1 row 8 saved",
    "spec": "Your saved settings didn't change.",
    "key": "wording/shell.ts#shell.BANNER_DEGRADED_SAVED",
    "args": [],
    "actual": "Your saved settings didn't change.",
    "renderer": "web/ui/shell/banners/banners.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E096",
    "ref": "§4.1 row 8 light",
    "spec": "Settings not fully applied",
    "key": "wording/shell.ts#shell.LIGHT_DEGRADED",
    "args": [],
    "actual": "Settings not fully applied",
    "renderer": "web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E097",
    "ref": "§4.1 row 8 resource summary",
    "spec": "Running now: Main as saved · Video Board with no NDI output · Remote control as saved",
    "key": "wording/settings.ts#settings.RUNNING_NOW",
    "args": [
      "Main as saved · Video Board with no NDI output · Remote control as saved"
    ],
    "actual": "Running now: Main as saved · Video Board with no NDI output · Remote control as saved",
    "renderer": "web/ui/settings/draft.ts",
    "status": "tested",
    "note": "Sample checks formatter only; the actual resource descriptions still come from the engine."
  },
  {
    "id": "E098",
    "ref": "§4.1 row 8 detailed reason",
    "spec": "Changing Video Board's NDI mode failed, and noPlayout couldn't put the old setting back: the source name NOPLAYOUT Video Board is in use on the network. Main is running normally. Video Board is running with no NDI output.",
    "key": "-",
    "args": [],
    "actual": null,
    "renderer": "missing",
    "status": "missing",
    "note": "No exact contextual engine paragraph found; UI composes actual failed/undo messages instead. Needs Usopp/engineering disposition, not a fabricated NDI clash."
  },
  {
    "id": "E099",
    "ref": "§4 restart",
    "spec": "Main has 2 graphics on air. Applying restarts Main's renderer: its outputs go blank briefly, then the graphics come back on their current step.",
    "key": "wording/settings.ts#settings.RESTART_BODY",
    "args": [
      "Main",
      2
    ],
    "actual": "Main has 2 graphics on air. Applying restarts Main's renderer: its outputs go blank briefly, then the graphics come back on their current step.",
    "renderer": "web/ui/settings/draft.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E100",
    "ref": "§4 restart",
    "spec": "Video Board is not affected.",
    "key": "wording/settings.ts#settings.NOT_AFFECTED",
    "args": [
      "Video Board"
    ],
    "actual": "Video Board is not affected.",
    "renderer": "web/ui/settings/draft.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E101",
    "ref": "§4 error bar",
    "spec": "Fix 1 error to apply",
    "key": "wording/settings.ts#settings.FIX_ERRORS",
    "args": [
      1
    ],
    "actual": "Fix 1 error to apply",
    "renderer": "web/ui/settings/ApplyBar.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E102",
    "ref": "§4 hotkey conflict",
    "spec": "→ is already NEXT STEP",
    "key": "wording/settings.ts#settings.CONFLICT",
    "args": [
      "→",
      "NEXT STEP"
    ],
    "actual": "→ is already NEXT STEP",
    "renderer": "web/ui/settings/validate.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E103",
    "ref": "§0.6 OS grab",
    "spec": "Pressed a key and nothing showed? The system kept it.",
    "key": "wording/settings.ts#settings.TEST_BOX_NOTE",
    "args": [],
    "actual": "Pressed a key and nothing showed? The system kept it.",
    "renderer": "web/ui/settings/Hotkeys.svelte",
    "status": "tested",
    "note": "UI.md prescribes a warning/Test box but no exact sentence; this existing auxiliary is included for context."
  },
  {
    "id": "E104",
    "ref": "§4 API port conflict",
    "spec": "Port 8686 is already used by another program.",
    "key": "rust:crates/noplayout-core/src/http/rebind.rs#Port {} is already used by another program.",
    "args": [
      8686
    ],
    "actual": "Port 8686 is already used by another program.",
    "renderer": "web/ui/settings/Remote.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E105",
    "ref": "§4 port action",
    "spec": "Use 8687",
    "key": "wording/settings.ts#settings.PORT_IN_USE_USE",
    "args": [
      8687
    ],
    "actual": "Use 8687",
    "renderer": "web/ui/settings/Remote.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E106",
    "ref": "§4 port action",
    "spec": "Choose another",
    "key": "wording/settings.ts#settings.PORT_IN_USE_CHOOSE",
    "args": [],
    "actual": "Choose another",
    "renderer": "web/ui/settings/Remote.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E107",
    "ref": "§4 RossTalk counterpart (card scope)",
    "spec": "Port 7788 is already used by another program.",
    "key": "rust:crates/noplayout-core/src/rosstalk/listener.rs#Port {n} is in use by another program.",
    "args": [
      7788
    ],
    "actual": "Port 7788 is in use by another program.",
    "renderer": "web/ui/settings/Remote.svelte; web/ui/health/Health.svelte",
    "status": "mismatched",
    "note": "Existing RossTalk literal differs from the API-port sentence; unchanged for Usopp."
  },
  {
    "id": "E108",
    "ref": "§1.4 NDI port example",
    "spec": "Error: port in use …",
    "key": "health.ts#senderStatus",
    "args": [
      {
        "state": "error",
        "detail": "port in use …"
      }
    ],
    "actual": "Not sending: port in use …",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts",
    "status": "mismatched",
    "note": "Illustrative error-detail sample, not a fabricated NDI bind: main uses the later §6 Not sending prefix rather than this §1.4 Error prefix. No NDI port-picker flow is designed."
  },
  {
    "id": "E109",
    "ref": "§2.11 lowest hover",
    "spec": "Away score is at its lowest (0)",
    "key": "wording/variables.ts#variablesW.LOWEST",
    "args": [
      "Away score",
      0
    ],
    "actual": "Away score is at its lowest (0)",
    "renderer": "web/ui/playout/variables/VariableRow.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E110",
    "ref": "§2.11 out of range",
    "spec": "Highest is 999",
    "key": "wording/variables.ts#variablesW.HIGH_ERROR",
    "args": [
      999
    ],
    "actual": "Highest is 999",
    "renderer": "web/ui/playout/variables/VariableRow.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E111",
    "ref": "§2.12 incompatible",
    "spec": "A clock can't feed a Yes/No field",
    "key": "wording/variables.ts#variablesW.INCOMPATIBLE",
    "args": [
      "clock",
      "boolean"
    ],
    "actual": "A clock can't feed a Yes/No field.",
    "renderer": "web/ui/lib/variable-format.ts",
    "status": "mismatched",
    "note": "Trailing full stop differs from the example in UI.md; preserve it for Usopp."
  },
  {
    "id": "E112",
    "ref": "§2.12 linked clock warning",
    "spec": "noPlayout sends it as the clock changes. If the graphic has its own clock switch (Scorebug: Clock running), leave it off.",
    "key": "wording/variables.ts#variablesW.CLOCK_NOTE",
    "args": [],
    "actual": "noPlayout sends it as the clock changes. If the graphic has its own clock switch (Scorebug: Clock running), leave it off.",
    "renderer": "web/ui/playout/data/link/LinkPicker.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E113",
    "ref": "§2.12 editing a shared variable",
    "spec": "Changes Home score everywhere: 3 fields use it",
    "key": "wording/variables.ts#variablesW.CHANGES",
    "args": [
      "Home score",
      3
    ],
    "actual": "Changes Home score everywhere: 3 fields use it",
    "renderer": "web/ui/playout/data/link/LinkedField.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E114",
    "ref": "§2.12 deleted variable notice",
    "spec": "Was linked to Home score (deleted at 14:52). Now typed.",
    "key": "wording/variables.ts#variablesW.DELETED_NOTICE",
    "args": [
      "Home score",
      "14:52"
    ],
    "actual": "Was linked to Home score (deleted at 14:52). Now typed.",
    "renderer": "web/ui/playout/data/link/notices.svelte.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E115",
    "ref": "§2.12 B3 deletion toast",
    "spec": "Home score deleted. 3 fields are now typed: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home.",
    "key": "wording/datasources.ts#datasourcesW.DELETED_FIELDS",
    "args": [
      "Home score",
      [
        "10 Scorebug · Home score",
        "13 Stat card · Home",
        "15 Board · Timeout · Home"
      ]
    ],
    "actual": "Home score deleted. 3 fields are now typed: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home.",
    "renderer": "web/ui/datasources/DataSources.svelte; web/ui/playout/data/link/notices.svelte.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E116",
    "ref": "§2.12 B3 singular",
    "spec": "Home score deleted. 10 Scorebug · Home score is now typed.",
    "key": "wording/datasources.ts#datasourcesW.DELETED_FIELDS",
    "args": [
      "Home score",
      [
        "10 Scorebug · Home score"
      ]
    ],
    "actual": "Home score deleted. 10 Scorebug · Home score is now typed.",
    "renderer": "web/ui/datasources/DataSources.svelte; web/ui/playout/data/link/notices.svelte.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E117",
    "ref": "§2.13 actions conflict title",
    "spec": "Scorebug has its own actions.",
    "key": "wording/variables.ts#variablesW.OWN_ACTIONS",
    "args": [
      "Scorebug"
    ],
    "actual": "Scorebug has its own actions.",
    "renderer": "web/ui/playout/data/link/HiddenActions.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E118",
    "ref": "§2.13 actions conflict body",
    "spec": "They change only the copy on air, so a linked field puts its value back at the next update. Hide the ones your variables now do?",
    "key": "wording/variables.ts#variablesW.OWN_HELP",
    "args": [],
    "actual": "They change only the copy on air, so a linked field puts its value back at the next update. Hide the ones your variables now do?",
    "renderer": "web/ui/playout/data/link/HiddenActions.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E119",
    "ref": "§5.6 name conflict",
    "spec": "Show variables already has Home score.",
    "key": "wording/variables.ts#variablesW.NAME_USED",
    "args": [
      "Home score"
    ],
    "actual": "Show variables already has Home score.",
    "renderer": "web/ui/lib/variable-errors.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E120",
    "ref": "§5.6 B1 type locked",
    "spec": "Fields are linked to this variable, so its type can't change. Make a new variable instead.",
    "key": "wording/datasources.ts#datasourcesW.TYPE_LOCKED",
    "args": [],
    "actual": "Fields are linked to this variable, so its type can't change. Make a new variable instead.",
    "renderer": "web/ui/datasources/VariableDialog.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E121",
    "ref": "§5.6 B2 delete title",
    "spec": "Delete Home score?",
    "key": "wording/datasources.ts#datasourcesW.DELETE_TITLE",
    "args": [
      "Home score"
    ],
    "actual": "Delete Home score?",
    "renderer": "web/ui/datasources/DataSources.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E122",
    "ref": "§5.6 B2 delete plural",
    "spec": "3 fields are linked to it. They become typed fields and keep 44: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home. Companion buttons that change Home score will stop working.",
    "key": "wording/datasources.ts#datasourcesW.DELETE_BODY",
    "args": [
      3,
      "44",
      "10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home",
      "Home score"
    ],
    "actual": "3 fields are linked to it. They become typed fields and keep 44: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home. Companion buttons that change Home score will stop working.",
    "renderer": "web/ui/datasources/DataSources.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E123",
    "ref": "§5.6 B2 delete singular",
    "spec": "1 field is linked to it. It becomes a typed field and keeps 44: 10 Scorebug · Home score. Companion buttons that change Home score will stop working.",
    "key": "wording/datasources.ts#datasourcesW.DELETE_BODY",
    "args": [
      1,
      "44",
      "10 Scorebug · Home score",
      "Home score"
    ],
    "actual": "1 field is linked to it. It becomes a typed field and keeps 44: 10 Scorebug · Home score. Companion buttons that change Home score will stop working.",
    "renderer": "web/ui/datasources/DataSources.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E124",
    "ref": "§5.6 B2 delete none",
    "spec": "Nothing is linked to it. Companion buttons that change Home score will stop working.",
    "key": "wording/datasources.ts#datasourcesW.DELETE_BODY",
    "args": [
      0,
      "44",
      "",
      "Home score"
    ],
    "actual": "Nothing is linked to it. Companion buttons that change Home score will stop working.",
    "renderer": "web/ui/datasources/DataSources.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E125",
    "ref": "§5.6 new game",
    "spec": "Every show variable goes back to its start value and clocks stop:",
    "key": "wording/datasources.ts#datasourcesW.RESET_BODY",
    "args": [],
    "actual": "Every show variable goes back to its start value and clocks stop:",
    "renderer": "web/ui/datasources/DataSources.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E126",
    "ref": "§5.6 new game on air",
    "spec": "Linked fields follow at once, including 10 Scorebug on air.",
    "key": "wording/datasources.ts#datasourcesW.RESET_FOLLOW",
    "args": [
      "10 Scorebug"
    ],
    "actual": "Linked fields follow at once, including 10 Scorebug on air.",
    "renderer": "web/ui/datasources/DataSources.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E127",
    "ref": "§6 error summary",
    "spec": "1 output has an error",
    "key": "health.ts#channelSummary->text",
    "args": [
      {
        "ndi": {
          "enabled": true,
          "senders": [
            {
              "state": "error"
            }
          ]
        }
      }
    ],
    "actual": "1 output has an error",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E128",
    "ref": "§6 error summary",
    "spec": "2 outputs have an error",
    "key": "health.ts#channelSummary->text",
    "args": [
      {
        "ndi": {
          "enabled": true,
          "senders": [
            {
              "state": "error"
            },
            {
              "state": "error"
            }
          ]
        }
      }
    ],
    "actual": "2 outputs have an error",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E129",
    "ref": "§6 late summary",
    "spec": "1 output sending late frames",
    "key": "health.ts#channelSummary->text",
    "args": [
      {
        "ndi": {
          "enabled": true,
          "senders": [
            {
              "state": "slow"
            }
          ]
        }
      }
    ],
    "actual": "1 output sending late frames",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E130",
    "ref": "§6 waiting summary",
    "spec": "1 output waiting for a receiver",
    "key": "health.ts#channelSummary->text",
    "args": [
      {
        "ndi": {
          "enabled": true,
          "senders": [
            {
              "state": "waiting"
            }
          ]
        }
      }
    ],
    "actual": "1 output waiting for a receiver",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E131",
    "ref": "§6 waiting summary",
    "spec": "2 outputs waiting for receivers",
    "key": "health.ts#channelSummary->text",
    "args": [
      {
        "ndi": {
          "enabled": true,
          "senders": [
            {
              "state": "waiting"
            },
            {
              "state": "waiting"
            }
          ]
        }
      }
    ],
    "actual": "2 outputs waiting for receivers",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E132",
    "ref": "§6 starting summary",
    "spec": "Outputs starting…",
    "key": "health.ts#channelSummary->text",
    "args": [
      {
        "ndi": {
          "enabled": true,
          "senders": [
            {
              "state": "off"
            }
          ]
        }
      }
    ],
    "actual": "Outputs starting…",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E133",
    "ref": "§6 no outputs",
    "spec": "No outputs turned on",
    "key": "health.ts#channelSummary->text",
    "args": [
      {
        "ndi": {
          "enabled": false,
          "senders": []
        }
      }
    ],
    "actual": "No outputs turned on",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E134",
    "ref": "§1.4/§6 waiting cell",
    "spec": "Waiting for a receiver",
    "key": "health.ts#senderStatus",
    "args": [
      {
        "state": "waiting"
      }
    ],
    "actual": "Waiting for a receiver",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E135",
    "ref": "§6 late cell",
    "spec": "Sending · late frames",
    "key": "health.ts#senderStatus",
    "args": [
      {
        "state": "slow"
      }
    ],
    "actual": "Sending · late frames",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E136",
    "ref": "§1.4/§6 error cell",
    "spec": "Not sending: NDI Runtime not installed",
    "key": "health.ts#senderStatus",
    "args": [
      {
        "state": "error",
        "detail": "NDI Runtime not installed"
      }
    ],
    "actual": "Not sending: NDI Runtime not installed",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E137",
    "ref": "§6 starting cell",
    "spec": "Starting…",
    "key": "health.ts#senderStatus",
    "args": [
      {
        "state": "off"
      }
    ],
    "actual": "Starting…",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/setup/wizard.ts; web/ui/shell/lights.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E138",
    "ref": "§6 off cell",
    "spec": "Off",
    "key": "wording/health.ts#health.OFF",
    "args": [],
    "actual": "Off",
    "renderer": "web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E139",
    "ref": "§6 late hover",
    "spec": "(limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.",
    "key": "health.ts#LATE_FRAMES_HOVER_TAIL",
    "args": [],
    "actual": "(limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.",
    "renderer": "web/ui/health.ts; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E140",
    "ref": "§6 runtime found",
    "spec": "NDI® Runtime found. Outputs are starting.",
    "key": "health.ts#RUNTIME_FOUND_TEXT",
    "args": [],
    "actual": "NDI® Runtime found. Outputs are starting.",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte; web/ui/settings/Outputs.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E141",
    "ref": "§6 restart-needed fallback",
    "spec": "NDI® Runtime found. Outputs start after noPlayout restarts. [ Restart now ]",
    "key": "-",
    "args": [],
    "actual": null,
    "renderer": "missing",
    "status": "missing",
    "note": "Conditional branch only; no restart-needed flag/renderer in audited main."
  },
  {
    "id": "E142",
    "ref": "§6 copy rebuilt clock",
    "spec": "Rebuilt 14:52:30 · clock up to 8 min 2 s behind",
    "key": "wording/health.ts#health.COPY_REBUILT_CLOCK",
    "args": [
      "14:52:30",
      "8 min 2 s"
    ],
    "actual": "Rebuilt 14:52:30 · clock up to 8 min 2 s behind",
    "renderer": "web/ui/health/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E143",
    "ref": "§6 copy rebuilt other",
    "spec": "Rebuilt · item may differ",
    "key": "wording/health.ts#health.COPY_REBUILT_TIMER",
    "args": [
      "14:52:30",
      "item"
    ],
    "actual": "Rebuilt 14:52:30 · item may differ",
    "renderer": "web/ui/health/recovery.ts",
    "status": "mismatched",
    "note": "Main includes the rebuild time while the example omits it; no rewording."
  },
  {
    "id": "E144",
    "ref": "§6 recovery fix",
    "spec": "Fix: take the graphic out and back in during a break.",
    "key": "wording/health.ts#health.FIX_LINE",
    "args": [],
    "actual": "Fix: take the graphic out and back in during a break.",
    "renderer": "web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E145",
    "ref": "§6 estimated restore cell",
    "spec": "1,284 actions · ≈ 0.4 s",
    "key": "wording/health.ts#health.RESTORE_CELL",
    "args": [
      "1,284",
      "0.4"
    ],
    "actual": "1,284 actions · ≈ 0.4 s",
    "renderer": "web/ui/health/recovery.ts",
    "status": "untested",
    "note": "UNTESTED live rendering: key exists, but Health renders RESTORE_ACTIONS because no calibrated estimate exists on the wire."
  },
  {
    "id": "E146",
    "ref": "§6 slow journal note",
    "spec": "▲ Restoring Ticker after a crash would take about 9 s (52,310 actions kept). Nothing is dropped; re-taking Ticker in a break resets this.",
    "key": "wording/health.ts#health.JOURNAL_NOTE",
    "args": [
      "Ticker",
      "9",
      "52,310"
    ],
    "actual": "▲ Restoring Ticker after a crash would take about 9 s (52,310 actions kept). Nothing is dropped; re-taking Ticker in a break resets this.",
    "renderer": "web/ui/health/recovery.ts",
    "status": "untested",
    "note": "UNTESTED live rendering: key exists, but Health passes allowEstimate=false and renders JOURNAL_COUNT_NOTE."
  },
  {
    "id": "E147",
    "ref": "§6 discarded checkpoint",
    "spec": "▲ Game clock · Designed: 1 checkpoint discarded at 14:20:11 and restored from its start instead; air not affected. This is a bug in the graphic or in noPlayout: please send Copy diagnostics.",
    "key": "wording/health.ts#health.CHECKPOINT_DISCARDED",
    "args": [
      "Game clock",
      "14:20:11"
    ],
    "actual": "▲ Game clock · Designed: 1 checkpoint discarded at 14:20:11 and restored from its start instead; air not affected. This is a bug in the graphic or in noPlayout: please send Copy diagnostics.",
    "renderer": "web/ui/health/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E148",
    "ref": "§6 overdue checkpoint",
    "spec": "▲ Game clock · Designed: no checkpoint for 45 s (it's busy); restore would replay more.",
    "key": "wording/health.ts#health.CHECKPOINT_OVERDUE",
    "args": [
      "Game clock",
      45
    ],
    "actual": "▲ Game clock · Designed: no checkpoint for 45 s (it's busy); restore would replay more.",
    "renderer": "web/ui/health/recovery.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E149",
    "ref": "§6 nondeterministic graphic",
    "spec": "▲ Ticker drew differently in two copies twice; it's treated as 'may differ' after a failover.",
    "key": "-",
    "args": [],
    "actual": null,
    "renderer": "missing",
    "status": "missing",
    "note": "No exact wording key/renderer found. Engine fidelity may still degrade; this sentence is missing."
  },
  {
    "id": "E150",
    "ref": "§6 standby event",
    "spec": "Main standby ready, not exact: Scorebug clock (8 min 2 s), Ticker item",
    "key": "wording/health.ts#health.EVENT_STANDBY_INEXACT",
    "args": [
      "Main",
      "Scorebug clock (8 min 2 s), Ticker item"
    ],
    "actual": "Main standby ready, not exact: Scorebug clock (8 min 2 s), Ticker item",
    "renderer": "web/ui/health/events.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E151",
    "ref": "§6 failover event",
    "spec": "Main switched to standby in 0.2 s: renderer stopped responding",
    "key": "wording/health.ts#health.EVENT_FAILOVER",
    "args": [
      "Main",
      "0.2",
      "renderer stopped responding"
    ],
    "actual": "Main switched to standby in 0.2 s: renderer stopped responding",
    "renderer": "web/ui/health/events.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E152",
    "ref": "§6 NDI event",
    "spec": "NDI output restarted: a sender stopped responding",
    "key": "wording/health.ts#health.EVENT_OUTPUT_RESTARTED",
    "args": [
      "a sender stopped responding"
    ],
    "actual": "NDI output restarted: a sender stopped responding",
    "renderer": "web/ui/health/events.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E153",
    "ref": "§6 cant-draw event",
    "spec": "Renderer can't draw (3 tries)",
    "key": "wording/health.ts#health.EVENT_CANT_DRAW",
    "args": [
      "Main",
      3
    ],
    "actual": "Main: renderer can't draw (3 tries)",
    "renderer": "web/ui/health/events.ts",
    "status": "mismatched",
    "note": "Example and main differ in channel prefix/case."
  },
  {
    "id": "E154",
    "ref": "§6 unknown Take ID event",
    "spec": "Remote: Take ID 47 not found (nothing taken)",
    "key": "wording/health.ts#health.EVENT_UNKNOWN_TAKE_ID",
    "args": [
      47
    ],
    "actual": "Remote: Take ID 47 not found (nothing taken)",
    "renderer": "web/ui/health/events.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E155",
    "ref": "§6 runtime event",
    "spec": "NDI Runtime found (Check again); outputs starting",
    "key": "wording/health.ts#health.EVENT_RUNTIME_FOUND",
    "args": [],
    "actual": "NDI Runtime found (Check again); outputs starting",
    "renderer": "web/ui/health/events.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E156",
    "ref": "§6 remote clock action event",
    "spec": "Set clock on 10 Scorebug (game 7:43). Air set; note stays until re-take",
    "key": "-",
    "args": [],
    "actual": null,
    "renderer": "missing",
    "status": "missing",
    "note": "Current RemoteStats stores request/action text, not this contextual explanatory sentence."
  },
  {
    "id": "E157",
    "ref": "§6 renderer restarted event",
    "spec": "Main renderer restarted (no heartbeat for 2 s); graphics restored",
    "key": "wording/health.ts#health.EVENT_RENDERER_RESTARTED",
    "args": [
      "Main"
    ],
    "actual": "Main renderer restarted; graphics restored",
    "renderer": "web/ui/health/events.ts",
    "status": "mismatched",
    "note": "Generic event omits the reason; no new 2 s assertion or fabricated reason is added."
  },
  {
    "id": "E158",
    "ref": "§2.7 duplicate Take ID",
    "spec": "10 is already Scorebug.",
    "key": "rust:crates/noplayout-core/src/show/model.rs#{number} is already {holder_name}.",
    "args": [
      10,
      "Scorebug"
    ],
    "actual": "10 is already Scorebug.",
    "renderer": "web/ui/playout/rundown/InlineEdit.svelte; web/ui/playout/rundown/Rundown.svelte",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E159",
    "ref": "§2.10 remote missing item",
    "spec": "No item 47 in this show",
    "key": "rust:crates/noplayout-core/src/playout/error.rs#No item {n} in this show",
    "args": [
      47
    ],
    "actual": "No item 47 in this show",
    "renderer": "web/ui/settings/Remote.svelte; web/ui/playout/actions.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E160",
    "ref": "§2.10 remote off-air item",
    "spec": "10 Scorebug isn't on air",
    "key": "rust:crates/noplayout-core/src/playout/error.rs#{item} isn't on air",
    "args": [
      "10 Scorebug"
    ],
    "actual": "10 Scorebug isn't on air",
    "renderer": "web/ui/settings/Remote.svelte; web/ui/playout/actions.ts",
    "status": "tested",
    "note": ""
  },
  {
    "id": "E161",
    "ref": "§0.2 output reason",
    "spec": "Video Board · NDI Runtime not installed",
    "key": "wording/shell.ts#shell.LIGHT_REASON",
    "args": [
      "Video Board",
      "NDI Runtime not installed"
    ],
    "actual": "Video Board · NDI Runtime not installed",
    "renderer": "web/ui/shell/TopBar.svelte",
    "status": "untested",
    "note": "TopBar renders name · reason inline rather than consuming this formatter. The unused key is protected, but not claimed as a tested key-to-screen path."
  },
  {
    "id": "E162",
    "ref": "§6 full late-frame hover",
    "spec": "A frame took 300 ms to send at 14:31:02 (limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.",
    "key": "health.ts#senderHover",
    "args": [
      {
        "state": "slow",
        "detail": "A frame took 300 ms to send at 14:31:02"
      }
    ],
    "actual": "A frame took 300 ms to send at 14:31:02 (limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.",
    "renderer": "web/ui/HealthPanel.svelte; web/ui/health/Health.svelte",
    "status": "tested",
    "note": ""
  }
]
```
