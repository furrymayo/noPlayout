// Conformance fixture (M1 task 8, K3b, PLAN §2.13.1/§2.13.3): a poison action. `showMessage`
// busy-loops on the page's main thread, so every replica that applies it stops beating; the
// engine must quarantine it and cold-restore without it. `count` proves the graphic still
// answers afterwards (its count restarts from the replayed journal).
class PoisonAction extends HTMLElement {
  async load(params) {
    if (params.renderType !== "realtime") {
      return { statusCode: 400, statusMessage: "realtime only" };
    }
    this.count = 0;
    this.box = document.createElement("div");
    this.box.style.cssText =
      "position:absolute;left:64px;top:64px;width:256px;height:64px;background:#c06020";
    this.box.hidden = true;
    this.appendChild(this.box);
    return { statusCode: 200 };
  }

  async playAction() {
    this.box.hidden = false;
    return { statusCode: 200, currentStep: 0 };
  }

  async updateAction() {
    return { statusCode: 200 };
  }

  async stopAction() {
    this.box.hidden = true;
    return { statusCode: 200 };
  }

  async customAction(params) {
    if (params.id === "showMessage") {
      for (;;) {
        // never returns: the graphic bug K3b is about
      }
    }
    if (params.id === "count") {
      this.count += 1;
      this.box.style.width = `${256 + 16 * this.count}px`;
      return { statusCode: 200, statusMessage: String(this.count) };
    }
    return { statusCode: 400, statusMessage: `unknown action ${params.id}` };
  }

  async dispose() {
    this.replaceChildren();
    return { statusCode: 200 };
  }
}

export default PoisonAction;
