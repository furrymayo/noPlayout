// noPlayout test pattern (PLAN §2.10.3, M2-D7). Four regions, all on a transparent page so the
// key path is exercised as well as the fill:
// - bars: seven opaque colour bars (white, yellow, cyan, green, magenta, red, blue) across the
//   top 55 % of the frame;
// - alpha ramp: 16 cells of white at alpha 17·i (0, 17, …, 255), left to right, under the bars;
// - a moving 64 × 64 white box that crosses the frame once every ~4 s at 60 fps (one rAF per
//   frame, 8 px per frame), so a frozen output is visible at a glance;
// - the channel name (data.channelName, default "Main") in large text at the bottom.
// Drawing starts at playAction and stops at stopAction; load paints nothing (OGraf rule).

const BARS = ["#ffffff", "#ffff00", "#00ffff", "#00ff00", "#ff00ff", "#ff0000", "#0000ff"];
const RAMP_STEPS = 16;
const BOX = 64;
const BOX_STEP = 8;

class TestPattern extends HTMLElement {
  constructor() {
    super();
    this.currentStep = undefined;
    this.channelName = "Main";
    this.raf = 0;
    this.x = 0;
  }

  async load(params) {
    if (params.renderType !== "realtime") {
      return { statusCode: 400, statusMessage: "realtime only" };
    }
    this.apply(params.data);
    this.canvas = document.createElement("canvas");
    this.canvas.width = window.innerWidth;
    this.canvas.height = window.innerHeight;
    this.canvas.style.cssText = "position:absolute;left:0;top:0;width:100%;height:100%";
    this.appendChild(this.canvas);
    this.ctx = this.canvas.getContext("2d", { alpha: true });
    return { statusCode: 200 };
  }

  apply(data) {
    if (data && typeof data.channelName === "string" && data.channelName) {
      this.channelName = data.channelName;
    }
  }

  frame() {
    const { ctx, canvas } = this;
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);

    // Bars.
    const barsH = Math.round(h * 0.55);
    const barW = w / BARS.length;
    BARS.forEach((colour, i) => {
      ctx.fillStyle = colour;
      ctx.fillRect(Math.round(i * barW), 0, Math.ceil(barW), barsH);
    });

    // Alpha ramp: 16 steps, 0–255, white.
    const rampY = barsH + Math.round(h * 0.03);
    const rampH = Math.round(h * 0.1);
    const cellW = w / RAMP_STEPS;
    for (let i = 0; i < RAMP_STEPS; i++) {
      ctx.fillStyle = `rgba(255,255,255,${(17 * i) / 255})`;
      ctx.fillRect(Math.round(i * cellW), rampY, Math.ceil(cellW), rampH);
    }

    // Moving box, one band below the ramp.
    const boxY = rampY + rampH + Math.round(h * 0.03);
    const span = Math.max(1, w - BOX);
    this.x = (this.x + BOX_STEP) % span;
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(this.x, boxY, BOX, BOX);

    // Channel name.
    const fontPx = Math.max(24, Math.round(h * 0.09));
    ctx.font = `bold ${fontPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "alphabetic";
    const textY = h - Math.round(h * 0.06);
    ctx.lineWidth = Math.max(2, Math.round(fontPx / 12));
    ctx.strokeStyle = "#000000";
    ctx.strokeText(this.channelName, w / 2, textY);
    ctx.fillStyle = "#ffffff";
    ctx.fillText(this.channelName, w / 2, textY);

    this.raf = requestAnimationFrame(() => this.frame());
  }

  async playAction() {
    this.currentStep = 0;
    if (!this.raf) this.raf = requestAnimationFrame(() => this.frame());
    return { statusCode: 200, currentStep: this.currentStep };
  }

  async stopAction() {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.currentStep = undefined;
    this.ctx?.clearRect(0, 0, this.canvas.width, this.canvas.height);
    return { statusCode: 200 };
  }

  async updateAction(params) {
    this.apply(params.data);
    return { statusCode: 200 };
  }

  async customAction() {
    return { statusCode: 404, statusMessage: "no custom actions" };
  }

  async dispose() {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.innerHTML = "";
    return { statusCode: 200 };
  }
}

export default TestPattern;
