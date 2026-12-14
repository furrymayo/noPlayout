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
      // Physical same-paint provenance, outside the document raster. The native client
      // reserves/crops eight rows; neither the relay nor a PNG can include this strip.
      const height = innerHeight - 8;
      document.getElementById('layers').style.height = height + 'px';
      let strip = document.getElementById('noplayout-editor-paint-ticket');
      if (!strip) {
        strip = document.createElement('canvas');
        strip.id = 'noplayout-editor-paint-ticket';
        strip.width = innerWidth; strip.height = 8;
        Object.assign(strip.style, { position: 'fixed', left: '0px', top: height + 'px', width: innerWidth + 'px', height: '8px', zIndex: '2147483647', pointerEvents: 'none' });
        document.body.append(strip);
      }
      const ctx = strip.getContext('2d');
      const pixels = ctx.createImageData(strip.width, 8);
      const bits = BigInt('0x4e5035') | (BigInt(seq) << 24n);
      for (let i = 0; i < 88; i++) {
        const value = Number((bits >> BigInt(i)) & 1n) * 255;
        pixels.data.set([value, value, value, 255], i * 4);
      }
      ctx.putImageData(pixels, 0, 0);
      console.debug('noplayout-editor-frame:' + [seq, sample.documentHash, sample.draftHash, segment,
        sample.timeMs, sample.paused ? 1 : 0, sample.loop ? 1 : 0, sample.loadId + '/' + sample.commandSeq].join(':'));
    } catch {
      console.debug('noplayout-editor-frame-none:' + seq);
    }
  });
  console.debug('noplayout-editor-frame-ready:' + seq);
})
