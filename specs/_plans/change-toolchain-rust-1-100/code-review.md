# Code Review Findings: change-toolchain-rust-1-100

## Summary
- Files reviewed: 14
- Total findings: 3

The toolchain literals in `rust-toolchain.toml`, `Dockerfile`, `.github/workflows/ci.yml`, `README.md`, and `docs/*` match the plan. `git grep -n '1\.98\.1' -- ':!specs/_decision' ':!specs/_plans'` prints the intended upgrade-note line, plus three lines in `specs/architecture.md`. Those three are covered by the plan's architecture delta, which `/speq:record` applies. The shared `exa_mock_db::fixture_cdylib_path` replaces three copies of the lookup, and every caller now uses it (`tests/common/mod.rs` re-exports it, `tests/fixtures.rs`, `benches/protocol.rs`). The `cb_log` rewrite keeps its old behavior: it writes to the file, or to stderr if the file cannot be opened. The `[workspace.package].version` bump to 0.36.0 and the `Cargo.lock` update are not in this change set. They belong to the `/speq:implement-pr` version step.

## Findings

### crates/exa-udf-runtime/src/connect_back.rs

#### [MISPLACED_DOC_COMMENT] `cb_log` carries `open_connection`'s doc comment
- Location: lines 285-288, above `fn cb_log`
- Issue: This change edits `cb_log`, but the doc comment above it describes `open_connection` ("Open a new external-client session ... SSL verification is disabled"). So rustdoc and IDE hovers show the wrong text for both functions.
- Fix: Move the four `///` lines (285-288) from above `fn cb_log` to directly above `pub fn open_connection`.

### crates/exa-mock-db/src/fixture.rs

#### [COMMENT_NARRATES_HISTORY] `find_cdylib` doc compares to the old layout
- Location: lines 19-20, doc comment of `find_cdylib`
- Issue: The clause "as the single `deps/` copy of the older layout was" tells the history of the layout instead of the invariant. The AGENTS.md code-style rules forbid comments that narrate history.
- Fix: In `crates/exa-mock-db/src/fixture.rs`, replace the `find_cdylib` doc comment with `/// The newest \`<build>/*/*/out/<lib>\` cdylib: several feature sets leave several hash dirs, and the newest is the one Cargo built last.`

### crates/exa-mock-db/src/fixture_tests.rs

#### [TEST_LEAKS_TEMP_DIRS] Scratch directories stay in the temp dir after each run
- Location: `scratch`, and the end of `picks_the_most_recently_built_copy` and `missing_fixture_names_the_file_and_the_searched_dir`
- Issue: Each run creates `exa-mock-db-{newest,missing}-<pid>` under `std::env::temp_dir()` and never removes it. Each new process id leaves two more directories behind.
- Fix: In both tests in `crates/exa-mock-db/src/fixture_tests.rs`, add `fs::remove_dir_all(&build).unwrap();` as the last statement, after the assertions.
