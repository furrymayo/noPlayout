import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import fixture from '../../fixtures/designed/contract-example/document.json';
import schema from '../../schemas/designed-graphic-v1.schema.json';
import routeSnapshot from '../../fixtures/designed/contracts/routes.json';
import gddSnapshot from '../../fixtures/designed/contracts/gdd-schema.json';
import { gddSchema, forRuntime, propertyKinds, stepCount, type ClockProperties, type ClockValueUnit, type Document, type Property } from '../shared/designed';
import { editorRoutes, type PreviewCommand, type EditorEvent, type ExportChecklist, type CodedMetadata, type EditorRequest, type EditorResponse, type EditorRoute, type CaptureResult, type ExportPreparation, type PreviewStatus, type LibraryRow } from '../shared/editor-api';
import * as editorApi from '../shared/editor-api';
import { createDesignedRuntime } from '../designed/runtime';
import type { DraftPanelProps, EditorSelection, EditorService } from '../shared/editor-ui';
import type { CheckpointResult, DesignedState, RuntimeFactory, HostTiming } from '../designed/runtime-contract';

// Deliberately a checked literal, not `unknown as Document`. Equality below keeps it in sync
// with the actual interchange fixture. JSON imports widen discriminants in TypeScript.
const example = {
  formatVersion: 1, id: 'contract-example', name: 'Contract example',
  raster: { width: 1920, height: 1080, frameRate: { numerator: 60000, denominator: 1001 } },
  elements: [
    { kind: 'group', id: 'root', name: 'Root', transform: { x: 0, y: 0, width: 1920, height: 1080, opacity: 1, rotation: 0, anchorX: 0, anchorY: 0, blend: 'normal' }, bindings: {}, properties: { mask: 'rectangle' } },
    { kind: 'rectangle', id: 'bar', name: 'Bar', parentId: 'root', transform: { x: 0, y: 800, width: 1200, height: 200, opacity: 1, rotation: 0, anchorX: 0, anchorY: 0, blend: 'normal' }, bindings: { x: { fieldId: 'elapsed' } }, properties: { fill: { kind: 'linear', angle: 90, stops: [{ offset: 0, colour: '#123abc' }, { offset: 1, colour: '#000000' }] }, border: { colour: '#ffffff', width: 2 }, radius: 12 } },
    { kind: 'text', id: 'title', name: 'Title', parentId: 'root', transform: { x: 100, y: 820, width: 900, height: 80, opacity: 1, rotation: 0, anchorX: 0, anchorY: 0, blend: 'normal' }, bindings: { text: { fieldId: 'headline' }, colour: { fieldId: 'accent' }, align: { fieldId: 'alignment' } }, properties: { text: 'Home', style: { font: { hash: '2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289', family: 'Barlow' }, fontSize: 48, fontWeight: 700, tracking: 0, align: 'left', shrinkToFit: true, overflow: 'clip', colour: '#ffffff' } } },
    { kind: 'image', id: 'logo', name: 'Logo', parentId: 'root', transform: { x: 1400, y: 800, width: 200, height: 200, opacity: 1, rotation: 0, anchorX: 0, anchorY: 0, blend: 'normal' }, bindings: { assetHash: { fieldId: 'picture' } }, properties: { assetHash: '9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3', fit: 'contain' } },
    { kind: 'clock', id: 'timer', name: 'Clock', parentId: 'root', transform: { x: 100, y: 100, width: 300, height: 80, opacity: 1, rotation: 0, anchorX: 0, anchorY: 0, blend: 'normal' }, bindings: {}, properties: { style: { font: { hash: '2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289', family: 'Barlow' }, fontSize: 48, fontWeight: 700, tracking: 0, align: 'right', shrinkToFit: false, overflow: 'clip', colour: '#ffffff' }, direction: 'down', display: 'm:ss', source: 'data', initialMs: 65000, running: false, valueField: 'elapsed', runningField: 'enabled' } },
    { kind: 'text', id: 'list-title', name: 'List title', parentId: 'root', transform: { x: 100, y: 920, width: 900, height: 80, opacity: 1, rotation: 0, anchorX: 0, anchorY: 0, blend: 'normal' }, bindings: { text: { fieldId: 'names', index: 0 } }, properties: { text: 'Home', style: { font: { hash: '2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289', family: 'Barlow' }, fontSize: 32, fontWeight: 400, tracking: 1, align: 'center', shrinkToFit: false, overflow: 'wrap', colour: '#ffffff' } } },
  ],
  fields: [
    { kind: 'text', id: 'headline', label: 'Headline', required: true, default: 'Home', multiline: false },
    { kind: 'number', id: 'elapsed', label: 'Elapsed milliseconds', required: true, default: 65000, min: 0, max: 120000 },
    { kind: 'boolean', id: 'enabled', label: 'Running', required: false, default: false },
    { kind: 'colour', id: 'accent', label: 'Accent', required: false, default: '#123abc' },
    { kind: 'image', id: 'picture', label: 'Picture', required: false, default: '9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3' },
    { kind: 'choice', id: 'alignment', label: 'Alignment', required: false, default: 'left', choices: [{ value: 'left', label: 'Left' }, { value: 'center', label: 'Center' }, { value: 'right', label: 'Right' }] },
    { kind: 'list', id: 'names', label: 'Names', required: false, items: { kind: 'text', multiline: false }, default: ['Home', 'Away'] },
  ],
  segments: [
    { kind: 'in', id: 'in', durationMs: 500, tracks: [
      { elementId: 'root', property: 'opacity', keyframes: [{ timeMs: 0, value: 0, easing: { kind: 'linear' } }, { timeMs: 500, value: 1, easing: { kind: 'linear' } }] },
      { elementId: 'bar', property: 'x', keyframes: [{ timeMs: 0, value: -1200, easing: { kind: 'ease-out' } }, { timeMs: 500, value: 0, easing: { kind: 'linear' } }] },
    ] },
    { kind: 'step', id: 'step-1', durationMs: 500, tracks: [
      { elementId: 'bar', property: 'x', keyframes: [{ timeMs: 0, value: 0, easing: { kind: 'cubic-bezier', controlPoints: [0.2, 0, 0.8, 1] } }, { timeMs: 500, value: 100, easing: { kind: 'linear' } }] },
      { elementId: 'title', property: 'text', keyframes: [{ timeMs: 0, value: 'Away', easing: { kind: 'snap' } }] },
    ] },
    { kind: 'out', id: 'out', durationMs: 500, tracks: [{ elementId: 'root', property: 'opacity', keyframes: [{ timeMs: 0, value: 1, easing: { kind: 'ease-in-out' } }, { timeMs: 500, value: 0, easing: { kind: 'linear' } }] }] },
  ],
  updateTransitions: [{ fieldId: 'headline', segmentId: 'step-1', durationMs: 200, tracks: [{ elementId: 'root', property: 'opacity', keyframes: [{ timeMs: 0, value: 0.5, easing: { kind: 'linear' } }, { timeMs: 200, value: 1, easing: { kind: 'linear' } }] }] }],
  actions: [{ kind: 'jumpToSegment', id: 'show-step', name: 'Show step', segmentId: 'step-1' }, { kind: 'setField', id: 'set-headline', name: 'Set headline', fieldId: 'headline', value: 'Away' }],
  assets: { '9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3': { mediaType: 'image/png', extension: 'png' } },
  fonts: [{ hash: '2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289', family: 'Barlow', style: 'normal', weight: 700, mediaType: 'font/woff2', extension: 'woff2', licenceHash: '4877e0c1b66f0b16cc3ebc4801c4def24c06252f618b9229428b20c7387aa0c0', embedding: { verdict: 'allowed', fsType: 0, source: 'reviewed', licence: 'verified', reason: 'Reviewed Barlow WOFF2 hash and OFL notice' } }],
  editor: { elements: { title: { hidden: true, locked: false }, root: { hidden: false, locked: true } }, referenceImage: { hash: 'dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd', mediaType: 'image/png', extension: 'png', opacity: 0.5 } },
} satisfies Document;

describe('Designed A0 contracts', () => {
  it('C1: font multipart confirmation is required and does not alter ordinary file uploads',()=>{
    const upload:EditorRequest<'fontUpload'>={file:new Blob(['font']),redistributionConfirmed:false};
    expect(upload.redistributionConfirmed).toBe(false);
    expect(editorRoutes.fontUpload.request).toBe('FontUpload');
    expect(editorRoutes.assetUpload.request).toBe('MultipartFile');
    expect(editorRoutes.importZip.request).toBe('MultipartFile');
    // @ts-expect-error C1 never infers permission from a missing confirmation field.
    const missing:EditorRequest<'fontUpload'>={file:upload.file};
    expect(missing).not.toHaveProperty('redistributionConfirmed');
  });
  it('editor frame wire constants match ADR0145', () => {
    expect(editorApi.EDITOR_FRAME_CREDIT).toBe('next');
    expect(editorApi.MAX_EDITOR_JPEG_BYTES).toBe(4 * 1024 * 1024);
    expect(editorApi.MAX_EDITOR_FRAME_TEXT_BYTES).toBe(6 * 1024 * 1024);
  });
  it('editor frame wire is inline JSON while PNG capture remains a separate binary download', () => {
    // Schema-only payload: AA== is one zero byte, NOT a decodable JPEG.
    const frame = { sourceKind: 'designed', leaseId: 'lease', documentRevision: 0,
      requestId: 'request', editSequence: 3, draftHash: 'd'.repeat(64), frameSeq: 9,
      segmentId: 'in', timeMs: 250, raster: example.raster, mediaType: 'image/jpeg',
      frameUrl: 'data:image/jpeg;base64,AA==' } satisfies editorApi.MonitorFrame;
    const text = JSON.stringify(frame);
    expect(frame.frameUrl.startsWith('data:image/jpeg;base64,')).toBe(true);
    expect(new TextEncoder().encode(text).byteLength).toBeLessThanOrEqual(editorApi.MAX_EDITOR_FRAME_TEXT_BYTES);
    expect(JSON.parse(text)).toEqual(frame);
    expect(frame).not.toHaveProperty('downloadUrl');
    const { frameUrl: _frameUrl, ...identity } = frame;
    const capture = { ...identity, mediaType: 'image/png', hash: 'e'.repeat(64), clean: true,
      captureId: 'capture', downloadUrl: '/api/v1/editor/captures/capture' } satisfies CaptureResult;
    expect(JSON.parse(JSON.stringify(capture))).toEqual(capture);
    expect(capture).not.toHaveProperty('frameUrl');
    expect(capture.downloadUrl).toBe('/api/v1/editor/captures/capture');
    expect(editorRoutes.captureDownload.response).toBe('PNG');
    type FrameStreamResult = Awaited<ReturnType<EditorService['previewFrames']>>;
    type FrameStream = Extract<FrameStreamResult, { ok: true }>['value'];
    const isAsyncFrameStream: FrameStream extends AsyncIterable<editorApi.MonitorFrame> ? true : false = true;
    const isBinaryPngDownload: EditorResponse<'captureDownload'> extends Blob ? true : false = true;
    expect(isAsyncFrameStream).toBe(true);
    expect(isBinaryPngDownload).toBe(true);
  });
  it('compile-checked complete literal equals the JSON fixture and round trips', () => {
    expect(example).toEqual(fixture);
    expect(JSON.parse(JSON.stringify(example))).toEqual(fixture);
    expect(stepCount(example)).toBe(2);
    expect(schema.$schema).toBe('https://json-schema.org/draft/2020-12/schema');
  });
  it('removes editor reference and eye/lock state, without changing elements', () => {
    const runtime = forRuntime(example);
    expect(runtime.editor).toBeUndefined();
    expect(runtime.elements).toEqual(example.elements);
    expect(JSON.stringify(runtime)).not.toContain('dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd');
  });
  it('maps all seven GDD kinds without invented numeric/boolean/list names', () => {
    const p = gddSchema(example).properties;
    expect(p.headline).toMatchObject({ type: 'string', gddType: 'single-line', default: 'Home' });
    expect(p.elapsed).toEqual({ type: 'number', title: 'Elapsed milliseconds', default: 65000, minimum: 0, maximum: 120000 });
    expect(p.enabled).toEqual({ type: 'boolean', title: 'Running', default: false });
    expect(p.accent).toMatchObject({ gddType: 'color-rrggbb', pattern: '^#[0-9a-f]{6}$' });
    expect(p.picture).toMatchObject({ gddType: 'file-path/image-path', default: `assets/${example.fields[4].default}.png` });
    expect(p.alignment).toMatchObject({ gddType: 'select', enum: ['left', 'center', 'right'], gddOptions: { labels: { left: 'Left', center: 'Center', right: 'Right' } } });
    expect(p.names).toMatchObject({ type: 'array', items: { type: 'string', gddType: 'single-line' }, default: ['Home', 'Away'] });
    expect(p.names.gddType).toBeUndefined();
    expect(propertyKinds(example.elements[2])).toMatchObject({ text: 'text', colour: 'colour', x: 'number', align: 'align' });
    expect(propertyKinds(example.elements[0]).text).toBeUndefined();
  });
  it('has unique editor-only route declarations and exact wire tags', () => {
    const rows = Object.values(editorRoutes);
    expect(new Set(rows.map(r => `${r.method} ${r.path}`)).size).toBe(rows.length);
    expect(rows.every(r => r.path.startsWith('/api/v1/editor/'))).toBe(true);
    expect(editorRoutes.documentSave.ifMatch).toBe(true);
    const command = { leaseId: 'lease', documentRevision: 4, requestId: 'req', editSequence: 3, draftHash: 'd'.repeat(64), kind: 'seek', segmentId: 'in', timeMs: 25 } satisfies PreviewCommand;
    expect(JSON.parse(JSON.stringify(command))).toEqual(command);
    const checklist = { manifestValid: 'pending', noExternalDependencies: 'pass', thumbnailRendered: 'warning', fontEmbedding: 'fail' } satisfies ExportChecklist;
    expect(Object.keys(checklist)).toHaveLength(4);
    const event = { rev: 1, epoch: 'epoch', kind: 'editorPreview', payload: { sourceKind: 'designed', state: 'starting', leaseId: 'lease', documentRevision: 4, requestId: 'req', editSequence: 3 } } satisfies EditorEvent;
    expect(event.kind).toBe('editorPreview');
  });
  it('keeps executable Rust and TS routes/GDD tied to the same frozen snapshots', () => {
    expect(Object.entries(editorRoutes).map(([name, route]) => ({ name, ...route }))).toEqual(routeSnapshot);
    expect(gddSchema(example)).toEqual(gddSnapshot);
  });
  it('keeps the property vocabulary in sync with the closed schema and binds all seven fields', () => {
    const properties = { x: true, y: true, width: true, height: true, opacity: true, rotation: true, anchorX: true, anchorY: true, blend: true, fillColour: true, borderColour: true, borderWidth: true, radius: true, text: true, colour: true, fontSize: true, fontWeight: true, tracking: true, align: true, shrinkToFit: true, overflow: true, assetHash: true, fit: true, mask: true, valueMs: true, running: true, direction: true, display: true } satisfies Record<Property, true>;
    expect(Object.keys(properties).sort()).toEqual(Object.keys(schema.$defs.bindings.properties).sort());
    expect(Object.keys(properties).sort()).toEqual([...schema.$defs.track.properties.property.enum].sort());
    const bound = new Set(example.elements.flatMap(e => Object.values(e.bindings).map(b => b.fieldId)));
    for (const element of example.elements) if (element.kind === 'clock') {
      if (element.properties.valueField) bound.add(element.properties.valueField);
      if (element.properties.runningField) bound.add(element.properties.runningField);
    }
    expect([...bound].sort()).toEqual(example.fields.map(f => f.id).sort());
  });
  it('D1: clock valueUnit is an optional ms|s enum tied to valueField, identical in TS and the schema', () => {
    const clock = schema.$defs.clock;
    expect(clock.properties.valueUnit).toEqual({ enum: ['ms', 's'] });
    expect(clock.dependentRequired).toEqual({ valueUnit: ['valueField'] });
    expect(clock.required).not.toContain('valueUnit');
    // The fixture predates D1 and carries no unit: it keeps its millisecond meaning unchanged.
    for (const element of example.elements) if (element.kind === 'clock') expect((element.properties as ClockProperties).valueUnit).toBeUndefined();
    const units: ClockValueUnit[] = ['ms', 's'];
    expect(units).toEqual(clock.properties.valueUnit.enum);
  });
  it('types every route request/response and preserves coded nested defaults', () => {
    type MissingRequests = { [R in EditorRoute]: [EditorRequest<R>] extends [never] ? R : never }[EditorRoute];
    type MissingResponses = { [R in EditorRoute]: [EditorResponse<R>] extends [never] ? R : never }[EditorRoute];
    const allMapped: [MissingRequests | MissingResponses] extends [never] ? true : false = true;
    const save: EditorRequest<'documentSave'> = example;
    const seek: EditorRequest<'previewSeek'> = { kind: 'seek', leaseId: 'lease', documentRevision: 4, requestId: 'req', editSequence: 3, draftHash: 'd'.repeat(64), segmentId: 'in', timeMs: 25 };
    const metadata = { name: 'Coded example', defaults: { team: { name: 'Home' }, players: [{ name: 'Player Name' }] } } satisfies CodedMetadata;
    expect(allMapped).toBe(true); expect(save).toEqual(example); expect(seek.kind).toBe('seek');
    expect(JSON.parse(JSON.stringify(metadata))).toEqual(metadata);
  });
  it('compiles frozen panel props against an explicitly failing test-only service', async () => {
    const refused = async () => ({ ok: false as const, error: { type: 'about:blank', title: 'Test service is not connected', status: 503 } });
    const service: EditorService = {
      documentsList: refused, documentCreate: refused, documentGet: refused, documentSave: refused,
      documentDuplicate: refused, documentRename: refused, documentDelete: refused,
      libraryList: refused, libraryDuplicate: refused, libraryRename: refused, libraryDelete: refused,
      codedMetadataSave: refused, libraryLocation: refused, importZip: refused, importFolder: refused,
      exportPrepare: refused, exportState: refused, artifactDownload: refused, previewStart: refused,
      previewState: refused, previewStop: refused, previewLoad: refused, previewSeek: refused,
      previewPlay: refused, previewPause: refused, previewLoop: refused, previewSetData: refused,
      previewCapture: refused, fontsList: refused, fontUpload: refused, assetUpload: refused,
      previewRenew: refused, previewFrames: refused, captureDownload: refused, codedExportPrepare: refused,
      previewLoadCoded: refused, previewPlayCoded: refused, previewCaptureCurrent: refused,
      referenceUpload: refused, referenceDownload: refused, previewPresentation: refused,
    };
    const selection: EditorSelection = { libraryGraphicId: 'local-library-uuid', documentId: example.id, elementIds: ['root'], segmentId: 'in' };
    const changed: string[] = []; const samples: unknown[] = [];
    const props: DraftPanelProps = {
      draft: { document: example, documentRevision: 0, editSequence: 3, dirty: true },
      selection, service, data: { headline: 'Preview only' }, preview: undefined,
      onSelectionChange: () => {}, onDocumentChange: (_next, change) => changed.push(change.transactionId),
      onPreviewData: data => samples.push(data), onPreviewCommand: () => {},
    };
    props.onDocumentChange(example, { transactionId: 'one-undo-transaction', coalesce: true });
    props.onPreviewData({ headline: 'Test data, not defaults' });
    expect(changed).toEqual(['one-undo-transaction']); expect(samples).toHaveLength(1);
    const result = await props.service.documentGet({ params: { id: example.id } });
    expect(result.ok).toBe(false);
    expect(selection.libraryGraphicId).not.toBe(selection.documentId);
  });
  it('correlates unsaved drafts, private presentation, captures and saved-only exports', () => {
    const identity = { leaseId: 'lease', documentRevision: 0, requestId: 'request', editSequence: 3, draftHash: 'd'.repeat(64) };
    const load = { kind: 'load', leaseId: identity.leaseId, documentRevision: 0, requestId: 'load', editSequence: 3, document: example } satisfies PreviewCommand;
    const capture = { ...identity, kind: 'capture', format: 'png', segmentId: 'in', timeMs: 250, clean: true } satisfies PreviewCommand;
    const frame: CaptureResult = { ...identity, sourceKind: 'designed', frameSeq: 7, segmentId: capture.segmentId, timeMs: capture.timeMs, raster: example.raster, clean: true, mediaType: 'image/png', hash: 'e'.repeat(64), captureId: 'capture', downloadUrl: '/api/v1/editor/captures/capture' };
    const status = { ...identity, sourceKind: 'designed', state: 'running', paused: true, loop: false, timeMs: 250, health: { rssBytes: 1000, capFps: 10, cefVersion: 'contract-test', priority: 'utility', lagMs: 12, lastFailure: { reasonCode: 'renderFailed', reason: 'Editor renderer stopped' } } } satisfies PreviewStatus;
    const event = { rev: 8, epoch: 'epoch', kind: 'editorPreview', payload: status } satisfies EditorEvent;
    const savedRequest = { documentRevision: 1, requestId: 'save-export', allowFontFallback: false } satisfies EditorRequest<'exportPrepare'>;
    const exported = { jobId: 'export', documentId: example.id, documentRevision: savedRequest.documentRevision, requestId: savedRequest.requestId, checklist: { manifestValid: 'pending', noExternalDependencies: 'pending', thumbnailRendered: 'pending', fontEmbedding: 'pending' }, issues: [] } satisfies ExportPreparation;
    const row = { kind: 'designed', id: 'local-library-uuid', documentId: example.id, name: example.name, revision: 1, warnings: [], usedInRundownItems: 0 } satisfies LibraryRow;
    const resource = { id: example.id, document: example, revision: 0 } satisfies EditorResponse<'documentGet'>;
    let hidden: readonly string[] = [];
    const controller: import('../designed/runtime-contract').EditorController = { seek() {}, play() {}, pause() {}, resume() {}, loop() {}, setData() {}, setPresentation(presentation) { hidden = presentation.hiddenElementIds; } };
    controller.setPresentation({ hiddenElementIds: ['title'] });
    expect(hidden).toEqual(['title']); expect(forRuntime(example).elements).toEqual(example.elements);
    expect(load.document.id).toBe(resource.id); expect(row.id).not.toBe(resource.id);
    expect(event.payload.draftHash).toBe(frame.draftHash); expect(frame.editSequence).toBe(load.editSequence);
    expect(frame.segmentId).toBe(capture.segmentId); expect(frame.timeMs).toBe(capture.timeMs); expect(frame.clean).toBe(capture.clean);
    expect(exported.requestId).toBe(savedRequest.requestId); expect(exported.documentRevision).toBe(1);
    // @ts-expect-error A mutation cannot target an unidentified draft.
    const missingHash: PreviewCommand = { kind: 'pause', leaseId: 'lease', documentRevision: 0, requestId: 'request', editSequence: 3 };
    // @ts-expect-error A load needs the unsaved edit sequence as well as its saved base revision.
    const missingSequence: PreviewCommand = { kind: 'load', leaseId: 'lease', documentRevision: 0, requestId: 'load', document: example };
    // @ts-expect-error Export is saved-only, not a draft export capability.
    const draftExport: EditorRequest<'exportPrepare'> = { ...savedRequest, draftHash: identity.draftHash };
    expect([missingHash.kind, missingSequence.kind, draftExport.requestId]).toEqual(['pause', 'load', savedRequest.requestId]);
    expect(JSON.parse(JSON.stringify(frame))).toEqual(frame);
  });
  it('types coded preview without pretending arbitrary seek or changing the source code', () => {
    const start: EditorRequest<'previewStart'> = { sourceKind: 'coded', graphicId: 'local-library-uuid', graphicVersion: 'a'.repeat(64), documentRevision: 2, editSequence: 3, requestId: 'start', raster: example.raster };
    const base = { leaseId: 'lease', documentRevision: 2, editSequence: 3, requestId: 'request' };
    const load: EditorRequest<'previewLoadCoded'> = { ...base, kind: 'loadCoded', graphicId: 'local-library-uuid', graphicVersion: 'a'.repeat(64), metadata: { name: 'Coded draft', defaults: { team: { name: 'Home' } } } };
    const play: EditorRequest<'previewPlayCoded'> = { ...base, kind: 'playCoded', draftHash: 'd'.repeat(64), target: { segment: 'step', step: 1 } };
    const capture: EditorRequest<'previewCaptureCurrent'> = { ...base, kind: 'captureCurrent', draftHash: 'd'.repeat(64), format: 'png' };
    // @ts-expect-error Coded steps require an explicit index.
    const missingStep: EditorRequest<'previewPlayCoded'> = { ...play, target: { segment: 'step' } };
    const detail: import('../ui/lib/types').LibraryGraphic = { id: 'local-library-uuid', manifestId: 'portable-coded-id', name: 'Coded', thumbnails: [], current: start.graphicVersion, manifestUrl: '/library/manifest', versions: [], manifest: { id: 'portable-coded-id', name: 'Coded', stepCount: 3, schema: { type: 'object' } } };
    type CodedProps = import('../shared/editor-ui').CodedPaneProps;
    const supplied: CodedProps['detail'] = detail;
    expect(supplied.manifest.stepCount).toBe(3); expect(supplied.current).toBe(load.graphicVersion);
    expect(play.target).toEqual({ segment: 'step', step: 1 }); expect(capture.kind).toBe('captureCurrent');
    const observed: EditorResponse<'previewCaptureCurrent'> = { ...base, sourceKind: 'coded', draftHash: capture.draftHash, frameSeq: 7, segmentId: 'step:1', timeMs: 25, raster: example.raster, mediaType: 'image/png', hash: 'e'.repeat(64), clean: true, captureId: 'coded-capture', downloadUrl: '/api/v1/editor/captures/coded-capture' };
    expect(observed.sourceKind).toBe('coded'); expect(observed.segmentId).toBe('step:1');
    expect(missingStep.target.segment).toBe('step');
    // @ts-expect-error Coded controls cannot manufacture a deterministic seek.
    const wrong: Parameters<CodedProps['onPreviewCommand']>[0] = { ...base, kind: 'seek', draftHash: 'd'.repeat(64), segmentId: 'in', timeMs: 25 };
    expect(wrong.kind).toBe('seek');
  });
  it('factory creates the runtime and checkpoint shape matches the host normalizer', () => {
    const factory: RuntimeFactory = createDesignedRuntime;
    const playback = forRuntime(example);
    const documentHash = createHash('sha256').update(JSON.stringify(playback), 'utf8').digest('hex');
    const runtime = factory(playback, { documentHash });
    expect(typeof runtime.load).toBe('function');
    expect(typeof runtime.customAction).toBe('function');
    // @ts-expect-error E's exact appended playback-byte hash is mandatory, never inferred by R.
    const missingHash: import('../designed/runtime-contract').RuntimeInjection = {};
    expect(Object.keys(missingHash)).toEqual([]);
    const ts = { utcUs: 0, mono: { run: 'run', us: 0 } };
    const state: DesignedState = { version: 1, documentId: example.id, documentHash: 'e'.repeat(64), data: { headline: 'Home', names: ['Home'] }, phase: 'playing', currentSegment: { segmentId: 'in', startTs: ts, explicitCut: false }, baseProperties: {}, activeTransitions: [], clocks: { timer: { running: false, valueAtTs: 65000, ts } } };
    const timing: HostTiming = { ts, replay: true, serverNow: () => ts, skipAnimationRequested: false };
    const explicit: DesignedState = { ...state, currentSegment: { segmentId: 'in', startTs: ts, explicitCut: true } };
    const loaded: DesignedState = { ...state, phase: 'loaded', currentSegment: undefined };
    const ended: DesignedState = { ...state, phase: 'ended' };
    expect(timing.replay).toBe(true); expect(timing.skipAnimationRequested).toBe(false);
    expect(explicit.currentSegment?.explicitCut).toBe(true);
    expect([loaded.phase, state.phase, ended.phase]).toEqual(['loaded', 'playing', 'ended']);
    const checkpoint: CheckpointResult = { statusCode: 200, result: state };
    expect(JSON.parse(JSON.stringify(checkpoint)).result).toEqual(state);
  });
});
