// Private editor wrapper around the original class. No code bytes or program loader change.
// These are HOST CONTROL observations, never a claim about a Coded graphic's own timeline.
function v_noplayout_prepare_coded(element, documentHash, draftHash) {
  let current = null;
  let loadId = '';
  let commandSeq = 0;
  let incarnation = 0;
  element.v_noplayoutEditorFrameSourceReady = () => current !== null;
  element.v_noplayoutEditorFrame = () => {
    if (!current) return null;
    const now = current.serverNow()?.mono;
    if (!now || now.run !== current.stamp.run || !Number.isSafeInteger(now.us)) return null;
    return { documentHash, draftHash, loadId, commandSeq, segmentId: current.label,
      timeMs: Math.max(0, (now.us - current.stamp.us) / 1000), paused: current.label === 'loaded', loop: false };
  };
  for (const method of ['load', 'playAction', 'stopAction', 'dispose']) {
    const original = element[method].bind(element);
    element[method] = async input => {
      console.debug('noplayout-editor-frame-command');
      current = null;
      const mine = ++incarnation;
      if (method === 'dispose') return original(input);
      const stamp = input?.v_noplayout?.ts?.mono;
      const serverNow = input?.v_noplayout?.serverNow;
      const result = await original(input);
      const success = result === undefined || (result && Number.isInteger(result.statusCode) && result.statusCode >= 200 && result.statusCode < 300);
      if (mine !== incarnation || !stamp || typeof serverNow !== 'function' || !Number.isSafeInteger(stamp.us)
        || !success) return result;
      if (method === 'load') { loadId = `${stamp.run}/${stamp.us}`; commandSeq = 0; }
      else commandSeq++;
      const label = method === 'load' ? 'loaded' : method === 'stopAction' ? 'out' : input.goto === 0 ? 'in' : `step:${input.goto}`;
      current = { stamp: { ...stamp }, serverNow, label };
      return result;
    };
  }
}
