// E's private frame adapter, not an exported editor switch. R's existing mount hook must
// already be present; an ordinary OGraf host receives neither a controller nor a sampler.
function v_noplayout_prepare_editor(element, documentHash, moduleUrl, input) {
  const hook = element.v_noplayoutEditor;
  if (!hook) return;
  const loadStamp = input?.v_noplayout?.ts?.mono;
  const loadId = loadStamp ? `${loadStamp.run}/${loadStamp.us}` : '';
  const clockKey = Symbol.for('v_noplayoutEditorRafClock');
  let clock = globalThis[clockKey];
  if (!clock) {
    clock = { stamp: undefined };
    globalThis[clockKey] = clock;
    const request = globalThis.requestAnimationFrame.bind(globalThis);
    globalThis.requestAnimationFrame = callback => request(stamp => {
      const previous = clock.stamp;
      clock.stamp = stamp;
      try { callback(stamp); } finally { clock.stamp = previous; }
    });
  }
  let observation;
  let observedAt;
  let commandSeq = 0;
  let presentation = { hiddenElementIds: [] };
  element.v_noplayoutEditor = {
    attachController: controller => {
      element.v_noplayoutEditorFrameSourceReady = () => Boolean(observation?.segmentId);
      element.v_noplayoutEditorFrame = () => {
        if (clock.stamp === undefined) return null;
        // A paused view has no recurring runtime rAF. Refresh it in this rAF. A playing
        // runtime must have observed this exact rAF; never substitute its previous sample.
        if (observedAt !== clock.stamp && (!observation || observation.paused)) controller.setPresentation(presentation);
        if (!observation || observedAt !== clock.stamp) return null;
        const source = new URL(moduleUrl).pathname.match(/^\/editor\/drafts\/([^/]+)\/([0-9a-f]{64})\/graphic\.mjs$/);
        return { ...observation, documentHash, draftHash: source?.[2] ?? documentHash, loadId, commandSeq };
      };
      const controls = { ...controller };
      for (const method of ['seek', 'play', 'resume', 'pause', 'loop', 'setData', 'setPresentation']) {
        controls[method] = (...args) => {
          // Invalidate any earlier rAF/paint BEFORE the page changes the rendered state.
          console.debug('noplayout-editor-frame-command');
          if (method === 'setPresentation') {
            const next = { hiddenElementIds: [...args[0].hiddenElementIds] };
            const result = controller.setPresentation(next);
            presentation = next;
            commandSeq++;
            return result;
          }
          const result = controller[method](...args);
          commandSeq++;
          return result;
        };
      }
      hook.attachController(controls);
    },
    observe: value => {
      observation = { ...value };
      observedAt = clock.stamp;
      hook.observe?.(value);
    },
  };
}
