// Engine registrations binding the `wasi_snapshot_preview1` imports of the
// standalone wasm-jit *command* module to the engine-independent `WasiCtx`
// (moved to `openmodelica_wasi::wasi`, the single FS surface over the in-memory
// store). wasmtime is the native default (and the only engine testable without a
// browser); wasmer drives the OMEdit worker (js backend) and native-wasmer.
//
// `WasiCtx`, `SliceMem`, the `GuestMem` trait and the WASI constants all come
// from `openmodelica_wasi::wasi`; each `mod` below re-imports them via
// `use super::*`.

use metamodelica::Result;

pub use openmodelica_wasi::wasi::*;

// ─────────────────────────── wasmtime registration ───────────────────────────
//
// Native default engine. Host functions reach the guest memory and the fd table
// together via `Memory::data_and_store_mut`, which hands back
// `(&mut [u8], &mut HostState)` from the `Caller`. `proc_exit` records its code and
// traps; `run_command` turns that trap back into the exit code.

#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
mod wasmtime_impl {
    use super::*;
    use crate::host::HostState;
    use wasmtime::Caller;

    type Linker = wasmtime::Linker<HostState>;

    /// Borrow `(SliceMem, ctx)` from the caller, or ERRNO_FAULT if there is no
    /// memory: the one the engine registered for the run, which every module of
    /// the store shares and costs no lookup by name, else the caller's export.
    macro_rules! mem_ctx {
        ($caller:expr) => {{
            let mem = $caller
                .data()
                .memory
                .or_else(|| $caller.get_export("memory").and_then(|e| e.into_memory()));
            match mem {
                Some(m) => {
                    let (data, ctx) = m.data_and_store_mut(&mut $caller);
                    (SliceMem(data), &mut ctx.wasi)
                }
                None => return ERRNO_FAULT,
            }
        }};
    }

    /// Register the `wasi_snapshot_preview1` imports into `linker`.
    pub fn add_to_linker(linker: &mut Linker) -> Result<()> {
        let m = "wasi_snapshot_preview1";
        let wt = |r: std::result::Result<&mut Linker, wasmtime::Error>| {
            r.map(|_| ()).map_err(|_| "CodegenWasmJit: wasm engine error")
        };

        wt(linker.func_wrap(
            m,
            "fd_write",
            |mut c: Caller<'_, HostState>, fd: i32, iovs: i32, n: i32, nw: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_write(&mut mem, fd as u32, iovs as u32, n as u32, nw as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_read",
            |mut c: Caller<'_, HostState>, fd: i32, iovs: i32, n: i32, nr: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_read(&mut mem, fd as u32, iovs as u32, n as u32, nr as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_seek",
            |mut c: Caller<'_, HostState>, fd: i32, off: i64, whence: i32, no: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_seek(&mut mem, fd as u32, off, whence, no as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_open",
            |mut c: Caller<'_, HostState>,
             dirfd: i32,
             dirflags: i32,
             path: i32,
             plen: i32,
             oflags: i32,
             rb: i64,
             ri: i64,
             fdflags: i32,
             ofd: i32|
             -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.path_open(
                    &mut mem,
                    dirfd as u32,
                    dirflags as u32,
                    path as u32,
                    plen as u32,
                    oflags,
                    rb as u64,
                    ri as u64,
                    fdflags,
                    ofd as u32,
                )
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_filestat_get",
            |mut c: Caller<'_, HostState>, dirfd: i32, flags: i32, path: i32, plen: i32, buf: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.path_filestat_get(
                    &mut mem,
                    dirfd as u32,
                    flags as u32,
                    path as u32,
                    plen as u32,
                    buf as u32,
                )
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_filestat_get",
            |mut c: Caller<'_, HostState>, fd: i32, buf: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_filestat_get(&mut mem, fd as u32, buf as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_create_directory",
            |mut c: Caller<'_, HostState>, dirfd: i32, path: i32, plen: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.path_create_directory(&mut mem, dirfd as u32, path as u32, plen as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_unlink_file",
            |mut c: Caller<'_, HostState>, dirfd: i32, path: i32, plen: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.path_unlink_file(&mut mem, dirfd as u32, path as u32, plen as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_remove_directory",
            |mut c: Caller<'_, HostState>, dirfd: i32, path: i32, plen: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.path_remove_directory(&mut mem, dirfd as u32, path as u32, plen as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_rename",
            |mut c: Caller<'_, HostState>, ofd: i32, op: i32, ol: i32, nfd: i32, np: i32, nl: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.path_rename(
                    &mut mem, ofd as u32, op as u32, ol as u32, nfd as u32, np as u32, nl as u32,
                )
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_readdir",
            |mut c: Caller<'_, HostState>, fd: i32, buf: i32, buf_len: i32, cookie: i64, bufused: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_readdir(
                    &mut mem,
                    fd as u32,
                    buf as u32,
                    buf_len as u32,
                    cookie as u64,
                    bufused as u32,
                )
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_fdstat_get",
            |mut c: Caller<'_, HostState>, fd: i32, buf: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_fdstat_get(&mut mem, fd as u32, buf as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_fdstat_set_flags",
            |_c: Caller<'_, HostState>, _fd: i32, _flags: i32| -> i32 { ERRNO_SUCCESS },
        ))?;
        wt(
            linker.func_wrap(m, "fd_close", |mut c: Caller<'_, HostState>, fd: i32| -> i32 {
                c.data_mut().wasi.fd_close(fd as u32)
            }),
        )?;
        wt(linker.func_wrap(
            m,
            "fd_prestat_get",
            |mut c: Caller<'_, HostState>, fd: i32, buf: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_prestat_get(&mut mem, fd as u32, buf as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_prestat_dir_name",
            |mut c: Caller<'_, HostState>, fd: i32, path: i32, plen: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_prestat_dir_name(&mut mem, fd as u32, path as u32, plen as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "args_sizes_get",
            |mut c: Caller<'_, HostState>, argc: i32, bs: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.args_sizes_get(&mut mem, argc as u32, bs as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "args_get",
            |mut c: Caller<'_, HostState>, argv: i32, buf: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.args_get(&mut mem, argv as u32, buf as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "environ_sizes_get",
            |mut c: Caller<'_, HostState>, count: i32, bs: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.environ_sizes_get(&mut mem, count as u32, bs as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "environ_get",
            |mut c: Caller<'_, HostState>, env: i32, buf: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.environ_get(&mut mem, env as u32, buf as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "clock_time_get",
            |mut c: Caller<'_, HostState>, id: i32, prec: i64, time: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.clock_time_get(&mut mem, id as u32, prec as u64, time as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "random_get",
            |mut c: Caller<'_, HostState>, buf: i32, len: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.random_get(&mut mem, buf as u32, len as u32)
            },
        ))?;
        // `proc_exit` is a normal termination: record the code and unwind via a
        // wasmtime error, which `run_command` turns back into the exit code.
        wt(linker.func_wrap(
            m,
            "proc_exit",
            |mut c: Caller<'_, HostState>, code: i32| -> std::result::Result<(), wasmtime::Error> {
                c.data_mut().wasi.exit_code = Some(code as u32);
                Err(wasmtime::Error::msg("wasi proc_exit"))
            },
        ))?;
        // `raise`: the process ends as a signal would end it.
        wt(linker.func_wrap(
            m,
            "proc_raise",
            |mut c: Caller<'_, HostState>, sig: i32| -> std::result::Result<i32, wasmtime::Error> {
                c.data_mut().wasi.exit_code = Some(128 + sig as u32);
                Err(wasmtime::Error::msg("wasi proc_raise"))
            },
        ))?;
        // Extra preview1 imports the clang/wasi-libc ModelicaExternalC module pulls
        // in. Real: clock_res_get + fd_tell + pread/pwrite, which HDF5's sec2 driver
        // uses for every access. No-op success: advisory / sync / metadata ops.
        // EINVAL: links / poll / sockets — off the file path but must exist for the
        // module to instantiate.
        wt(linker.func_wrap(
            m,
            "clock_res_get",
            |mut c: Caller<'_, HostState>, id: i32, out: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.clock_res_get(&mut mem, id as u32, out as u32)
            },
        ))?;
        wt(
            linker.func_wrap(m, "fd_tell", |mut c: Caller<'_, HostState>, fd: i32, out: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_tell(&mut mem, fd as u32, out as u32)
            }),
        )?;
        wt(linker.func_wrap(m, "sched_yield", |_c: Caller<'_, HostState>| -> i32 { ERRNO_SUCCESS }))?;
        wt(
            linker.func_wrap(m, "fd_sync", |_c: Caller<'_, HostState>, _fd: i32| -> i32 {
                ERRNO_SUCCESS
            }),
        )?;
        wt(
            linker.func_wrap(m, "fd_datasync", |_c: Caller<'_, HostState>, _fd: i32| -> i32 {
                ERRNO_SUCCESS
            }),
        )?;
        wt(linker.func_wrap(
            m,
            "fd_advise",
            |_c: Caller<'_, HostState>, _fd: i32, _o: i64, _l: i64, _a: i32| -> i32 { ERRNO_SUCCESS },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_allocate",
            |_c: Caller<'_, HostState>, _fd: i32, _o: i64, _l: i64| -> i32 { ERRNO_SUCCESS },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_fdstat_set_rights",
            |_c: Caller<'_, HostState>, _fd: i32, _b: i64, _i: i64| -> i32 { ERRNO_SUCCESS },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_filestat_set_size",
            |_c: Caller<'_, HostState>, _fd: i32, _s: i64| -> i32 { ERRNO_SUCCESS },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_filestat_set_times",
            |_c: Caller<'_, HostState>, _fd: i32, _a: i64, _m: i64, _f: i32| -> i32 { ERRNO_SUCCESS },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_renumber",
            |_c: Caller<'_, HostState>, _fd: i32, _to: i32| -> i32 { ERRNO_SUCCESS },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_filestat_set_times",
            |_c: Caller<'_, HostState>, _d: i32, _f: i32, _p: i32, _pl: i32, _a: i64, _mt: i64, _ff: i32| -> i32 {
                ERRNO_SUCCESS
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_pread",
            |mut c: Caller<'_, HostState>, fd: i32, i: i32, il: i32, o: i64, n: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_pread(&mut mem, fd as u32, i as u32, il as u32, o, n as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "fd_pwrite",
            |mut c: Caller<'_, HostState>, fd: i32, i: i32, il: i32, o: i64, n: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.fd_pwrite(&mut mem, fd as u32, i as u32, il as u32, o, n as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_link",
            |_c: Caller<'_, HostState>, _a: i32, _b: i32, _cc: i32, _d: i32, _e: i32, _f: i32, _g: i32| -> i32 {
                ERRNO_INVAL
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_readlink",
            |_c: Caller<'_, HostState>, _d: i32, _p: i32, _pl: i32, _b: i32, _bl: i32, _u: i32| -> i32 { ERRNO_INVAL },
        ))?;
        wt(linker.func_wrap(
            m,
            "path_symlink",
            |_c: Caller<'_, HostState>, _op: i32, _ol: i32, _d: i32, _np: i32, _nl: i32| -> i32 { ERRNO_INVAL },
        ))?;
        wt(linker.func_wrap(
            m,
            "poll_oneoff",
            |mut c: Caller<'_, HostState>, subs: i32, events: i32, n: i32, nevents: i32| -> i32 {
                let (mut mem, ctx) = mem_ctx!(c);
                ctx.poll_oneoff(&mut mem, subs as u32, events as u32, n as u32, nevents as u32)
            },
        ))?;
        wt(linker.func_wrap(
            m,
            "sock_accept",
            |_c: Caller<'_, HostState>, _fd: i32, _fl: i32, _r: i32| -> i32 { ERRNO_INVAL },
        ))?;
        wt(linker.func_wrap(
            m,
            "sock_recv",
            |_c: Caller<'_, HostState>, _fd: i32, _a: i32, _b: i32, _cc: i32, _d: i32, _e: i32| -> i32 { ERRNO_INVAL },
        ))?;
        wt(linker.func_wrap(
            m,
            "sock_send",
            |_c: Caller<'_, HostState>, _fd: i32, _a: i32, _b: i32, _cc: i32, _d: i32| -> i32 { ERRNO_INVAL },
        ))?;
        wt(linker.func_wrap(
            m,
            "sock_shutdown",
            |_c: Caller<'_, HostState>, _fd: i32, _how: i32| -> i32 { ERRNO_INVAL },
        ))?;
        Ok(())
    }

    /// Instantiate `wasm` as a WASI command module and call `_start`, returning
    /// the process exit code (0 if `_start` returns normally). Files land in
    /// `openmodelica_wasi`, with relative paths keyed under `cwd`.
    pub fn run_command(wasm: &[u8], cwd: &str, args: Vec<String>) -> Result<u32> {
        let mut cfg = wasmtime::Config::new();
        crate::tune_memory(&mut cfg);
        let engine = wasmtime::Engine::new(&cfg).map_err(|_| "CodegenWasmJit: wasm engine error")?;
        let module = wasmtime::Module::new(&engine, wasm).map_err(|_| "CodegenWasmJit: wasm engine error")?;
        let mut linker = Linker::new(&engine);
        add_to_linker(&mut linker)?;
        let mut store = wasmtime::Store::new(&engine, HostState::new(WasiCtx::new(cwd, args)));
        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|_| "CodegenWasmJit: wasm engine error")?;
        let start = instance
            .get_typed_func::<(), ()>(&mut store, "_start")
            .map_err(|_| "module has no `_start")?;
        match start.call(&mut store, ()) {
            Ok(()) => Ok(0),
            // A `proc_exit` unwinds as an error after setting `exit_code`; that is
            // a normal termination, not a trap.
            Err(_) => match store.data().wasi.exit_code {
                Some(code) => Ok(code),
                None => Err("wasi command trapped"),
            },
        }
    }
}

// ──────────────────────────── wasmer registration ────────────────────────────
//
// Drives the OMEdit worker (wasmer's js backend) and native-wasmer. Host
// functions reach the guest memory + fd table via `FunctionEnvMut`'s
// `data_and_store_mut`; the memory is a `MemoryView` (copy-based, the only option
// on the js backend), set into the env after instantiation since the command
// module exports its own `memory`. `proc_exit` records its code and unwinds via
// a `RuntimeError`, which `run_command` turns back into the exit code.

#[cfg(all(feature = "jit", any(feature = "engine-wasmer", target_arch = "wasm32")))]
mod wasmer_impl {
    use super::*;
    use wasmer::{Function, FunctionEnv, FunctionEnvMut, Imports, Instance, Memory, Module, RuntimeError, Store};

    /// Host-function environment: the WASI state plus the guest memory, which is
    /// filled in after instantiation (the command module exports its own `memory`).
    pub struct Env {
        ctx: WasiCtx,
        memory: Option<Memory>,
    }

    impl Env {
        /// A WASI env rooted at `cwd`, with no args and its guest memory unset
        /// (fill it after instantiation with [`Env::set_memory`]).
        pub fn new(cwd: &str) -> Self {
            Env {
                ctx: WasiCtx::new(cwd, Vec::new()),
                memory: None,
            }
        }
        /// Bind the guest memory the WASI calls read/write (the module's own
        /// `memory` export). Must be set before any WASI import is invoked.
        pub fn set_memory(&mut self, memory: Memory) {
            self.memory = Some(memory);
        }
        /// What the guest passed to `proc_exit`, if it called it.
        pub fn exit_code(&self) -> Option<u32> {
            self.ctx.exit_code
        }
        pub fn memory(&self) -> Option<&Memory> {
            self.memory.as_ref()
        }
    }

    /// A wasmer `MemoryView` as `GuestMem`. Reads/writes copy (the js backend has
    /// no Rust slice into linear memory), matching the trait's copy-based contract.
    struct ViewMem<'a>(wasmer::MemoryView<'a>);
    impl GuestMem for ViewMem<'_> {
        fn size(&self) -> usize {
            self.0.data_size() as usize
        }
        fn read(&self, addr: u32, buf: &mut [u8]) -> bool {
            self.0.read(addr as u64, buf).is_ok()
        }
        fn write(&mut self, addr: u32, bytes: &[u8]) -> bool {
            self.0.write(addr as u64, bytes).is_ok()
        }
    }

    /// Bind `$mem` (a `ViewMem` over the guest memory) and `$ctx` (`&mut WasiCtx`)
    /// from the function env, or `return ERRNO_FAULT` if memory is not set yet.
    macro_rules! view_ctx {
        ($env:ident, $mem:ident, $ctx:ident) => {
            let (data, store) = $env.data_and_store_mut();
            let memory = match &data.memory {
                Some(m) => m.clone(),
                None => return ERRNO_FAULT,
            };
            let mut $mem = ViewMem(memory.view(&store));
            let $ctx = &mut data.ctx;
        };
    }

    /// Register the `wasi_snapshot_preview1` imports into `imports`.
    pub fn add_to_imports(store: &mut Store, env: &FunctionEnv<Env>, imports: &mut Imports) {
        let m = "wasi_snapshot_preview1";
        let mut def = |name: &str, f: Function| {
            imports.define(m, name, f);
        };

        def(
            "fd_write",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, fd: i32, iovs: i32, n: i32, nw: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.fd_write(&mut mem, fd as u32, iovs as u32, n as u32, nw as u32)
                },
            ),
        );
        def(
            "fd_read",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, fd: i32, iovs: i32, n: i32, nr: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.fd_read(&mut mem, fd as u32, iovs as u32, n as u32, nr as u32)
                },
            ),
        );
        def(
            "fd_seek",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, fd: i32, off: i64, whence: i32, no: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.fd_seek(&mut mem, fd as u32, off, whence, no as u32)
                },
            ),
        );
        def(
            "path_open",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>,
                 dirfd: i32,
                 dirflags: i32,
                 path: i32,
                 plen: i32,
                 oflags: i32,
                 rb: i64,
                 ri: i64,
                 fdflags: i32,
                 ofd: i32|
                 -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.path_open(
                        &mut mem,
                        dirfd as u32,
                        dirflags as u32,
                        path as u32,
                        plen as u32,
                        oflags,
                        rb as u64,
                        ri as u64,
                        fdflags,
                        ofd as u32,
                    )
                },
            ),
        );
        def(
            "path_filestat_get",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, dirfd: i32, flags: i32, path: i32, plen: i32, buf: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.path_filestat_get(
                        &mut mem,
                        dirfd as u32,
                        flags as u32,
                        path as u32,
                        plen as u32,
                        buf as u32,
                    )
                },
            ),
        );
        def(
            "fd_filestat_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, fd: i32, buf: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.fd_filestat_get(&mut mem, fd as u32, buf as u32)
            }),
        );
        def(
            "path_create_directory",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, dirfd: i32, path: i32, plen: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.path_create_directory(&mut mem, dirfd as u32, path as u32, plen as u32)
                },
            ),
        );
        def(
            "path_unlink_file",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, dirfd: i32, path: i32, plen: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.path_unlink_file(&mut mem, dirfd as u32, path as u32, plen as u32)
                },
            ),
        );
        def(
            "path_remove_directory",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, dirfd: i32, path: i32, plen: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.path_remove_directory(&mut mem, dirfd as u32, path as u32, plen as u32)
                },
            ),
        );
        def(
            "path_rename",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, ofd: i32, op: i32, ol: i32, nfd: i32, np: i32, nl: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.path_rename(
                        &mut mem, ofd as u32, op as u32, ol as u32, nfd as u32, np as u32, nl as u32,
                    )
                },
            ),
        );
        def(
            "fd_readdir",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, fd: i32, buf: i32, buf_len: i32, cookie: i64, bufused: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.fd_readdir(
                        &mut mem,
                        fd as u32,
                        buf as u32,
                        buf_len as u32,
                        cookie as u64,
                        bufused as u32,
                    )
                },
            ),
        );
        def(
            "fd_fdstat_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, fd: i32, buf: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.fd_fdstat_get(&mut mem, fd as u32, buf as u32)
            }),
        );
        def(
            "fd_fdstat_set_flags",
            Function::new_typed_with_env(store, env, |_env: FunctionEnvMut<Env>, _fd: i32, _flags: i32| -> i32 {
                ERRNO_SUCCESS
            }),
        );
        def(
            "fd_close",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, fd: i32| -> i32 {
                env.data_mut().ctx.fd_close(fd as u32)
            }),
        );
        def(
            "fd_prestat_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, fd: i32, buf: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.fd_prestat_get(&mut mem, fd as u32, buf as u32)
            }),
        );
        def(
            "fd_prestat_dir_name",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, fd: i32, path: i32, plen: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.fd_prestat_dir_name(&mut mem, fd as u32, path as u32, plen as u32)
                },
            ),
        );
        def(
            "args_sizes_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, argc: i32, bs: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.args_sizes_get(&mut mem, argc as u32, bs as u32)
            }),
        );
        def(
            "args_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, argv: i32, buf: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.args_get(&mut mem, argv as u32, buf as u32)
            }),
        );
        def(
            "environ_sizes_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, count: i32, bs: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.environ_sizes_get(&mut mem, count as u32, bs as u32)
            }),
        );
        def(
            "environ_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, e: i32, buf: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.environ_get(&mut mem, e as u32, buf as u32)
            }),
        );
        def(
            "clock_time_get",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, id: i32, prec: i64, time: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.clock_time_get(&mut mem, id as u32, prec as u64, time as u32)
                },
            ),
        );
        def(
            "random_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, buf: i32, len: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.random_get(&mut mem, buf as u32, len as u32)
            }),
        );
        def(
            "proc_exit",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, code: i32| -> std::result::Result<(), RuntimeError> {
                    env.data_mut().ctx.exit_code = Some(code as u32);
                    Err(RuntimeError::new("wasi proc_exit"))
                },
            ),
        );
        def(
            "proc_raise",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, sig: i32| -> std::result::Result<i32, RuntimeError> {
                    env.data_mut().ctx.exit_code = Some(128 + sig as u32);
                    Err(RuntimeError::new("wasi proc_raise"))
                },
            ),
        );
        // Extra preview1 imports the clang/wasi-libc ModelicaExternalC module pulls in
        // (see add_to_linker). Real: clock_res_get + fd_tell + pread/pwrite, which HDF5's
        // sec2 driver uses for every access. No-op success: advisory / sync / metadata
        // ops. EINVAL: links / poll / sockets — off the file path but must exist or the
        // module fails to instantiate.
        def(
            "clock_res_get",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, id: i32, out: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.clock_res_get(&mut mem, id as u32, out as u32)
            }),
        );
        def(
            "fd_tell",
            Function::new_typed_with_env(store, env, |mut env: FunctionEnvMut<Env>, fd: i32, out: i32| -> i32 {
                view_ctx!(env, mem, ctx);
                ctx.fd_tell(&mut mem, fd as u32, out as u32)
            }),
        );
        def(
            "sched_yield",
            Function::new_typed_with_env(store, env, |_env: FunctionEnvMut<Env>| -> i32 { ERRNO_SUCCESS }),
        );
        def(
            "fd_sync",
            Function::new_typed_with_env(store, env, |_env: FunctionEnvMut<Env>, _fd: i32| -> i32 {
                ERRNO_SUCCESS
            }),
        );
        def(
            "fd_datasync",
            Function::new_typed_with_env(store, env, |_env: FunctionEnvMut<Env>, _fd: i32| -> i32 {
                ERRNO_SUCCESS
            }),
        );
        def(
            "fd_advise",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _fd: i32, _o: i64, _l: i64, _a: i32| -> i32 { ERRNO_SUCCESS },
            ),
        );
        def(
            "fd_allocate",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _fd: i32, _o: i64, _l: i64| -> i32 { ERRNO_SUCCESS },
            ),
        );
        def(
            "fd_fdstat_set_rights",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _fd: i32, _b: i64, _i: i64| -> i32 { ERRNO_SUCCESS },
            ),
        );
        def(
            "fd_filestat_set_size",
            Function::new_typed_with_env(store, env, |_env: FunctionEnvMut<Env>, _fd: i32, _s: i64| -> i32 {
                ERRNO_SUCCESS
            }),
        );
        def(
            "fd_filestat_set_times",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _fd: i32, _a: i64, _m: i64, _f: i32| -> i32 { ERRNO_SUCCESS },
            ),
        );
        def(
            "fd_renumber",
            Function::new_typed_with_env(store, env, |_env: FunctionEnvMut<Env>, _fd: i32, _to: i32| -> i32 {
                ERRNO_SUCCESS
            }),
        );
        def(
            "path_filestat_set_times",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _d: i32, _f: i32, _p: i32, _pl: i32, _a: i64, _mt: i64, _ff: i32| -> i32 {
                    ERRNO_SUCCESS
                },
            ),
        );
        def(
            "fd_pread",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, fd: i32, i: i32, il: i32, o: i64, n: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.fd_pread(&mut mem, fd as u32, i as u32, il as u32, o, n as u32)
                },
            ),
        );
        def(
            "fd_pwrite",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, fd: i32, i: i32, il: i32, o: i64, n: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.fd_pwrite(&mut mem, fd as u32, i as u32, il as u32, o, n as u32)
                },
            ),
        );
        def(
            "path_link",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _a: i32, _b: i32, _cc: i32, _d: i32, _e: i32, _f: i32, _g: i32| -> i32 {
                    ERRNO_INVAL
                },
            ),
        );
        def(
            "path_readlink",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _d: i32, _p: i32, _pl: i32, _b: i32, _bl: i32, _u: i32| -> i32 {
                    ERRNO_INVAL
                },
            ),
        );
        def(
            "path_symlink",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _op: i32, _ol: i32, _d: i32, _np: i32, _nl: i32| -> i32 { ERRNO_INVAL },
            ),
        );
        def(
            "poll_oneoff",
            Function::new_typed_with_env(
                store,
                env,
                |mut env: FunctionEnvMut<Env>, subs: i32, events: i32, n: i32, nevents: i32| -> i32 {
                    view_ctx!(env, mem, ctx);
                    ctx.poll_oneoff(&mut mem, subs as u32, events as u32, n as u32, nevents as u32)
                },
            ),
        );
        def(
            "sock_accept",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _fd: i32, _fl: i32, _r: i32| -> i32 { ERRNO_INVAL },
            ),
        );
        def(
            "sock_recv",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _fd: i32, _a: i32, _b: i32, _cc: i32, _d: i32, _e: i32| -> i32 {
                    ERRNO_INVAL
                },
            ),
        );
        def(
            "sock_send",
            Function::new_typed_with_env(
                store,
                env,
                |_env: FunctionEnvMut<Env>, _fd: i32, _a: i32, _b: i32, _cc: i32, _d: i32| -> i32 { ERRNO_INVAL },
            ),
        );
        def(
            "sock_shutdown",
            Function::new_typed_with_env(store, env, |_env: FunctionEnvMut<Env>, _fd: i32, _how: i32| -> i32 {
                ERRNO_INVAL
            }),
        );
    }

    /// Instantiate `wasm` as a WASI command module and call `_start`, returning
    /// the exit code (0 if `_start` returns normally). Files land in
    /// `openmodelica_wasi`, with relative paths keyed under `cwd`.
    pub fn run_command(wasm: &[u8], cwd: &str, args: Vec<String>) -> Result<u32> {
        // Match the engine/store construction the rest of the wasmer paths use
        // (works on both the native `sys` and the worker `js` backends, where
        // `Store::default()` is not available).
        let engine = wasmer::Engine::default();
        let module = Module::new(&engine, wasm).map_err(|_| "CodegenWasmJit: wasm engine error")?;
        let mut store = Store::new(engine);
        let env = FunctionEnv::new(
            &mut store,
            Env {
                ctx: WasiCtx::new(cwd, args),
                memory: None,
            },
        );
        let mut imports = Imports::new();
        add_to_imports(&mut store, &env, &mut imports);
        let instance = Instance::new(&mut store, &module, &imports).map_err(|_| "CodegenWasmJit: wasm engine error")?;
        let memory = instance
            .exports
            .get_memory("memory")
            .map_err(|_| "no `memory` export")?
            .clone();
        env.as_mut(&mut store).memory = Some(memory);
        let start = instance
            .exports
            .get_typed_function::<(), ()>(&store, "_start")
            .map_err(|_| "module has no `_start")?;
        match start.call(&mut store) {
            Ok(()) => Ok(0),
            Err(_) => match env.as_ref(&store).ctx.exit_code {
                Some(code) => Ok(code),
                None => Err("wasi command trapped"),
            },
        }
    }
}

#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
#[allow(unused_imports)] // wired into the run path in a later step
pub use wasmtime_impl::{add_to_linker, run_command};

#[cfg(all(feature = "jit", any(feature = "engine-wasmer", target_arch = "wasm32")))]
#[allow(unused_imports)] // wired into the run path in a later step
pub use wasmer_impl::{Env, add_to_imports, run_command};

#[cfg(test)]
#[cfg(all(feature = "jit", not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use wasm_encoder as we;

    /// Build a tiny wasip1 command module that, from `_start`:
    ///   * `path_open`s a relative name for writing (CREAT|TRUNC, write rights),
    ///   * `fd_write`s a fixed payload,
    ///   * `fd_close`s (flushing the file out),
    ///   * `proc_exit(0)`.
    /// The data segment lays out, from address 0:
    ///   [0]   the path string         (`path_bytes`)
    ///   [256] the payload string      (`data_bytes`)
    ///   [512] iovec { buf=256, len }
    ///   [520] scratch: opened-fd out  (u32)
    ///   [524] scratch: nwritten out   (u32)
    fn build_writer_module(path: &str, data: &str) -> Vec<u8> {
        use we::Instruction as I;
        const PATH_OFF: i32 = 0;
        const DATA_OFF: i32 = 256;
        const IOVEC_OFF: i32 = 512;
        const OPENED_FD_OFF: i32 = 520;
        const NWRITTEN_OFF: i32 = 524;
        const WASI: &str = "wasi_snapshot_preview1";

        let mut m = we::Module::new();

        // Types: each import + _start. Index them as we add.
        let mut types = we::TypeSection::new();
        // 0: path_open (i32 x4, i32 oflags, i64, i64, i32 fdflags, i32) -> i32  => 9 params
        types.ty().function(
            [
                we::ValType::I32,
                we::ValType::I32,
                we::ValType::I32,
                we::ValType::I32,
                we::ValType::I32,
                we::ValType::I64,
                we::ValType::I64,
                we::ValType::I32,
                we::ValType::I32,
            ],
            [we::ValType::I32],
        );
        // 1: fd_write (i32,i32,i32,i32) -> i32
        types.ty().function([we::ValType::I32; 4], [we::ValType::I32]);
        // 2: fd_close (i32) -> i32
        types.ty().function([we::ValType::I32], [we::ValType::I32]);
        // 3: proc_exit (i32) -> ()
        types.ty().function([we::ValType::I32], []);
        // 4: _start () -> ()
        types.ty().function([], []);
        m.section(&types);

        let mut imports = we::ImportSection::new();
        imports.import(WASI, "path_open", we::EntityType::Function(0));
        imports.import(WASI, "fd_write", we::EntityType::Function(1));
        imports.import(WASI, "fd_close", we::EntityType::Function(2));
        imports.import(WASI, "proc_exit", we::EntityType::Function(3));
        m.section(&imports);
        // Import function indices: path_open=0, fd_write=1, fd_close=2, proc_exit=3.

        let mut funcs = we::FunctionSection::new();
        funcs.function(4); // _start uses type 4
        m.section(&funcs);

        let mut mems = we::MemorySection::new();
        mems.memory(we::MemoryType {
            minimum: 1,
            maximum: None,
            memory64: false,
            shared: false,
            page_size_log2: None,
        });
        m.section(&mems);

        let mut exports = we::ExportSection::new();
        exports.export("memory", we::ExportKind::Memory, 0);
        exports.export("_start", we::ExportKind::Func, 4); // after 4 imported funcs
        m.section(&exports);

        let mut code = we::CodeSection::new();
        let mut f = we::Function::new([]);
        // path_open(dirfd=3, dirflags=0, path=PATH_OFF, path_len, oflags=CREAT|TRUNC,
        //           rights_base=FD_WRITE, rights_inheriting=0, fdflags=0, &opened_fd)
        f.instruction(&I::I32Const(3));
        f.instruction(&I::I32Const(0));
        f.instruction(&I::I32Const(PATH_OFF));
        f.instruction(&I::I32Const(path.len() as i32));
        f.instruction(&I::I32Const(OFLAGS_CREAT | OFLAGS_TRUNC));
        f.instruction(&I::I64Const(RIGHTS_FD_WRITE as i64));
        f.instruction(&I::I64Const(0));
        f.instruction(&I::I32Const(0));
        f.instruction(&I::I32Const(OPENED_FD_OFF));
        f.instruction(&I::Call(0));
        f.instruction(&I::Drop);
        // fd_write(opened_fd, iovec=IOVEC_OFF, iovs_len=1, &nwritten)
        f.instruction(&I::I32Const(OPENED_FD_OFF));
        f.instruction(&I::I32Load(we::MemArg {
            offset: 0,
            align: 2,
            target: we::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&I::I32Const(IOVEC_OFF));
        f.instruction(&I::I32Const(1));
        f.instruction(&I::I32Const(NWRITTEN_OFF));
        f.instruction(&I::Call(1));
        f.instruction(&I::Drop);
        // fd_close(opened_fd)
        f.instruction(&I::I32Const(OPENED_FD_OFF));
        f.instruction(&I::I32Load(we::MemArg {
            offset: 0,
            align: 2,
            target: we::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&I::Call(2));
        f.instruction(&I::Drop);
        // proc_exit(0)
        f.instruction(&I::I32Const(0));
        f.instruction(&I::Call(3));
        f.instruction(&I::End);
        code.function(&f);
        m.section(&code);

        // Active data: path, payload, and the iovec {buf=DATA_OFF, len=data.len}.
        let mut iovec = Vec::new();
        iovec.extend_from_slice(&(DATA_OFF as u32).to_le_bytes());
        iovec.extend_from_slice(&(data.len() as u32).to_le_bytes());
        let off = |o: i32| we::ConstExpr::i32_const(o);
        let mut dsec = we::DataSection::new();
        dsec.active(0, &off(PATH_OFF), path.as_bytes().iter().copied());
        dsec.active(0, &off(DATA_OFF), data.as_bytes().iter().copied());
        dsec.active(0, &off(IOVEC_OFF), iovec.iter().copied());
        m.section(&dsec);

        m.finish()
    }

    /// A run directory of our own, since the shim serves real files natively.
    fn test_root(tag: &str) -> String {
        format!(
            "{}/om-wasi-shim-{tag}-{}",
            std::env::temp_dir().display(),
            std::process::id()
        )
    }

    #[test]
    fn wasi_writes_through_fs() {
        let root = test_root("abs");
        openmodelica_wasi::fs::create_dir_all(&root).unwrap();
        let path = format!("{root}/wasi_shim_test_out.txt");
        let payload = "hello from wasi over the fs facade\n";
        let wasm = build_writer_module(&path, payload);
        let code = run_command(&wasm, "", vec!["sim".to_string()]).unwrap();
        assert_eq!(code, 0);
        let got = openmodelica_wasi::fs::read(&path).expect("file should exist");
        assert_eq!(String::from_utf8(got).unwrap(), payload);
        let _ = openmodelica_wasi::fs::remove_dir_all(&root);
    }

    #[test]
    fn wasi_writes_under_cwd_prefix() {
        let root = test_root("cwd");
        openmodelica_wasi::fs::create_dir_all(&root).unwrap();
        let payload = "MATDATA";
        let wasm = build_writer_module("res.mat", payload);
        let code = run_command(&wasm, &root, vec!["sim".to_string()]).unwrap();
        assert_eq!(code, 0);
        // cwd <root> + relative "res.mat" -> <root>/res.mat.
        let got = openmodelica_wasi::fs::read(&format!("{root}/res.mat")).expect("file under cwd prefix");
        assert_eq!(String::from_utf8(got).unwrap(), payload);
        let _ = openmodelica_wasi::fs::remove_dir_all(&root);
    }
}
