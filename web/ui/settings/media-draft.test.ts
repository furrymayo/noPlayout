import { expect, it } from 'vitest';
import { rebaseDraft, removeImageHost, removedImageHosts } from './draft.ts';
import { twoChannels } from './fixtures.ts';
it('removing the final host stages an explicit empty list without mutating saved settings', () => {
  const base = twoChannels(); base.media = { lanImageHosts: ['device.test:80'] };
  const draft = removeImageHost(base, 'device.test:80');
  expect(base.media.lanImageHosts).toEqual(['device.test:80']);
  expect(draft.media?.lanImageHosts).toEqual([]);
  expect(removedImageHosts(base, draft)).toEqual(['device.test:80']);
});
it('Reload and keep my changes removes only the staged host and preserves a newly approved device', () => {
  const base = twoChannels(); base.media = { lanImageHosts: ['first.test:80', 'kept.test:443'] };
  const draft = removeImageHost(base, 'first.test:80');
  const fresh = structuredClone(base); fresh.media!.lanImageHosts.push('new.test:8080');
  const result = rebaseDraft(fresh, base, draft);
  expect(result.media?.lanImageHosts).toEqual(['kept.test:443', 'new.test:8080']);
  expect(fresh.media?.lanImageHosts).toEqual(['first.test:80', 'kept.test:443', 'new.test:8080']);
});
