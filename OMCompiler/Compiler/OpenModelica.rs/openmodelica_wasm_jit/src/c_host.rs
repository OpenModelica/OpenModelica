//! A model on the C runtime in wasm: the runtime module
//! ([`crate::blobs::C_RUNTIME_WASIP1`]) and the model's side module in one store,
//! run as the executable of a C model runs.

use std::collections::HashMap;

use wasmtime::{ExternType, Mutability, Val, ValType};

use crate::dylink_engine::{self as dylink, Library, Main};
use crate::host::HostState;
use openmodelica_wasi::wasi::WasiCtx;

type Result<T> = std::result::Result<T, String>;

/// How a run ended: the exit code of `main` and what it wrote to stdout and stderr.
pub struct Outcome {
    pub exit_code: i32,
    pub output: String,
}

fn err(what: &str) -> impl Fn(wasmtime::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn runtime_module(engine: &wasmtime::Engine) -> Result<wasmtime::Module> {
    let blob = crate::blobs::C_RUNTIME_WASIP1();
    if blob.is_empty() {
        return Err("this omc has no wasm runtime module: it was built without the wasm solver archives".into());
    }
    crate::sim_runtime::library_module(engine, "c_runtime_wasip1.wasm", blob, true)
}

/// Compile the modules of a run of `model` ahead of it: a later [`run`] in this
/// process finds them compiled.
pub fn prepare(model: &[u8], libs: &[Library]) -> Result<()> {
    crate::sim_runtime::select_engine_for(model);
    let engine = crate::sim_runtime::sim_engine();
    runtime_module(engine)?;
    for l in libs {
        crate::sim_runtime::library_module(engine, &l.name, &l.bytes, l.fixed)?;
    }
    crate::sim_runtime::library_module(engine, "model", model, false)?;
    Ok(())
}

/// A run of the side module `model`, with `libs` (its external libraries) loaded
/// before it, that its caller continues in steps (the runtime's
/// `omc_model_session_*`).
pub struct Session {
    store: wasmtime::Store<HostState>,
    advance: wasmtime::TypedFunc<f64, i32>,
    fflush: Option<wasmtime::TypedFunc<i32, i32>>,
    /// What the run printed since the last [`Session::take_output`].
    output: String,
    /// 0 while it runs, else 1 done, 2 terminated, 3 cancelled, -1 failed.
    status: i32,
    /// What the run passed to `exit`, if it called it.
    exit: Option<i32>,
}

impl Session {
    /// Instantiate and initialize; the run may be over when this returns.
    pub fn start(model: &[u8], libs: Vec<Library>, args: &[String]) -> Result<Session> {
        crate::sim_runtime::select_engine_for(model);
        let engine = crate::sim_runtime::sim_engine();
        let runtime = runtime_module(engine)?;
        let mut store = wasmtime::Store::new(engine, HostState::new(WasiCtx::new("/", args.to_vec())));
        store.set_epoch_deadline(u64::MAX);
        let mut linker = wasmtime::Linker::new(engine);
        crate::wasi_shim::add_to_linker(&mut linker)?;
        crate::ipopt_host::add_to_linker(&mut linker).map_err(err("omc_ipopt"))?;
        add_host_libm(&mut linker).map_err(err("omc_libm"))?;
        add_host_lapack(&mut linker).map_err(err("omc_lapack"))?;
        linker
            .func_wrap("omc_clock", "now_ms", || {
                openmodelica_wasi::monotonic_nanos() as f64 / 1e6
            })
            .map_err(err("omc_clock"))?;
        crate::c_run::set_alarm(0);
        linker
            .func_wrap("omc_clock", "alarm", crate::c_run::set_alarm)
            .map_err(err("omc_clock"))?;
        let instance = match linker.instantiate(&mut store, &runtime) {
            Ok(i) => i,
            Err(e) if crate::sim_runtime::out_of_address_space(&e) && !crate::sim_runtime::constrained() => {
                crate::sim_runtime::constrain();
                return Self::start(model, libs, args);
            }
            Err(e) => return Err(err("the wasm runtime module failed to load")(e)),
        };
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or("the wasm runtime module has no memory")?;
        let table = instance
            .get_table(&mut store, "__indirect_function_table")
            .ok_or("the wasm runtime module has no function table")?;
        let stack_pointer = instance
            .get_global(&mut store, "__stack_pointer")
            .ok_or("the wasm runtime module has no stack pointer")?;
        store.data_mut().memory = Some(memory);
        instance
            .get_typed_func::<(), ()>(&mut store, "__wasm_call_ctors")
            .map_err(err("the wasm runtime module"))?
            .call(&mut store, ())
            .map_err(err("the wasm runtime module failed to initialise"))?;

        let mut funcs = HashMap::new();
        let mut data = HashMap::new();
        for export in runtime.exports() {
            let name = export.name();
            match export.ty() {
                ExternType::Func(_) => {
                    if let Some(f) = instance.get_func(&mut store, name) {
                        funcs.insert(name.to_string(), f);
                    }
                }
                // A data symbol: an immutable global with its address.
                ExternType::Global(g) if g.mutability() == Mutability::Const && matches!(g.content(), ValType::I32) => {
                    if let Some(Val::I32(a)) = instance.get_global(&mut store, name).map(|g| g.get(&mut store)) {
                        data.insert(name.to_string(), a as u32);
                    }
                }
                _ => {}
            }
        }
        let malloc = instance
            .get_typed_func::<u32, u32>(&mut store, "malloc")
            .map_err(err("the wasm runtime module"))?;
        // A library's zero-initialised data is not in its data segment.
        let calloc = instance
            .get_typed_func::<(u32, u32), u32>(&mut store, "calloc")
            .map_err(err("the wasm runtime module"))?;
        let zeroed = wasmtime::Func::wrap(&mut store, move |mut c: wasmtime::Caller<'_, HostState>, n: u32| {
            calloc.call(&mut c, (1, n))
        })
        .typed::<u32, u32>(&store)
        .map_err(err("calloc"))?;
        let advance = instance
            .get_typed_func::<f64, i32>(&mut store, "omc_model_session_advance")
            .map_err(err("the wasm runtime module"))?;
        let fflush = funcs.get("fflush").and_then(|f| f.typed::<i32, i32>(&store).ok());
        if let Some(table) = libs.iter().find_map(|l| natives_table(&l.bytes)) {
            let free = instance
                .get_typed_func::<u32, ()>(&mut store, "free")
                .map_err(err("the wasm runtime module"))?;
            let rhs_flag = data.get("RHSFinalFlag").copied();
            let call = natives::host_call(&mut store, &table, malloc.clone(), free, rhs_flag)?;
            funcs.insert("omc_native_call".to_string(), call);
        }
        let own = libs.iter().map(|l| (&l.name[..], &l.bytes[..]));
        for name in crate::dylink::replaced_functions(own, |n| funcs.contains_key(n)) {
            funcs.remove(&name);
        }
        let mut all = libs;
        all.push(Library::model("model", model.to_vec()));
        let tags = instance
            .get_tag(&mut store, "__c_longjmp")
            .map(|t| ("__c_longjmp".to_string(), t))
            .into_iter()
            .collect();
        let main = Main {
            data,
            stack_pointer,
            tags,
        };
        let loaded = dylink::load_on(&mut store, engine, memory, table, &zeroed, &all, &funcs, Some(&main))?;
        let session_main = loaded
            .func("omc_session_main")
            .ok_or("the model module has no omc_session_main")?
            .typed::<(i32, i32), i32>(&store)
            .map_err(err("the model's omc_session_main"))?;

        let mut argv = Vec::with_capacity(args.len() + 1);
        for a in args {
            let p = malloc.call(&mut store, a.len() as u32 + 1).map_err(err("malloc"))?;
            let mut bytes = a.as_bytes().to_vec();
            bytes.push(0);
            memory
                .write(&mut store, p as usize, &bytes)
                .map_err(|e| e.to_string())?;
            argv.push(p);
        }
        argv.push(0);
        let array = malloc.call(&mut store, 4 * argv.len() as u32).map_err(err("malloc"))?;
        let bytes: Vec<u8> = argv.iter().flat_map(|p| p.to_le_bytes()).collect();
        memory
            .write(&mut store, array as usize, &bytes)
            .map_err(|e| e.to_string())?;

        let mut s = Session {
            store,
            advance,
            fflush,
            output: String::new(),
            status: -1,
            exit: None,
        };
        // An external's own `printf` goes in the log too, in order.
        crate::host::native_stdout::install();
        openmodelica_wasi::wasi::start_stdout_capture();
        let ran = session_main.call(&mut s.store, (args.len() as i32, array as i32));
        s.ended(ran);
        Ok(s)
    }

    /// Integrate for about `budget_ms` of wall-clock; the status after it.
    pub fn advance(&mut self, budget_ms: f64) -> i32 {
        if self.status != 0 {
            return self.status;
        }
        openmodelica_wasi::wasi::start_stdout_capture();
        let ran = self.advance.call(&mut self.store, budget_ms);
        self.ended(ran);
        crate::c_run::check_alarm(&mut self.status, &mut self.output);
        self.status
    }

    pub fn status(&self) -> i32 {
        self.status
    }

    /// What the run printed since the last call.
    pub fn take_output(&mut self) -> String {
        std::mem::take(&mut self.output)
    }

    /// The status of a call that returned `ran`, and what it printed.
    fn ended(&mut self, ran: wasmtime::Result<i32>) {
        if let Some(fflush) = &self.fflush {
            let _ = fflush.call(&mut self.store, 0);
        }
        self.output.push_str(&openmodelica_wasi::wasi::take_stdout_capture());
        self.status = match ran {
            Ok(status) => status,
            Err(e) => match self.store.data().wasi.exit_code {
                Some(code) => {
                    self.exit = Some(code as i32);
                    if code == 0 { 1 } else { -1 }
                }
                None => {
                    self.output.push_str(&format!("wasm trap: {e:?}\n"));
                    -1
                }
            },
        };
    }
}

/// Run the side module `model` to its end, as its executable would.
pub fn run(model: &[u8], libs: Vec<Library>, args: &[String]) -> Result<Outcome> {
    let mut s = Session::start(model, libs, args)?;
    crate::c_run::run_to_end(|budget_ms| s.advance(budget_ms))?;
    let exit_code = s.exit.unwrap_or(match s.status() {
        1 | 2 => 0,
        _ => 1,
    });
    Ok(Outcome {
        exit_code,
        output: s.take_output(),
    })
}

/// The C library's functions for the runtime module's `omc_libm` imports
/// (`host_libm.c`), so that it computes what the C target does.
fn add_host_libm(linker: &mut wasmtime::Linker<HostState>) -> wasmtime::Result<()> {
    // `OMC_WASM_HOST_LIBM=0`: the browser's, for a native run that computes what
    // the web one does.
    if std::env::var("OMC_WASM_HOST_LIBM").as_deref() == Ok("0") {
        macro_rules! portable {
            ($($name:literal: $f:expr),* $(,)?) => {{
                $(linker.func_wrap("omc_libm", $name, $f)?;)*
            }};
        }
        portable_libm!(portable);
        return Ok(());
    }
    macro_rules! libm {
        ($($f:ident),*; $($g:ident),*) => {{
            unsafe extern "C" {
                $(fn $f(x: f64) -> f64;)*
                $(fn $g(x: f64, y: f64) -> f64;)*
            }
            $(linker.func_wrap("omc_libm", stringify!($f), |x: f64| unsafe { $f(x) })?;)*
            $(linker.func_wrap("omc_libm", stringify!($g), |x: f64, y: f64| unsafe { $g(x, y) })?;)*
        }};
    }
    libm!(
        sin, cos, tan, asin, acos, atan, sinh, cosh, tanh, asinh, acosh, atanh, exp, exp2, expm1, log, log2, log10,
        log1p, cbrt; pow, atan2, hypot
    );
    Ok(())
}

/// `omc_lapack`: `dgesv`, `dgetrf` and `dgetrs` of the LAPACK that an executable
/// links, so that both take the same Newton steps. They work in the memory of the
/// module, on arrays that are checked first.
fn add_host_lapack(linker: &mut wasmtime::Linker<HostState>) -> wasmtime::Result<()> {
    type Caller<'a> = wasmtime::Caller<'a, HostState>;
    type Result<T> = wasmtime::Result<T>;

    fn array<T>(c: &mut Caller<'_>, ptr: i32, count: i64) -> Result<*mut T> {
        let memory = c
            .data()
            .memory
            .ok_or_else(|| wasmtime::Error::msg("omc_lapack: no memory"))?;
        let mem = memory.data_mut(c);
        let start = ptr as u32 as usize;
        let elements = usize::try_from(count)
            .ok()
            .and_then(|n| n.checked_mul(size_of::<T>()))
            .and_then(|bytes| mem.get_mut(start..start.checked_add(bytes)?))
            .map(|m| m.as_mut_ptr().cast::<T>())
            .filter(|p| p.is_aligned());
        elements.ok_or_else(|| wasmtime::Error::msg("omc_lapack: an array outside the memory"))
    }
    /// The elements of a matrix with `n` columns and `rows <= ld`.
    fn size(rows: i32, n: i32, ld: i32) -> Result<i64> {
        if rows < 0 || n < 0 || ld < rows {
            return Err(wasmtime::Error::msg("omc_lapack: a wrong size"));
        }
        Ok(ld as i64 * n as i64)
    }

    linker.func_wrap("omc_lapack", "available", || host_lapack::system().is_some() as i32)?;
    linker.func_wrap(
        "omc_lapack",
        "dgesv",
        |mut c: Caller<'_>, n: i32, nrhs: i32, a: i32, lda: i32, ipiv: i32, b: i32, ldb: i32| -> Result<i32> {
            let a = array::<f64>(&mut c, a, size(n, n, lda)?)?;
            let ipiv = array::<i32>(&mut c, ipiv, n as i64)?;
            let b = array::<f64>(&mut c, b, size(n, nrhs, ldb)?)?;
            let mut info = 0;
            unsafe { (host_lapack::get()?.gesv)(&n, &nrhs, a, &lda, ipiv, b, &ldb, &mut info) };
            Ok(info)
        },
    )?;
    linker.func_wrap(
        "omc_lapack",
        "dgetrf",
        |mut c: Caller<'_>, m: i32, n: i32, a: i32, lda: i32, ipiv: i32| -> Result<i32> {
            let a = array::<f64>(&mut c, a, size(m, n, lda)?)?;
            let ipiv = array::<i32>(&mut c, ipiv, m.min(n) as i64)?;
            let mut info = 0;
            unsafe { (host_lapack::get()?.getrf)(&m, &n, a, &lda, ipiv, &mut info) };
            Ok(info)
        },
    )?;
    linker.func_wrap(
        "omc_lapack",
        "dgetrs",
        |mut c: Caller<'_>,
         trans: i32,
         n: i32,
         nrhs: i32,
         a: i32,
         lda: i32,
         ipiv: i32,
         b: i32,
         ldb: i32|
         -> Result<i32> {
            let a = array::<f64>(&mut c, a, size(n, n, lda)?)?;
            let ipiv = array::<i32>(&mut c, ipiv, n as i64)?;
            let b = array::<f64>(&mut c, b, size(n, nrhs, ldb)?)?;
            // LAPACK swaps these rows of `b` without a check.
            let pivots = unsafe { std::slice::from_raw_parts(ipiv, n as usize) };
            if pivots.iter().any(|p| !(1..=n).contains(p)) {
                return Err(wasmtime::Error::msg("omc_lapack: a wrong pivot"));
            }
            let (trans, mut info) = (trans as u8, 0);
            unsafe { (host_lapack::get()?.getrs)(&trans, &n, &nrhs, a, &lda, ipiv, b, &ldb, &mut info, 1) };
            Ok(info)
        },
    )?;
    Ok(())
}

/// The LAPACK that an executable links, by the name that it links.
mod host_lapack {
    use std::sync::OnceLock;

    type Gesv =
        unsafe extern "C" fn(*const i32, *const i32, *mut f64, *const i32, *mut i32, *mut f64, *const i32, *mut i32);
    type Getrf = unsafe extern "C" fn(*const i32, *const i32, *mut f64, *const i32, *mut i32, *mut i32);
    type Getrs = unsafe extern "C" fn(
        *const u8,
        *const i32,
        *const i32,
        *const f64,
        *const i32,
        *const i32,
        *mut f64,
        *const i32,
        *mut i32,
        usize,
    );

    pub struct Lapack {
        pub gesv: Gesv,
        pub getrf: Getrf,
        pub getrs: Getrs,
    }

    const LIBRARY: &str = if cfg!(target_os = "macos") {
        "/System/Library/Frameworks/Accelerate.framework/Accelerate"
    } else if cfg!(windows) {
        "libopenblas.dll"
    } else {
        "liblapack.so.3"
    };

    pub fn system() -> Option<&'static Lapack> {
        static LAPACK: OnceLock<Option<Lapack>> = OnceLock::new();
        LAPACK
            .get_or_init(|| {
                use openmodelica_util::dynload::{function_addr, load_library, lookup_function};
                // `OMC_WASM_HOST_LIN_SOLVE=0`: the port, which is what the browser has.
                if std::env::var("OMC_WASM_HOST_LIN_SOLVE").as_deref() == Ok("0") {
                    return None;
                }
                let lib = load_library(LIBRARY, false, false).ok()?;
                let addr = |name| lookup_function(lib, name).and_then(function_addr).ok();
                let (gesv, getrf, getrs) = (addr("dgesv_")?, addr("dgetrf_")?, addr("dgetrs_")?);
                Some(unsafe {
                    Lapack {
                        gesv: std::mem::transmute::<usize, Gesv>(gesv),
                        getrf: std::mem::transmute::<usize, Getrf>(getrf),
                        getrs: std::mem::transmute::<usize, Getrs>(getrs),
                    }
                })
            })
            .as_ref()
    }

    pub fn get() -> wasmtime::Result<&'static Lapack> {
        system().ok_or_else(|| wasmtime::Error::msg("omc_lapack: the host has no LAPACK"))
    }
}

/// The marshalling table of a native externals stub (`omc.natives`).
pub(crate) fn natives_table(module: &[u8]) -> Option<String> {
    crate::dylink::custom_section(module, "omc.natives").map(|t| String::from_utf8_lossy(t).into_owned())
}

/// `external "C"` functions served from native code: the host side of the
/// stub's `omc_native_call(index, frame, table, table_len)`.
pub(crate) mod natives {
    use std::sync::{Arc, Mutex};

    use openmodelica_ext_native::Natives;
    use openmodelica_ext_native::marshal::{self, Guest, Table};
    use wasmtime::{Caller, Func, Memory, TypedFunc};

    use crate::host::HostState;

    /// The memory of the run, where a String is its `char*` and an array is
    /// passed in place.
    struct Mem<'a, 'b> {
        caller: &'a mut Caller<'b, HostState>,
        memory: Memory,
        malloc: TypedFunc<u32, u32>,
        free: TypedFunc<u32, ()>,
    }

    impl Guest for Mem<'_, '_> {
        fn load_i32(&self, addr: u32) -> i32 {
            let mut b = [0u8; 4];
            let _ = self.memory.read(&*self.caller, addr as usize, &mut b);
            i32::from_le_bytes(b)
        }
        fn load_f64(&self, addr: u32) -> f64 {
            let mut b = [0u8; 8];
            let _ = self.memory.read(&*self.caller, addr as usize, &mut b);
            f64::from_le_bytes(b)
        }
        fn store_i32(&mut self, addr: u32, v: i32) {
            let _ = self.memory.write(&mut *self.caller, addr as usize, &v.to_le_bytes());
        }
        fn store_f64(&mut self, addr: u32, v: f64) {
            let _ = self.memory.write(&mut *self.caller, addr as usize, &v.to_le_bytes());
        }
        fn read(&self, addr: u32, len: u32) -> Vec<u8> {
            let data = self.memory.data(&*self.caller);
            let (a, n) = (addr as usize, len as usize);
            data.get(a..(a + n).min(data.len())).unwrap_or(&[]).to_vec()
        }
        fn write(&mut self, addr: u32, bytes: &[u8]) {
            let _ = self.memory.write(&mut *self.caller, addr as usize, bytes);
        }
        fn str_len(&self, handle: u32) -> u32 {
            let data = self.memory.data(&*self.caller);
            data.get(handle as usize..)
                .and_then(|s| s.iter().position(|b| *b == 0))
                .unwrap_or(0) as u32
        }
        fn str_data(&self, handle: u32) -> u32 {
            handle
        }
        fn array_total(&self, _: u32) -> u32 {
            0
        }
        fn array_data(&self, handle: u32) -> u32 {
            handle
        }
        fn array_dims(&self, _: u32) -> Vec<u32> {
            Vec::new()
        }
        fn alloc(&mut self, len: u32) -> u32 {
            self.malloc.call(&mut *self.caller, len.max(1)).unwrap_or(0)
        }
        fn free(&mut self, addr: u32) {
            let _ = self.free.call(&mut *self.caller, addr);
        }
        fn host_addr(&self, addr: u32) -> Option<u64> {
            Some(match addr {
                0 => 0,
                a => self.memory.data_ptr(&*self.caller) as u64 + a as u64,
            })
        }
    }

    const CHECKPOINT: arcstr::ArcStr = arcstr::literal!("wasm-jit native external");

    /// [`marshal::USERTAB`]: the table goes to memory of its own, which MSL's
    /// tables keep for the run.
    fn usertab(natives: &Mutex<Natives>, g: &mut Mem<'_, '_>, frame: u32) -> Result<(), String> {
        let slot = |k: u32| frame + 8 * k;
        let name = String::from_utf8_lossy(&marshal::read_cstr(g, g.load_i32(slot(0)) as u32)).into_owned();
        let nipo = g.load_i32(slot(1));
        let t = natives.lock().unwrap_or_else(|e| e.into_inner()).usertab(&name, nipo)?;
        let dim = g.load_i32(slot(2)) as u32;
        g.store_i32(dim, t.dim[0]);
        g.store_i32(dim + 4, t.dim[1]);
        g.store_i32(g.load_i32(slot(3)) as u32, t.col_wise);
        if t.result == 0 {
            let bytes: Vec<u8> = t.table.iter().flat_map(|v| v.to_le_bytes()).collect();
            let p = g.alloc(bytes.len() as u32);
            g.write(p, &bytes);
            g.store_i32(g.load_i32(slot(4)) as u32, p as i32);
        }
        g.store_i32(slot(5), t.result);
        Ok(())
    }

    pub(crate) fn host_call(
        store: &mut wasmtime::Store<HostState>,
        table: &str,
        malloc: TypedFunc<u32, u32>,
        free: TypedFunc<u32, ()>,
        rhs_flag: Option<u32>,
    ) -> Result<Func, String> {
        let table: Table = marshal::parse(table)?;
        // First: with the C runtime they need loaded `RHSFinalFlag`-wide, and its
        // `ModelicaError` raising what `Natives::call` catches.
        let (handles, _) = openmodelica_util::dynload::load_external_libraries(&table.libs);
        openmodelica_util::dynload::install_modelica_message_interception(
            openmodelica_modelica_utilities::modelica_message_hook,
            openmodelica_modelica_utilities::modelica_warning_hook,
        );
        // A library that had to define its own `RHSFinalFlag` reads that copy.
        openmodelica_util::dynload::register_rhs_final_flag(&handles);
        let natives = Arc::new(Mutex::new(Natives::open(&table, std::path::Path::new("/"))?));
        let scratch: Arc<Mutex<Vec<u32>>> = Arc::default();
        Ok(Func::wrap(
            store,
            move |mut caller: Caller<'_, HostState>, index: u32, frame: u32, _table: u32, _len: u32| -> u32 {
                let Some(memory) = caller.data().memory else {
                    return 0;
                };
                let mut g = Mem {
                    caller: &mut caller,
                    memory,
                    malloc: malloc.clone(),
                    free: free.clone(),
                };
                for p in std::mem::take(&mut *scratch.lock().unwrap_or_else(|e| e.into_inner())) {
                    g.free(p);
                }
                let failed = |g: &mut Mem<'_, '_>, msg: String| -> u32 {
                    let p = g.alloc(msg.len() as u32 + 1);
                    g.write(p, msg.as_bytes());
                    g.write(p + msg.len() as u32, &[0]);
                    p
                };
                if index == marshal::USERTAB {
                    return match usertab(&natives, &mut g, frame) {
                        Ok(()) => 0,
                        Err(e) => failed(&mut g, e),
                    };
                }
                let Some(sig) = table.fns.get(index as usize) else {
                    return 0;
                };
                if let Some(at) = rhs_flag {
                    openmodelica_util::dynload::set_rhs_final_flag(g.load_i32(at) != 0);
                }
                let args = match marshal::gather(sig, frame, &g) {
                    Ok(a) => a,
                    Err(e) => return failed(&mut g, e),
                };
                openmodelica_modelica_utilities::sim_external_begin();
                openmodelica_error::ErrorExt::setCheckpoint(CHECKPOINT);
                let called = natives.lock().unwrap_or_else(|e| e.into_inner()).call(index, &args);
                let results = match called {
                    Ok(r) => {
                        openmodelica_error::ErrorExt::delCheckpoint(CHECKPOINT);
                        r
                    }
                    Err(e) => {
                        let msg = openmodelica_error::ErrorExt::take_last_runtime_error().unwrap_or(e);
                        openmodelica_error::ErrorExt::rollBack(CHECKPOINT);
                        openmodelica_modelica_utilities::sim_external_end();
                        return failed(&mut g, msg);
                    }
                };
                let mut kept = Vec::new();
                let scattered = marshal::scatter(sig, frame, &results, &mut g, &mut kept);
                openmodelica_modelica_utilities::sim_external_end();
                scratch.lock().unwrap_or_else(|e| e.into_inner()).extend(kept);
                match scattered {
                    Ok(()) => 0,
                    Err(e) => failed(&mut g, e),
                }
            },
        ))
    }
}
