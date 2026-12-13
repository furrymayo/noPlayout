// The dialog and toast queues (ADR 0131 / ADR-E): a shell layer renders them
// (`shell/Dialogs.svelte`, `shell/Toasts.svelte`); screens only enqueue. One modal at a time,
// in order; toasts stack and expire on their own.

export interface DialogButton {
  id: string;
  label: string;
  /** Destructive action: dark fill with error-coloured outline and text. */
  danger?: boolean;
  /** The default button: Enter presses it; focus, not a light fill, marks it. */
  isDefault?: boolean;
  /** Blue primary (dialogs/wizard), per tokens. */
  primary?: boolean;
}

export interface DialogInput {
  label: string;
  value?: string;
  placeholder?: string;
  /** Pressing Enter in the field presses the default button. */
}

export interface DialogSpec {
  title: string;
  /** Plain sentences; each entry is one line. */
  body?: string[];
  /** A small grey line under the body (m4-wording: "Home vs Away stays open."). */
  footer?: string;
  buttons: DialogButton[];
  /** The button Esc (and the scrim) presses; defaults to the first non-default button. */
  cancelId?: string;
  input?: DialogInput;
}

export interface DialogResult {
  button: string;
  /** The input's value when the dialog has one. */
  value?: string;
}

export interface DialogEntry extends DialogSpec {
  id: number;
  resolve: (result: DialogResult) => void;
}

export type ToastTone = 'ok' | 'warn' | 'error';

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface ToastEntry {
  id: number;
  text: string;
  /** Optional bold headline; text remains the complete, canonical wording. */
  headline?: string;
  tone: ToastTone;
  action?: ToastAction;
  /** Lines under the text (a failover toast's per-timer notes). */
  lines?: string[];
}

export interface UiState {
  dialogs: DialogEntry[];
  toasts: ToastEntry[];
  /** Custom modals on screen (U1's Renumber / Target / picker / restore prompt): they gate hotkeys like dialogs. */
  modals: number;
}

export const ui: UiState = $state({ dialogs: [], toasts: [], modals: 0 });

/** Custom modal callbacks are local UI ownership, not a second keyboard listener. */
const modalClosers: { close?: () => void }[] = [];

/** A custom modal opened; returns its closer. `dialogOpen` in the key context counts these too. */
export function holdModal(close?: () => void): () => void {
  const entry = { close };
  modalClosers.push(entry);
  ui.modals += 1;
  let released = false;
  return () => {
    if (released) return;
    released = true;
    const index = modalClosers.indexOf(entry);
    if (index >= 0) modalClosers.splice(index, 1);
    ui.modals = Math.max(0, ui.modals - 1);
  };
}

/** The top custom modal owns Escape, including an uncloseable restore prompt. */
export function closeTopModal(): void {
  modalClosers.at(-1)?.close?.();
}

/** Any modal layer is up: the dialog queue's head or a custom modal. */
export function modalOpen(): boolean {
  return ui.dialogs.length > 0 || ui.modals > 0;
}

let nextId = 1;
const toastTimers = new Map<number, ReturnType<typeof setTimeout>>();

/** Default toast life (UI.md: the failover toast is 8 s, "recovered" 5 s). */
export const TOAST_MS = 5000;

/** Queue a modal; resolves with the pressed button (and the input's value). */
export function openDialog(spec: DialogSpec): Promise<DialogResult> {
  return new Promise((resolve) => {
    ui.dialogs.push({ ...spec, id: nextId++, resolve });
  });
}

/** The dialog on screen (the head of the queue). */
export function currentDialog(): DialogEntry | null {
  return ui.dialogs[0] ?? null;
}

export function closeDialog(id: number, result: DialogResult): void {
  const i = ui.dialogs.findIndex((d) => d.id === id);
  if (i < 0) return;
  const [entry] = ui.dialogs.splice(i, 1);
  entry?.resolve(result);
}

/** Esc / the scrim: the cancel button, else the first non-default button, else the first. */
export function cancelButton(d: DialogSpec): DialogButton | null {
  return (
    d.buttons.find((b) => b.id === d.cancelId) ??
    d.buttons.find((b) => !b.isDefault) ??
    d.buttons[0] ??
    null
  );
}

export function defaultButton(d: DialogSpec): DialogButton | null {
  return d.buttons.find((b) => b.isDefault) ?? null;
}

export interface ToastOptions {
  headline?: string;
  tone?: ToastTone;
  ms?: number;
  action?: ToastAction;
  lines?: string[];
}

export function toast(text: string, opts: ToastOptions = {}): number {
  const id = nextId++;
  ui.toasts.push({ id, text, tone: opts.tone ?? 'ok', headline: opts.headline, action: opts.action, lines: opts.lines });
  const ms = opts.ms ?? TOAST_MS;
  if (ms > 0) {
    toastTimers.set(
      id,
      setTimeout(() => dismissToast(id), ms),
    );
  }
  return id;
}

export function dismissToast(id: number): void {
  const t = toastTimers.get(id);
  if (t) clearTimeout(t);
  toastTimers.delete(id);
  const i = ui.toasts.findIndex((x) => x.id === id);
  if (i >= 0) ui.toasts.splice(i, 1);
}

/** Tests: clear both queues. */
export function resetUi(): void {
  for (const t of toastTimers.values()) clearTimeout(t);
  toastTimers.clear();
  ui.dialogs.splice(0);
  ui.toasts.splice(0);
  ui.modals = 0;
  modalClosers.splice(0);
}
