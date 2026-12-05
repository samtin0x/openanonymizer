//! Every crate of the repository, and the Python binding, ships its own copy of the licence files, because a
//! package can only include files from its own directory (and symbolic links break on Windows checkouts). The
//! copies must stay identical to the authoritative files at the repository root.

use std::path::{Path, PathBuf};

/// Each package directory, relative to the repository root, with the root files it ships.
const COPIES: &[(&str, &[&str])] = &[
    ("crates/openanonymizer", &["LICENSE", "THIRD_PARTY_NOTICES"]),
    ("crates/openanonymizer-core", &["LICENSE", "THIRD_PARTY_NOTICES"]),
    ("crates/openanonymizer-cli", &["LICENSE", "THIRD_PARTY_NOTICES"]),
    ("crates/openanonymizer-model", &["LICENSE", "THIRD_PARTY_NOTICES"]),
    ("crates/openanonymizer-stdnum", &["LICENSE", "THIRD_PARTY_NOTICES", "COPYING.LESSER"]),
    ("bindings/python", &["LICENSE", "THIRD_PARTY_NOTICES", "COPYING.LESSER"]),
];

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn every_package_ships_the_root_licence_files_unchanged() {
    let root = repository_root();
    for (package, files) in COPIES {
        for file in *files {
            let copy = root.join(package).join(file);
            let meta = std::fs::symlink_metadata(&copy).unwrap_or_else(|e| panic!("{}: {e}", copy.display()));
            assert!(meta.is_file(), "{package}/{file} must be a regular file, not a link");
            assert!(read(&copy) == read(&root.join(file)), "{package}/{file} differs from the root {file}");
        }
    }
}
