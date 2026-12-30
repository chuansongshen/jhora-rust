use std::env;
use std::path::PathBuf;

const C_FILES: &[&str] = &[
    "swedate.c",
    "swehouse.c",
    "swejpl.c",
    "swemmoon.c",
    "swemplan.c",
    "sweph.c",
    "swephlib.c",
    "swecl.c",
    "swehel.c",
];

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let vendor_dir = env::var("SWISSEPH_SRC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest_dir.join("../../vendor/swisseph"));

    println!("cargo:rerun-if-env-changed=SWISSEPH_SRC_DIR");
    println!("cargo:rerun-if-changed=build.rs");

    if !vendor_dir.join("swephexp.h").is_file() {
        panic!(
            "Swiss Ephemeris 2.10.03 C 源码缺失: {}。请先运行 `python3 scripts/install_swisseph_src.py`。",
            vendor_dir.display()
        );
    }

    let mut build = cc::Build::new();
    build.include(&vendor_dir).warnings(false).opt_level(2);

    for file in C_FILES {
        let path = vendor_dir.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        build.file(path);
    }

    build.compile("swe");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        println!("cargo:rustc-link-lib=m");
    }
}
