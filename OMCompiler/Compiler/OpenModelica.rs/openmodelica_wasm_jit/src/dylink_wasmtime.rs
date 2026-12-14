//! Loading shared-everything wasm libraries into a running simulation (wasmtime).
//!
//! The libraries share the runtime's memory and `__indirect_function_table`, so an
//! `external "C"` function takes pointers straight from the model. Placing one
//! means giving it a slice of the runtime heap (`env.__memory_base`), a run of
//! table slots (`env.__table_base`) and a stack; its own start function then
//! initialises its data relative to that base.

use std::collections::HashMap;

use wasmtime::{Caller, Extern, Func, FuncType, Global, GlobalType, Memory, Mutability, Ref, Table, Val, ValType};

use crate::dylink::{self, Dylink, SIDE_STACK_SIZE};
use crate::host::HostState;

type Result<T> = std::result::Result<T, String>;

pub struct Library {
    pub name: String,
    pub bytes: Vec<u8>,
    /// Worth an on-disk AOT artifact: a built-in library or one a `Library`
    /// annotation named, so every run loads the same bytes. One compiled from a
    /// model's own `Include` sources is not — caching it would leave a file per
    /// model behind, and only that process ever reloads it.
    pub fixed: bool,
}

impl Library {
    pub fn model(name: &str, bytes: Vec<u8>) -> Self {
        Library {
            name: name.to_string(),
            bytes,
            fixed: false,
        }
    }
}

pub struct Loaded {
    /// First library to define a symbol wins.
    funcs: HashMap<String, Func>,
    /// Data symbols as absolute addresses in the shared memory.
    data: HashMap<String, u32>,
    func_slots: HashMap<String, u32>,
    table: Table,
    /// The libraries' shared shadow stack: after a `ModelicaError` unwound their
    /// frames the epilogues that would have handed it back never ran, so the
    /// model's recovery path restores what it saved (`rt_ext_stack_restore`).
    stack_pointer: Option<Global>,
    /// Tags such as `__cpp_exception`, one per name for every library to share.
    tags: HashMap<String, wasmtime::Tag>,
}

impl Loaded {
    pub fn func(&self, name: &str) -> Option<&Func> {
        self.funcs.get(name)
    }

    /// The address of a data symbol.
    pub fn data(&self, name: &str) -> Option<u32> {
        self.data.get(name).copied()
    }
}

/// `rt_alloc` guarantees only 8-byte alignment, so over-allocate and round up.
fn alloc_aligned(
    store: &mut wasmtime::Store<HostState>,
    rt_alloc: &wasmtime::TypedFunc<u32, u32>,
    size: u32,
    align: u32,
) -> Result<u32> {
    if size == 0 {
        // A distinct base even so: a zero-size library must not alias another.
        return rt_alloc.call(&mut *store, 8).map_err(|e| format!("rt_alloc: {e}"));
    }
    let raw = rt_alloc
        .call(&mut *store, size + align)
        .map_err(|e| format!("rt_alloc: {e}"))?;
    Ok(dylink::align_up(raw, align))
}

/// A non-PIC module the libraries link against: its data symbols at their
/// addresses, and its stack pointer, which the libraries share.
pub struct Main {
    pub data: HashMap<String, u32>,
    pub stack_pointer: Global,
    /// Its exception tags, which the libraries throw and catch too.
    pub tags: HashMap<String, wasmtime::Tag>,
}

/// [`load`] on top of `main`, whose functions are in `host_imports`. An import
/// from a module other than `env` is looked up there as `module#name`.
#[allow(clippy::too_many_arguments)]
pub fn load_on(
    store: &mut wasmtime::Store<HostState>,
    engine: &wasmtime::Engine,
    memory: Memory,
    table: Table,
    rt_alloc: &wasmtime::TypedFunc<u32, u32>,
    libs: &[Library],
    host_imports: &HashMap<String, Func>,
    main: Option<&Main>,
) -> Result<Loaded> {
    let mut loaded = Loaded {
        funcs: HashMap::new(),
        data: HashMap::new(),
        func_slots: HashMap::new(),
        table,
        stack_pointer: None,
        tags: HashMap::new(),
    };
    if libs.is_empty() {
        return Ok(loaded);
    }
    // A library imports the memory rather than exporting one, so the WASI shim
    // cannot find it through the caller.
    store.data_mut().memory = Some(memory);

    let stack_pointer = match main {
        Some(main) => {
            loaded.data.extend(main.data.iter().map(|(k, v)| (k.clone(), *v)));
            loaded
                .tags
                .extend(main.tags.iter().map(|(k, v)| (k.clone(), v.clone())));
            main.stack_pointer
        }
        None => {
            // `libc.so` asks for the stack bounds by name (weak `GOT.mem` imports a
            // main module would define), so they are seeded as data symbols.
            let stack = alloc_aligned(store, rt_alloc, SIDE_STACK_SIZE, 16)?;
            let stack_pointer = Global::new(
                &mut *store,
                GlobalType::new(ValType::I32, Mutability::Var),
                Val::I32((stack + SIDE_STACK_SIZE) as i32),
            )
            .map_err(|e| format!("dylink: cannot create __stack_pointer: {e}"))?;
            loaded.data.insert("__stack_low".to_string(), stack);
            loaded.data.insert("__stack_high".to_string(), stack + SIDE_STACK_SIZE);
            // An empty initial dlmalloc segment: every allocation then comes from
            // `sbrk`, i.e. freshly grown pages, so libc cannot hand out `rt_alloc`'s
            // bytes.
            loaded.data.insert("__heap_base".to_string(), stack + SIDE_STACK_SIZE);
            loaded.data.insert("__heap_end".to_string(), stack + SIDE_STACK_SIZE);
            stack_pointer
        }
    };
    loaded.stack_pointer = Some(stack_pointer);

    // A GOT entry may name a symbol only a later library defines, so these are
    // mutable and patched once everything is placed.
    let mut got_mem: HashMap<String, Global> = HashMap::new();
    let mut got_func: HashMap<String, Global> = HashMap::new();

    // libc's file I/O goes through the same VFS omc uses.
    let mut wasi = wasmtime::Linker::new(engine);
    crate::wasi_shim::add_to_linker(&mut wasi).map_err(|e| format!("dylink: {e}"))?;

    // Every library's exports before any is placed: a PIC library reaches even its
    // own exported symbols through `env`, so they can be interposed, and one may
    // call what a later one defines. Such an import gets a trampoline, bound below.
    let mut modules = Vec::with_capacity(libs.len());
    let mut defined: std::collections::HashSet<String> = std::collections::HashSet::new();
    for lib in libs {
        let module = crate::sim_runtime::library_module(engine, &lib.name, &lib.bytes, lib.fixed)
            .map_err(|e| format!("external \"C\" library `{}` is not valid wasm: {e}", lib.name))?;
        defined.extend(
            module
                .exports()
                .filter(|e| e.ty().func().is_some())
                .map(|e| e.name().to_string()),
        );
        modules.push(module);
    }
    let mut deferred: HashMap<String, DeferredTarget> = HashMap::new();
    let host_first = HashMap::from([("strtod", host_strtod(store))]);

    let mut weak: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (lib, module) in libs.iter().zip(&modules) {
        let dl = dylink::parse(&lib.bytes).ok_or_else(|| {
            format!(
                "external \"C\" library `{}` is not a shared library (no dylink.0 section) \
                 — build it with `clang -fPIC -shared`, not `-c`",
                lib.name
            )
        })?;
        weak.extend(dl.weak_imports.iter().cloned());
        place(
            store,
            module,
            &lib.name,
            &dl,
            memory,
            table,
            rt_alloc,
            &stack_pointer,
            &wasi,
            &host_first,
            host_imports,
            &defined,
            &mut deferred,
            &mut got_mem,
            &mut got_func,
            &mut loaded,
        )?;
        if lib.name == "libc.so" {
            store.data_mut().vsnprintf = loaded.funcs.get("vsnprintf").and_then(|f| f.typed(&*store).ok());
            store.data_mut().strtod = loaded.funcs.get("strtod").and_then(|f| f.typed(&*store).ok());
        }
    }
    for (sym, target) in &deferred {
        if let Some(f) = loaded.funcs.get(sym) {
            let _ = target.set(*f);
        }
    }

    for (sym, g) in &got_mem {
        let addr = match loaded.data.get(sym).copied() {
            Some(a) => a,
            None if weak.contains(sym) => 0,
            None => {
                return Err(format!(
                    "external \"C\" library references undefined data symbol `{sym}`"
                ));
            }
        };
        g.set(&mut *store, Val::I32(addr as i32))
            .map_err(|e| format!("dylink: cannot set GOT.mem.{sym}: {e}"))?;
    }
    for (sym, g) in &got_func {
        let idx = match func_slot(store, &mut loaded, host_imports, sym) {
            Ok(i) => i,
            Err(_) if weak.contains(sym) => 0,
            Err(e) => return Err(e),
        };
        g.set(&mut *store, Val::I32(idx as i32))
            .map_err(|e| format!("dylink: cannot set GOT.func.{sym}: {e}"))?;
    }

    // Data relocations read the GOT, so they wait for its final values.
    for lib in libs {
        if let Some(f) = loaded.funcs.get(&reloc_key(&lib.name)).cloned() {
            f.call(&mut *store, &[], &mut [])
                .map_err(|e| format!("external \"C\" library `{}` failed to relocate: {e}", lib.name))?;
        }
    }

    // Last, so a constructor may call into any library.
    for lib in libs {
        if let Some(init) = loaded.funcs.get(&init_key(&lib.name)).cloned() {
            init.call(&mut *store, &[], &mut [])
                .map_err(|e| format!("external \"C\" library `{}` failed to initialise: {e}", lib.name))?;
        }
    }
    set_guest_cwd(store, rt_alloc, memory, &loaded)?;
    unbuffer_stdout(store, &loaded)?;
    Ok(loaded)
}

/// Give libc the process's own working directory: `__wasilibc_find_relpath`
/// resolves every path a library opens against `__wasilibc_cwd`, which is `"/"` out
/// of the box. A later `chdir` frees only a buffer libc allocated itself.
fn set_guest_cwd(
    store: &mut wasmtime::Store<HostState>,
    rt_alloc: &wasmtime::TypedFunc<u32, u32>,
    memory: Memory,
    loaded: &Loaded,
) -> Result<()> {
    let (Some(&slot), Ok(cwd)) = (loaded.data.get("__wasilibc_cwd"), openmodelica_wasi::fs::guest_cwd()) else {
        return Ok(());
    };
    let bytes = cwd.as_bytes();
    let p = rt_alloc
        .call(&mut *store, bytes.len() as u32 + 1)
        .map_err(|e| format!("rt_alloc: {e}"))?;
    let data = memory.data_mut(&mut *store);
    let too_small = "dylink: the shared memory is too small for the working directory";
    let dst = data
        .get_mut(p as usize..p as usize + bytes.len() + 1)
        .ok_or(too_small)?;
    dst[..bytes.len()].copy_from_slice(bytes);
    dst[bytes.len()] = 0;
    let ptr = data.get_mut(slot as usize..slot as usize + 4).ok_or(too_small)?;
    ptr.copy_from_slice(&p.to_le_bytes());
    Ok(())
}

/// Nothing flushes libc's buffer — the module is torn down, not exited — so a
/// library's `printf` would come out interleaved, or not at all.
fn unbuffer_stdout(store: &mut wasmtime::Store<HostState>, loaded: &Loaded) -> Result<()> {
    const IONBF: i32 = 2;
    let (Some(setvbuf), Some(&stdout)) = (loaded.funcs.get("setvbuf").cloned(), loaded.data.get("stdout")) else {
        return Ok(());
    };
    // `stdout` is a `FILE **`, so the stream is one load away.
    let handle = store
        .data()
        .memory
        .and_then(|m| {
            let d = m.data(&*store);
            d.get(stdout as usize..stdout as usize + 4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        })
        .unwrap_or(0);
    if handle == 0 {
        return Ok(());
    }
    let mut ret = [Val::I32(0)];
    setvbuf
        .call(
            &mut *store,
            &[Val::I32(handle as i32), Val::I32(0), Val::I32(IONBF), Val::I32(0)],
            &mut ret,
        )
        .map_err(|e| format!("dylink: cannot make the external library's stdout unbuffered: {e}"))?;
    Ok(())
}

fn init_key(lib: &str) -> String {
    format!("\0init\0{lib}")
}

fn reloc_key(lib: &str) -> String {
    format!("\0reloc\0{lib}")
}

/// The table index of `sym`, appending it the first time it is taken by address.
fn func_slot(
    store: &mut wasmtime::Store<HostState>,
    loaded: &mut Loaded,
    host_imports: &HashMap<String, Func>,
    sym: &str,
) -> Result<u32> {
    if let Some(idx) = loaded.func_slots.get(sym) {
        return Ok(*idx);
    }
    let f = loaded
        .funcs
        .get(sym)
        .or_else(|| host_imports.get(sym))
        .cloned()
        .ok_or_else(|| format!("external \"C\" library takes the address of undefined function `{sym}`"))?;
    let idx = loaded
        .table
        .grow(&mut *store, 1, Ref::Func(Some(f)))
        .map_err(|e| format!("dylink: cannot grow the indirect function table: {e}"))? as u32;
    loaded.func_slots.insert(sym.to_string(), idx);
    Ok(idx)
}

/// Give one library its addresses, bind its imports and instantiate it.
#[allow(clippy::too_many_arguments)]
fn place(
    store: &mut wasmtime::Store<HostState>,
    module: &wasmtime::Module,
    lib_name: &str,
    dl: &Dylink,
    memory: Memory,
    table: Table,
    rt_alloc: &wasmtime::TypedFunc<u32, u32>,
    stack_pointer: &Global,
    wasi: &wasmtime::Linker<HostState>,
    host_first: &HashMap<&str, Func>,
    host_imports: &HashMap<String, Func>,
    defined: &std::collections::HashSet<String>,
    deferred: &mut HashMap<String, DeferredTarget>,
    got_mem: &mut HashMap<String, Global>,
    got_func: &mut HashMap<String, Global>,
    loaded: &mut Loaded,
) -> Result<()> {
    let memory_base = alloc_aligned(store, rt_alloc, dl.mem.mem_size, dl.mem.mem_align())?;
    let table_base = if dl.mem.table_size == 0 {
        table.size(&*store)
    } else {
        table
            .grow(&mut *store, dl.mem.table_size as u64, Ref::Func(None))
            .map_err(|e| format!("dylink: cannot grow the indirect function table for `{lib_name}`: {e}"))?
    } as u32;

    let mut imports: Vec<Extern> = Vec::new();
    for imp in module.imports() {
        let ext = match (imp.module(), imp.name()) {
            ("env", "memory") => Extern::Memory(memory),
            ("env", "__indirect_function_table") => Extern::Table(table),
            ("env", "__stack_pointer") => Extern::Global(*stack_pointer),
            ("env", "__memory_base") => Extern::Global(const_i32(store, memory_base)?),
            ("env", "__table_base") => Extern::Global(const_i32(store, table_base)?),
            // The 64-bit variant's spelling; same value.
            ("env", "__table_base32") => Extern::Global(const_i32(store, table_base)?),
            ("GOT.mem", sym) => Extern::Global(got_entry(store, got_mem, sym)?),
            ("GOT.func", sym) => Extern::Global(got_entry(store, got_func, sym)?),
            ("env", sym) if imp.ty().tag().is_some() => {
                let tag = match loaded.tags.get(sym) {
                    Some(t) => t.clone(),
                    None => {
                        let t = wasmtime::Tag::new(&mut *store, imp.ty().tag().unwrap())
                            .map_err(|e| format!("dylink: cannot create the tag env.{sym}: {e}"))?;
                        loaded.tags.insert(sym.to_string(), t.clone());
                        t
                    }
                };
                Extern::Tag(tag)
            }
            ("env", sym) => {
                // A placed library's export, else a host import, else deferred.
                let ty = imp.ty().func().cloned().ok_or_else(|| {
                    format!("external \"C\" library `{lib_name}` imports env.{sym}, which is not a function")
                })?;
                let found = host_first
                    .get(sym)
                    .or_else(|| loaded.funcs.get(sym))
                    .or_else(|| host_imports.get(sym));
                match found {
                    Some(f) => Extern::Func(*f),
                    None if defined.contains(sym) => Extern::Func(deferred_import(store, &ty, deferred, sym)),
                    None => Extern::Func(missing_symbol_stub(store, &ty, lib_name, sym)),
                }
            }
            ("wasi_snapshot_preview1", sym) => {
                // Real file I/O over omc's VFS.
                let ty = imp.ty().func().cloned().ok_or_else(|| {
                    format!("external \"C\" library `{lib_name}` imports a non-function from wasi_snapshot_preview1")
                })?;
                match wasi.get(&mut *store, "wasi_snapshot_preview1", sym) {
                    Ok(e) => e,
                    Err(_) => Extern::Func(missing_symbol_stub(store, &ty, lib_name, sym)),
                }
            }
            (module, name) => match host_imports.get(&format!("{module}#{name}")) {
                Some(f) => Extern::Func(*f),
                None => {
                    return Err(format!(
                        "external \"C\" library `{lib_name}` imports {module}.{name}, which no wasm-jit host provides"
                    ));
                }
            },
        };
        imports.push(ext);
    }

    let instance = wasmtime::Instance::new(&mut *store, &module, &imports)
        .map_err(|e| format!("external \"C\" library `{lib_name}` failed to load: {e}"))?;

    // Before running anything, so a constructor can reach the rest of the library.
    let mut apply_relocs = None;
    let mut initialize = None;
    for exp in module.exports() {
        let name = exp.name().to_string();
        match instance.get_export(&mut *store, &name) {
            Some(Extern::Func(f)) => {
                match name.as_str() {
                    "__wasm_apply_data_relocs" => apply_relocs = Some(f),
                    // A reactor's `_initialize` runs `__wasm_call_ctors` itself.
                    "_initialize" => initialize = Some(f),
                    "__wasm_call_ctors" if initialize.is_none() => initialize = Some(f),
                    _ => {}
                }
                loaded.funcs.entry(name).or_insert(f);
            }
            Some(Extern::Global(g)) => {
                // A data symbol's global holds an offset within the library's data.
                if let Val::I32(off) = g.get(&mut *store) {
                    loaded.data.entry(name).or_insert(memory_base.wrapping_add(off as u32));
                }
            }
            _ => {}
        }
    }
    // Deferred to `load`: the GOT is not final until every library is placed.
    if let Some(f) = apply_relocs {
        loaded.funcs.insert(reloc_key(lib_name), f);
    }
    if let Some(f) = initialize {
        loaded.funcs.insert(init_key(lib_name), f);
    }
    Ok(())
}

/// `strtod` for the plain decimals a table file is made of. wasi-libc's computes
/// in `long double`, which is soft-float in wasm: ~0.6 us a number, seconds for
/// a large text table. Any other syntax, and a result that sets `errno`, goes to
/// libc's own.
fn host_strtod(store: &mut wasmtime::Store<HostState>) -> Func {
    Func::wrap(
        store,
        |mut caller: wasmtime::Caller<'_, HostState>, s: i32, end: i32| -> std::result::Result<f64, wasmtime::Error> {
            let memory = caller
                .data()
                .memory
                .expect("the libraries' memory is set before they load");
            if let Some((len, v)) = memory.data(&caller).get(s as u32 as usize..).and_then(parse_decimal) {
                if end != 0 {
                    memory.write(&mut caller, end as u32 as usize, &(s as u32 + len as u32).to_le_bytes())?;
                }
                return Ok(v);
            }
            match caller.data().strtod.clone() {
                Some(libc) => libc.call(&mut caller, (s, end)),
                None => Err(wasmtime::Error::msg(
                    "external \"C\" library calls strtod, but no libc.so is loaded",
                )),
            }
        },
    )
}

/// C-locale `strtod` over `[space][sign]digits[.digits][(e|E)[sign]digits]`, as
/// (bytes consumed, value); `None` for anything else, an overflow or an underflow.
fn parse_decimal(b: &[u8]) -> Option<(usize, f64)> {
    let digits = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut i = b
        .iter()
        .take_while(|&&c| matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r'))
        .count();
    let start = i;
    if matches!(b.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let int = digits(i);
    i += int;
    let mut frac = 0;
    if b.get(i) == Some(&b'.') {
        frac = digits(i + 1);
        i += 1 + frac;
    }
    // Hexadecimal, `inf` and `nan` have a syntax of their own.
    if int + frac == 0 || matches!(b.get(i), Some(b'x' | b'X')) {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let sign = matches!(b.get(i + 1), Some(b'+' | b'-')) as usize;
        let exp = digits(i + 1 + sign);
        if exp > 0 {
            i += 1 + sign + exp;
        }
    }
    let v: f64 = std::str::from_utf8(&b[start..i]).ok()?.parse().ok()?;
    let nonzero = b[start..i]
        .iter()
        .take_while(|c| !matches!(c, b'e' | b'E'))
        .any(|c| matches!(c, b'1'..=b'9'));
    if !v.is_finite() || (nonzero && v.abs() < f64::MIN_POSITIVE) {
        return None;
    }
    Some((i, v))
}

fn const_i32(store: &mut wasmtime::Store<HostState>, value: u32) -> Result<Global> {
    Global::new(
        &mut *store,
        GlobalType::new(ValType::I32, Mutability::Const),
        Val::I32(value as i32),
    )
    .map_err(|e| format!("dylink: cannot create a base global: {e}"))
}

/// The mutable global backing one GOT entry, created on first reference.
fn got_entry(store: &mut wasmtime::Store<HostState>, map: &mut HashMap<String, Global>, sym: &str) -> Result<Global> {
    if let Some(g) = map.get(sym) {
        return Ok(*g);
    }
    let g = Global::new(&mut *store, GlobalType::new(ValType::I32, Mutability::Var), Val::I32(0))
        .map_err(|e| format!("dylink: cannot create GOT entry for {sym}: {e}"))?;
    map.insert(sym.to_string(), g);
    Ok(g)
}

/// Traps naming the symbol, rather than returning a plausible zero.
fn missing_symbol_stub(store: &mut wasmtime::Store<HostState>, ty: &FuncType, lib_name: &str, sym: &str) -> Func {
    let msg = format!("external \"C\" library `{lib_name}` called `{sym}`, which is not available in wasm");
    Func::new(&mut *store, ty.clone(), move |_: Caller<'_, HostState>, _, _| {
        Err(wasmtime::Error::msg(msg.clone()))
    })
}

/// Where a deferred `env` import ends up, once every library is instantiated.
type DeferredTarget = std::sync::Arc<std::sync::OnceLock<Func>>;

/// A trampoline over the [`DeferredTarget`] `load` fills in; one target per symbol.
fn deferred_import(
    store: &mut wasmtime::Store<HostState>,
    ty: &FuncType,
    deferred: &mut HashMap<String, DeferredTarget>,
    sym: &str,
) -> Func {
    let target = deferred.entry(sym.to_string()).or_default().clone();
    let sym = sym.to_string();
    Func::new(
        &mut *store,
        ty.clone(),
        move |mut caller: Caller<'_, HostState>, args, rets| match target.get() {
            Some(f) => f.call(&mut caller, args, rets),
            None => Err(wasmtime::Error::msg(format!(
                "external \"C\": `{sym}` was never defined"
            ))),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compile `src` the way a user (and the testsuite's `setup_command`) does.
    fn build_library(name: &str, src: &str) -> Option<Vec<u8>> {
        let sysroot = option_env!("OMC_WASI_PIC_SYSROOT")?;
        let dir = std::env::temp_dir().join(format!("om-dylink-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let c = dir.join(format!("{name}.c"));
        let wasm = dir.join(format!("{name}.wasm"));
        std::fs::write(&c, src).ok()?;
        let status = std::process::Command::new("clang")
            .args(["--target=wasm32-wasip1", "-fPIC", "-shared", "-nodefaultlibs", "-O1"])
            .arg(format!("--sysroot={sysroot}"))
            .args(["-Wl,--export-all", "-Wl,--allow-undefined"])
            .arg("-o")
            .arg(&wasm)
            .arg(&c)
            .status()
            .ok()?;
        status.success().then(|| std::fs::read(&wasm).ok())?
    }

    /// `libc.so` under the library: a library's `_initialize` calls its
    /// `__wasi_init_tp`, so it is never absent.
    fn with_libc(name: &str, bytes: Vec<u8>) -> Option<[Library; 2]> {
        if crate::LIBC_PIC().is_empty() {
            eprintln!("no PIC libc; skipping");
            return None;
        }
        Some([
            Library {
                name: "libc.so".into(),
                bytes: crate::LIBC_PIC().to_vec(),
                fixed: true,
            },
            Library::model(name, bytes),
        ])
    }

    /// What a runtime gives the libraries: its memory, its table and its
    /// allocator, here a bump allocator.
    fn runtime() -> (
        wasmtime::Store<HostState>,
        wasmtime::Engine,
        Memory,
        Table,
        wasmtime::TypedFunc<u32, u32>,
    ) {
        let engine = wasmtime::Engine::default();
        let mut store = wasmtime::Store::new(
            &engine,
            HostState::new(openmodelica_wasi::wasi::WasiCtx::new("/", Vec::new())),
        );
        let memory = Memory::new(&mut store, wasmtime::MemoryType::new(64, None)).unwrap();
        let table = Table::new(
            &mut store,
            wasmtime::TableType::new(wasmtime::RefType::FUNCREF, 1, None),
            wasmtime::Ref::Func(None),
        )
        .unwrap();
        let next = std::sync::atomic::AtomicU32::new(1 << 16);
        let alloc = Func::wrap(&mut store, move |size: u32| -> u32 {
            next.fetch_add(size.next_multiple_of(16), std::sync::atomic::Ordering::Relaxed)
        })
        .typed::<u32, u32>(&store)
        .unwrap();
        (store, engine, memory, table, alloc)
    }

    fn load(
        store: &mut wasmtime::Store<HostState>,
        engine: &wasmtime::Engine,
        memory: Memory,
        table: Table,
        alloc: &wasmtime::TypedFunc<u32, u32>,
        libs: &[Library],
    ) -> Result<Loaded> {
        load_on(store, engine, memory, table, alloc, libs, &HashMap::new(), None)
    }

    /// Placement, data-segment init against `__memory_base`, and the call.
    #[test]
    fn loads_a_library_and_calls_it() {
        let Some(bytes) = build_library("scalar", "double triple(double x) { return 3*x; }") else {
            eprintln!("no wasi sysroot; skipping");
            return;
        };
        let (mut store, engine, memory, table, alloc) = runtime();

        let Some(libs) = with_libc("scalar.wasm", bytes) else {
            return;
        };
        let loaded = load(&mut store, &engine, memory, table, &alloc, &libs).unwrap();
        let f = loaded.func("triple").expect("the library exports `triple`").clone();
        let f = f.typed::<f64, f64>(&store).unwrap();
        assert_eq!(f.call(&mut store, 5.0).unwrap(), 15.0);
    }

    /// Static data is reachable, and inside the region the loader allocated.
    #[test]
    fn static_data_is_relocated_into_the_shared_memory() {
        let Some(bytes) = build_library(
            "data",
            "static const double table[3] = {1.5, 2.5, 3.5};\n\
             double pick(int i) { return table[i]; }\n\
             const double *addr(void) { return table; }",
        ) else {
            eprintln!("no wasi sysroot; skipping");
            return;
        };
        let (mut store, engine, memory, table, alloc) = runtime();

        let Some(libs) = with_libc("data.wasm", bytes) else {
            return;
        };
        let loaded = load(&mut store, &engine, memory, table, &alloc, &libs).unwrap();
        let pick = loaded.func("pick").unwrap().clone().typed::<i32, f64>(&store).unwrap();
        assert_eq!(pick.call(&mut store, 1).unwrap(), 2.5);

        // It really is in the simulation's memory, so the host can read it.
        let addr = loaded.func("addr").unwrap().clone().typed::<(), i32>(&store).unwrap();
        let at = addr.call(&mut store, ()).unwrap() as usize;
        let raw = &memory.data(&store)[at..at + 8];
        assert_eq!(f64::from_le_bytes(raw.try_into().unwrap()), 1.5);
    }

    /// A library calling libc is served by the `libc.so` beneath it.
    #[test]
    fn a_library_can_use_libc() {
        let Some(bytes) = build_library(
            "uselibc",
            "#include <string.h>\n#include <stdlib.h>\n\
             int len_of_copy(const char *s) { char *d = strdup(s); int n = strlen(d); free(d); return n; }",
        ) else {
            eprintln!("no wasi sysroot; skipping");
            return;
        };
        let (mut store, engine, memory, table, alloc) = runtime();

        let Some(libs) = with_libc("uselibc.wasm", bytes) else {
            return;
        };
        let loaded = load(&mut store, &engine, memory, table, &alloc, &libs).unwrap();

        // A NUL-terminated string in the shared memory, as `Str` marshalling does.
        let cell = alloc.call(&mut store, 6).unwrap();
        memory.data_mut(&mut store)[cell as usize..cell as usize + 6].copy_from_slice(b"hello\0");
        let f = loaded
            .func("len_of_copy")
            .unwrap()
            .clone()
            .typed::<i32, i32>(&store)
            .unwrap();
        assert_eq!(f.call(&mut store, cell as i32).unwrap(), 5);
    }

    #[test]
    fn plain_decimals_parse_like_strtod() {
        assert_eq!(super::parse_decimal(b" 233.5521974 1"), Some((12, 233.5521974)));
        assert_eq!(super::parse_decimal(b"-1.5e-3x"), Some((7, -1.5e-3)));
        assert_eq!(super::parse_decimal(b"+.5"), Some((3, 0.5)));
        assert_eq!(super::parse_decimal(b"7.e"), Some((2, 7.0)));
        assert_eq!(super::parse_decimal(b"1e+"), Some((1, 1.0)));
        assert_eq!(super::parse_decimal(b"0e999"), Some((5, 0.0)));
        for libc_only in [
            &b"0x1p3"[..],
            b"inf",
            b"nan",
            b".",
            b"-",
            b"1e999",
            b"1e-999",
            b"4e-320",
            b"",
        ] {
            assert_eq!(
                super::parse_decimal(libc_only),
                None,
                "{:?}",
                std::str::from_utf8(libc_only)
            );
        }
    }

    /// The mistake to expect, reported as such rather than as unresolved imports.
    #[test]
    fn an_object_file_is_rejected_with_a_useful_message() {
        let Some(sysroot) = option_env!("OMC_WASI_PIC_SYSROOT") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("om-dylink-test-{}-obj", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = dir.join("obj.c");
        let o = dir.join("obj.o");
        std::fs::write(&c, "double twice(double x) { return 2*x; }").unwrap();
        let ok = std::process::Command::new("clang")
            .args(["--target=wasm32-wasip1", "-fPIC", "-c"])
            .arg(format!("--sysroot={sysroot}"))
            .arg("-o")
            .arg(&o)
            .arg(&c)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let (mut store, engine, memory, table, alloc) = runtime();
        let libs = [Library::model("obj.o", std::fs::read(&o).unwrap())];
        let err = match load(&mut store, &engine, memory, table, &alloc, &libs) {
            Err(e) => e,
            Ok(_) => panic!("an object file was accepted as a library"),
        };
        assert!(err.contains("not a shared library"), "{err}");
    }
}
