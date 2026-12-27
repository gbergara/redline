# content/

Authored Redline content packs (TOML) land here with the compiled content pipeline in Phase 2
(`rlpack validate` / `rlpack build`, schema, closed `Cond` / `Effect` vocabulary, parity
fixtures and provenance rows). Nothing in this folder is loaded by the Phase 0 kernel yet.

Run `cargo run -p redline-tools -- pack validate content/` — with zero TOML files it is a clean
no-op; any TOML file fails loudly until the compiler exists.
