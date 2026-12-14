// Test-only DOM gestures. No store imports, API authoring, eval or reducer access (ADR 0166).
export type Action = (
  | { kind: 'click'; target: string }
  | { kind: 'input'; target: string; value: string }
  | { kind: 'check' | 'expectChecked'; target: string; checked: boolean }
  | { kind: 'expectValue'; target: string; value: string }
  | { kind: 'key'; target: string; code: string; key: string }
  | { kind: 'drag'; target: string; from: [number, number]; to: [number, number] }
  | { kind: 'expect'; target: string; text: string }) & {scope?:string};
export interface Row {
  index: number; target: string; kind: Action['kind']; status: 'passed' | 'failed';
  elapsedMs: number; observed: string; reason?: string;
}
const delay = () => new Promise<void>((resolve) => setTimeout(resolve, 20));
export function locate(target: string, prefix = false): HTMLElement[] {
  const parts=target.split('::');
  if(parts.length>2 || parts.some(p=>!p))return [];
  let root:ParentNode=document;
  if(parts.length===2){
    const scopes=[...document.querySelectorAll<HTMLElement>('[data-testid]')].filter(el=>el.dataset.testid===parts[0]);
    if(scopes.length!==1)return [];
    root=scopes[0];
  }
  const id=parts.at(-1)!;
  return [...root.querySelectorAll<HTMLElement>('[data-testid]')].filter(el=>prefix?el.dataset.testid?.startsWith(id):el.dataset.testid===id);
}
function control(target: string): HTMLElement | undefined {
  // Attribute equality avoids interpreting scenario ids as CSS selectors.
  const matches = locate(target);
  if (matches.length !== 1) return;
  const el = matches[0];
  if (el.closest('[hidden], [inert], [aria-hidden="true"]') || el.matches(':disabled') || el.getAttribute('aria-disabled') === 'true') return;
  const style = getComputedStyle(el);
  if (style.display === 'none' || style.visibility === 'hidden') return;
  return el;
}
export async function run(actions: readonly Action[], waitMs = 5000): Promise<Row[]> {
  const rows: Row[] = [];
  for (const [index, action] of actions.entries()) {
    const started = performance.now();
    let el: HTMLElement | undefined;
    while (!(el = control(action.scope?`${action.scope}::${action.target}`:action.target)) && performance.now() - started < waitMs) await delay();
    if (!el) {
      rows.push({ index, target: action.target, kind: action.kind, status: 'failed', elapsedMs: performance.now() - started, observed: '', reason: 'control unavailable or ambiguous' });
      break;
    }
    try {
      el.focus();
      switch (action.kind) {
        case 'click': {
          if (el instanceof HTMLDetailsElement) {
            const summary = el.querySelector(':scope > summary');
            if (!(summary instanceof HTMLElement)) throw new Error('details summary missing');
            summary.click();
          } else el.click();
          break;
        }
        case 'input': {
          if (el instanceof HTMLSelectElement && ![...el.options].some(option => option.value === action.value && !option.disabled)) throw new Error('requested option unavailable');
          const proto = el instanceof HTMLInputElement ? HTMLInputElement.prototype : el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : el instanceof HTMLSelectElement ? HTMLSelectElement.prototype : undefined;
          if (!proto) throw new Error('not an input control');
          Object.getOwnPropertyDescriptor(proto, 'value')!.set!.call(el, action.value);
          el.dispatchEvent(new Event('input', { bubbles: true }));
          el.dispatchEvent(new Event('change', { bubbles: true }));
          break;
        }
        case 'check':
          if(!(el instanceof HTMLInputElement)||el.type!=='checkbox')throw new Error('not a checkbox');
          if(el.checked!==action.checked)el.click();
          if(el.checked!==action.checked)throw new Error('checkbox outcome differs');
          break;
        case 'expectChecked':
          if(!(el instanceof HTMLInputElement)||el.type!=='checkbox'||el.checked!==action.checked)throw new Error('checkbox outcome differs');
          break;
        case 'expectValue':
          if(!(el instanceof HTMLInputElement||el instanceof HTMLTextAreaElement||el instanceof HTMLSelectElement)||el.value!==action.value)throw new Error('input value outcome differs');
          break;
        case 'key':
          for (const type of ['keydown', 'keyup']) el.dispatchEvent(new KeyboardEvent(type, { key: action.key, code: action.code, bubbles: true, cancelable: true }));
          break;
        case 'drag': {
          const box = el.getBoundingClientRect();
          if (box.width <= 0 || box.height <= 0) throw new Error('empty pointer target');
          for (const [type, point] of [['pointerdown', action.from], ['pointermove', action.to], ['pointerup', action.to]] as const) {
            if (point.some((v) => !Number.isFinite(v) || v < 0 || v > 1)) throw new Error('pointer outside normalized bounds');
            el.dispatchEvent(new PointerEvent(type, { pointerId: 1, isPrimary: true, pointerType: 'mouse', button: 0, buttons: type === 'pointerup' ? 0 : 1, clientX: box.left + point[0] * box.width, clientY: box.top + point[1] * box.height, bubbles: true, cancelable: true }));
          }
          break;
        }
        case 'expect':
          while (!el.textContent?.includes(action.text) && performance.now() - started < waitMs) await delay();
          if (!el.textContent?.includes(action.text)) throw new Error('visible outcome differs');
          break;
      }
      await delay();
      rows.push({ index, target: action.target, kind: action.kind, status: 'passed', elapsedMs: performance.now() - started, observed: (el.textContent ?? '').slice(0, 256) });
    } catch (e) {
      rows.push({ index, target: action.target, kind: action.kind, status: 'failed', elapsedMs: performance.now() - started, observed: '', reason: e instanceof Error ? e.message : 'gesture failed' });
      break;
    }
  }
  return rows;
}
