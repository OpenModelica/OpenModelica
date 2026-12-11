//! The `omgendoc` of an installed distribution: like `omc`, a launcher into
//! libOpenModelicaCompiler.so.

use std::os::raw::{c_char, c_int};

unsafe extern "C" {
    fn omgendoc_cli_run(argc: c_int, argv: *const *const c_char) -> c_int;
}

fn main() -> std::process::ExitCode {
    openmodelica::launch(omgendoc_cli_run)
}
