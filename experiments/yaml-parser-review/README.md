# Parser candidate review (isolated research)

No production dependency, schema writes, or provider operations. Tests use
synthetic strings and the repository's public example. Pins rust-yaml 1.1.0 and
yaml-rust2 0.13.0, with default features off. This is a limited comparison,
not a parser security audit, compliance proof or completed supply-chain review.

In a network-enabled environment run:

```
cargo test --locked --manifest-path experiments/yaml-parser-review/Cargo.toml -- --nocapture
```

See `plans/yaml-parser-options-0.2.md` for version-specific findings, limits,
and the editor decision. Never test untrusted schemas with the code here.
