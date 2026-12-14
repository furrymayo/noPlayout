// UI.md rev3 §3 + locked tokens. Bracketed keys are NOT approved copy; Usopp inventory
// is exported for review rather than quietly inventing product wording.
export const editWords = {
  LIBRARY: 'LIBRARY', ELEMENTS: 'ELEMENTS', PROPERTIES: 'PROPERTIES', DESIGNED: 'Designed',
  SAVE: 'Save', EXPORT: 'Export OGraf…', SAFE: 'Safe', GRID: 'Grid', REF: 'Ref', ADVANCED: 'Advanced',
  STARTING: '⟳ Preview renderer starting… Usually a second or two. Outputs are not affected.',
  FAILED: "Preview renderer didn't start.", RETRY: 'Try again', DETAILS_HEALTH: 'Details in Health',
  CODED: 'Coded graphic: built outside noPlayout. You can change its name, thumbnail and default data. The design is locked.',
  CAPTURE: 'Capture from canvas', CHOOSE: 'Choose file',
} as const;
export const wordingNeeded = {
  requestFailed: '[wording:edit.requestFailed]', invalidValue: '[wording:edit.invalidValue]',
  selectGraphic: '[wording:edit.selectGraphic]', selectElement: '[wording:edit.selectElement]',
  unsavedSelection: '[wording:edit.unsavedSelection]', conflict: '[wording:edit.conflict]',
  variableUnavailable: '[wording:edit.variableUnavailable]',
  undo: '[wording:edit.undo]', redo: '[wording:edit.redo]',
  show: '[wording:edit.eye]', lock: '[wording:edit.lock]', parent: '[wording:edit.parent]', root: '[wording:edit.root]',
  moveUp: '[wording:edit.moveUp]', moveDown: '[wording:edit.moveDown]',
  referenceTime: '[wording:edit.referenceTime]', referenceFrame: '[wording:edit.referenceFrame]',
  unsupportedMedia: '[wording:edit.unsupportedMedia]', referenceUnavailable: '[wording:edit.referenceUnavailable]',
  importFont: '[wording:edit.importFont]', fontLicence: '[wording:edit.fontLicence]',
  unsupportedFont: '[wording:edit.unsupportedFont]', fontRequired: '[wording:edit.fontRequired]',
  source: '[wording:edit.clockSource]', initialMs: '[wording:edit.clockInitialMs]',
  // D1 proposes Value in / Milliseconds / Seconds. Round 2 keeps unapproved copy bracketed.
  valueIn: '[wording:edit.valueIn]', milliseconds: '[wording:edit.milliseconds]', seconds: '[wording:edit.seconds]',
  internal: '[wording:edit.clockInternal]', data: '[wording:edit.clockData]', running: '[wording:edit.clockRunning]',
  gradient: '[wording:edit.gradient]', solid: '[wording:edit.solid]', angle: '[wording:edit.gradientAngle]',
  offset: '[wording:edit.gradientOffset]', addStop: '[wording:edit.addGradientStop]', remove: '[wording:edit.remove]',
  binding: '[wording:edit.binding]', unbind: '[wording:edit.unbind]',
  resize: '[wording:edit.resize]',
  healthState: '[wording:edit.healthState]', healthMemory: '[wording:edit.healthMemory]', healthPriority: '[wording:edit.healthPriority]', healthLag: '[wording:edit.healthLag]',
  healthStates: {starting:'[wording:edit.healthStarting]',running:'[wording:edit.healthRunning]',failed:'[wording:edit.healthFailed]',stopped:'[wording:edit.healthStopped]'},
} as const;
export const propertyLabels: Record<string, string> = {
  x: 'X', y: 'Y', width: 'W', height: 'H', opacity: 'Opacity', rotation: 'Rotation', blend: 'Blend',
  text: 'Text', fontSize: 'Size', fontWeight: 'Weight', tracking: 'Tracking', align: 'Align',
  shrinkToFit: 'Shrink to fit', overflow: 'Text overflow rules', colour: 'Colour',
  fillColour: 'Fill', borderColour: 'Border', borderWidth: '[wording:edit.borderWidth]', radius: 'Corner radius',
  anchorX: '[wording:edit.anchorX]', anchorY: '[wording:edit.anchorY]',
  fit: 'Fit', assetHash: 'Image', mask: 'Mask', direction: '[wording:edit.clockDirection]',
  display: '[wording:edit.clockFormat]', valueMs: wordingNeeded.initialMs, running: wordingNeeded.running,
};
// Exact enum serialization stays internal. These additional user labels need Usopp's review.
export function choiceLabel(value: string): string {
  if (value === 'm:ss') return 'M:SS'; if (value === 'ss.t') return 'SS.t';
  return `[wording:edit.choice.${value}]`;
}
