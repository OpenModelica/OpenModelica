//! Links OMEncryption's interface for loading encrypted packages, the SEMLA tool
//! library and its OpenSSL for the `encryption` feature. CMake collects the
//! archives into `OMC_ENCRYPTION_NATIVE_DIR/lib`.

use std::path::Path;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(encryption)");
    println!("cargo:rerun-if-env-changed=OMC_ENCRYPTION_NATIVE_DIR");
    if std::env::var_os("CARGO_FEATURE_ENCRYPTION").is_none()
        || std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32")
    {
        return;
    }
    let dir = std::env::var_os("OMC_ENCRYPTION_NATIVE_DIR").expect(
        "the encryption feature needs OMC_ENCRYPTION_NATIVE_DIR (the rust_encryption_native_collect CMake target)",
    );
    let lib = Path::new(&dir).join("lib");
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rerun-if-changed={}", lib.display());
    // In link order. OpenSSL's archives are libssl.lib on MSVC, libssl.a elsewhere.
    for name in ["parse_encryption", "tool", "ssl", "crypto"] {
        let link_name = [
            (format!("{name}.lib"), name.to_owned()),
            (format!("lib{name}.lib"), format!("lib{name}")),
            (format!("lib{name}.a"), name.to_owned()),
        ]
        .into_iter()
        .find(|(file, _)| lib.join(file).exists())
        .map(|(_, link_name)| link_name)
        .unwrap_or_else(|| panic!("{} has no archive for {name}", lib.display()));
        println!("cargo:rustc-link-lib=static={link_name}");
    }
    let system_libs: &[&str] = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => &["crypt32", "ws2_32", "advapi32", "user32", "bcrypt"],
        Ok("linux") => &["dl", "pthread"],
        _ => &[],
    };
    for l in system_libs {
        println!("cargo:rustc-link-lib=dylib={l}");
    }
    println!("cargo:rustc-cfg=encryption");
}
