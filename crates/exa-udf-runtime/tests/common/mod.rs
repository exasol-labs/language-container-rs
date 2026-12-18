//! Shared helpers for the runtime's integration tests.

/// Fixtures are dev-dependencies of this crate: the edge is what makes Cargo build them.
pub use exa_mock_db::fixture_cdylib_path;
