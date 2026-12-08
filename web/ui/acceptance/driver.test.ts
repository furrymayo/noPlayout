// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { run, type Action } from './driver.ts';

describe('M5 DOM driver (logic evidence, not real-window authoring)', () => {
  it('delivers click, native input/change and key gestures through ordinary handlers', async () => {
    document.body.innerHTML = '<button data-testid="add">Add</button><input data-testid="name"><output data-testid="out"></output>';
    const input = document.querySelector('input')!;
    const seen: string[] = [];
    document.querySelector('button')!.onclick = () => seen.push('click');
    input.oninput = () => seen.push(`input:${input.value}`);
    input.onchange = () => seen.push(`change:${input.value}`);
    input.onkeydown = (e) => seen.push(`key:${e.code}`);
    const actions: Action[] = [
      { kind: 'click', target: 'add' }, { kind: 'input', target: 'name', value: 'Player Name' },
      { kind: 'key', target: 'name', code: 'Enter', key: 'Enter' },
    ];
    const rows = await run(actions);
    expect(seen).toEqual(['click', 'input:Player Name', 'change:Player Name', 'key:Enter']);
    expect(rows.map((r) => r.status)).toEqual(['passed', 'passed', 'passed']);
  });
  it('does not click a missing, ambiguous, disabled or hidden control', async () => {
    document.body.innerHTML = '<button data-testid="dup"></button><button data-testid="dup"></button><button data-testid="off" disabled></button><button data-testid="hidden" hidden></button>';
    for (const target of ['absent', 'dup', 'off', 'hidden']) {
      const rows = await run([{ kind: 'click', target }], 1);
      expect(rows[0].status).toBe('failed');
      expect(rows[0].target).toBe(target);
    }
  });
  it('retains the first failure and stops dependent actions', async () => {
    document.body.innerHTML = '<input data-testid="name">';
    const rows = await run([{ kind: 'click', target: 'missing' }, { kind: 'input', target: 'name', value: 'must not run' }], 1);
    expect(rows).toHaveLength(1);
    expect(rows[0].status).toBe('failed');
    expect(document.querySelector('input')!.value).toBe('');
  });
  it('records pointer positions in normalized control coordinates, never document reducers', async () => {
    document.body.innerHTML = '<div data-testid="canvas"></div>';
    const el = document.querySelector('div')!;
    el.getBoundingClientRect = () => ({ left: 10, top: 20, width: 100, height: 200 } as DOMRect);
    const seen: number[][] = [];
    for (const name of ['pointerdown', 'pointermove', 'pointerup']) el.addEventListener(name, (e) => seen.push([(e as PointerEvent).clientX, (e as PointerEvent).clientY]));
    const rows = await run([{ kind: 'drag', target: 'canvas', from: [0.25, 0.25], to: [0.75, 0.75] }]);
    expect(seen).toEqual([[35, 70], [85, 170], [85, 170]]);
    expect(rows[0].status).toBe('passed');
  });
});
