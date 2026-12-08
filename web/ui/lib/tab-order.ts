// Tab and Shift+Tab move through every control in the window, buttons included, on every
// platform. WKWebView follows the macOS "Keyboard navigation" setting: with it off (the
// default) Tab visits text fields only and with it on Option+Tab does, so an operator could
// not reach a graphic's custom actions ("Start clock") from the keyboard (mini keys run
// m1-501). The modal dialogs already cycle Tab themselves and stop the event first; this is
// the same rule for the main window. Option+Tab behaves as Tab.

const FOCUSABLE = [
  'button:not([disabled])',
  'a[href]',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

function shown(el: HTMLElement): boolean {
  if (el.closest('[inert], [hidden], [aria-hidden="true"]')) return false;
  // checkVisibility covers display:none ancestors (WebKit 17.4+); jsdom lacks it.
  if (typeof el.checkVisibility === 'function') return el.checkVisibility({ visibilityProperty: true });
  const style = getComputedStyle(el);
  return style.display !== 'none' && style.visibility !== 'hidden';
}

/** The window's Tab order: DOM order (the UI sets no positive tabindex). */
export function tabOrder(root: ParentNode = document): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(shown);
}

export function nextFocus(order: HTMLElement[], current: Element | null, back: boolean): HTMLElement | null {
  if (!order.length) return null;
  const at = current ? order.indexOf(current as HTMLElement) : -1;
  if (at < 0) return back ? order[order.length - 1] : order[0];
  return order[(at + (back ? order.length - 1 : 1)) % order.length];
}

export function installTabOrder(target: Window, trace?: (line: string) => void): () => void {
  const onKeydown = (e: KeyboardEvent) => {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey) return;
    if (e.key !== 'Tab' && !(e.key === 'Enter' && e.shiftKey && !e.altKey)) return;
    // Modal dialogs keep their own Tab cycle (playout/Modal.svelte, shell/Dialogs.svelte).
    if (target.document.querySelector('[aria-modal="true"]')) return;
    const active = target.document.activeElement;
    if (e.key === 'Enter') {
      // Shift+Enter presses the focused button (ADR 0135): plain Enter and Space stay the
      // Take ID cue and TAKE wherever focus is. Handled here, once, not by WebKit's keypress.
      if (!(active instanceof HTMLButtonElement) || active.disabled) return;
      e.preventDefault();
      // One press per physical press (ADR 0130 "Held keys"): the auto-repeat of a held
      // Shift+Enter is consumed, never a second click.
      if (e.repeat) return;
      trace?.(`press BUTTON ${label(active)}`);
      active.click();
      return;
    }
    const next = nextFocus(tabOrder(target.document), active, e.shiftKey);
    if (!next) return;
    e.preventDefault();
    next.focus();
    trace?.(`focus ${next.tagName} ${label(next)}`);
  };
  target.addEventListener('keydown', onKeydown);
  return () => target.removeEventListener('keydown', onKeydown);
}

function label(el: Element): string {
  return (el.getAttribute('aria-label') ?? el.textContent ?? '').trim().slice(0, 40);
}
