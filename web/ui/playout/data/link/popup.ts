// Keep anchored popups out of scrolling-panel clipping. One local DOM action, no transport listener.
import { FIELD_CANCEL } from '../../../lib/field-keys.ts';
export function popup(node: HTMLElement, close: () => void) {
  const parent = node.parentElement;
  const previous = document.activeElement as HTMLElement | null;
  const position = () => {
    if (!node.isConnected || !parent) return;
    const anchor = parent.getBoundingClientRect(), box = node.getBoundingClientRect();
    node.style.position = 'fixed'; node.style.bottom = 'auto'; node.style.right = 'auto';
    node.style.left = `${Math.max(16, Math.min(anchor.left, window.innerWidth - box.width - 16))}px`;
    const top = node.hasAttribute('data-popup-above') ? anchor.top - box.height - 4 : anchor.bottom + 4;
    node.style.top = `${Math.max(16, Math.min(top, window.innerHeight - box.height - 32))}px`;
  };
  const outside = (e: PointerEvent) => { if (e.target instanceof Node && !parent?.contains(e.target)) close(); };
  const cancel = () => close();
  queueMicrotask(position);
  const resize = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(position);
  resize?.observe(node);
  document.addEventListener('pointerdown', outside, true);
  node.addEventListener(FIELD_CANCEL, cancel, true);
  window.addEventListener('resize', position);
  return { destroy() { resize?.disconnect(); document.removeEventListener('pointerdown', outside, true); node.removeEventListener(FIELD_CANCEL, cancel, true); window.removeEventListener('resize', position); queueMicrotask(() => { if (previous?.isConnected) previous.focus(); }); } };
}
