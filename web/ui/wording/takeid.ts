// Every on-screen string of the Take ID zone (ADR 0131 / ADR-I). Verbatim from UI.md §2.7 and
// the locked tokens' "Take ID zone" table (visual/design-tokens.md rev 2); the "● !" glyph of
// the unknown state is drawn, not text. `wording.test.ts` snapshots this list for Usopp's card.

export const takeid = {
  /** Caps label above the zone. */
  LABEL: 'CUE BY TAKE ID',
  /** The number box while nothing is typed. */
  BOX_EMPTY: '#',

  // Empty
  EMPTY_STATUS: 'Type a number',
  EMPTY_HINT: 'Enter cues it on Preview',

  // Typing (pending)
  TYPED: (digits: string) => `Typed ${digits} · not cued`,
  TYPING_HINT: 'Enter cues · Esc clears',
  /** Space pressed while digits are pending: the hint line changes, nothing is taken. */
  SPACE_IGNORED: 'Space ignored: Enter first',

  // WORDING: Usopp to confirm (D6: acknowledgement is not authoritative tally).
  CUEING: (takeId: number) => `cueing ${takeId}…`,

  // Just cued (after Enter)
  CUED: (takeId: number) => `✓ ${takeId} cued`,
  CUED_HINT: 'Space takes it',

  // Unknown number (also a Take ID key that points nowhere, m4-wording §2)
  UNKNOWN: (digits: string) => `No item ${digits}`,
  UNKNOWN_NAME: 'Nothing was cued',
  UNKNOWN_HINT: 'Esc clears',
} as const;
