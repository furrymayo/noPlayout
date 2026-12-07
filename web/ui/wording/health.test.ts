import { expect, it } from 'vitest';
import { healthWording } from './health.ts';

it('lists the Health status wording for Usopp', () => {
  expect(healthWording).toMatchSnapshot();
});
