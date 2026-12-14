// happy-dom 21's :checked matches INPUT only; native browsers also match OPTION.
// Svelte 5 bind:select uses querySelector(':checked'). This test-only adapter models
// that missing browser behaviour without changing either production controls or deps.
import { vi } from 'vitest';
export function nativeSelects(): void {
  const original = HTMLSelectElement.prototype.querySelector;
  vi.spyOn(HTMLSelectElement.prototype, 'querySelector').mockImplementation(function(this: HTMLSelectElement, selector: string) {
    return selector === ':checked' ? [...this.options].find(o => o.selected) ?? null : original.call(this, selector);
  } as typeof original);
}
