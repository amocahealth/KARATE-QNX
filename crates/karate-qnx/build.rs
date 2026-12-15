use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=native/qnx_support.c");
    println!("cargo:rerun-if-changed=native/qnx_support.h");
    println!("cargo:rerun-if-changed=../../include/karate_devctl.h");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "nto" {
        return;
    }

    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let spec = match arch.as_str() {
        "x86_64" => "gcc_ntox86_64",
        "aarch64" => "gcc_ntoaarch64le",
        other => panic!("unsupported QNX architecture {other}"),
    };

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let include = manifest.join("../../include");
    let source = manifest.join("native/qnx_support.c");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let object = out_dir.join("qnx_support.o");
    let archive = out_dir.join("libkarate_qnx_support.a");

    let compile = Command::new("qcc")
        .arg(format!("-V{spec}"))
        .args(["-std=gnu11", "-Wall", "-Wextra", "-c", "-O2"])
        .arg(format!("-I{}", include.display()))
        .arg(&source)
        .arg("-o")
        .arg(&object)
        .status()
        .unwrap_or_else(|err| panic!("failed to run qcc ({err}). Source qnxsdp-env.sh first."));
    if !compile.success() {
        panic!("qcc failed to compile native/qnx_support.c");
    }

    let archive_status = Command::new("ar")
        .args(["crs"])
        .arg(&archive)
        .arg(&object)
        .status()
        .unwrap_or_else(|err| panic!("failed to run ar ({err})"));
    if !archive_status.success() {
        panic!("ar failed to archive qnx_support.o");
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=karate_qnx_support");
}
