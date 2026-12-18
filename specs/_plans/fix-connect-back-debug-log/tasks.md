# Tasks: fix-connect-back-debug-log

- [x] Test: connect-back diagnostics are debug-level tracing events (`connect_back_diagnostics_are_debug_tracing_events`) (Scenario)
- [x] Replace every `cb_log` call with `tracing::debug!` and delete `cb_log` and its clippy allow (Requirements: Same messages, No file or raw stderr)
- [x] Drop the `cb_debug.txt` search from `Harness::dump_udf_logs` (Dead Code Removal)
- [x] Manual checks: `git grep` for `cb_log`/`cb_debug`, integration connect-back scenarios (Verification)
