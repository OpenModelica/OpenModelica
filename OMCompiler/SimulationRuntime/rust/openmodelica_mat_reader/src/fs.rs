//! Where the result readers get their bytes: plain `std::fs`, or
//! `openmodelica_wasi`'s in-memory store with the `vfs` feature. The store is the
//! only filesystem on wasm32-unknown-unknown, hence the refusal below.

#[cfg(all(
    target_arch = "wasm32",
    not(target_os = "wasi"),
    not(target_os = "emscripten"),
    not(feature = "vfs")
))]
compile_error!(
    "wasm32-unknown-unknown has no OS filesystem: build openmodelica_mat_reader \
     with the `vfs` feature so the readers go through openmodelica_wasi's store"
);

#[cfg(feature = "vfs")]
pub use openmodelica_wasi::fs::{Reader, open_read, read};

#[cfg(not(feature = "vfs"))]
mod plain {
    use std::io;

    pub use std::fs::File as Reader;

    pub fn open_read(path: &str) -> io::Result<Reader> {
        Reader::open(path)
    }

    pub fn read(path: &str) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }
}

#[cfg(not(feature = "vfs"))]
pub use plain::{Reader, open_read, read};
