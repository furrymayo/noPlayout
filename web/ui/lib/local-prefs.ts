// This-computer UI memory only. Never let unavailable/corrupt storage break playout.
export type Preference = 'variables-collapsed' | `more-fields.${string}` | `first-link.${string}`;
export function readPreference(key: Preference): boolean | undefined {
  try { const v: unknown = JSON.parse(localStorage.getItem(`noplayout.s1.${key}`) ?? 'null'); return typeof v === 'boolean' ? v : undefined; } catch { return undefined; }
}
export function writePreference(key: Preference, value: boolean): void {
  try { localStorage.setItem(`noplayout.s1.${key}`, JSON.stringify(value)); } catch { /* private/storage-full */ }
}
