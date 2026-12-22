//! Loading shared-everything wasm libraries under wasmer: the `dylink.0` protocol
//! of [`crate::dylink_wasmtime`].
//!
//! With a simulation behind it ([`link_on`]) the libraries go in the runtime's
//! memory. Without one — the compiler evaluating a function — this loader owns the
//! memory: it places them with a bump allocator and leaves `__heap_base` at the
//! top, so libc's dlmalloc grows the rest from `sbrk`.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use openmodelica_external_c::{EXT_ADDR_PREFIX, EXT_CALL_PREFIX, EXT_REC_PREFIX};
use wasmer::{
    AsStoreMut, AsStoreRef, Extern, Function, FunctionEnv, FunctionEnvMut, FunctionType, Global, Imports, Instance,
    Memory, MemoryType, Module, Pages, RuntimeError, Store, Table, TableType, Type, TypedFunction, Value,
};

use crate::dylink::{self, Dylink, SIDE_STACK_SIZE};

type Result<T> = std::result::Result<T, String>;

/// A shared library to place, in link order (first definition of a symbol wins).
pub struct Library<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

/// Host state the `Modelica*` imports work against. The memory and the allocator
/// exist only once the libraries are placed, so the imports read them from here
/// rather than capturing them.
pub struct Host {
    memory: Option<Memory>,
    malloc: Option<TypedFunction<u32, u32>>,
    /// The guest's own `vsnprintf`, so a `Modelica*Format*` message is interpolated
    /// where its `va_list` lives rather than shown as a bare format string.
    vsnprintf: Option<TypedFunction<(u32, u32, u32, u32), u32>>,
    /// Offsets `ModelicaAllocateString` handed out since the last [`Linked::take_temps`].
    temps: Vec<u32>,
    /// The message of the last `ModelicaError`, which the trap itself cannot carry
    /// across the engine.
    error: Option<String>,
}

pub struct Linked {
    pub memory: Memory,
    pub table: Table,
    funcs: HashMap<String, Function>,
    pub malloc: TypedFunction<u32, u32>,
    pub free: TypedFunction<u32, ()>,
    /// The libraries' shared shadow stack: after a `ModelicaError` unwound their
    /// frames, the epilogues that would have handed it back never ran.
    pub stack_pointer: Option<Global>,
    host: FunctionEnv<Host>,
}

impl Linked {
    pub fn func(&self, name: &str) -> Option<&Function> {
        self.funcs.get(name)
    }

    /// `name`, else its `Include` wrapper: the call one for a macro, or what the
    /// address one points at.
    pub fn func_or_addr(&self, store: &mut impl AsStoreMut, name: &str) -> Option<Function> {
        if let Some(f) = self.funcs.get(&format!("{}{name}", EXT_REC_PREFIX)) {
            return Some(f.clone());
        }
        if let Some(f) = self.funcs.get(name) {
            return Some(f.clone());
        }
        if let Some(f) = self.funcs.get(&format!("{}{name}", EXT_CALL_PREFIX)) {
            return Some(f.clone());
        }
        let w = self.funcs.get(&format!("{}{name}", EXT_ADDR_PREFIX))?;
        let w: TypedFunction<(), i32> = w.typed(&*store).ok()?;
        // Slot 0 is the null function pointer: the sources only declared it.
        match w.call(&mut *store).ok()? {
            0 => None,
            idx => self.table.get(store, idx as u32)?.funcref().cloned().flatten(),
        }
    }

    /// What `ModelicaAllocateString` allocated for the call just made; the caller
    /// frees them once it has copied the results out.
    pub fn take_temps(&self, store: &mut impl AsStoreMut) -> Vec<u32> {
        std::mem::take(&mut self.host.as_mut(store).temps)
    }

    /// The `ModelicaError` message behind the last trap, if that is what it was.
    pub fn take_error(&self, store: &mut impl AsStoreMut) -> Option<String> {
        self.host.as_mut(store).error.take()
    }
}

/// How the loader reserves bytes in the memory it places libraries in: its own
/// bump allocator when it created that memory, the runtime's `rt_alloc` when a
/// simulation owns it.
enum Reserve<'a> {
    /// The libraries' data segments and their shared shadow stack, and nothing
    /// else. It never runs again once a library has been called, so the pages
    /// dlmalloc grows for itself stay its own.
    Bump {
        memory: Memory,
        next: u32,
    },
    Guest(&'a TypedFunction<u32, u32>),
}

impl Reserve<'_> {
    fn alloc(&mut self, store: &mut impl AsStoreMut, size: u32, align: u32) -> Result<u32> {
        match self {
            Reserve::Bump { memory, next } => {
                let align = align.max(1);
                let addr = next.next_multiple_of(align);
                let end = addr
                    .checked_add(size.max(1))
                    .ok_or("dylink: the libraries do not fit in 4 GB")?;
                let have = memory.view(&store.as_store_ref()).data_size();
                if u64::from(end) > have {
                    let need = u64::from(end) - have;
                    let pages = need.div_ceil(u64::from(wasmer::WASM_PAGE_SIZE as u32));
                    memory
                        .grow(store, Pages(pages as u32))
                        .map_err(|e| format!("dylink: cannot grow the memory for a library: {e}"))?;
                }
                *next = end;
                Ok(addr)
            }
            // `rt_alloc` guarantees only 8-byte alignment, so over-allocate and
            // round up. A zero-size library still gets a distinct base.
            Reserve::Guest(alloc) => {
                let raw = alloc
                    .call(store, if size == 0 { 8 } else { size + align })
                    .map_err(|e| format!("rt_alloc: {e}"))?;
                Ok(if size == 0 { raw } else { dylink::align_up(raw, align) })
            }
        }
    }
}

/// Place `libs` in a memory of this loader's own, with the `Modelica*` utilities
/// of a host that has no run for a message to belong to.
pub fn link(store: &mut Store, libs: &[Library]) -> Result<Linked> {
    let memory = Memory::new(store, MemoryType::new(Pages(4), None, false))
        .map_err(|e| format!("dylink: cannot create the memory: {e}"))?;
    // Slot 0 stays the null function pointer, address 0 unused: both are real
    // values in the C these libraries are compiled from.
    let table = Table::new(store, TableType::new(Type::FuncRef, 1, None), Value::FuncRef(None))
        .map_err(|e| format!("dylink: cannot create the indirect function table: {e}"))?;
    let mut reserve = Reserve::Bump {
        memory: memory.clone(),
        next: 64,
    };
    let host = FunctionEnv::new(
        store,
        Host {
            memory: Some(memory.clone()),
            malloc: None,
            vsnprintf: None,
            temps: Vec::new(),
            error: None,
        },
    );
    let imports = modelica_utilities_imports(store, &host);
    link_with(store, memory, table, &mut reserve, libs, &imports, host, None)
}

/// A non-PIC module the libraries link against: its data symbols at their
/// addresses, and its stack pointer, which the libraries share.
pub struct Main {
    pub data: HashMap<String, u32>,
    pub stack_pointer: Global,
    /// Its exception tags, which the libraries throw and catch too.
    pub tags: HashMap<String, wasmer::Tag>,
}

/// Place `libs` on top of `main`, whose functions are in `host_imports`,
/// reserving with `alloc`.
pub fn link_on(
    store: &mut Store,
    memory: Memory,
    table: Table,
    alloc: &TypedFunction<u32, u32>,
    libs: &[Library],
    host_imports: &HashMap<String, Function>,
    main: &Main,
) -> Result<Linked> {
    let mut reserve = Reserve::Guest(alloc);
    let host = FunctionEnv::new(
        store,
        Host {
            memory: Some(memory.clone()),
            malloc: None,
            vsnprintf: None,
            temps: Vec::new(),
            error: None,
        },
    );
    link_with(store, memory, table, &mut reserve, libs, host_imports, host, Some(main))
}

#[allow(clippy::too_many_arguments)]
fn link_with(
    store: &mut Store,
    memory: Memory,
    table: Table,
    reserve: &mut Reserve,
    libs: &[Library],
    host_imports: &HashMap<String, Function>,
    host: FunctionEnv<Host>,
    main: Option<&Main>,
) -> Result<Linked> {
    if libs.is_empty() {
        return Err("dylink: nothing to link".to_owned());
    }
    let mut funcs: HashMap<String, Function> = HashMap::new();
    let mut data: HashMap<String, u32> = HashMap::new();
    let mut tags: HashMap<String, wasmer::Tag> = HashMap::new();

    let stack_pointer = match main {
        Some(main) => {
            data.extend(main.data.iter().map(|(k, v)| (k.clone(), *v)));
            tags.extend(main.tags.iter().map(|(k, v)| (k.clone(), v.clone())));
            main.stack_pointer.clone()
        }
        None => {
            // `libc.so` asks for the stack bounds by name (weak `GOT.mem` imports a
            // main module would define). An empty initial dlmalloc segment (base ==
            // end) sends every allocation to `sbrk`, i.e. to freshly grown pages.
            let stack = reserve.alloc(store, SIDE_STACK_SIZE, 16)?;
            data.insert("__stack_low".to_owned(), stack);
            data.insert("__stack_high".to_owned(), stack + SIDE_STACK_SIZE);
            data.insert("__heap_base".to_owned(), stack + SIDE_STACK_SIZE);
            data.insert("__heap_end".to_owned(), stack + SIDE_STACK_SIZE);
            Global::new_mut(store, Value::I32((stack + SIDE_STACK_SIZE) as i32))
        }
    };

    // Every library's exports before any is placed: a PIC library reaches even its
    // own exported symbols through `env`, so one may call what a later one defines.
    // Such an import gets a trampoline, bound once everything is placed.
    let mut modules = Vec::with_capacity(libs.len());
    let mut defined: std::collections::HashSet<String> = std::collections::HashSet::new();
    for lib in libs {
        let module = crate::sim_runtime::module_from_binary(lib.bytes)
            .map_err(|e| format!("external \"C\" library `{}` is not valid wasm: {e}", lib.name))?;
        defined.extend(
            module
                .exports()
                .filter(|e| e.ty().func().is_some())
                .map(|e| e.name().to_owned()),
        );
        modules.push(module);
    }

    let mut got_mem: HashMap<String, Global> = HashMap::new();
    let mut got_func: HashMap<String, Global> = HashMap::new();
    let mut deferred: HashMap<String, DeferredTarget> = HashMap::new();
    let mut weak: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut relocs: Vec<(String, Function)> = Vec::new();
    let mut inits: Vec<(String, Function)> = Vec::new();

    let wasi_env = FunctionEnv::new(store, crate::wasi_shim::Env::new("/"));
    wasi_env.as_mut(store).set_memory(memory.clone());

    for (lib, module) in libs.iter().zip(&modules) {
        let dl = dylink::parse(lib.bytes).ok_or_else(|| {
            format!(
                "external \"C\" library `{}` is not a shared library (no dylink.0 section) \
                 — build it with `clang -fPIC -shared`, not `-c`",
                lib.name
            )
        })?;
        weak.extend(dl.weak_imports.iter().cloned());
        let placed = place(
            store,
            module,
            lib.name,
            &dl,
            &memory,
            &table,
            reserve,
            &stack_pointer,
            &wasi_env,
            &host,
            host_imports,
            &defined,
            &mut deferred,
            &mut got_mem,
            &mut got_func,
            &mut funcs,
            &mut data,
            &mut tags,
        )?;
        if let Some(f) = placed.relocs {
            relocs.push((lib.name.to_owned(), f));
        }
        if let Some(f) = placed.init {
            inits.push((lib.name.to_owned(), f));
        }
    }

    for (sym, target) in &deferred {
        if let Some(f) = funcs.get(sym) {
            target.bind(store, f);
        }
    }

    for (sym, g) in &got_mem {
        let addr = match data.get(sym).copied() {
            Some(a) => a,
            None if weak.contains(sym) => 0,
            None => {
                return Err(format!(
                    "external \"C\" library references undefined data symbol `{sym}`"
                ));
            }
        };
        g.set(store, Value::I32(addr as i32))
            .map_err(|e| format!("dylink: cannot set GOT.mem.{sym}: {e}"))?;
    }
    let mut func_slots: HashMap<String, u32> = HashMap::new();
    for (sym, g) in &got_func {
        let idx = match func_slot(store, &table, &funcs, host_imports, &mut func_slots, sym) {
            Ok(i) => i,
            Err(_) if weak.contains(sym) => 0,
            Err(e) => return Err(e),
        };
        g.set(store, Value::I32(idx as i32))
            .map_err(|e| format!("dylink: cannot set GOT.func.{sym}: {e}"))?;
    }

    // Data relocations read the GOT, so they wait for its final values.
    for (name, f) in &relocs {
        f.call(&mut *store, &[])
            .map_err(|e| format!("external \"C\" library `{name}` failed to relocate: {e}"))?;
    }
    // Last, so a constructor may call into any library.
    for (name, f) in &inits {
        f.call(&mut *store, &[])
            .map_err(|e| format!("external \"C\" library `{name}` failed to initialise: {e}"))?;
    }

    let malloc = match funcs.contains_key("malloc") {
        true => typed(store, &funcs, "malloc")?,
        false => typed(store, host_imports, "malloc")?,
    };
    let free: TypedFunction<u32, ()> = funcs
        .get("free")
        .or_else(|| host_imports.get("free"))
        .ok_or_else(|| "dylink: the linked libraries define no `free`".to_owned())?
        .typed(&*store)
        .map_err(|e| format!("dylink: `free` has an unexpected signature: {e}"))?;
    host.as_mut(store).malloc = Some(malloc.clone());
    host.as_mut(store).vsnprintf = funcs.get("vsnprintf").and_then(|f| f.typed(&*store).ok());
    set_guest_cwd(store, &memory, &data)?;

    Ok(Linked {
        memory,
        table,
        funcs,
        malloc,
        free,
        stack_pointer: Some(stack_pointer),
        host,
    })
}

fn typed(store: &mut Store, funcs: &HashMap<String, Function>, name: &str) -> Result<TypedFunction<u32, u32>> {
    funcs
        .get(name)
        .ok_or_else(|| format!("dylink: the linked libraries define no `{name}`"))?
        .typed(&*store)
        .map_err(|e| format!("dylink: `{name}` has an unexpected signature: {e}"))
}

/// Give libc the process's own working directory: `__wasilibc_find_relpath`
/// resolves every relative path a library opens against `__wasilibc_cwd`.
fn set_guest_cwd(store: &mut Store, memory: &Memory, data: &HashMap<String, u32>) -> Result<()> {
    let (Some(&slot), Ok(dir)) = (data.get("__wasilibc_cwd"), openmodelica_wasi::fs::guest_cwd()) else {
        return Ok(());
    };
    let mut bytes = dir.into_bytes();
    bytes.push(0);
    let Some(off) = grow_for(store, memory, bytes.len() as u32) else {
        return Ok(());
    };
    let view = memory.view(&*store);
    view.write(off as u64, &bytes)
        .map_err(|e| format!("dylink: cannot write the cwd: {e}"))?;
    view.write(slot as u64, &off.to_le_bytes())
        .map_err(|e| format!("dylink: cannot set __wasilibc_cwd: {e}"))
}

/// A page past everything placed, rather than a byte of dlmalloc's.
fn grow_for(store: &mut Store, memory: &Memory, size: u32) -> Option<u32> {
    let have = memory.view(&*store).data_size();
    let pages = u64::from(size).div_ceil(u64::from(wasmer::WASM_PAGE_SIZE as u32));
    memory.grow(store, Pages(pages as u32)).ok()?;
    Some(have as u32)
}

/// What [`place`] leaves for `link` to run once every library is in.
struct Placed {
    relocs: Option<Function>,
    init: Option<Function>,
}

/// Give one library its addresses, bind its imports and instantiate it.
#[allow(clippy::too_many_arguments)]
fn place(
    store: &mut Store,
    module: &Module,
    lib_name: &str,
    dl: &Dylink,
    memory: &Memory,
    table: &Table,
    reserve: &mut Reserve,
    stack_pointer: &Global,
    wasi_env: &FunctionEnv<crate::wasi_shim::Env>,
    host: &FunctionEnv<Host>,
    host_imports: &HashMap<String, Function>,
    defined: &std::collections::HashSet<String>,
    deferred: &mut HashMap<String, DeferredTarget>,
    got_mem: &mut HashMap<String, Global>,
    got_func: &mut HashMap<String, Global>,
    funcs: &mut HashMap<String, Function>,
    data: &mut HashMap<String, u32>,
    tags: &mut HashMap<String, wasmer::Tag>,
) -> Result<Placed> {
    let memory_base = reserve.alloc(store, dl.mem.mem_size, dl.mem.mem_align())?;
    let table_base = if dl.mem.table_size == 0 {
        table.size(&*store)
    } else {
        table
            .grow(store, dl.mem.table_size, Value::FuncRef(None))
            .map_err(|e| format!("dylink: cannot grow the table for `{lib_name}`: {e}"))?
    };

    let mut imports = Imports::new();
    // Real file I/O over omc's VFS, for a library that reads files.
    crate::wasi_shim::add_to_imports(store, wasi_env, &mut imports);
    for imp in module.imports() {
        let (m, name) = (imp.module().to_owned(), imp.name().to_owned());
        let ext: Extern = match (m.as_str(), name.as_str()) {
            ("env", "memory") => memory.clone().into(),
            ("env", "__indirect_function_table") => table.clone().into(),
            ("env", "__stack_pointer") => stack_pointer.clone().into(),
            ("env", "__memory_base") => Global::new(store, Value::I32(memory_base as i32)).into(),
            // `__table_base32` is the 64-bit variant's spelling of the same value.
            ("env", "__table_base" | "__table_base32") => Global::new(store, Value::I32(table_base as i32)).into(),
            ("GOT.mem", sym) => got_entry(store, got_mem, sym).into(),
            ("GOT.func", sym) => got_entry(store, got_func, sym).into(),
            ("env", sym) if matches!(imp.ty(), wasmer::ExternType::Tag(_)) => {
                let wasmer::ExternType::Tag(ty) = imp.ty() else {
                    unreachable!()
                };
                tags.entry(sym.to_string())
                    .or_insert_with(|| wasmer::Tag::new(store, ty.params.clone()))
                    .clone()
                    .into()
            }
            ("env", sym) => {
                let Some(ty) = imp.ty().func().cloned() else {
                    return Err(format!(
                        "external \"C\" library `{lib_name}` imports env.{sym}, which is not a function"
                    ));
                };
                // A placed library's export, else a host import, else deferred.
                match funcs.get(sym).or_else(|| host_imports.get(sym)) {
                    Some(f) => f.clone().into(),
                    None if defined.contains(sym) => deferred_import(store, host, &ty, deferred, sym).into(),
                    None => missing_symbol_stub(store, host, &ty, lib_name, sym).into(),
                }
            }
            ("wasi_snapshot_preview1", sym) => match imports.get_export(&m, sym) {
                Some(e) => e,
                None => {
                    let Some(ty) = imp.ty().func().cloned() else { continue };
                    missing_symbol_stub(store, host, &ty, lib_name, sym).into()
                }
            },
            (m, name) => {
                return Err(format!(
                    "external \"C\" library `{lib_name}` imports {m}.{name}, which no wasm-jit host provides"
                ));
            }
        };
        imports.define(&m, &name, ext);
    }

    let instance = Instance::new(store, module, &imports)
        .map_err(|e| format!("external \"C\" library `{lib_name}` failed to load: {e}"))?;

    let mut placed = Placed {
        relocs: None,
        init: None,
    };
    for (name, ext) in instance.exports.iter() {
        match ext {
            Extern::Function(f) => {
                match name.as_str() {
                    "__wasm_apply_data_relocs" => placed.relocs = Some(f.clone()),
                    // A reactor's `_initialize` runs `__wasm_call_ctors` itself.
                    "_initialize" => placed.init = Some(f.clone()),
                    "__wasm_call_ctors" if placed.init.is_none() => placed.init = Some(f.clone()),
                    _ => {}
                }
                funcs.entry(name.clone()).or_insert_with(|| f.clone());
            }
            // A data symbol's global holds an offset within the library's data.
            Extern::Global(g) => {
                if let Value::I32(off) = g.get(store) {
                    data.entry(name.clone()).or_insert(memory_base.wrapping_add(off as u32));
                }
            }
            _ => {}
        }
    }
    Ok(placed)
}

/// The table index of `sym`, appending it the first time it is taken by address.
fn func_slot(
    store: &mut Store,
    table: &Table,
    funcs: &HashMap<String, Function>,
    host_imports: &HashMap<String, Function>,
    slots: &mut HashMap<String, u32>,
    sym: &str,
) -> Result<u32> {
    if let Some(idx) = slots.get(sym) {
        return Ok(*idx);
    }
    let f = match (funcs.get(sym), host_imports.get(sym)) {
        (Some(f), _) => f.clone(),
        (None, Some(f)) => as_table_function(store, f)?,
        (None, None) => {
            return Err(format!(
                "external \"C\" library takes the address of undefined function `{sym}`"
            ));
        }
    };
    let idx = table
        .grow(store, 1, Value::FuncRef(Some(f)))
        .map_err(|e| format!("dylink: cannot grow the indirect function table: {e}"))?;
    slots.insert(sym.to_owned(), idx);
    Ok(idx)
}

/// A host function as a Wasm one, re-exported by a module importing it: the js
/// backend's table takes no plain JS function.
#[cfg(target_arch = "wasm32")]
fn as_table_function(store: &mut Store, f: &Function) -> Result<Function> {
    use wasm_encoder as we;
    let val = |t: &Type| match t {
        Type::I64 => we::ValType::I64,
        Type::F32 => we::ValType::F32,
        Type::F64 => we::ValType::F64,
        _ => we::ValType::I32,
    };
    let ty = f.ty(&*store);
    let mut types = we::TypeSection::new();
    types
        .ty()
        .function(ty.params().iter().map(val), ty.results().iter().map(val));
    let mut imports = we::ImportSection::new();
    imports.import("host", "f", we::EntityType::Function(0));
    let mut exports = we::ExportSection::new();
    exports.export("f", we::ExportKind::Func, 0);
    let mut m = we::Module::new();
    m.section(&types).section(&imports).section(&exports);
    let module = Module::new(&*store, m.finish()).map_err(|e| format!("dylink: {e}"))?;
    let mut defs = Imports::new();
    defs.define("host", "f", f.clone());
    let instance = Instance::new(store, &module, &defs).map_err(|e| format!("dylink: {e}"))?;
    instance
        .exports
        .get_function("f")
        .cloned()
        .map_err(|e| format!("dylink: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn as_table_function(_store: &mut Store, f: &Function) -> Result<Function> {
    Ok(f.clone())
}

/// The mutable global backing one GOT entry, created on first reference.
fn got_entry(store: &mut Store, map: &mut HashMap<String, Global>, sym: &str) -> Global {
    map.entry(sym.to_owned())
        .or_insert_with(|| Global::new_mut(store, Value::I32(0)))
        .clone()
}

/// Traps naming the symbol, rather than returning a plausible zero.
fn missing_symbol_stub(
    store: &mut Store,
    host: &FunctionEnv<Host>,
    ty: &FunctionType,
    lib_name: &str,
    sym: &str,
) -> Function {
    let msg = format!("external \"C\" library `{lib_name}` called `{sym}`, which is not available in wasm");
    Function::new_with_env(store, host, ty.clone(), move |_: FunctionEnvMut<Host>, _: &[Value]| {
        Err(RuntimeError::new(msg.clone()))
    })
}

/// Where a deferred `env` import ends up, once every library is instantiated.
#[derive(Clone, Default)]
struct DeferredTarget {
    func: Arc<OnceLock<Function>>,
    /// What the js backend's forwarder calls (`f`), see [`deferred_import`].
    #[cfg(target_arch = "wasm32")]
    holder: Option<js_sys::Object>,
}

impl DeferredTarget {
    fn bind(&self, _store: &mut Store, f: &Function) {
        let _ = self.func.set(f.clone());
        #[cfg(target_arch = "wasm32")]
        if let Some(holder) = &self.holder {
            use wasmer::js::AsJs;
            let _ = js_sys::Reflect::set(holder, &"f".into(), &f.as_jsvalue(&*_store));
        }
    }
}

/// A trampoline over the [`DeferredTarget`] `link` fills in; one target per symbol.
#[cfg(not(target_arch = "wasm32"))]
fn deferred_import(
    store: &mut Store,
    host: &FunctionEnv<Host>,
    ty: &FunctionType,
    deferred: &mut HashMap<String, DeferredTarget>,
    sym: &str,
) -> Function {
    let target = deferred.entry(sym.to_owned()).or_default().func.clone();
    let sym = sym.to_owned();
    Function::new_with_env(
        store,
        host,
        ty.clone(),
        move |mut env: FunctionEnvMut<Host>, args: &[Value]| match target.get() {
            Some(f) => f.call(&mut env, args).map(Vec::from),
            None => Err(RuntimeError::new(format!("external \"C\": `{sym}` was never defined"))),
        },
    )
}

/// The js backend's trampoline is a JS function: an exception thrown in wasm
/// (a C++ one) passes through it intact, where a host function turns it into a
/// string.
#[cfg(target_arch = "wasm32")]
fn deferred_import(
    store: &mut Store,
    _host: &FunctionEnv<Host>,
    ty: &FunctionType,
    deferred: &mut HashMap<String, DeferredTarget>,
    sym: &str,
) -> Function {
    use wasmer::js::AsJs;
    let target = deferred.entry(sym.to_owned()).or_default();
    let holder = target.holder.get_or_insert_with(js_sys::Object::new).clone();
    let _ = js_sys::Reflect::set(
        &holder,
        &"missing".into(),
        &format!("external \"C\": `{sym}` was never defined").into(),
    );
    let forward = js_sys::Function::new_with_args(
        "h",
        "return function () { if (!h.f) throw new Error(h.missing); return h.f.apply(null, arguments); };",
    )
    .call1(&wasm_bindgen::JsValue::NULL, &holder)
    .expect("a JS function");
    Function::from_jsvalue(store, ty, &forward).expect("a JS function")
}

// ── the ModelicaUtilities a library links against ────────────────────────────

/// `vsnprintf(buf, 2048, fmt, va)` in the guest, as C's `SIZE_LOG_BUFFER` does.
/// Without a `vsnprintf` to call, the format string itself is the best available.
fn format_va(env: &mut FunctionEnvMut<Host>, fmt: i32, va: i32) -> std::result::Result<String, RuntimeError> {
    const LOG_BUFFER: u32 = 2048;
    let (vsnprintf, malloc) = (env.data().vsnprintf.clone(), env.data().malloc.clone());
    let (Some(vsnprintf), Some(malloc)) = (vsnprintf, malloc) else {
        return Ok(read_cstr(&*env, fmt));
    };
    let buf = malloc.call(&mut *env, LOG_BUFFER)?;
    if buf == 0 {
        return Ok(read_cstr(&*env, fmt));
    }
    vsnprintf.call(&mut *env, buf, LOG_BUFFER, fmt as u32, va as u32)?;
    let msg = read_cstr(&*env, buf as i32);
    env.data_mut().temps.push(buf);
    Ok(msg)
}

fn read_cstr(env: &FunctionEnvMut<Host>, ptr: i32) -> String {
    let Some(mem) = env.data().memory.clone() else {
        return String::new();
    };
    crate::sim_runtime::read_cstr(&mem, &env.as_store_ref(), ptr as u32)
}

/// The `env` functions a library compiled against `ModelicaUtilities.h` expects,
/// and the `rt_ext_*` one carrying `external_c_callbacks.c` calls instead. A
/// `ModelicaError` ends the call, its message kept for the caller since the trap
/// cannot carry it.
fn modelica_utilities_imports(store: &mut Store, host: &FunctionEnv<Host>) -> HashMap<String, Function> {
    let mut m: HashMap<String, Function> = HashMap::new();

    let error = Function::new_typed_with_env(store, host, |mut env: FunctionEnvMut<Host>, ptr: i32| {
        let msg = read_cstr(&env, ptr);
        env.data_mut().error = Some(msg.clone());
        Err::<(), _>(RuntimeError::new(msg))
    });
    let warning = Function::new_typed_with_env(store, host, |env: FunctionEnvMut<Host>, ptr: i32| {
        openmodelica_error::ErrorExt::runtime_warning(&read_cstr(&env, ptr));
    });
    let message = Function::new_typed_with_env(store, host, |env: FunctionEnvMut<Host>, ptr: i32| {
        openmodelica_error::ErrorExt::runtime_message(&read_cstr(&env, ptr));
    });
    // The varargs forms: `%s` and friends are interpolated by the guest's own
    // `vsnprintf`, where the `va_list` it is given points.
    let error_fmt = Function::new_typed_with_env(
        store,
        host,
        |mut env: FunctionEnvMut<Host>, fmt: i32, va: i32| -> std::result::Result<(), RuntimeError> {
            let msg = format_va(&mut env, fmt, va)?;
            env.data_mut().error = Some(msg.clone());
            Err(RuntimeError::new(msg))
        },
    );
    let warning_fmt = Function::new_typed_with_env(
        store,
        host,
        |mut env: FunctionEnvMut<Host>, fmt: i32, va: i32| -> std::result::Result<(), RuntimeError> {
            openmodelica_error::ErrorExt::runtime_warning(&format_va(&mut env, fmt, va)?);
            Ok(())
        },
    );
    let message_fmt = Function::new_typed_with_env(
        store,
        host,
        |mut env: FunctionEnvMut<Host>, fmt: i32, va: i32| -> std::result::Result<(), RuntimeError> {
            openmodelica_error::ErrorExt::runtime_message(&format_va(&mut env, fmt, va)?);
            Ok(())
        },
    );
    // `ModelicaAllocateString`'s buffer lives in the shared memory, so the caller
    // can read it; it is freed once the call's results are out.
    let allocate = Function::new_typed_with_env(
        store,
        host,
        |mut env: FunctionEnvMut<Host>, len: i32| -> std::result::Result<i32, RuntimeError> {
            let malloc = env
                .data()
                .malloc
                .clone()
                .ok_or_else(|| RuntimeError::new("ModelicaAllocateString before the libraries are up"))?;
            let n = len.max(0) as u32 + 1;
            let off = malloc.call(&mut env, n)?;
            if let Some(mem) = env.data().memory.clone() {
                mem.view(&env)
                    .write(off as u64, &vec![0u8; n as usize])
                    .map_err(|e| RuntimeError::new(format!("{e}")))?;
            }
            env.data_mut().temps.push(off);
            Ok(off as i32)
        },
    );
    let duplicate = Function::new_typed_with_env(
        store,
        host,
        |mut env: FunctionEnvMut<Host>, s: i32| -> std::result::Result<i32, RuntimeError> {
            let malloc = env
                .data()
                .malloc
                .clone()
                .ok_or_else(|| RuntimeError::new("ModelicaDuplicateString before the libraries are up"))?;
            let mem = env
                .data()
                .memory
                .clone()
                .ok_or_else(|| RuntimeError::new("ModelicaDuplicateString before the libraries are up"))?;
            let bytes = crate::sim_runtime::read_cstr_bytes(&mem.view(&env), s as u64);
            let off = malloc.call(&mut env, bytes.len() as u32 + 1)?;
            mem.view(&env)
                .write(off as u64, &[bytes, vec![0]].concat())
                .map_err(|e| RuntimeError::new(format!("{e}")))?;
            env.data_mut().temps.push(off);
            Ok(off as i32)
        },
    );
    // ModelicaRandom's automatic global seed is the only caller: `getTime` leaves
    // its seven int* outputs alone and `getpid` is a constant.
    let get_time = Function::new_typed(store, |_: i32, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32| {});
    let getpid = Function::new_typed(store, || -> i32 { 1 });

    m.insert("ModelicaError".into(), error.clone());
    m.insert("ModelicaFormatError".into(), error_fmt.clone());
    m.insert("ModelicaVFormatError".into(), error_fmt);
    m.insert("ModelicaWarning".into(), warning.clone());
    m.insert("ModelicaFormatWarning".into(), warning_fmt.clone());
    m.insert("ModelicaVFormatWarning".into(), warning_fmt);
    m.insert("ModelicaMessage".into(), message.clone());
    m.insert("ModelicaFormatMessage".into(), message_fmt.clone());
    m.insert("ModelicaVFormatMessage".into(), message_fmt);
    m.insert("rt_ext_error".into(), error);
    m.insert("rt_ext_warning".into(), warning);
    m.insert("rt_ext_message".into(), message);
    m.insert("ModelicaAllocateString".into(), allocate.clone());
    m.insert("ModelicaAllocateStringWithErrorReturn".into(), allocate);
    m.insert("ModelicaDuplicateString".into(), duplicate.clone());
    m.insert("ModelicaDuplicateStringWithErrorReturn".into(), duplicate);
    m.insert("ModelicaInternal_getTime".into(), get_time);
    m.insert("ModelicaInternal_getpid".into(), getpid.clone());
    // wasi-libc leaves getpid to its emulation library, which the bundles' libc
    // does not carry; expat seeds its hash salt with it.
    m.insert("getpid".into(), getpid);
    m
}
