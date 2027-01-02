//! The library, its interfaces and the browser build are pure Rust: nothing
//! they depend on, on any system, compiles or links C, C++ or assembly files.

/// Crates that exist to build or find code in other languages.
const BUILDERS: [&str; 10] = [
    "autotools",
    "bindgen",
    "cc",
    "cmake",
    "cxx",
    "cxx-build",
    "nasm-rs",
    "pkg-config",
    "system-deps",
    "vcpkg",
];

/// `-sys` crates that only declare what the system or the browser offers.
const DECLARATIONS: [&str; 4] = ["js-sys", "web-sys", "windows-sys", "linux-raw-sys"];

#[test]
fn no_dependency_builds_or_links_foreign_code() {
    // The lock files list the optional and system specific dependencies too.
    for file in ["Cargo.lock", "bindings/Cargo.lock", "web/Cargo.lock"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
        let lock = std::fs::read_to_string(path).unwrap();
        let names: Vec<&str> = lock
            .lines()
            .filter_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
            .collect();
        assert!(names.contains(&"mojifolia"), "{file} was not understood");
        let foreign: Vec<_> = names
            .into_iter()
            .filter(|n| BUILDERS.contains(n) || n.ends_with("-sys") && !DECLARATIONS.contains(n))
            .collect();
        assert!(foreign.is_empty(), "{file}: not pure Rust: {foreign:?}");
    }
}
