// Every asynchronous panel mutation is cancellable, bounded and identity-guarded.
// A transport ignoring AbortSignal still cannot complete this operation after cancellation.
export class Operation {
  private active?: AbortController;
  cancel(): void { this.active?.abort(); this.active = undefined; }
  async run<T>(work: (signal: AbortSignal) => Promise<T>, timeoutMs = 30000): Promise<T> {
    this.cancel(); const controller = new AbortController(); this.active = controller;
    let rejectAbort!: (error: Error) => void;
    const cancelled = new Promise<never>((_resolve, reject) => { rejectAbort = reject; });
    const abort = () => rejectAbort(new Error('Operation cancelled'));
    controller.signal.addEventListener('abort', abort, { once: true });
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
      const result = await Promise.race([work(controller.signal), cancelled]);
      if (this.active !== controller || controller.signal.aborted) throw new Error('Operation superseded');
      return result;
    } finally {
      clearTimeout(timer); controller.signal.removeEventListener('abort', abort);
      if (this.active === controller) this.active = undefined;
    }
  }
}
