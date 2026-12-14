// Queued before the native BeginFrame: the ready marker confirms that the rAF is installed.
// TODO(M5-E): coded-source observation adapter joins this bridge with its transport routes;
// see STATUS.md. An unobserved page is never given a fabricated Designed timestamp.
(seq => {
  const source = Array.from(document.querySelectorAll('#layers *')).find(node => typeof node.v_noplayoutEditorFrameSourceReady === 'function' && node.v_noplayoutEditorFrameSourceReady());
  if (!source) { console.debug('noplayout-editor-frame-waiting:' + seq); return; }
  requestAnimationFrame(() => {
    try {
      let sample;
      if (source.isConnected) sample = source.v_noplayoutEditorFrame();
      if (!sample || !sample.segmentId) {
        console.debug('noplayout-editor-frame-none:' + seq);
        return;
      }
      const segment = Array.from(new TextEncoder().encode(sample.segmentId), byte => byte.toString(16).padStart(2, '0')).join('');
      console.debug('noplayout-editor-frame:' + [seq, sample.documentHash, sample.draftHash, segment,
        sample.timeMs, sample.paused ? 1 : 0, sample.loop ? 1 : 0, sample.loadId + '/' + sample.commandSeq].join(':'));
    } catch {
      console.debug('noplayout-editor-frame-none:' + seq);
    }
  });
  console.debug('noplayout-editor-frame-ready:' + seq);
})
