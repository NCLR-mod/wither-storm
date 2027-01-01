# Native Wither Storm victory-state persistence (1.64.81-preview)

The original CWSM 3.5 fix list includes recovery of pets consumed by phase-six
segments after the storm's defeat (author-confirmed issue #2093). Restoring pets
without a reliable terminal group state risks duplicates or permanent loss.
This release addresses the prerequisite only; it does **not** yet restore pets.

The existing NCLR port recorded CoreDestroyed and Retired in RAM and mirrored
them into online players' persistent data. A server with no online player could
lose those records on restart. Keep the original player fallback, add a
server-only typed attachment `wither_storm:victories_v1` on Holder::Level,
loaded on the first server tick and periodically before adopting storm/core
entities, updated on actual existing victory events, and flushed before the
history is cleared at stopping. The native host backs this holder with
the active dimension's own data/horizon/attachments.dat (SaveDir
load_attachments/save_attachments); it is not a global cross-dimension database.
Only dimensions visited by the same live session can receive its known history;
do not treat an inactive dimension or a missing entity as proof of a kill.

- Bounded 64 records; deduplicate before eviction; terminal Retired wins even
  when a stale older snapshot is full. Preserve current record ordering and
  ignore identical writes.
- Read existing without creating empty entries. Preserve malformed typed
  saved records instead of overwriting them; old player fallback remains.
- No changes to storm attacks, evolution, rewards, beam effects or IDs.
- Native tests: 185 passed; verified real SDK attachment encode/decode,
  no-player/isolated-store round trip, bounded merge, and malformed data
  preservation. This is not a live iPad save/restart test.

Future pet recovery needs native capture/restore (including UUID collision and
transaction commit) plus per-root durable recovery state. Native level attachment
writes and entity-region saves are separate; this prerequisite alone cannot
provide atomic pet recovery across a crash.

- Actual WASM optimized build 5m03s, 992 archive entries (964 resources), unchanged assets/data and exact source/stage bytes; official Pulley verifier passed three std library links, package linking, API, initialization and registration.
