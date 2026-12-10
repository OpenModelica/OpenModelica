//! [`crate::c_host`] under wasmer, for the omc that runs in a browser.

use std::collections::HashMap;

use wasmer::{
    ExternType, Function, FunctionEnv, FunctionEnvMut, Imports, Instance, Mutability, Store, Type, TypedFunction, Value,
};

use crate::dylink_wasmer::{self as dylink, Library, Main};

type Result<T> = std::result::Result<T, String>;

/// How a run ended: the exit code and what it wrote to stdout and stderr.
pub struct Outcome {
    pub exit_code: i32,
    pub output: String,
}

fn err<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> String + '_ {
    move |e| format!("{what}: {e}")
}

thread_local! {
    static RUNTIME: std::cell::RefCell<Option<wasmer::Module>> = const { std::cell::RefCell::new(None) };
}

/// The runtime module, compiled once per worker.
fn runtime_module() -> Result<wasmer::Module> {
    if let Some(m) = RUNTIME.with(|r| r.borrow().clone()) {
        return Ok(m);
    }
    let blob = crate::blobs::C_RUNTIME_WASIP1();
    if blob.is_empty() {
        return Err("this omc has no wasm runtime module (c_runtime_wasip1.wasm)".into());
    }
    let m = crate::sim_runtime::module_from_binary(blob)?;
    RUNTIME.with(|r| *r.borrow_mut() = Some(m.clone()));
    Ok(m)
}

/// Compile the runtime module ahead of the first run.
pub fn prepare() -> Result<()> {
    runtime_module().map(|_| ())
}

/// A run its caller continues in steps, as [`crate::c_host::Session`].
pub struct Session {
    store: Store,
    wasi: FunctionEnv<crate::wasi_shim::Env>,
    advance: TypedFunction<f64, i32>,
    fflush: Option<TypedFunction<i32, i32>>,
    output: String,
    status: i32,
    exit: Option<i32>,
}

impl Session {
    pub fn start(model: &[u8], libs: Vec<(String, Vec<u8>)>, args: &[String]) -> Result<Session> {
        let runtime = runtime_module()?;
        let mut store = Store::new(crate::sim_runtime::sim_engine().clone());
        let wasi = FunctionEnv::new(&mut store, crate::wasi_shim::Env::new("/"));
        let mut imports = Imports::new();
        crate::wasi_shim::add_to_imports(&mut store, &wasi, &mut imports);
        // No Ipopt here: `optimize()` reports it.
        for (name, params, results) in [
            ("omc_ipopt_available", vec![], vec![Type::I32]),
            ("CreateIpoptProblem", vec![Type::I32; 14], vec![Type::I32]),
            ("FreeIpoptProblem", vec![Type::I32], vec![]),
            ("AddIpoptStrOption", vec![Type::I32; 3], vec![Type::I32]),
            (
                "AddIpoptNumOption",
                vec![Type::I32, Type::I32, Type::F64],
                vec![Type::I32],
            ),
            ("AddIpoptIntOption", vec![Type::I32; 3], vec![Type::I32]),
            ("IpoptSolve", vec![Type::I32; 8], vec![Type::I32]),
        ] {
            let zero: Vec<Value> = results.iter().map(|_| Value::I32(0)).collect();
            let f = Function::new(&mut store, wasmer::FunctionType::new(params, results), move |_| {
                Ok(zero.clone())
            });
            imports.define("omc_ipopt", name, f);
        }
        // The runtime module's libm (`host_libm.c`).
        macro_rules! libm {
            ($($name:literal: $f:expr),* $(,)?) => {
                $(imports.define("omc_libm", $name, Function::new_typed(&mut store, $f));)*
            };
        }
        portable_libm!(libm);
        let now_ms = || openmodelica_wasi::monotonic_nanos() as f64 / 1e6;
        imports.define("omc_clock", "now_ms", Function::new_typed(&mut store, now_ms));
        define_lapack(&mut store, &wasi, &mut imports);
        let instance =
            Instance::new(&mut store, &runtime, &imports).map_err(err("the wasm runtime module failed to load"))?;
        let memory = instance
            .exports
            .get_memory("memory")
            .map_err(err("the wasm runtime module"))?
            .clone();
        wasi.as_mut(&mut store).set_memory(memory.clone());
        let table = instance
            .exports
            .get_table("__indirect_function_table")
            .map_err(err("the wasm runtime module"))?
            .clone();
        let stack_pointer = instance
            .exports
            .get_global("__stack_pointer")
            .map_err(err("the wasm runtime module"))?
            .clone();
        instance
            .exports
            .get_typed_function::<(), ()>(&store, "__wasm_call_ctors")
            .map_err(err("the wasm runtime module"))?
            .call(&mut store)
            .map_err(err("the wasm runtime module failed to initialise"))?;

        let mut funcs: HashMap<String, Function> = HashMap::new();
        let mut data = HashMap::new();
        for export in runtime.exports() {
            let name = export.name();
            match export.ty() {
                ExternType::Function(_) => {
                    if let Ok(f) = instance.exports.get_function(name) {
                        funcs.insert(name.to_string(), f.clone());
                    }
                }
                // A data symbol: an immutable global with its address.
                ExternType::Global(g) if g.mutability == Mutability::Const && g.ty == Type::I32 => {
                    if let Ok(Value::I32(a)) = instance.exports.get_global(name).map(|g| g.get(&mut store)) {
                        data.insert(name.to_string(), a as u32);
                    }
                }
                _ => {}
            }
        }
        let malloc: TypedFunction<u32, u32> = instance
            .exports
            .get_typed_function(&store, "malloc")
            .map_err(err("the wasm runtime module"))?;
        // A library's zero-initialised data is not in its data segment.
        let calloc: TypedFunction<(u32, u32), u32> = instance
            .exports
            .get_typed_function(&store, "calloc")
            .map_err(err("the wasm runtime module"))?;
        let zero_env = FunctionEnv::new(&mut store, calloc);
        let zeroed = Function::new_typed_with_env(
            &mut store,
            &zero_env,
            |mut env: FunctionEnvMut<TypedFunction<(u32, u32), u32>>, n: u32| -> u32 {
                let (calloc, mut store) = env.data_and_store_mut();
                calloc.call(&mut store, 1, n).unwrap_or(0)
            },
        )
        .typed::<u32, u32>(&store)
        .map_err(err("calloc"))?;
        let advance: TypedFunction<f64, i32> = instance
            .exports
            .get_typed_function(&store, "omc_model_session_advance")
            .map_err(err("the wasm runtime module"))?;
        let fflush = instance.exports.get_typed_function::<i32, i32>(&store, "fflush").ok();

        let mut all: Vec<Library> = libs.iter().map(|(name, bytes)| Library { name, bytes }).collect();
        all.push(Library {
            name: "model",
            bytes: model,
        });
        let tags = match instance.exports.get_extern("__c_longjmp") {
            Some(wasmer::Extern::Tag(t)) => HashMap::from([("__c_longjmp".to_string(), t.clone())]),
            _ => HashMap::new(),
        };
        let main = Main {
            data,
            stack_pointer,
            tags,
        };
        let linked = dylink::link_on(&mut store, memory.clone(), table, &zeroed, &all, &funcs, &main)?;
        let session_main: TypedFunction<(i32, i32), i32> = linked
            .func("omc_session_main")
            .ok_or("the model module has no omc_session_main")?
            .typed(&store)
            .map_err(err("the model's omc_session_main"))?;

        let mut argv = Vec::with_capacity(args.len() + 1);
        for a in args {
            let p = malloc.call(&mut store, a.len() as u32 + 1).map_err(err("malloc"))?;
            let mut bytes = a.as_bytes().to_vec();
            bytes.push(0);
            memory.view(&store).write(p as u64, &bytes).map_err(err("argv"))?;
            argv.push(p);
        }
        argv.push(0);
        let array = malloc.call(&mut store, 4 * argv.len() as u32).map_err(err("malloc"))?;
        let bytes: Vec<u8> = argv.iter().flat_map(|p| p.to_le_bytes()).collect();
        memory.view(&store).write(array as u64, &bytes).map_err(err("argv"))?;

        let mut s = Session {
            store,
            wasi,
            advance,
            fflush,
            output: String::new(),
            status: -1,
            exit: None,
        };
        openmodelica_wasi::wasi::start_stdout_capture();
        let ran = session_main.call(&mut s.store, args.len() as i32, array as i32);
        s.ended(ran);
        Ok(s)
    }

    pub fn advance(&mut self, budget_ms: f64) -> i32 {
        if self.status != 0 {
            return self.status;
        }
        openmodelica_wasi::wasi::start_stdout_capture();
        let ran = self.advance.call(&mut self.store, budget_ms);
        self.ended(ran);
        self.status
    }

    pub fn status(&self) -> i32 {
        self.status
    }

    pub fn take_output(&mut self) -> String {
        std::mem::take(&mut self.output)
    }

    /// What the run passed to `exit`, if it called it.
    pub fn exit(&self) -> Option<i32> {
        self.exit
    }

    fn ended(&mut self, ran: std::result::Result<i32, wasmer::RuntimeError>) {
        if let Some(fflush) = &self.fflush {
            let _ = fflush.call(&mut self.store, 0);
        }
        self.output.push_str(&openmodelica_wasi::wasi::take_stdout_capture());
        self.status = match ran {
            Ok(status) => status,
            Err(e) => match self.wasi.as_ref(&self.store).exit_code() {
                Some(code) => {
                    self.exit = Some(code as i32);
                    if code == 0 { 1 } else { -1 }
                }
                None => {
                    self.output.push_str(&format!("wasm trap: {e}\n"));
                    -1
                }
            },
        };
    }
}

/// Run the side module `model` to its end, as its executable would.
pub fn run(model: &[u8], libs: Vec<(String, Vec<u8>)>, args: &[String]) -> Result<Outcome> {
    let mut s = Session::start(model, libs, args)?;
    while s.advance(f64::INFINITY) == 0 {}
    let exit_code = s.exit().unwrap_or(match s.status() {
        1 | 2 => 0,
        _ => 1,
    });
    Ok(Outcome {
        exit_code,
        output: s.take_output(),
    })
}

/// The runtime module's dense LU (`omc_lapack`), with the port: in a browser
/// there is no other LAPACK.
fn define_lapack(store: &mut Store, wasi: &FunctionEnv<crate::wasi_shim::Env>, imports: &mut Imports) {
    type Env<'a> = FunctionEnvMut<'a, crate::wasi_shim::Env>;
    fn read<T: Copy, const N: usize>(
        env: &Env,
        ptr: i32,
        count: usize,
        f: fn([u8; N]) -> T,
    ) -> std::result::Result<Vec<T>, wasmer::RuntimeError> {
        let memory = env
            .data()
            .memory()
            .ok_or_else(|| wasmer::RuntimeError::new("omc_lapack: no memory"))?;
        let mut bytes = vec![0u8; count * N];
        memory
            .view(env)
            .read(ptr as u32 as u64, &mut bytes)
            .map_err(|_| wasmer::RuntimeError::new("omc_lapack: an array outside the memory"))?;
        Ok(bytes.chunks_exact(N).map(|c| f(c.try_into().unwrap())).collect())
    }
    fn write<T: Copy, const N: usize>(
        env: &Env,
        ptr: i32,
        values: &[T],
        f: fn(T) -> [u8; N],
    ) -> std::result::Result<(), wasmer::RuntimeError> {
        let memory = env
            .data()
            .memory()
            .ok_or_else(|| wasmer::RuntimeError::new("omc_lapack: no memory"))?;
        let bytes: Vec<u8> = values.iter().flat_map(|v| f(*v)).collect();
        memory
            .view(env)
            .write(ptr as u32 as u64, &bytes)
            .map_err(|_| wasmer::RuntimeError::new("omc_lapack: an array outside the memory"))
    }
    let getrf = |env: Env, n: i32, a: i32, ipiv: i32| -> std::result::Result<i32, wasmer::RuntimeError> {
        let n = n.max(0) as usize;
        let mut lu = read(&env, a, n * n, f64::from_le_bytes)?;
        let mut piv = vec![0i32; n];
        let info = openmodelica_lapack::dgetrf(n, n, &mut lu, n, &mut piv);
        write(&env, a, &lu, f64::to_le_bytes)?;
        write(&env, ipiv, &piv, i32::to_le_bytes)?;
        Ok(info)
    };
    let getrs = |env: Env, n: i32, a: i32, ipiv: i32, b: i32| -> std::result::Result<(), wasmer::RuntimeError> {
        let n = n.max(0) as usize;
        let lu = read(&env, a, n * n, f64::from_le_bytes)?;
        let piv = read(&env, ipiv, n, i32::from_le_bytes)?;
        let mut x = read(&env, b, n, f64::from_le_bytes)?;
        openmodelica_lapack::dgetrs("N", n, 1, &lu, n, &piv, &mut x, n);
        write(&env, b, &x, f64::to_le_bytes)
    };
    imports.define("omc_lapack", "dgetrf", Function::new_typed_with_env(store, wasi, getrf));
    imports.define("omc_lapack", "dgetrs", Function::new_typed_with_env(store, wasi, getrs));
}
