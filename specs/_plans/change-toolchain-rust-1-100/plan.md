# Plan: change-toolchain-rust-1-100

## Summary

Move the workspace, the SLC builder image, and CI from Rust 1.98.1 to Rust 1.100.1, the current stable release. Remove the version literal from `specs/architecture.md` so `rust-toolchain.toml` stays the single named source of the version.

## Context

- The workspace pins Rust 1.98.1 in `rust-toolchain.toml`. The `Dockerfile` builds `exaudfclient` in `rust:1.98.1-trixie`, and every CI job installs `dtolnay/rust-toolchain@1.98.1`.
- Rust 1.100.1 is the current stable release (2026-11-25). The `rust:1.100.1-trixie` image and the `dtolnay/rust-toolchain@1.100.1` ref both exist.
- The SDK fingerprint embeds the rustc version, so the SLC and every UDF `.so` must be built by the same toolchain.
- The feature specs (`container/slim-image`, `container/crate-license-notices`) already name no version. `specs/architecture.md` still names 1.98.1 in Components, Constraints, and External Dependencies. The architecture delta is `architecture.md` in this plan directory.
- User-facing docs name 1.98.1: `README.md` (badge, prerequisites), `docs/writing-a-udf.md` (prerequisites, build image, upgrade note), `docs/installation.md` (example fingerprint error), `docs/cargo-ecosystem.md`.

## Features

| Feature | Status | Spec |
|---------|--------|------|
| none | n/a | No feature spec changes; see `architecture.md` in this plan directory |

## Impact

- Breaking for deployed UDFs at load time, released as a minor version (0.36.0) per the interview: every UDF `.so` built with Rust 1.98.1 fails the fingerprint check against the new SLC with `Fingerprint mismatch: expected 0.36.0:rustc_1.100.1__…`. Authors rebuild with Rust 1.100.1 and upload again; no source change is needed. The version bump alone already forces this rebuild.
- UDF authors need Rust 1.100.1 installed, or build inside `rust:1.100.1-trixie`.
- The SLC tarball changes: `exaudfclient` is built by Rust 1.100.1. The glibc floor is unchanged, because it comes from `debian:trixie-slim`, not the toolchain.

## Requirements

| Requirement | Details |
|-------------|---------|
| Toolchain pin | `rust-toolchain.toml` `channel = "1.100.1"` |
| Builder image | `Dockerfile` `FROM rust:1.100.1-trixie`; the comment above `RUN rm rust-toolchain.toml` names 1.100.1 |
| CI | Every `dtolnay/rust-toolchain@1.98.1`, `rustup component add ... --toolchain 1.98.1`, step name, and comment in `.github/workflows/ci.yml` names 1.100.1 |
| Docs | `README.md`, `docs/writing-a-udf.md`, `docs/installation.md`, `docs/cargo-ecosystem.md` name 1.100.1. The upgrade note in `docs/writing-a-udf.md` describes 1.98.1 → 1.100.1, with `found <sdk>:rustc_1.98.1__…` |
| Version | `[workspace.package].version` and the pinned `exasol-udf-sdk` entry move to 0.36.0; `Cargo.lock` regenerated in the same PR |
| No stale literal | `git grep -n '1\.98\.1' -- ':!specs/_decision' ':!specs/_plans'` prints only the `found <sdk>:rustc_1.98.1__…` line of the upgrade note in `docs/writing-a-udf.md` |

## Dead Code Removal

| Type | Location | Reason |
|------|----------|--------|
| None | n/a | A version bump leaves no code redundant |

## Verification

### Scenario Coverage

No scenario is new or changed. The existing suites run on the new toolchain as the regression check:

| Scenario | Test Type | Test Location | Test Name |
|----------|-----------|---------------|-----------|
| All existing scenarios, unchanged | Unit | workspace | `cargo test --workspace --all-features` |
| All existing integration scenarios, unchanged, including the fingerprint check of fixtures built by the same toolchain as the SLC | Integration | `crates/it/` | `cargo test -p it --features integration` |

### Manual Testing

| Feature | Command | Expected Output |
|---------|---------|-----------------|
| Toolchain pin | `rustc --version` in the repo root | `rustc 1.100.1 (20ddd0171 2026-11-25)` |
| SLC builder | `docker build --output type=local,dest=/tmp/slc .` | Exit 0; `lc-rs.tar.gz` written |
| Fingerprint | `cargo run --release -p cargo-exasol-udf -- exasol-udf validate target/release/libscalar_double.so` after `cargo build --release -p scalar-double` | Exit 0 with no fingerprint mismatch; `grep -ac 'rustc_1.100.1' target/release/libscalar_double.so` prints a count above 0 |

### Checklist

| Step | Command | Expected |
|------|---------|----------|
| Build | `cargo build --release` | Exit 0 |
| Test | `cargo test` | 0 failures |
| Integration | `cargo test -p it --features integration` | 0 failures |
| Lint | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 errors/warnings |
| Format | `cargo fmt --all -- --check` | No changes |
