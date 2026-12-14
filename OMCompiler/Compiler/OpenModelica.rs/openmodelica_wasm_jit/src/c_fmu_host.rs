//! An exported wasm FMU run by this omc without its component: `libc.so`, the
//! FMU runtime ([`crate::blobs::FMU_RUNTIME_WASIP1`]), the model's libraries and
//! the model side module, linked here. The fixed modules come from the AOT
//! cache, so a run compiles the model alone.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use wasmtime::{
    Caller, Func, FuncType, Global, GlobalType, Memory, MemoryType, Mutability, Ref, RefType, Table, TableType,
    TypedFunc, Val, ValType, WasmParams, WasmResults,
};

use crate::dylink_engine::{self as dylink, Library, Main};
use crate::host::HostState;
use openmodelica_wasi::wasi::WasiCtx;

type Result<T> = std::result::Result<T, String>;

/// The library name the FMU runtime is cached under.
pub const RUNTIME: &str = "fmu_runtime_wasip1.wasm";

/// What `wit-component` gives the libraries of a component.
const STACK_SIZE: u32 = 1 << 20;

type Log = Arc<Mutex<Vec<(i32, String, String)>>>;

pub struct FmuHost {
    store: wasmtime::Store<HostState>,
    memory: Memory,
    loaded: dylink::Loaded,
    malloc: TypedFunc<u32, u32>,
    fflush: Option<TypedFunc<i32, i32>>,
    log: Log,
    logger: u32,
}

fn err(what: &str) -> impl Fn(wasmtime::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn c_str(memory: &[u8], at: u32) -> String {
    let tail = memory.get(at as usize..).unwrap_or_default();
    let end = tail.iter().position(|b| *b == 0).unwrap_or(tail.len());
    String::from_utf8_lossy(&tail[..end]).into_owned()
}

impl FmuHost {
    /// Link `model` and `libs`, which are loaded before it in this order, with the
    /// FMU runtime. `root` is the FMU's `resources`. `natives` is the table of
    /// the external functions its stub serves from native code.
    pub fn load(
        model: &[u8],
        libs: Vec<Library>,
        root: &str,
        env: Vec<String>,
        natives: Option<&str>,
    ) -> Result<FmuHost> {
        let runtime = crate::blobs::FMU_RUNTIME_WASIP1();
        if runtime.is_empty() {
            return Err("this omc has no wasm FMU runtime (fmu_runtime_wasip1.wasm)".into());
        }
        crate::sim_runtime::select_engine_for(model);
        let engine = crate::sim_runtime::sim_engine();
        openmodelica_wasi::wasi::set_guest_env(env);
        let mut store = wasmtime::Store::new(engine, HostState::new(WasiCtx::new(root, Vec::new())));
        store.set_epoch_deadline(u64::MAX);
        let memory = Memory::new(&mut store, MemoryType::new(8, None)).map_err(err("memory"))?;
        let table =
            Table::new(&mut store, TableType::new(RefType::FUNCREF, 0, None), Ref::Func(None)).map_err(err("table"))?;
        // Whole pages at the end of the memory, which is where libc's `sbrk` takes
        // its own from, so the two never overlap.
        let alloc = Func::wrap(
            &mut store,
            move |mut c: Caller<'_, HostState>, n: u32| -> wasmtime::Result<u32> {
                Ok((memory.grow(&mut c, (u64::from(n) + 0xffff) >> 16)? << 16) as u32)
            },
        )
        .typed::<u32, u32>(&store)
        .map_err(err("alloc"))?;
        let stack = alloc.call(&mut store, STACK_SIZE).map_err(err("stack"))?;
        let top = stack + STACK_SIZE;
        let stack_pointer = Global::new(
            &mut store,
            GlobalType::new(ValType::I32, Mutability::Var),
            Val::I32(top as i32),
        )
        .map_err(err("__stack_pointer"))?;
        let main = Main {
            data: HashMap::from([
                ("__stack_low".to_string(), stack),
                ("__stack_high".to_string(), top),
                ("__heap_base".to_string(), top),
                ("__heap_end".to_string(), top),
            ]),
            stack_pointer,
            tags: HashMap::new(),
        };

        // The component's own imports, which the C API this host calls never reaches.
        let mut host = HashMap::new();
        for imp in crate::sim_runtime::library_module(engine, RUNTIME, runtime, true)?.imports() {
            let module = imp.module();
            if matches!(module, "env" | "GOT.mem" | "GOT.func" | "wasi_snapshot_preview1") {
                continue;
            }
            if let Some(ty) = imp.ty().func() {
                let msg = format!("{module}.{} is not served outside a component", imp.name());
                let stub = Func::new(&mut store, ty.clone(), move |_, _, _| {
                    Err(wasmtime::Error::msg(msg.clone()))
                });
                host.insert(format!("{module}#{}", imp.name()), stub);
            }
        }

        // The stub's calls, which need libc's `malloc`: bound once it is placed.
        let native_call: Arc<OnceLock<Func>> = Arc::default();
        if natives.is_some() {
            let target = native_call.clone();
            let ty = FuncType::new(engine, std::iter::repeat_n(ValType::I32, 4), [ValType::I32]);
            let tramp = Func::new(&mut store, ty, move |mut c, args, results| {
                let f = *target
                    .get()
                    .ok_or_else(|| wasmtime::Error::msg("native externals are not bound yet"))?;
                f.call(&mut c, args, results)
            });
            host.insert("omc_native_call".to_string(), tramp);
        }

        let log: Log = Arc::default();
        let sink = log.clone();
        let logger = Func::wrap(
            &mut store,
            move |c: Caller<'_, HostState>, _env: u32, status: i32, category: u32, message: u32| {
                let m = memory.data(&c);
                let entry = (status, c_str(m, category), c_str(m, message));
                sink.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
            },
        );

        let mut all = libs;
        all.push(Library {
            name: RUNTIME.to_string(),
            bytes: runtime.to_vec(),
            fixed: true,
        });
        all.push(Library::model("model", model.to_vec()));
        all.push(Library {
            name: "libc.so".to_string(),
            bytes: crate::blobs::LIBC_PIC().to_vec(),
            fixed: true,
        });
        openmodelica_wasi::wasi::start_stdout_capture();
        let loaded = dylink::load_on(&mut store, engine, memory, table, &alloc, &all, &host, Some(&main))?;
        let logger = table
            .grow(&mut store, 1, Ref::Func(Some(logger)))
            .map_err(err("table"))? as u32;
        let malloc = loaded
            .func("malloc")
            .ok_or("libc.so has no malloc")?
            .typed::<u32, u32>(&store)
            .map_err(err("malloc"))?;
        let fflush = loaded.func("fflush").and_then(|f| f.typed::<i32, i32>(&store).ok());
        if let Some(table) = natives {
            let free = loaded
                .func("free")
                .ok_or("libc.so has no free")?
                .typed::<u32, ()>(&store)
                .map_err(err("free"))?;
            let rhs_flag = loaded.data("RHSFinalFlag");
            let call = crate::c_host::natives::host_call(&mut store, table, malloc.clone(), free, rhs_flag)?;
            let _ = native_call.set(call);
        }
        Ok(FmuHost {
            store,
            memory,
            loaded,
            malloc,
            fflush,
            log,
            logger,
        })
    }

    pub fn typed<P: WasmParams, R: WasmResults>(&self, name: &str) -> Result<TypedFunc<P, R>> {
        self.loaded
            .func(name)
            .ok_or_else(|| format!("the FMU runtime has no {name}"))?
            .typed(&self.store)
            .map_err(err(name))
    }

    pub fn call<P: WasmParams, R: WasmResults>(&mut self, f: &TypedFunc<P, R>, args: P) -> Result<R> {
        f.call(&mut self.store, args).map_err(|e| format!("{e:#}"))
    }

    /// The table slot of the `fmi3LogMessageCallback` this host serves.
    pub fn logger(&self) -> u32 {
        self.logger
    }

    pub fn alloc(&mut self, n: u32) -> Result<u32> {
        match self.malloc.call(&mut self.store, n.max(1)).map_err(err("malloc"))? {
            0 => Err("malloc: out of memory".into()),
            p => Ok(p),
        }
    }

    pub fn write(&mut self, at: u32, bytes: &[u8]) -> Result<()> {
        self.memory
            .write(&mut self.store, at as usize, bytes)
            .map_err(|e| e.to_string())
    }

    pub fn read(&self, at: u32, out: &mut [u8]) -> Result<()> {
        self.memory
            .read(&self.store, at as usize, out)
            .map_err(|e| e.to_string())
    }

    pub fn c_str(&self, at: u32) -> String {
        c_str(self.memory.data(&self.store), at)
    }

    pub fn take_log(&mut self) -> Vec<(i32, String, String)> {
        std::mem::take(&mut *self.log.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// What the FMU printed since it was loaded. Ends the capture.
    pub fn output(&mut self) -> String {
        if let Some(f) = &self.fflush {
            let _ = f.call(&mut self.store, 0);
        }
        openmodelica_wasi::wasi::take_stdout_capture()
    }
}
