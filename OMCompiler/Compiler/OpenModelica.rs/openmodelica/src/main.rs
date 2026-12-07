use std::os::raw::{c_char, c_int};

// The compiler itself lives in `libOpenModelicaCompiler.so` (the
// `libopenmodelica_compiler` cdylib). This executable is a thin launcher that
// dynamically links that library and forwards its argv to the CLI entry point,
// so the ~400 MB of compiler code exists once on disk and is shared with the
// in-process OMEdit host rather than statically duplicated into both. The
// artifact dependency in Cargo.toml builds the .so and build.rs wires up the
// link search path + rpath.
unsafe extern "C" {
    fn omc_cli_run(argc: c_int, argv: *const *const c_char) -> c_int;
}

fn main() -> std::process::ExitCode {
    openmodelica::launch(omc_cli_run)
}
