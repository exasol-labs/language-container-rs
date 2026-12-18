# Plan Review Findings: change-toolchain-rust-1-100

## Summary
- Axes checked: 4/4
- Total findings: 2 (Blockers: 1, Findings: 1)
- Intent Fidelity blockers: 0

## Intent Fidelity
No objection. Axis checked: the user asked to move from 1.98.1 to "the latest Rust version 1.100.1". The plan pins 1.100.1 in `rust-toolchain.toml`, the `Dockerfile` builder, and every `dtolnay/rust-toolchain@1.98.1` in `.github/workflows/ci.yml` (lines 40, 102, 157, 250, 296, 347, and the release job at 670). Both interview answers are carried out: the architecture delta drops the literal, and the release is 0.36.0 with the rebuild note in `docs/writing-a-udf.md`. I checked that 1.100.1 is the current stable: `channel-rust-stable.toml` gives `1.100.1 (20ddd0171 2026-11-25)`. No extra work is planned.

## Feasibility
No objection. Axis checked: Docker Hub returns 200 for `library/rust:1.100.1-trixie`, and GitHub returns 200 for the `dtolnay/rust-toolchain` ref `1.100.1`. A repo-wide grep for `1.98.1` outside `specs/_plans` finds only the files the plan lists: `rust-toolchain.toml`, `Dockerfile`, `ci.yml`, `README.md`, the three docs files, and `specs/architecture.md`. No crate sets `rust-version`, and the `cargo exasol-udf new` scaffold writes no toolchain pin. D2 covers new lints from 1.99 and 1.100. The Impact section covers the downstream rebuild and the irreversible crates.io publish. The glibc floor comes from `debian:trixie-slim`, so it does not change. I did not run clippy on 1.100.

## Requirement Quality

#### [REQUIREMENT_CONFLICT] BLOCKER
- Location: plan.md § Requirements, rows "Docs" and "No stale literal"
- Issue: The "Docs" row requires the upgrade note in `docs/writing-a-udf.md` to contain `found <sdk>:rustc_1.98.1__…`. The "No stale literal" row requires that `git grep -n '1\.98\.1' -- ':!specs/_decision' ':!specs/_recorded'` "prints nothing". Both cannot hold. The grep also matches `specs/_plans/change-toolchain-rust-1-100/plan.md` and `intent.md`, which stay in the tree until `/speq:record`. As written, the check fails every time.
- Fix: In plan.md § Requirements, change the "No stale literal" command to `git grep -n '1\.98\.1' -- ':!specs/_decision' ':!specs/_recorded' ':!specs/_plans' ':!docs/writing-a-udf.md'`. Then add a separate check that the only `1.98.1` left in `docs/writing-a-udf.md` is the `found <sdk>:rustc_1.98.1__…` example in the upgrade note. Alternatively, keep the command and change the expected output to "only the upgrade-note line in `docs/writing-a-udf.md`".

#### [AMBIGUOUS_REQUIREMENT] FINDINGS
- Location: plan.md § Verification › Manual Testing, row "Fingerprint"
- Issue: `cargo exasol-udf validate target/release/libscalar_double.so` compares the `.so` against the fingerprint of the SDK that the `cargo-exasol-udf` binary was built with (`validate.rs` `runtime_fingerprint()`). This box has no `cargo-exasol-udf` installed. A copy installed from crates.io is 0.35.0 built with 1.98.1, so the check reports a mismatch that proves nothing about this change.
- Fix: In plan.md § Manual Testing, change the command to `cargo run --release -p cargo-exasol-udf -- exasol-udf validate target/release/libscalar_double.so`, so that the validator is the workspace build at 0.36.0 on 1.100.1.

## Design Depth
No objection. Axis checked: `intent.md` has no `ADR: yes` directions, so nothing is over-promoted. The delta's BASE `76aa286…` equals `git hash-object specs/architecture.md`. Its three CHANGED blocks (Components, Constraints, External Dependencies) are full copies of the current sections. Each differs from them in exactly one line, which drops the `1.98.1` literal, so no lines are lost. The format follows `architecture-delta-template.md`. Every architecture fact in `plan.md` (the builder image and the toolchain-equality constraint) appears in the delta. No accepted ADR in `specs/_decision/` pins a Rust version, so there is no ADR conflict. D3 keeps the historical `rust:1.94-trixie` comment, which records a past observation and does not conflict with any ADR.
