# Intent: change-toolchain-rust-1-100

## Interview

- Q: `specs/architecture.md` names the Rust version literally in 3 places (1.98.1), while the feature specs point at `rust-toolchain.toml`. Update the literals or drop them?
  A: Drop the literal. Write `rust:<version>-trixie` and "the channel in `rust-toolchain.toml`", like the specs, so the next bump does not touch `architecture.md`.
  Rejected: Update to 1.100.1.
- Q: The bump changes the ABI fingerprint, so every downstream UDF `.so` built with 1.98.1 fails to load until it is rebuilt. How does the release treat that?
  A: Minor bump to 0.36.0, as with the 1.98.1 bump (0.31.0), plus the rebuild note in `docs/writing-a-udf.md`.
  Rejected: Major/breaking.

## Directions

- [D1] No feature spec delta; the specs already name no Rust version, so the toolchain behavior they describe is unchanged.
- [D2] Breakage that Rust or Cargo 1.99/1.100 adds is fixed in this plan: new clippy lints (CI runs `-D warnings`) and the stabilized Cargo build-dir layout, which moved the fixture cdylibs that the tests `dlopen`.
- [D3] Recorded ADRs and the historical `rust:1.94-trixie` comment in the `Dockerfile` stay unchanged; they record past observations, not the current pin.
