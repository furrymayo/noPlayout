// Real-CEF fixture for Coded transport, not a Designed runtime or timeline surrogate.
export default class CodedFixture extends HTMLElement {
  load = async input => { this.label = input.data.label; this.style.background = '#000000'; return { statusCode: 200 }; };
  playAction = async input => { this.style.background = input.goto === 0 ? '#ff0000' : '#00ff00'; this.textContent = this.label; return { statusCode: 200, currentStep: input.goto }; };
  stopAction = async () => { this.style.background = '#0000ff'; return { statusCode: 200 }; };
  updateAction = async () => ({ statusCode: 200 });
  customAction = async () => ({ statusCode: 200, payload: { label: this.label } });
  dispose = async () => ({ statusCode: 200 });
}
