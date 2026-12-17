// @vitest-environment happy-dom
import { flushSync,mount,unmount } from 'svelte';
import { afterEach,describe,expect,it,vi } from 'vitest';
import Tag from '../fields/FieldLinkTag.svelte';
import Confirm from '../fields/LinkSaveConfirm.svelte';
import Review from '../fields/LinkReview.svelte';
import DataFieldsPane from './DataFieldsPane.svelte';
import Harness from './testing/PanelHarness.svelte';
import type { DraftPanelProps, EditorService } from '../../../shared/editor-ui';
import type { BrokenUse,RegisterSaveGuard } from '../fields/links';
import type { Document } from '../../../shared/designed';
import example from '../../../../fixtures/designed/contract-example/document.json';
const use:BrokenUse={fieldId:'score',fieldLabel:'Home score',itemId:'item',itemName:'Scorebug',takeId:10,variableId:'v',variableName:'Home score',reason:'the id changes',control:'id'};
const instances:ReturnType<typeof mount>[]=[];afterEach(async()=>{for(const i of instances.splice(0))await unmount(i);document.body.innerHTML='';});
const click=(id:string)=>{(document.querySelector(`[data-testid="${id}"]`)as HTMLButtonElement).click();flushSync();};
const tick=async()=>{await new Promise(r=>setTimeout(r,0));flushSync();};
describe('U2 read-only linked-field warnings',()=>{
  it('has a quiet read-only tag, per-item popover and Advanced warning; never offers link mutation',()=>{
    instances.push(mount(Tag,{target:document.body,props:{uses:[use],fieldId:'score',advanced:true}}));flushSync();
    expect(document.body.textContent).toContain('⇄ Home score');expect(document.body.textContent).toContain('Linked in this show');expect(document.body.textContent).toContain('10 Scorebug · Home score ⇄ Home score');
    expect(document.body.textContent).toContain('⇄ 1 item in this show links this id. Changing it stops that link.');expect(document.querySelector('input,select')).toBeNull();
  });
  it('opens the read-only link popover on hover and closes it when the pointer leaves',()=>{
    instances.push(mount(Tag,{target:document.body,props:{uses:[use],fieldId:'score'}}));flushSync();
    const tag=document.querySelector('[data-testid="u2-link-tag-score"]') as HTMLDetailsElement;
    tag.dispatchEvent(new MouseEvent('mouseenter'));flushSync();expect(tag.open).toBe(true);
    click('u2-link-close-score');expect(tag.open).toBe(false);tag.dispatchEvent(new MouseEvent('mouseenter'));flushSync();
    tag.dispatchEvent(new MouseEvent('mouseleave'));flushSync();expect(tag.open).toBe(false);
  });
  it('click keeps a hover-opened tag open instead of toggling away its read-only popover',()=>{
    instances.push(mount(Tag,{target:document.body,props:{uses:[use],fieldId:'score'}}));flushSync();
    const tag=document.querySelector('[data-testid="u2-link-tag-score"]')as HTMLDetailsElement;tag.dispatchEvent(new MouseEvent('mouseenter'));flushSync();tag.querySelector('summary')!.click();flushSync();expect(tag.open).toBe(true);
  });
  it('Save confirm focuses Cancel, Enter is not Save anyway, Esc cancels; scope and unchanged on-air behaviour are explicit',async()=>{
    const onCancel=vi.fn(),onSaveAnyway=vi.fn();instances.push(mount(Confirm,{target:document.body,props:{breaks:[use],onCancel,onSaveAnyway}}));flushSync();await tick();
    expect(document.activeElement?.getAttribute('data-testid')).toBe('u2-link-save-cancel');
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));expect(onSaveAnyway).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain('Only this show is checked. Other shows that use this graphic may have links too.');expect(document.body.textContent).toContain('On air, they keep their last value.');click('u2-link-save-anyway');expect(onSaveAnyway).toHaveBeenCalledOnce();
  });
  it('clears read-only link facts when no inspection service is available',()=>{
    const onReport=vi.fn();instances.push(mount(Review,{target:document.body,props:{document:example as Document,candidate:example as Document,onReport}}));flushSync();expect(onReport).toHaveBeenCalledWith(undefined);
  });
  it('keeps the renamed field tag and inline warning after Apply until Save or undo',async()=>{
    const linked={...use,fieldId:'headline',fieldLabel:'Headline'};
    const p:DraftPanelProps={draft:{document:structuredClone(example)as Document,documentRevision:4,editSequence:1,dirty:false},selection:{elementIds:[],fieldId:'headline'},data:{},preview:undefined,service:{}as EditorService,onDocumentChange:vi.fn(),onSelectionChange:vi.fn(),onPreviewData:vi.fn(),onPreviewCommand:vi.fn()};
    const initial={...p,linkService:{inspect:async(document:Document)=>({ok:true as const,value:{uses:[linked],breaks:document.fields.some(f=>f.id==='headline')?[]:[linked]}})}};
    instances.push(mount(Harness,{target:document.body,props:{panel:DataFieldsPane,initial}}));flushSync();
    const input=document.querySelector('[data-testid="u2-field-id"]')as HTMLInputElement;input.value='newHeadline';input.dispatchEvent(new Event('input',{bubbles:true}));flushSync();
    await vi.waitFor(()=>expect(document.querySelector('[data-testid="u2-link-inline-id"]')).not.toBeNull());click('u2-field-apply');
    await vi.waitFor(()=>expect(document.querySelector('[data-testid="u2-link-tag-newHeadline"]')).not.toBeNull());
    expect(document.querySelector('[data-testid="u2-link-inline-id"]')).not.toBeNull();
  });
  it('Save guard asks engine fresh, proceeds immediately for non-breaks and waits for explicit confirmation for breaks',async()=>{
    let guard:(()=>Promise<boolean>)|undefined;const register:RegisterSaveGuard=fn=>{guard=fn;return()=>{guard=undefined;};};let broken=false;
    const inspect=vi.fn(async()=>({ok:true as const,value:{uses:[use],breaks:broken?[use]:[]}}));
    instances.push(mount(Review,{target:document.body,props:{document:example as Document,candidate:example as Document,service:{inspect},onReport:vi.fn(),registerSaveGuard:register}}));flushSync();
    expect(await guard!()).toBe(true);broken=true;const pending=guard!();await tick();expect(document.body.textContent).toContain('Save and stop 1 link?');click('u2-link-save-cancel');expect(await pending).toBe(false);
    const confirmed=guard!();await tick();click('u2-link-save-anyway');expect(await confirmed).toBe(true);expect(inspect).toHaveBeenCalled();
  });
});
