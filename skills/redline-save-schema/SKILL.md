---
name: redline-save-schema
description: Use when changing the Redline save or snapshot format, SaveManifest, migrations or export/import (.redsave) — chunks first, manifest last, revision-fenced, single writer.
---
# Save format and migrations

## Rules
- A save is a SaveManifest plus Zstd chunks. Chunks first, manifest last, one IndexedDB transaction for the swap.
- Every write carries (save_id, rev); an older rev is discarded at commit. One writer tab via Web Locks.
- schema, rule_version, pack_hash and wasm_hash are part of the contract — never drop or default them.
- A newer build's save never loads silently in an older build; mismatches return a typed error.
- Old saves load through migrations tested on golden fixtures.

## Steps
1. Change the Rust types first; regenerate the TypeScript bindings with ts-rs.
2. If the layout changed: bump schema, write the old → new migration, keep tests that decode the old schema.
3. If gameplay semantics changed: bump rule_version and record the replay comparison note.
4. Add fault-injection tests: interrupted write, stale tab, duplicate commit, import with wrong pack or wasm hash.
5. Export a .redsave and re-import it on a clean profile: hash before = hash after.

## Done when
- Golden old-save fixtures load and continue; new saves round-trip; fault tests pass;
- DESIGN.md §7 and paper §05 are updated if a rule changed.
