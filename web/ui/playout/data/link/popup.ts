// Keep anchored popups out of scrolling-panel clipping. One local DOM action, no transport listener.
import { FIELD_CANCEL } from '../../../lib/field-keys.ts';
export function popup(node: HTMLElement, close: () => void, point?: () => { left: number; top: number; bottom: number }) {
  const parent = node.parentElement;
  const previous = document.activeElement as HTMLElement | null;
  const position = () => {
    if (!node.isConnected || !parent) return;
    node.setAttribute('data-playout-popup', '');
    node.style.overflowY = node.classList.contains('picker') ? 'hidden' : 'auto';
    const anchor = point?.() ?? parent.getBoundingClientRect();
    const transport = document.querySelector('[data-testid="transport"]')?.getBoundingClientRect();
    const bottom = Math.min(window.innerHeight - 16, transport ? transport.top - 16 : window.innerHeight - 16);
    node.style.position = 'fixed'; node.style.bottom = 'auto'; node.style.right = 'auto';
    // Size against the entire safe area when neither side fits; lists flex and scroll inside it.
    node.style.maxHeight = `${Math.max(0, bottom - 16)}px`;
    const box = node.getBoundingClientRect();
    node.style.left = `${Math.max(16, Math.min(anchor.left, window.innerWidth - box.width - 16))}px`;
    const below = anchor.bottom + 4, above = anchor.top - box.height - 4;
    const top = node.hasAttribute('data-popup-above') && above >= 16 ? above
      : below + box.height <= bottom ? below : above >= 16 ? above : bottom - box.height;
    node.style.top = `${Math.max(16, top)}px`;
  };
  const outside = (e: PointerEvent) => { if (e.target instanceof Node && !(point ? node : parent)?.contains(e.target)) close(); };
  const cancel = () => close();
  queueMicrotask(position);
  const resize = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(position);
  resize?.observe(node);
  document.addEventListener('pointerdown', outside, true);
  node.addEventListener(FIELD_CANCEL, cancel, true);
  const scrolled = (e: Event) => { if (e.target instanceof Node && !node.contains(e.target)) position(); };
  window.addEventListener('scroll', scrolled, true);
  window.addEventListener('resize', position);
  return { destroy() { window.removeEventListener('scroll', scrolled, true); resize?.disconnect(); document.removeEventListener('pointerdown', outside, true); node.removeEventListener(FIELD_CANCEL, cancel, true); window.removeEventListener('resize', position); queueMicrotask(() => { if (previous?.isConnected) previous.focus(); }); } };
}
