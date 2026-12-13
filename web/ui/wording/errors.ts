// Error words the UI itself needs (ADR 0131 / ADR-I). Engine problems show their `title`
// verbatim (ADR 0125 §1); these cover what the engine cannot say: it did not answer, it is
// not running, or the answer was not a problem document. Texts are Usopp's M4 wording pass
// (design/m4-wording.md §3) where it has them.

export const errors = {
  /** Final (m4-wording §3 ENGINE_NOT_ANSWERING). */
  ENGINE_NOT_ANSWERING: "noPlayout didn't answer in time. Try again.",
  /** Final (m4-wording §3 ENGINE_STOPPED). */
  ENGINE_STOPPED: 'noPlayout has stopped. Restart it to continue.',
  /** Final (m4-wording §3 ENGINE_STARTING, = `http/problem.rs`). */
  ENGINE_STARTING: 'noPlayout is still starting. Try again in a moment.',
  /** A non-problem answer with an error status (never shown with the status code). */
  ANSWER_NOT_UNDERSTOOD: "noPlayout answered, but not in a way this window understands. Try again.", // WORDING: Usopp to confirm
  /** `413` without a problem body (the import cap). */
  REQUEST_TOO_LARGE: 'The request is too large.', // WORDING: Usopp to confirm
  /** An unsent TAKE whose bounded preparation expired. Final (m4-wording §5.1). */
  TAKE_NOT_SENT: "TAKE not sent: noPlayout wasn't ready in time. Press TAKE again.",
  /** The Transport status line for a `held` refusal on a transport route (m4-wording §5.2):
   *  composed here from the press's channel, never from the engine title (W1). */
  TRANSPORT_HELD: (channel: string) => `Not sent: settings for ${channel} are being applied. Try again in a moment.`,
  /** The same line for a press with no single channel: CLEAR ALL, Undo, Redo (Usopp, t_0b5dd061 C). */
  TRANSPORT_HELD_ANY: 'Not sent: settings are being applied. Try again in a moment.',
  /** Settings 428 without a body (If-Match missing: a client bug, shown plainly). */
  READ_SETTINGS_FIRST: 'Read the settings before applying changes.', // WORDING: Usopp to confirm
} as const;

/** "Channel 2" → the channel's name where the UI knows it (m4-wording W1 fallback rule). */
export function channelLabel(id: string, name: string | undefined): string {
  return name ?? `Channel ${id}`;
}
