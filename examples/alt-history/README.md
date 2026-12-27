# Alt-history sample pack

A self-contained clean-room content root that demonstrates an alternate-history pack:
one world reference table (`alt.world`), two diverging history cards (`alt.history`) with wide
windows, conditional MTTH modifiers, weighted choices and explicit fallback effects, and
English + Spanish localisation catalogues.

```
cargo run -p redline-tools -- pack validate examples/alt-history
cargo run -p redline-tools -- pack build examples/alt-history --out /tmp/alt-packs
```

See `docs/modding.md`.
