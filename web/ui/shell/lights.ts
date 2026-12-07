// The top bar's output lights (UI.md §0.2, §2.5, §4.1 row 8): one per channel, worst output
// wins through `channelSummary()`; a missing NDI runtime and a degraded settings step are red
// with their one-line reason. Pure, so the bar's derivation is unit-tested without a DOM.

import {
  type Tone,
  channelSummary,
  runtimeMissing,
  senderLabel,
  senderStatus,
  senderTone,
  GLYPH,
} from '../health.ts';
import type { Degraded, HealthView } from '../lib/types.ts';
import { shell as W } from '../wording/shell.ts';

export interface Light {
  id: string;
  name: string;
  tone: Tone;
  /** The one-line reason beside a red light ("NDI Runtime not installed"), else `null`. */
  reason: string | null;
  outputs: { label: string; status: string; tone: Tone; glyph: string }[];
  /** The hover: one line per output with its status (UI.md §0.2). */
  hover: string;
}

export interface LightsInput {
  ids: string[];
  name: (id: string) => string;
  health: HealthView | null;
  degraded: Degraded[];
}

/** A degraded step names its channel in `step` ("channel 2 …") when it is one (GAP-E9 refines). */
export function degradedChannels(degraded: Degraded[]): Set<string> {
  const out = new Set<string>();
  for (const d of degraded) {
    const m = d.step.match(/\bchannel[\s:]*"?(\d+)"?/i);
    if (m?.[1]) out.add(m[1]);
  }
  return out;
}

export function channelLights(input: LightsInput): Light[] {
  const missing = runtimeMissing(input.health) !== null;
  const degraded = degradedChannels(input.degraded);
  return input.ids.map((id) => {
    const name = input.name(id);
    const ch = input.health?.channels?.find((c) => c.id === id) ?? null;
    const summary = ch ? channelSummary(ch) : null;
    let tone: Tone = summary?.tone ?? 'off';
    const reasons: string[] = [];
    if (degraded.has(id)) {
      tone = 'error';
      reasons.push(W.LIGHT_DEGRADED);
    }
    if (missing && ch?.ndi.enabled) {
      tone = 'error';
      reasons.push(W.LIGHT_RUNTIME_MISSING);
    }
    if (tone === 'error' && reasons.length === 0 && summary) {
      reasons.push(summary.text);
    }
    const outputs = ch ? ch.ndi.senders.map((s) => {
      const tone = senderTone(s.state);
      return { label: senderLabel(s), status: senderStatus(s), tone, glyph: GLYPH[tone] };
    }) : [];
    const lines = outputs.map((output) => `${output.label} · ${output.status}`);
    if (summary) lines.unshift(summary.text);
    return {
      id,
      name,
      tone,
      reason: tone === 'error' ? (reasons[0] ?? null) : null,
      outputs,
      hover: lines.join('\n'),
    };
  });
}
