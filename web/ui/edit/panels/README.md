# M5-U2 paused checkpoint

D-060 pauses M5 while S1 is built. This directory contains model tests only, not mounted
panels. No `index.ts` exports exist yet, and U1 must not import these panels until the
package resumes and the components are implemented, gated and reviewed.

Delivered helper coverage:
- `../fields/model.ts`: typed fields, bindings, id/reference edits and actions.
- `../timeline/model.ts`: Steps, base properties, keyframes/durations and Update filters.
- `../library/operation.ts`: bounded cancellable operations.
- `../transfer/model.ts`: checklist/report/portable-folder input guards.

TODO(M5-U2): implement all five frozen editor-ui.ts panel components and export them
from this directory on resume. See STATUS.md for milestone status; this helper checkpoint
is not M5 acceptance. Mount tests, every scripted control selector, screenshots, Usopp
review and live E/R integration remain required. Callers must pass plain document snapshots
into these pure helpers; reactive local drafts are not engine/publication state.

TODO(M5-E): approved resource-id reveal and folder materialization still need E's native
boundary. Do not pass resource ids into reveal_path's host-path argument. See STATUS.md.

No existing importer, shared contract, parent/store, timing code or dependency changed.
Unfinished UI drafts are retained outside the repository by the package worker; they are
not completed controls or accepted screenshots.
