# Verification Report: change-toolchain-rust-1-100

## Verdict

| Result | Details |
|--------|---------|
| **PASS** | Workspace, SLC builder, and CI pin Rust 1.100.1; unit, integration, and SLC contract checks pass on it |
| Code review | 3 findings — 3 fixed |

| Check | Status |
|-------|--------|
| Build | ✓ |
| Tests | ✓ |
| Lint | ✓ |
| Format | ✓ |
| Scenario Coverage | ✓ |
| Manual Tests | ✓ |

## Test Evidence

### Coverage

| Type | Coverage % |
|------|------------|
| Unit | not measured |
| Integration | not measured |

### Test Results

| Type | Run | Passed | Ignored |
|------|-----|--------|---------|
| Unit | `cargo test` | 432 | 2 (pre-existing, need a live ZMQ endpoint) |
| Unit, all features | `cargo test --workspace --all-features --no-fail-fast` | 478 (the only failure was `it`, which needs `SLC_TARBALL`) | 2 |
| Integration | `it` test binary in external mode against `exasol/docker-db:2026.1.1` | 1 test, 60 scenarios | 0 |
| SLC contract | `dist/tests/slc_tarball_test.sh` | all PASS | 0 |

### Manual Tests

| Test | Result |
|------|--------|
| `rustc --version` prints `rustc 1.100.1 (20ddd0171 2026-11-25)` | ✓ |
| `docker build --target artifact` builds from `rust:1.100.1-trixie` and writes `lc-rs.tar.gz` | ✓ |
| `cargo run --release -p cargo-exasol-udf -- exasol-udf validate target/release/libscalar_double.so` prints `fingerprint 0.35.0:rustc_1.100.1__20ddd0171_2026-11-25_ — OK`; `grep -ac rustc_1.100.1` prints 1 | ✓ (the version reads 0.36.0 after the version bump) |
| `git grep -n '1\.98\.1' -- ':!specs/_decision' ':!specs/_plans'` prints only the upgrade-note line and the 3 `specs/architecture.md` lines that the architecture delta replaces | ✓ |

## Tool Evidence

### Linter

```
cargo clippy --workspace --all-targets --all-features -- -D warnings: exit 0
```

### Formatter

```
cargo fmt --all -- --check: exit 0
```

## Scenario Coverage

| Domain | Feature | Scenario | Test Location | Test Name | Passes |
|--------|---------|----------|---------------|-----------|--------|
| all | all | Existing scenarios, unchanged | workspace | `cargo test` | Pass |
| all | all | Existing integration scenarios, unchanged | `crates/it/tests/db_roundtrip.rs` | `db_roundtrip_all_scenarios` | Pass |

## Notes

- Cargo 1.100 stabilized a new build-dir layout: a dependency cdylib stays at `target/<profile>/build/<pkg>/<hash>/out/` and is not copied next to the test binary. 56 tests that `dlopen` fixtures could not find them. The shared `exa_mock_db::fixture_cdylib_path` now finds the newest copy, and it replaces three copies of the old lookup.
- Rust 1.100 clippy flagged `single_element_loop` in `connect_back.rs::cb_log`. The fix keeps the behavior.
- Cargo 1.100 also warns about `redundant_homepage` and an unused `prost-types` workspace dependency. These are warnings that fail no CI command, and this change leaves them.
- Local DNS: `exasol/docker-db` uses `NameServers = 8.8.8.8`, which this host cannot reach, so `resolv_udf_resolves_external_host` failed here on both this branch and `main` (Rust 1.98.1). The integration run used a database container whose `/etc/resolv.conf` points at the Podman resolvers. CI runners reach 8.8.8.8.
- Integration ran on 2026.1.1 only. CI runs the 8.29.x / 2025.1.x / 2026.1.x matrix.
