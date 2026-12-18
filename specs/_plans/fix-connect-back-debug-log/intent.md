# Intent: fix-connect-back-debug-log

## Interview

- Q: The connect-back diagnostics include the full SQL text of every `query_for_each`, `execute`, and `execute_batch` call. At which `tracing` level does the replacement log them?
  A: All at `debug`, SQL included, as proposed in the PR #144 review. Visible only with `%udf_debug_level debug` or lower.
  Rejected: SQL lines at `trace`, lifecycle lines at `debug`.
- Q: The error and panic diagnostics are also returned to the UDF as `UdfError::ConnectBack`. What level do they get?
  A: `debug` like the rest: the error already reaches the UDF and the database as `UdfError`, so the log line is diagnostic only.
  Rejected: `warn`.
- Q: Removing the file and stderr writes is observable, and an observable runtime change gets a version bump that forces every downstream UDF rebuild. Bump?
  A: Patch bump to 0.36.1: the runtime's stderr and sandbox file output change.
  Rejected: No bump.

## Directions

- [D1] The integration harness's `dump_udf_logs` drops only its `cb_debug.txt` search and keeps the database log sections; nothing writes that file after this change.
- [D2] The unit test relies on exarrow-rs failing at once for a refused `127.0.0.1:1` connection, with no network access or retry; if it does not, the test checks only the address line emitted before `db.connect` and accepts any `Err`.
