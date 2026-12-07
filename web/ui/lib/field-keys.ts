// Local editor notifications from the shell's consumed Enter/Escape. These are DOM
// events, not transport actions; other fields continue committing through blur.
export const FIELD_COMMIT = 'noplayout:field-commit';
export const FIELD_CANCEL = 'noplayout:field-cancel';

export function notifyField(event: KeyboardEvent, type: typeof FIELD_COMMIT | typeof FIELD_CANCEL): void {
  (event.target as EventTarget | null)?.dispatchEvent(new Event(type));
}
