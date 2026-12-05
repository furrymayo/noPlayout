# 0083. NDI runtime detection: the macOS install location is tried after grafton's search; sources are matched by their advertised `HOST (name)`

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker A (t_2d28b380), under Franky's M2-D4
- **Related:** PLAN.md §2.10.1, §3 (grafton-ndi 3.0.0 notes); M2-D4; ADR 0011

## Context

On the M2 mini (macOS arm64, NDI Runtime 6.3.2 installed by the vendor's installer at
`/usr/local/lib/libndi.dylib`) `Ndi::new()` reported the runtime missing. grafton-ndi 3.0.0's
documented search is: the executable's directory, the absolute directory in
`NDI_RUNTIME_DIR_V6`, then the platform search, which on macOS is `@rpath/<name>` plus
absolute `DYLD_LIBRARY_PATH` entries. None of those reach `/usr/local/lib`, and dyld's
fallback paths do not apply to an `@rpath/` name. The Windows runtime installer sets
`NDI_RUNTIME_DIR_V6` itself and the Linux one installs into the loader's search path, so only
macOS is affected.

Separately, NDI advertises a sender named `NOPLAYOUT Main` as `HOSTNAME (NOPLAYOUT Main)`, so
`Finder::find_source_by_name("NOPLAYOUT Main")` never matches.

## Options considered

1. Set `NDI_RUNTIME_DIR_V6=/usr/local/lib` in the output process's environment before
   detection: changes the process environment at run time (grafton reads it at search time;
   the renderer and engine would not see it) and would still be wrong for a user who moved
   the library.
2. Ask operators to set the variable: no; the vendor's installer is the documented path.
3. **After grafton's search fails, try each entry of a per-OS `INSTALL_LOCATIONS` list as an
   explicit `RuntimeOptions::library_path`, and append it to `searched`** (chosen). macOS:
   `/usr/local/lib/libndi.dylib`. Windows and Linux: empty.

## Decision

`Grafton::detect_runtime`: default search, then the install locations as explicit paths when
no explicit path was requested. The `RuntimeMissing.searched` list stays complete: grafton's
attempts (with their origins) followed by `"/usr/local/lib/libndi.dylib (runtime install
location)"`, with the load error appended when the file exists but does not load. An explicit
`library_path` request never falls back (tests rely on that to prove retry, M2-D4).

`GraftonRuntime::find_source(name)` matches a source whose advertised name is `name` or
`<anything> (name)` (`source_matches`), so the receiver-side oracle and the loopback test find
the senders by the configured source name on any host.

## Consequences

- On the M2 mini detection reports `NDI SDK APPLE 12:49:17 Apr 13 2026 6.3.2.0` (grafton's
  `raw_version`, verbatim per M2-D4) and the loopback test passes; without a runtime the
  searched list names four grafton locations plus the install location.
- Once the explicit path has selected the runtime, later default-option calls in the process
  (other handles) are met by it (grafton: "later calls return the same implementation,
  provided their options are met by it").
- If a future grafton release searches `/usr/local/lib` itself, the fallback becomes a no-op
  (the default search succeeds first) and the list can be emptied.
