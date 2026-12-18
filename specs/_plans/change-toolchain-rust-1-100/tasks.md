# Tasks: change-toolchain-rust-1-100

- [x] Pin Rust 1.100.1 in `rust-toolchain.toml` and the `Dockerfile` builder (Requirements: Toolchain pin, Builder image)
- [x] Move every CI toolchain reference in `.github/workflows/ci.yml` to 1.100.1 (Requirements: CI)
- [x] Update `README.md`, `docs/writing-a-udf.md`, `docs/installation.md`, `docs/cargo-ecosystem.md` (Requirements: Docs)
- [x] Fix new compiler and clippy diagnostics from Rust 1.99/1.100 (intent D2)
- [x] Confirm no stale `1.98.1` literal (Requirements: No stale literal)
- [x] Run unit and integration suites on 1.100.1 (Verification: Scenario Coverage)
- [x] Manual checks: rustc version, SLC Docker build, fingerprint validate (Verification: Manual Testing)
- [x] Replace the fixture cdylib lookup for Cargo 1.100's build-dir layout with `exa_mock_db::fixture_cdylib_path` (intent D2)
