//! The host state of a run, model errors, the external array layout and native
//! stdout, shared by both engines.

use openmodelica_sim_meta::driver::AssertHold;

thread_local! {
    /// Violations that did not throw: `[kind, cond, msg, file, sline, scol, eline,
    /// ecol, read_only, initial, eq]`, `kind` per `driver::ASSERT_*`.
    static PENDING_WARNINGS: std::cell::RefCell<Vec<[i32; 11]>> = const { std::cell::RefCell::new(Vec::new()) };
    /// C's `noThrowAsserts`: the driver has the model on a provisional state, so
    /// `rt_assert` holds a violation instead of telling the caller to trap.
    static ASSERT_HOLD: std::cell::Cell<AssertHold> = const { std::cell::Cell::new(AssertHold::Throw) };
    /// Executed `reinit`s, `(state SimData offset, value)`, for the driver's
    /// `LOG_EVENTS` block. Only filled while that stream is on.
    static PENDING_REINITS: std::cell::RefCell<Vec<(u32, f64)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Per-store host state. Store data, not thread-locals: a run and the FMI faces
/// of an artifact are separate stores on one thread.
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
pub struct HostState {
    pub wasi: openmodelica_wasi::wasi::WasiCtx,
    /// The model module imports it, so `Caller::get_export` cannot find it.
    pub memory: Option<wasmtime::Memory>,
    /// What a library's `ModelicaError` throws; only a model with external "C" has it.
    model_error: Option<(wasmtime::Tag, wasmtime::ExnRefPre)>,
    /// The libraries' shadow stack, which a caught throw leaves claimed.
    pub shadow_stack: Option<wasmtime::Global>,
    /// An artifact's own `rt_ext_error_report`.
    pub ext_error_report: Option<wasmtime::TypedFunc<u32, ()>>,
    /// The libraries' `vsnprintf`, for `ModelicaFormat*` messages.
    pub vsnprintf: Option<wasmtime::TypedFunc<(i32, i32, i32, i32), i32>>,
    /// The libraries' `strtod`, for what [`crate::dylink_wasmtime`]'s does not parse.
    pub strtod: Option<wasmtime::TypedFunc<(i32, i32), f64>>,
}

#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
impl HostState {
    pub fn new(wasi: openmodelica_wasi::wasi::WasiCtx) -> Self {
        HostState {
            wasi,
            memory: None,
            model_error: None,
            shadow_stack: None,
            ext_error_report: None,
            vsnprintf: None,
            strtod: None,
        }
    }
}

#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
mod model_error {
    use super::HostState;
    use wasmtime::{AsContextMut, ExnRef, ExnRefPre, ExnType, Rooted, Tag, Val};

    /// `None` clears it.
    pub fn set_tag(mut store: impl AsContextMut<Data = HostState>, tag: Option<Tag>) -> Result<(), wasmtime::Error> {
        let entry = match tag {
            Some(tag) => {
                let ty = ExnType::from_tag_type(&tag.ty(&store.as_context_mut()))?;
                Some((tag, ExnRefPre::new(&mut store, ty)))
            }
            None => None,
        };
        store.as_context_mut().data_mut().model_error = entry;
        Ok(())
    }

    /// A fresh exception object to throw, when this run catches them at all.
    pub fn exception(
        store: &mut impl AsContextMut<Data = HostState>,
    ) -> Result<Option<Rooted<ExnRef>>, wasmtime::Error> {
        let Some((tag, pre)) = store.as_context_mut().data_mut().model_error.take() else {
            return Ok(None);
        };
        let exn = ExnRef::new(&mut *store, &pre, &tag, &[]);
        store.as_context_mut().data_mut().model_error = Some((tag, pre));
        exn.map(Some)
    }

    /// `rt.rt_ext_stack_save`: the libraries' shadow stack, which the module's own
    /// (`__stack_pointer` in the runtime) is not — they are separate instances here.
    pub fn save_shadow_stack(mut store: impl AsContextMut<Data = HostState>) -> Result<i32, wasmtime::Error> {
        match store.as_context().data().shadow_stack {
            Some(g) => Ok(g.get(&mut store).i32().unwrap_or(0)),
            None => Ok(0),
        }
    }

    /// `rt.rt_ext_stack_restore`.
    pub fn restore_shadow_stack(
        mut store: impl AsContextMut<Data = HostState>,
        sp: i32,
    ) -> Result<(), wasmtime::Error> {
        if let Some(g) = store.as_context().data().shadow_stack {
            g.set(&mut store, Val::I32(sp))?;
        }
        Ok(())
    }
}

#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
pub use model_error::{
    exception as model_error_exception, restore_shadow_stack, save_shadow_stack, set_tag as set_model_error_tag,
};

/// The runtime array object as both engines' external-"C" trampolines read it:
/// header `[refcount][elem kind][ndims][total][dim…]`, then the flat row-major
/// elements from the next 8-byte boundary on.
pub mod array_abi {
    use openmodelica_external_c::SigTy;

    /// Every heap handle is a 4-byte `i32`.
    pub fn elem_size(elem: &SigTy) -> usize {
        match elem {
            SigTy::Real => 8,
            _ => 4,
        }
    }

    /// Copy `src` to `dst` converting between row-major and column-major storage
    /// (C's `convert_alloc_*_{to,from}_f77`, without its 2-D-only restriction).
    pub fn reorder(src: &[u8], dst: &mut [u8], dims: &[usize], esz: usize, to_fortran: bool) {
        if let [d0, d1] = *dims {
            for i in 0..d0 {
                for j in 0..d1 {
                    let (r, c) = (i * d1 + j, i + j * d0);
                    let (from, to) = if to_fortran { (r, c) } else { (c, r) };
                    dst[to * esz..(to + 1) * esz].copy_from_slice(&src[from * esz..(from + 1) * esz]);
                }
            }
            return;
        }
        let total: usize = dims.iter().product();
        let mut idx = vec![0usize; dims.len()];
        for r in 0..total {
            let mut c = 0usize;
            let mut stride = 1usize;
            for k in 0..dims.len() {
                c += idx[k] * stride;
                stride *= dims[k];
            }
            let (from, to) = if to_fortran { (r, c) } else { (c, r) };
            dst[to * esz..(to + 1) * esz].copy_from_slice(&src[from * esz..(from + 1) * esz]);
            for k in (0..dims.len()).rev() {
                idx[k] += 1;
                if idx[k] < dims[k] {
                    break;
                }
                idx[k] = 0;
            }
        }
    }
}

/// Redirect the process's stdout/stderr into the run's log for one capture phase
/// (`openmodelica_wasi::wasi::set_native_capture`). A temp file, not a pipe, which
/// would deadlock on its buffer with nothing draining it; `fflush(NULL)` empties
/// libc's own buffers into it before each read.
#[cfg(not(target_arch = "wasm32"))]
pub mod native_stdout {
    use std::cell::RefCell;

    /// Raw CRT fds throughout: a `File` must not own the same one, or both close it.
    struct Redirect {
        fd: i32,
        saved_out: i32,
        saved_err: i32,
    }

    thread_local! {
        static ACTIVE: RefCell<Option<Redirect>> = const { RefCell::new(None) };
    }

    pub fn install() {
        openmodelica_wasi::wasi::set_native_capture(openmodelica_wasi::wasi::NativeCapture { begin, write, end });
    }

    /// C's `messageText`: written whole and now, so our log lines and a `dlopen`ed
    /// external's own output reach the log in the order the two produced them.
    /// To the capture's own fd, which fds 1 and 2 are dups of: fd 1 may be
    /// redirected on top of ours, as the Ipopt solve pipes it.
    fn write(bytes: &[u8], _is_err: bool) -> bool {
        let Some(fd) = ACTIVE.with(|a| a.borrow().as_ref().map(|r| r.fd)) else {
            return false;
        };
        let mut rest = bytes;
        unsafe {
            // Whatever an external left in libc's buffers happened before this line.
            libc::fflush(std::ptr::null_mut());
            while !rest.is_empty() {
                // Windows counts bytes in a c_uint, POSIX in a size_t.
                let n = libc::write(fd, rest.as_ptr() as *const _, rest.len() as _);
                if n <= 0 {
                    break;
                }
                rest = &rest[n as usize..];
            }
        }
        true
    }

    fn begin() {
        ACTIVE.with(|a| {
            let mut a = a.borrow_mut();
            if a.is_some() {
                return;
            }
            let Some(fd) = scratch_fd() else { return };
            unsafe {
                let (saved_out, saved_err) = (libc::dup(1), libc::dup(2));
                if saved_out < 0 || saved_err < 0 {
                    libc::close(fd);
                    return;
                }
                libc::fflush(std::ptr::null_mut());
                libc::dup2(fd, 1);
                libc::dup2(fd, 2);
                *a = Some(Redirect {
                    fd,
                    saved_out,
                    saved_err,
                });
            }
        });
    }

    /// The most of a run's output that is kept: a run that prints without end
    /// must not take the memory of the process with it.
    const MAX_OUTPUT: usize = 64 << 20;

    fn end() -> Vec<u8> {
        ACTIVE.with(|a| {
            let Some(r) = a.borrow_mut().take() else {
                return Vec::new();
            };
            let mut out = Vec::new();
            unsafe {
                libc::fflush(std::ptr::null_mut());
                libc::dup2(r.saved_out, 1);
                libc::dup2(r.saved_err, 2);
                libc::close(r.saved_out);
                libc::close(r.saved_err);
                let size = libc::lseek(r.fd, 0, libc::SEEK_END).max(0) as usize;
                libc::lseek(r.fd, 0, libc::SEEK_SET);
                let mut buf = [0u8; 8192];
                while out.len() < MAX_OUTPUT {
                    let n = libc::read(r.fd, buf.as_mut_ptr() as *mut _, buf.len() as _);
                    if n <= 0 {
                        break;
                    }
                    out.extend_from_slice(&buf[..n as usize]);
                }
                if size > out.len() {
                    out.extend_from_slice(format!("\n... {} more bytes of output\n", size - out.len()).as_bytes());
                }
                libc::close(r.fd);
            }
            out
        })
    }

    /// A file only this redirect can reach: unlinked at once on unix, delete-on-close
    /// on Windows, where an open file cannot be unlinked.
    fn scratch_fd() -> Option<i32> {
        let path = std::env::temp_dir().join(format!("om-simout-{}", std::process::id()));
        let mut opts = std::fs::File::options();
        opts.read(true).write(true).create(true).truncate(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
            opts.custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
        }
        let file = opts.open(&path).ok()?;
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&path);
            Some(std::os::fd::IntoRawFd::into_raw_fd(file))
        }
        // `_open_osfhandle` takes the handle over, so `File` must give it up first.
        #[cfg(windows)]
        {
            let h = std::os::windows::io::IntoRawHandle::into_raw_handle(file);
            match unsafe { libc::open_osfhandle(h as isize, 0) } {
                fd if fd >= 0 => Some(fd),
                _ => None,
            }
        }
    }
}

/// The browser has no process stdout to redirect.
#[cfg(target_arch = "wasm32")]
pub mod native_stdout {
    pub fn install() {}
}
