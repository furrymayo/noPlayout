// Every on-screen string of the Output Setup wizard (ADR 0131 / ADR-I; UI.md rev 4 §1, §1.5;
// mockups r3 p.3–7, r4 p.12–13; Usopp's M4 wording pass `design/m4-wording.md` §2 "Wizard").
// UI.md text verbatim where it exists; mockup-drawn text carries its page; the rest is marked.

export const setup = {
  TITLE: 'Output setup',
  /** r4 p.12 top bar: "First launch". */
  FIRST_LAUNCH: 'First launch',
  STEP_OF: (n: number, of: number) => `Step ${n} of ${of}`,

  // Stepper (UI.md §1).
  STEP_FORMAT: 'Format',
  STEP_CHANNELS: 'Channels',
  STEP_OUTPUTS: 'Outputs',
  STEP_TEST: 'Test',
  /** r4 p.12: a done step carries its result, "Format · 1080p59.94", "Channels · 2". */
  STEP_DONE: (step: string, result: string) => `${step} · ${result}`,

  // ① Format (UI.md §1.1).
  FORMAT_QUESTION: 'What video format does your switcher or encoder run?',
  FORMAT_HELP: 'Match the format of the system the graphics go into. You can change it later in Settings → Outputs.',
  FORMAT_INTERLACED: 'Interlaced formats are not supported',
  FORMAT_FAMILY_5994: '59.94 / 29.97 family', // r3 p.3
  FORMAT_FAMILY_50: '50 / 25 family', // r3 p.3
  FORMAT_DEFAULT_TAG: 'default', // r3 p.3
  FORMAT_GPU_TAG: 'needs a strong GPU',

  // ② Channels (UI.md §1.2).
  CHANNELS_TITLE: 'Channels', // r3 p.4
  CHANNELS_HELP: 'Channels are separate graphics feeds. Most shows need one.',
  CHANNEL_NAME_LABEL: 'Channel name',
  CHANNEL_DEFAULT_NAME: 'Main',
  /** "Channel 2" (UI.md §1.2: the second channel's default name). */
  CHANNEL_NEW_NAME: (n: number) => `Channel ${n}`,
  CHANNEL_PLACEHOLDER: 'Video Board',
  CHANNEL_REMOVE: 'Remove', // r3 p.4 "✕ Remove"
  ADD_CHANNEL: '+ Add channel',
  UP_TO_FOUR: 'Up to 4 channels',
  /** r3 p.4 inline error. */
  NAME_TAKEN: (name: string) => `Another channel is already called "${name}".`,
  NAME_EMPTY: 'Enter a name.',
  CHANNELS_FORMAT_NOTE: 'All channels use the format from step 1',

  // ③ Outputs (UI.md §1.3 rev 4).
  OUTPUTS_QUESTION: 'How should each channel send its graphics?',
  OUTPUTS_HELP: 'Each channel is an NDI® source on your network. You can change this later in Settings → Outputs.',
  NDI_OUTPUT_FIRST: 'NDI® output',
  NDI_OUTPUT: 'NDI output',
  NDI_LINK: 'ndi.video ↗',
  WAITS_FOR_RUNTIME: '▲ Waits for the NDI Runtime · settings below are kept',
  SOURCE_NAME: 'Source name',
  KEY_AND_FILL: 'Key and fill',
  MODE_FILL_ALPHA: 'Fill + Alpha: one source with key',
  MODE_FILL_ALPHA_HINT: '(most switchers, OBS, vMix)',
  MODE_SEPARATE: 'Separate Fill & Key: two sources',
  FILL_TYPE: 'Fill type',
  FILL_TYPE_SEPARATE: 'FILL type',
  FILL_SHAPED: 'Shaped (premultiplied)',
  FILL_UNSHAPED: 'Unshaped (straight)',
  /** r4 p.12 "· default for Separate"; r3 p.5 "default · what NDI® expects". */
  FILL_DEFAULT_SEPARATE: 'default for Separate',
  FILL_DEFAULT_FILL_ALPHA: 'default · what NDI® expects',
  FILL_SHAPED_HINT: 'Choose Shaped only if your receiver expects premultiplied NDI.',
  FILL_CONFIRM_SWITCHER: "Confirm on your switcher: if the graphic's edges look dark or haloed, pick Unshaped.",
  ADVANCED: 'Advanced',
  /** r4 p.12 collapsed: "▸ Advanced · Fill type: Unshaped (straight)". */
  ADVANCED_FILL_SUMMARY: (fill: string) => `Fill type: ${fill}`,
  NO_OUTPUT: (channel: string) => `Turn on at least one output for ${channel}`,
  SOURCE_NAME_TAKEN: 'Another channel already uses this name.',
  SOURCE_NAME_EMPTY: 'Enter a name.',

  // Runtime box (UI.md §1.5, rev 4).
  RUNTIME_FOUND_WIZARD: (channels: string) => `NDI® Runtime found. ${channels} will send when you finish.`,

  // ④ Test (UI.md §1.4).
  SEND_TEST_PATTERN: '▶ Send test pattern',
  STOP_TEST_PATTERN: '■ Stop test pattern',
  TEST_RUNS_EVERYWHERE: 'Runs on every channel', // r4 p.13
  TEST_NOTHING_TITLE: 'Nothing to test until the NDI Runtime is installed.',
  TEST_NOTHING_HELP:
    'The pattern below is drawn by noPlayout, so you can see the graphics engine works. It reaches your switcher once the runtime is installed.',
  TEST_FOOTER_NO_RUNTIME:
    'Finish is always available. Channels start sending when Check again finds the runtime, or at the next start.',
  /** r3 p.6 under the button. */
  TEST_HELP: 'Bars, an alpha ramp and a moving box on every enabled output. Check them on your switcher or monitor.',
  WAITING_WHAT_TO_DO: 'Open the source on your switcher or in NDI Studio Monitor (ndi.video/tools ↗).',
  NDI_TOOLS_URL: 'https://ndi.video/tools',
  NDI_TOOLS_LINK: 'ndi.video/tools ↗',
  /** r3 p.6: the what-to-do line under a red NDI row whose reason is a name clash. */
  ERROR_NAME_WHAT_TO_DO: 'Another computer uses this name. Go Back and change the source name.',
  TEST_ROW_KIND: 'NDI',
  /** The test-pattern request failed (r3 p.6 has no words: the row shows the engine's reason). */
  TEST_PATTERN_FAILED: "The test pattern couldn't be started. Try again.", // WORDING: Usopp to confirm
  THUMBNAIL_CONNECTING: (channel: string) => `Connecting to ${channel}'s renderer…`,

  // Footer (UI.md §1).
  BACK: 'Back',
  NEXT: 'Next ▸',
  FINISH: 'Finish',
  SKIP: 'Skip for now',
  SKIP_NOTE: 'leaves Main with NDI output on', // r4 p.12
  CANCEL: 'Cancel',
  /** m4-wording §2 Wizard: toast on Skip for now. */
  SKIP_TOAST: (channel: string, source: string) =>
    `${channel} sends as the NDI® source ${source}. Change it any time in ⚙ → Output setup…`,
  SKIP_TOAST_NO_RUNTIME: (channel: string, source: string) =>
    `${channel} sends as ${source} once the NDI® Runtime is installed. Change it any time in ⚙ → Output setup…`,
  CANCEL_TITLE: 'Discard your Output setup changes?',
  CANCEL_BODY: "What's running now stays as it is.",
  KEEP_EDITING: 'Keep editing',
  DISCARD: 'Discard',
  /** r3 p.7: re-running setup with graphics on air. */
  ON_AIR_NOTE: (channels: string) =>
    `Graphics are on air on ${channels}. Changes are applied when you press Next on the Outputs step; you'll be asked before any channel restarts.`, // WORDING: Usopp to confirm (r3 p.7 says "when you press Finish"; the Test step needs the outputs running)
  APPLIED_TOAST: 'Settings applied',
} as const;
