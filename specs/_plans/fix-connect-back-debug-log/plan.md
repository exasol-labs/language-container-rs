# Plan: fix-connect-back-debug-log

## Summary

Replace the leftover `cb_log` helper in the connect-back runtime with `tracing::debug!` events, so connect-back diagnostics follow the `%udf_debug_level` setting like every other runtime line. The runtime stops writing `/tmp/cb_debug.txt` and unfiltered `[slc-cb]` lines to stderr.

## Context

- `crates/exa-udf-runtime/src/connect_back.rs` routes about 20 connect-back diagnostics through `cb_log`, which appends each line to `/tmp/cb_debug.txt` and falls back to an unfiltered `[slc-cb]` line on stderr when the file cannot be opened.
- The lines include the full SQL text of each connect-back statement and are written at every debug level.
- `runtime/debug-output` states that the runtime writes all diagnostics to stderr through `tracing`; `cb_log` contradicts it.
- PR #144 kept `cb_log` unchanged under `#[allow(clippy::single_element_loop)]` and left its removal to this change.
- `Harness::dump_udf_logs` in `crates/it/src/lib.rs` searches the container for `cb_debug.txt` when an integration scenario fails.

## Features

| Feature | Status | Spec |
|---------|--------|------|
| runtime/debug-output | CHANGED | `runtime/debug-output/spec.md` |

## Impact

- Connect-back diagnostics appear only at `%udf_debug_level debug` or lower, as `tracing` lines tagged like every other runtime line. At the default `info` level the UDF log no longer receives `[slc-cb]` lines.
- The runtime no longer writes `/tmp/cb_debug.txt` inside the UDF sandbox, so connect-back SQL text no longer lands in a file.
- Patch release 0.36.1. The version is part of the ABI fingerprint, so every UDF `.so` built against 0.36.0 must be rebuilt.

## Requirements

| Requirement | Details |
|-------------|---------|
| Same messages | Each former `cb_log` call becomes one `tracing::debug!` event with the same information, without the `[cb]` prefix |
| No file or raw stderr | `cb_log`, its `#[allow(clippy::single_element_loop)]`, and the `/tmp/cb_debug.txt` path are gone from the workspace |
| Harness | `dump_udf_logs` no longer searches for `cb_debug.txt` |
| Version | `[workspace.package].version` and the pinned `exasol-udf-sdk` entry move to 0.36.1; `Cargo.lock` regenerated |

## Dead Code Removal

| Type | Location | Reason |
|------|----------|--------|
| Function | `crates/exa-udf-runtime/src/connect_back.rs` `cb_log` | Replaced by `tracing::debug!` |
| Harness step | `crates/it/src/lib.rs` `dump_udf_logs`, the `cb_debug.txt` search | Nothing writes the file |

## Verification

### Scenario Coverage

| Scenario | Test Type | Test Location | Test Name |
|----------|-----------|---------------|-----------|
| Connect-back diagnostics are debug-level tracing events | Unit | `crates/exa-udf-runtime/src/connect_back_tests.rs` | `connect_back_diagnostics_are_debug_tracing_events` |

The test installs a capturing `tracing` subscriber with `tracing::subscriber::with_default`, calls `open_connection` with a `ConnInfo` whose address refuses connections (`127.0.0.1:1`), and asserts: the call returns `UdfError::ConnectBack`; at `debug` the capture holds a `DEBUG` line naming the address; and at `info` the capture holds no connect-back line. The `git grep` row in Manual Testing covers the MUST NOT clause (no file, no raw stderr). The existing connect-back integration scenarios in `crates/it/tests/db_roundtrip.rs` cover `query_for_each`, `execute`, and `execute_batch` end to end.

### Manual Testing

| Feature | Command | Expected Output |
|---------|---------|-----------------|
| runtime/debug-output | `git grep -n 'cb_log\|cb_debug' -- ':!specs/_decision' ':!specs/_plans'` | No output |
| runtime/debug-output | `cargo test -p it --features integration`, then `grep -E 'scenario connect_back.* ok' ` on its output | Every connect-back scenario reports `ok` after the switch to `tracing` |

### Checklist

| Step | Command | Expected |
|------|---------|----------|
| Build | `cargo build --release` | Exit 0 |
| Test | `cargo test` | 0 failures |
| Integration | `cargo test -p it --features integration` | 0 failures |
| Lint | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 errors/warnings |
| Format | `cargo fmt --all -- --check` | No changes |
