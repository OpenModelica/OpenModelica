// A Mach-O library records the path its dependents load it from (its install
// name), and ld64 defaults that to the output path — here the cargo target
// directory of whoever built it. `@rpath` defers the lookup to the loading
// binary's rpath list instead, which the omc launcher (openmodelica/build.rs)
// and the CMake install rules point at the install layout.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libOpenModelicaCompiler.dylib");
    }
    // Where libLLVM is, from cmake/OMCLLVM.cmake.
    println!("cargo:rerun-if-env-changed=OMC_LLVM_RPATH");
    if let Some(rpath) = std::env::var_os("OMC_LLVM_RPATH").filter(|_| std::env::var_os("CARGO_FEATURE_LLVM").is_some())
    {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-rpath,{}", rpath.to_string_lossy());
    }
}
