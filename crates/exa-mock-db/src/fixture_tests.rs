use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::find_cdylib;

fn dll(lib: &str) -> String {
    format!(
        "{}{lib}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    )
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("exa-mock-db-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn place(build: &std::path::Path, pkg: &str, hash: &str, file: &str, age_secs: u64) -> PathBuf {
    let out = build.join(pkg).join(hash).join("out");
    fs::create_dir_all(&out).unwrap();
    let so = out.join(file);
    fs::write(&so, b"").unwrap();
    let mtime = SystemTime::now() - Duration::from_secs(age_secs);
    fs::File::options()
        .write(true)
        .open(&so)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    so
}

#[test]
fn picks_the_most_recently_built_copy() {
    let build = scratch("newest");
    place(&build, "scalar-double", "aaa", &dll("scalar_double"), 60);
    let newest = place(&build, "scalar-double", "bbb", &dll("scalar_double"), 0);
    place(&build, "set-sum", "ccc", &dll("set_sum"), 0);

    assert_eq!(find_cdylib(&build, "scalar_double").unwrap(), newest);
    fs::remove_dir_all(&build).unwrap();
}

#[test]
fn missing_fixture_names_the_file_and_the_searched_dir() {
    let build = scratch("missing");
    place(&build, "set-sum", "ccc", &dll("set_sum"), 0);

    let err = find_cdylib(&build, "scalar_double").unwrap_err();
    assert!(err.contains(&dll("scalar_double")), "{err}");
    assert!(err.contains(&build.display().to_string()), "{err}");
    fs::remove_dir_all(&build).unwrap();
}
