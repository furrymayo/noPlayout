// Times as the screens show them (m4-wording: `14:52:30` today, `5 Dec 22:14` otherwise;
// UI.md §0.2 clock 24 h with seconds, 12 h as a Settings option). Local time, never Unix ms
// on screen (§0.4).

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const two = (n: number) => String(n).padStart(2, '0');

/** The top-bar clock: "14:32:07" or "2:32:07 PM". */
export function clock(d: Date, hour24: boolean): string {
  const s = two(d.getSeconds());
  const m = two(d.getMinutes());
  if (hour24) return `${two(d.getHours())}:${m}:${s}`;
  const h = d.getHours();
  const h12 = h % 12 === 0 ? 12 : h % 12;
  return `${h12}:${m}:${s} ${h < 12 ? 'AM' : 'PM'}`;
}

/** "14:52:30" today, "5 Dec 22:14" on another day. `when` is Unix ms or an ISO string. */
export function when(value: number | string, now: Date = new Date()): string {
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return '';
  const sameDay =
    d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth() && d.getDate() === now.getDate();
  if (sameDay) return `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
  return `${d.getDate()} ${MONTHS[d.getMonth()]} ${two(d.getHours())}:${two(d.getMinutes())}`;
}
