//! Locates a fixture cdylib that Cargo built as a dependency of the running test or bench.

use std::path::{Path, PathBuf};

/// Path of the fixture cdylib `lib` that Cargo built for the running test or bench binary.
///
/// Since Cargo 1.100 a dependency cdylib stays at `<profile>/build/<pkg>/<hash>/out/` and is not
/// copied next to the test binary, which itself sits in its own `<profile>/build/<pkg>/<hash>/out/`.
/// Scoped to cargo-driven host runs: a copied test binary or a cross-compile does not find it.
pub fn fixture_cdylib_path(lib: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("current_exe");
    let build = exe
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .unwrap_or_else(|| panic!("test binary {exe:?} is not under a Cargo `build/` directory"));
    find_cdylib(build, lib).unwrap_or_else(|e| panic!("{e}"))
}

/// The newest `<build>/*/*/out/lib<lib>.so`: several feature sets leave several hash dirs, and
/// the newest is the one Cargo built last.
fn find_cdylib(build: &Path, lib: &str) -> Result<PathBuf, String> {
    let file = format!(
        "{}{lib}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let read = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    read(build)
        .flat_map(|pkg| read(&pkg.path()).collect::<Vec<_>>())
        .map(|hash| hash.path().join("out").join(&file))
        .filter_map(|so| Some((so.metadata().ok()?.modified().ok()?, so)))
        .max_by_key(|(mtime, _)| *mtime)
        .map(|(_, so)| so)
        .ok_or_else(|| {
            format!(
                "fixture cdylib `{file}` not found under {}/*/*/out: is `{lib}`'s crate a dependency of the test crate?",
                build.display()
            )
        })
}

#[cfg(test)]
#[path = "fixture_tests.rs"]
mod tests;
