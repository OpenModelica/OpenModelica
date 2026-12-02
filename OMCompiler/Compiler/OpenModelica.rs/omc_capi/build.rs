// Link libOpenModelicaCompiler from the cargo profile directory, as
// openmodelica/build.rs does for the launcher. Both libraries are installed in
// the same directory, so the runtime search path is the library's own.
fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR set by cargo");
    let dir = std::path::Path::new(&out_dir)
        .ancestors()
        .nth(3)
        .expect("OUT_DIR has the <target>/<profile>/build/<pkg>/out layout")
        .display()
        .to_string();

    if target_os == "windows" {
        println!("cargo:rustc-link-arg-cdylib={dir}/OpenModelicaCompiler.dll.lib");
        println!("cargo:rerun-if-changed={dir}/OpenModelicaCompiler.dll.lib");
        return;
    }
    let origin = if target_os == "macos" {
        // The install renames liblibOMCDLL.dylib.
        println!("cargo:rustc-link-arg-cdylib=-Wl,-install_name,@rpath/libOMCDLL.dylib");
        "@loader_path"
    } else {
        "$ORIGIN"
    };
    println!("cargo:rustc-link-arg-cdylib=-Wl,-rpath,{origin}");
    // After the objects, so that --as-needed keeps the DT_NEEDED.
    println!("cargo:rustc-link-arg-cdylib=-L{dir}");
    println!("cargo:rustc-link-arg-cdylib=-lOpenModelicaCompiler");
}
