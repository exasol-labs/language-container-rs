# Plan Review Findings: fix-connect-back-debug-log

## Summary
- Axes checked: 4/4
- Total findings: 3 (Blockers: 0, Findings: 3)
- Intent Fidelity blockers: 0

## Intent Fidelity
No objection. Axis checked: the request asks to replace the `cb_log` calls with `tracing::debug!`, delete the `/tmp/cb_debug.txt` write and the `#[allow(clippy::single_element_loop)]`, and drop the harness `cb_debug.txt` search. `plan.md` § Requirements and § Dead Code Removal cover all four. The version bump and the `debug` level for every line, SQL and errors included, come from `## Interview`. D1 keeps the other `dump_udf_logs` sections, which is in scope. The code has 3 `cb_debug` sites and about 30 `cb_log` sites, all in `connect_back.rs` and `crates/it/src/lib.rs:275`, which matches § Context.

## Feasibility

#### [UNSTATED_ASSUMPTION] FINDINGS
- Location: plan.md § Verification › Scenario Coverage
- Issue: The unit test "calls `open_connection` with a `ConnInfo` whose address refuses connections (`127.0.0.1:1`)" and expects `UdfError::ConnectBack`. This depends on exarrow-rs failing at once with no retry or long connect timeout on `ECONNREFUSED`, and on `Driver::open` accepting the DSN offline. The plan does not state this. No current unit test calls `open_connection` (`connect_back_tests.rs` tests only DSN building and value mapping), so nothing confirms it yet.
- Fix: Add a direction to intent.md § Directions: "The unit test relies on exarrow-rs returning an error at once for a refused `127.0.0.1:1` connection, with no network access or retry. If it does not, the test checks only the events emitted before `db.connect` (the `open_connection` address line) and accepts any `Err`."

No other objection. Axis checked: `tracing` is already a dependency of `exa-udf-runtime` (Cargo.toml:16) and `tracing-subscriber` is a dev-dependency (:49). `with_default` is thread-local, and `connect_back_rt().block_on` runs on the caller thread, so the capture sees events from inside the `catch_unwind`. `rowset_tests.rs:1296` already uses this capture pattern. The version sites are Cargo.toml:93 and :101 only. NFR: removing the file write takes SQL text out of the sandbox filesystem, and the user chose to log SQL at `debug`.

## Requirement Quality

#### [COMPLETENESS_GAP] FINDINGS
- Location: runtime/debug-output/spec.md § Scenario: Connect-back diagnostics are debug-level tracing events, WHEN step
- Issue: The WHEN step lists "the connection open, the start and end of a statement, an error, or a caught panic". The `Drop` shutdown lines (`drop: shutdown start/done`) and the transaction-control calls (`{name}`, `connect_back.rs:241`) are diagnostics too, and the list leaves them out. But plan.md § Requirements says "Each former `cb_log` call becomes one `tracing::debug!` event".
- Fix: In the spec's WHEN step, replace the list with "any connect-back diagnostic, including connection open and close, statement and transaction-control start and end, errors, and caught panics".

#### [COMPLETENESS_GAP] FINDINGS
- Location: plan.md § Verification › Scenario Coverage, test description
- Issue: The assertion "`/tmp/cb_debug.txt` does not exist afterwards" depends on the environment. A file left by an older build on a shared dev box makes the test fail. The assertion also passes for code that writes the file under another path, or writes raw `[slc-cb]` lines to stderr, so it does not test the "no file or raw stderr" THEN clause. The `git grep` manual check is the real guard.
- Fix: In § Scenario Coverage, drop the `/tmp/cb_debug.txt` assertion from the unit test. State that the `git grep -n 'cb_log\|cb_debug'` row in § Manual Testing covers the MUST NOT clause. If you keep the file check, the test must first remove the file, then assert that it does not exist.

No other objection. Axis checked: `speq feature list` shows that only `runtime/debug-output` deals with log output. No recorded spec mentions `cb_debug` or `slc-cb`. The new scenario agrees with the existing Background line "The runtime writes all diagnostics to stderr through the `tracing` crate" and with the scenario "Every runtime line is tagged with its origin VM". The delta does not touch the Background.

## Design Depth
No objection. Axis checked: the plan removes a shallow side-channel helper and puts the existing `tracing` path in its place, with no new module or interface. Connect-back stays host-side, and nothing crosses the `.so` boundary. intent.md has no `ADR: yes` direction, and the plan has no architecture delta. That is correct, because no component, boundary, or dependency changes (`tracing` is already listed in the Tech Stack). No accepted ADR covers connect-back logging.
