import type { Document } from '../shared/designed';
import type { DesignedRuntime, RuntimeInjection } from './runtime-contract';

/** A0 build/path contract only. E appends the immutable document to these same bundled bytes.
 * TODO(M5-R): implement rendering/recovery/controller; TODO(M5-E): embed artifact; see STATUS.md. */
export function createDesignedRuntime(_document: Document, _injection: RuntimeInjection): DesignedRuntime {
  throw new Error('TODO(M5-R): Designed runtime is not implemented; see STATUS.md');
}
