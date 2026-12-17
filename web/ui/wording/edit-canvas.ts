export const editWords = {
  LIBRARY: 'LIBRARY', ELEMENTS: 'ELEMENTS', PROPERTIES: 'PROPERTIES', DESIGNED: 'Designed',
  SAVE: 'Save', EXPORT: 'Export OGraf…', SAFE: 'Safe', GRID: 'Grid', REF: 'Ref', ADVANCED: 'Advanced',
  STARTING: '⟳ Preview renderer starting… Usually a second or two. Outputs are not affected.',
  FAILED: "Preview renderer didn't start.", RETRY: 'Try again', DETAILS_HEALTH: 'Details in Health',
  CODED: 'Coded graphic: built outside noPlayout. You can change its name, thumbnail and default data. The design is locked.',
  CAPTURE: 'Capture from canvas', CHOOSE: 'Choose file',
} as const;
export const wordingNeeded = {
  requestFailed: "noPlayout couldn't finish that. Your edits are still here. Try again.", invalidValue: "That value can't be used here. The last good value is kept.",
  selectGraphic: 'Choose a graphic in the Library, or make a New graphic.', noGraphic: 'No graphic open', selectElement: 'Select an element on the canvas or in Elements.',
  unsavedSelection: 'This graphic has unsaved changes. Save them before you open another graphic.', conflict: 'This graphic changed outside this editor. Open it again from the Library before you save.',
  undo: 'Undo', redo: 'Redo',
  show: 'Show in editor', hide: 'Hide in editor', lock: 'Lock', parent: 'Inside group', root: 'None (top level)', moveUp: 'Move up', moveDown: 'Move down',
  referenceTime: 'Still at (s)', referenceFrame: 'Use this frame',
  unsupportedImage: "This file can't be used. Choose a PNG, JPEG or WebP image no larger than 8192 × 8192 pixels.",
  unsupportedReference: "This file can't be used. Choose a PNG, JPEG or WebP image no larger than 8192 × 8192 pixels; for a reference, an MP4, MOV or WebM video also works.",
  referenceUnavailable: "Reference images aren't available right now. Try again in a moment.", referenceMissing: 'This reference image is no longer stored. noPlayout clears older references to make room. Choose it again.',
  fonts: (n:number) => `Fonts (${n})`, fontsEmpty: 'No fonts yet. Text and clocks need one.',
  chooseFontFile: 'Choose font file', fontFileHint: 'TTF or OTF, 16 MB or less.', importFontConfirm: 'Import',
  importFontNotReady: 'Choose a font file and confirm you have permission.',
  importFont: 'Import font', fontLicence: 'I have permission to use and redistribute this font in exported graphics.',
  unsupportedFont: 'Choose a TTF or OTF font file of 16 MB or less.', fontRequired: 'Text and clocks need a font. Import one first.',
  source: 'Driven by', initialMs: 'Start time (ms)', valueIn: 'Data field counts in', milliseconds: 'Milliseconds', seconds: 'Seconds',
  internal: 'Its own timer', data: 'A data field', running: 'Running', gradient: 'Gradient', solid: 'Solid colour', angle: 'Angle (°)',
  offset: 'Position (%)', addStop: '+ Colour stop', remove: 'Remove', binding: 'Bind to a data field', unbind: 'Not bound', resize: 'Resize handle',
  healthState: 'State', healthMemory: 'Memory', healthPriority: 'Priority', healthLag: 'Behind by',
  healthStates: {starting:'Starting',running:'Running',failed:'Failed',stopped:'Stopped'},
} as const;
export const propertyLabels: Record<string, string> = {
  x: 'X', y: 'Y', width: 'W', height: 'H', opacity: 'Opacity', rotation: 'Rotation', blend: 'Blend',
  text: 'Text', fontSize: 'Size', fontWeight: 'Weight', tracking: 'Tracking', align: 'Align',
  shrinkToFit: 'Shrink to fit', overflow: 'Text overflow rules', colour: 'Colour',
  fillColour: 'Fill', borderColour: 'Border', borderWidth: 'Border width', radius: 'Corner radius',
  anchorX: 'Anchor X', anchorY: 'Anchor Y',
  fit: 'Fit', assetHash: 'Image', mask: 'Mask', direction: 'Direction',
  display: 'Format', valueMs: wordingNeeded.initialMs, running: wordingNeeded.running,
};
export function choiceLabel(value: string): string {
  if (value === 'm:ss') return 'M:SS'; if (value === 'ss.t') return 'SS.t';
  const labels: Record<string, string> = {left:'Left',center:'Centre',right:'Right',clip:'Cut off',ellipsis:'Cut off with …',wrap:'Wrap onto more lines',contain:'Fit whole image',cover:'Fill and crop',stretch:'Stretch',none:'None',rectangle:'Rectangle',ellipse:'Ellipse',normal:'Normal',multiply:'Multiply',screen:'Screen',overlay:'Overlay',darken:'Darken',lighten:'Lighten',up:'Count up',down:'Count down'};
  return labels[value] ?? value;
}
