// Conformance fixture (ADR 0079, `recovery/k3a-mid-intro`): an intro that outlasts the D-030
// window. `playAction` fades a box in over INTRO_MS on requestAnimationFrame and resolves
// `{statusCode: 200, currentStep: 0}` when the fade ends (OGraf graphics answer at the end of
// the animation); the main thread stays free, so the page keeps beating. The Basketball matchup's
// 1.4 s intro is too short for this case: with the active stalled 800 ms in, the standby gets
// past the action before the 1.5 s window ends and K3a is ruled on that, which today's
// applied-seq rule promotes too. Here the standby is still mid-intro when the window ends.
// `skipAnimation` (replay, stale actions) resolves at once.
const INTRO_MS = 4000;

class LongIntro extends HTMLElement {
  async load(params) {
    if (params.renderType !== "realtime") {
      return { statusCode: 400, statusMessage: "realtime only" };
    }
    this.currentStep = undefined;
    this.box = document.createElement("div");
    this.box.style.cssText =
      "position:absolute;left:400px;top:400px;width:320px;height:120px;background:#2060c0;opacity:0";
    this.box.hidden = true;
    this.appendChild(this.box);
    return { statusCode: 200 };
  }

  async playAction(params = {}) {
    this.box.hidden = false;
    if (!params.skipAnimation) {
      await new Promise((resolve) => {
        const t0 = performance.now();
        const frame = (t) => {
          this.box.style.opacity = String(Math.min(1, (t - t0) / INTRO_MS));
          if (t - t0 < INTRO_MS) requestAnimationFrame(frame);
        };
        requestAnimationFrame(frame);
        // The intro's length is the timer's, not the frame rate's.
        setTimeout(resolve, INTRO_MS);
      });
    }
    this.box.style.opacity = "1";
    this.currentStep = 0;
    return { statusCode: 200, currentStep: 0 };
  }

  async updateAction() {
    return { statusCode: 200 };
  }

  async stopAction() {
    this.box.hidden = true;
    this.currentStep = undefined;
    return { statusCode: 200 };
  }

  async customAction(params) {
    return { statusCode: 400, statusMessage: `unknown action ${params.id}` };
  }

  async dispose() {
    this.replaceChildren();
    return { statusCode: 200 };
  }
}

export default LongIntro;
