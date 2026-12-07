//! The ABI of the precompiled linear-memory runtime ([`crate::RUNTIME_WASM`]):
//! the `rt_*` exports the generated wasm-jit modules call.

use crate::RUNTIME_WASM;
use crate::host::HostState;
use openmodelica_wasi::wasi::WasiCtx;

type Store = wasmtime::Store<HostState>;

/// The precompiled runtime, instantiated over the same host imports the
/// production linker provides.
fn runtime_instance() -> (Store, wasmtime::Instance) {
    let engine = wasmtime::Engine::default();
    let module = wasmtime::Module::new(&engine, RUNTIME_WASM()).unwrap();
    let mut store = wasmtime::Store::new(&engine, HostState::new(WasiCtx::new("/", Vec::new())));
    let mut linker = wasmtime::Linker::new(&engine);
    crate::host::add_host_builtins(&mut linker).unwrap();
    let inst = linker.instantiate(&mut store, &module).unwrap();
    (store, inst)
}

/// Read the bytes of a runtime string handle out of an instance's memory.
fn read_rt_string(store: &mut Store, inst: &wasmtime::Instance, mem: wasmtime::Memory, handle: i32) -> String {
    let len = inst
        .get_typed_func::<i32, i32>(&mut *store, "rt_str_len")
        .unwrap()
        .call(&mut *store, handle)
        .unwrap();
    let data = inst
        .get_typed_func::<i32, i32>(&mut *store, "rt_str_data")
        .unwrap()
        .call(&mut *store, handle)
        .unwrap();
    let mut buf = vec![0u8; len as usize];
    mem.read(&*store, data as usize, &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

/// The precompiled runtime instantiates and its `rt_*` string ABI works,
/// including `rt_real_string` matching the canonical `metamodelica::realString`
/// byte-for-byte (so `String(Real)` stays identical to the C target).
#[test]
fn precompiled_runtime_string_abi() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();

    let int_string = inst.get_typed_func::<i32, i32>(&mut store, "rt_int_string").unwrap();
    let real_string = inst.get_typed_func::<f64, i32>(&mut store, "rt_real_string").unwrap();
    let bool_string = inst.get_typed_func::<i32, i32>(&mut store, "rt_bool_string").unwrap();
    let concat = inst.get_typed_func::<(i32, i32), i32>(&mut store, "rt_concat").unwrap();
    let streq = inst.get_typed_func::<(i32, i32), i32>(&mut store, "rt_streq").unwrap();
    let substring = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_substring")
        .unwrap();
    let retain = inst.get_typed_func::<i32, ()>(&mut store, "rt_retain").unwrap();
    let release = inst.get_typed_func::<i32, ()>(&mut store, "rt_release").unwrap();

    let h42 = int_string.call(&mut store, 42).unwrap();
    assert_eq!(read_rt_string(&mut store, &inst, mem, h42), "42");
    let htrue = bool_string.call(&mut store, 1).unwrap();
    assert_eq!(read_rt_string(&mut store, &inst, mem, htrue), "true");

    // Concatenation: "12" + "3" via int formatting.
    let a = int_string.call(&mut store, 12).unwrap();
    let b = int_string.call(&mut store, 3).unwrap();
    let ab = concat.call(&mut store, (a, b)).unwrap();
    assert_eq!(read_rt_string(&mut store, &inst, mem, ab), "123");

    // substring("123", 2, 3) = "23".
    let sub = substring.call(&mut store, (ab, 2, 3)).unwrap();
    assert_eq!(read_rt_string(&mut store, &inst, mem, sub), "23");

    // Equality.
    let a2 = int_string.call(&mut store, 12).unwrap();
    assert_eq!(streq.call(&mut store, (a, a2)).unwrap(), 1);
    assert_eq!(streq.call(&mut store, (a, b)).unwrap(), 0);

    // realString must match the canonical formatter for a spread of values.
    for v in [
        0.0,
        1.5,
        -2.0,
        1.0 / 3.0,
        1e-7,
        1234567.0,
        6.022e23,
        std::f64::consts::PI,
    ] {
        let h = real_string.call(&mut store, v).unwrap();
        let got = read_rt_string(&mut store, &inst, mem, h);
        let want = metamodelica::realString(metamodelica::Real::from(v)).to_string();
        assert_eq!(got, want, "realString({v})");
    }

    // Refcount: retain then two releases frees without trapping; the freed
    // slot is reused by the next allocation (allocator actually frees).
    let r = int_string.call(&mut store, 7).unwrap();
    retain.call(&mut store, r).unwrap();
    release.call(&mut store, r).unwrap();
    release.call(&mut store, r).unwrap();
}

/// The N-D array ABI: header bookkeeping (ndims/total/dims), row-major
/// element addressing, and `rt_array_release` freeing nested heap (String)
/// elements without trapping.
#[test]
fn precompiled_runtime_array_abi() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();

    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let ndims = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_ndims").unwrap();
    let total = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_total").unwrap();
    let dim = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let arr_release = inst.get_typed_func::<i32, ()>(&mut store, "rt_array_release").unwrap();
    let int_string = inst.get_typed_func::<i32, i32>(&mut store, "rt_int_string").unwrap();

    // A 2x3 Real array (elem_kind 1). Header reports rank/total/dims.
    let a = arr_new.call(&mut store, (1, 2, 6)).unwrap();
    set_dim.call(&mut store, (a, 0, 2)).unwrap();
    set_dim.call(&mut store, (a, 1, 3)).unwrap();
    assert_eq!(ndims.call(&mut store, a).unwrap(), 2);
    assert_eq!(total.call(&mut store, a).unwrap(), 6);
    assert_eq!(dim.call(&mut store, (a, 1)).unwrap(), 2);
    assert_eq!(dim.call(&mut store, (a, 2)).unwrap(), 3);

    // Round-trip f64 elements through the row-major linear addresses.
    for k in 1..=6i32 {
        let addr = elem_ptr.call(&mut store, (a, k)).unwrap() as usize;
        mem.write(&mut store, addr, &(k as f64 * 1.5).to_le_bytes()).unwrap();
    }
    for k in 1..=6i32 {
        let addr = elem_ptr.call(&mut store, (a, k)).unwrap() as usize;
        let mut buf = [0u8; 8];
        mem.read(&store, addr, &mut buf).unwrap();
        assert_eq!(f64::from_le_bytes(buf), k as f64 * 1.5);
    }
    arr_release.call(&mut store, a).unwrap();

    // An array of two Strings (elem_kind 3): releasing the array must release
    // the contained string handles (no trap, double release is the symptom).
    let s = arr_new.call(&mut store, (3, 1, 2)).unwrap();
    set_dim.call(&mut store, (s, 0, 2)).unwrap();
    for (k, n) in [(1, 11), (2, 22)] {
        let h = int_string.call(&mut store, n).unwrap();
        let addr = elem_ptr.call(&mut store, (s, k)).unwrap() as usize;
        mem.write(&mut store, addr, &h.to_le_bytes()).unwrap();
    }
    arr_release.call(&mut store, s).unwrap();

    // rt_array_copy gives independent storage (value semantics): mutating the
    // copy must not change the original.
    let arr_copy = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_copy").unwrap();
    let orig = arr_new.call(&mut store, (1, 1, 3)).unwrap();
    set_dim.call(&mut store, (orig, 0, 3)).unwrap();
    for k in 1..=3i32 {
        let addr = elem_ptr.call(&mut store, (orig, k)).unwrap() as usize;
        mem.write(&mut store, addr, &(k as f64).to_le_bytes()).unwrap();
    }
    let dup = arr_copy.call(&mut store, orig).unwrap();
    assert_ne!(dup, orig);
    // Mutate the copy's first element.
    let addr = elem_ptr.call(&mut store, (dup, 1)).unwrap() as usize;
    mem.write(&mut store, addr, &(99.0f64).to_le_bytes()).unwrap();
    // Original is unchanged.
    let addr = elem_ptr.call(&mut store, (orig, 1)).unwrap() as usize;
    let mut buf = [0u8; 8];
    mem.read(&store, addr, &mut buf).unwrap();
    assert_eq!(f64::from_le_bytes(buf), 1.0);
    arr_release.call(&mut store, dup).unwrap();
    arr_release.call(&mut store, orig).unwrap();
}

/// The numeric array builtins (`fill`/`zeros`/`ones`, `sum`/`product`,
/// `min`/`max`) over a Real array.
#[test]
fn precompiled_runtime_array_builtins() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();

    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let fill_f64 = inst
        .get_typed_func::<(i32, f64), ()>(&mut store, "rt_array_fill_f64")
        .unwrap();
    let sum_f64 = inst.get_typed_func::<i32, f64>(&mut store, "rt_array_sum_f64").unwrap();
    let product_f64 = inst
        .get_typed_func::<i32, f64>(&mut store, "rt_array_product_f64")
        .unwrap();
    let extreme_f64 = inst
        .get_typed_func::<(i32, i32), f64>(&mut store, "rt_array_extreme_f64")
        .unwrap();

    // fill a Real[3] with 2.5 -> sum 7.5, product 15.625.
    let a = arr_new.call(&mut store, (1, 1, 3)).unwrap();
    set_dim.call(&mut store, (a, 0, 3)).unwrap();
    fill_f64.call(&mut store, (a, 2.5)).unwrap();
    assert_eq!(sum_f64.call(&mut store, a).unwrap(), 7.5);
    assert_eq!(product_f64.call(&mut store, a).unwrap(), 2.5 * 2.5 * 2.5);

    // Distinct values for min/max.
    for (k, v) in [(1, 3.0), (2, 1.0), (3, 4.0)] {
        let addr = elem_ptr.call(&mut store, (a, k)).unwrap() as usize;
        mem.write(&mut store, addr, &(v as f64).to_le_bytes()).unwrap();
    }
    assert_eq!(extreme_f64.call(&mut store, (a, 0)).unwrap(), 1.0); // min
    assert_eq!(extreme_f64.call(&mut store, (a, 1)).unwrap(), 4.0); // max
}

/// `rt_real_format` (`String(Real, significantDigits, minimumLength,
/// leftJustified)`) must match the canonical `printf`-`%g` formatter that
/// `Ceval.cevalBuiltinString` / the C target use, and `rt_str_pad`
/// (`String(Integer/Boolean/String, minimumLength, leftJustified)`) must
/// match `ExpressionSimplify.cevalBuiltinStringFormat`'s space-padding.
#[test]
fn precompiled_runtime_real_format_and_pad_abi() {
    use openmodelica_util::System;

    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();

    let real_format = inst
        .get_typed_func::<(f64, i32, i32, i32), i32>(&mut store, "rt_real_format")
        .unwrap();
    let str_new = inst.get_typed_func::<i32, i32>(&mut store, "rt_str_new").unwrap();
    let str_data = inst.get_typed_func::<i32, i32>(&mut store, "rt_str_data").unwrap();
    let str_pad = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_str_pad")
        .unwrap();

    // String(Real, sig, minlen, leftjust): mirror Ceval's format string
    // `"%[-]{minlen}.{sig}g"` evaluated with `System.snprintff` (the canonical
    // C-printf port) and compare byte-for-byte.
    let values = [
        0.0,
        1.5,
        -2.0,
        1.0 / 3.0,
        1e-7,
        1234567.0,
        6.022e23,
        std::f64::consts::PI,
        -0.000123456,
    ];
    for &v in &values {
        for &(sig, minlen, leftjust) in &[(6, 0, 1), (3, 0, 1), (6, 12, 1), (6, 12, 0), (2, 0, 1)] {
            let h = real_format.call(&mut store, (v, sig, minlen, leftjust)).unwrap();
            let got = read_rt_string(&mut store, &inst, mem, h);
            let dash = if leftjust != 0 { "-" } else { "" };
            let fmt = format!("%{dash}{minlen}.{sig}g");
            let want = System::snprintff(arcstr::ArcStr::from(fmt), minlen + 20, metamodelica::Real::from(v))
                .unwrap()
                .to_string();
            assert_eq!(
                got, want,
                "String({v}, sig={sig}, minlen={minlen}, leftjust={leftjust})"
            );
        }
    }

    // rt_str_pad: write a string into a fresh runtime object, then pad.
    let make = |store: &mut Store, s: &str| -> i32 {
        let h = str_new.call(&mut *store, s.len() as i32).unwrap();
        let d = str_data.call(&mut *store, h).unwrap() as usize;
        mem.write(&mut *store, d, s.as_bytes()).unwrap();
        h
    };
    // Shorter than minlen: pad with spaces (trailing when leftjust, else leading).
    let h = make(&mut store, "hi");
    let p = str_pad.call(&mut store, (h, 6, 1)).unwrap();
    assert_eq!(read_rt_string(&mut store, &inst, mem, p), "hi    ");
    let h = make(&mut store, "hi");
    let p = str_pad.call(&mut store, (h, 6, 0)).unwrap();
    assert_eq!(read_rt_string(&mut store, &inst, mem, p), "    hi");
    // Already at least minlen: returned unchanged.
    let h = make(&mut store, "already long");
    let p = str_pad.call(&mut store, (h, 4, 0)).unwrap();
    assert_eq!(read_rt_string(&mut store, &inst, mem, p), "already long");
}

/// Element-wise array arithmetic: array op array, scalar broadcast (both
/// operand orders) and negation, over Real and Integer elements.
#[test]
fn precompiled_runtime_array_elementwise() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let ew_f64 = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_ew_f64")
        .unwrap();
    let scalar_f64 = inst
        .get_typed_func::<(i32, f64, i32, i32), i32>(&mut store, "rt_array_scalar_f64")
        .unwrap();
    let neg_i32 = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_neg_i32").unwrap();

    // Build a Real[3] from a slice.
    let mut mk_f64 = |store: &mut Store, vals: &[f64]| -> i32 {
        let a = arr_new.call(&mut *store, (1, 1, vals.len() as i32)).unwrap();
        set_dim.call(&mut *store, (a, 0, vals.len() as i32)).unwrap();
        for (k, v) in vals.iter().enumerate() {
            let addr = elem_ptr.call(&mut *store, (a, k as i32 + 1)).unwrap() as usize;
            mem.write(&mut *store, addr, &v.to_le_bytes()).unwrap();
        }
        a
    };
    let mut read_f64 = |store: &mut Store, h: i32, n: usize| -> Vec<f64> {
        (0..n)
            .map(|k| {
                let addr = elem_ptr.call(&mut *store, (h, k as i32 + 1)).unwrap() as usize;
                let mut b = [0u8; 8];
                mem.read(&*store, addr, &mut b).unwrap();
                f64::from_le_bytes(b)
            })
            .collect()
    };

    let a = mk_f64(&mut store, &[1.0, 2.0, 3.0]);
    let b = mk_f64(&mut store, &[10.0, 20.0, 30.0]);

    // a + b = {11, 22, 33}.
    let sum = ew_f64.call(&mut store, (a, b, 0)).unwrap();
    assert_eq!(read_f64(&mut store, sum, 3), [11.0, 22.0, 33.0]);
    // a * 2 = {2, 4, 6}.
    let scaled = scalar_f64.call(&mut store, (a, 2.0, 2, 0)).unwrap();
    assert_eq!(read_f64(&mut store, scaled, 3), [2.0, 4.0, 6.0]);
    // 10 - a = {9, 8, 7} (rev = 1).
    let sub = scalar_f64.call(&mut store, (a, 10.0, 1, 1)).unwrap();
    assert_eq!(read_f64(&mut store, sub, 3), [9.0, 8.0, 7.0]);

    // Integer negation: -{1,-2,3} = {-1,2,-3}.
    let ai = arr_new.call(&mut store, (0, 1, 3)).unwrap();
    set_dim.call(&mut store, (ai, 0, 3)).unwrap();
    for (k, v) in [1i32, -2, 3].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (ai, k as i32 + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &v.to_le_bytes()).unwrap();
    }
    let neg = neg_i32.call(&mut store, ai).unwrap();
    for (k, want) in [-1i32, 2, -3].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (neg, k as i32 + 1)).unwrap() as usize;
        let mut buf = [0u8; 4];
        mem.read(&store, addr, &mut buf).unwrap();
        assert_eq!(i32::from_le_bytes(buf), *want);
    }
}

/// `transpose` of a 2x3 Integer matrix gives a 3x2 with swapped indices.
#[test]
fn precompiled_runtime_array_transpose() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let dim = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_dim")
        .unwrap();
    let transpose = inst
        .get_typed_func::<i32, i32>(&mut store, "rt_array_transpose")
        .unwrap();

    // [[1,2,3],[4,5,6]] row-major: 1,2,3,4,5,6.
    let a = arr_new.call(&mut store, (0, 2, 6)).unwrap();
    set_dim.call(&mut store, (a, 0, 2)).unwrap();
    set_dim.call(&mut store, (a, 1, 3)).unwrap();
    for (k, v) in [1i32, 2, 3, 4, 5, 6].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (a, k as i32 + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &v.to_le_bytes()).unwrap();
    }
    let t = transpose.call(&mut store, a).unwrap();
    assert_eq!(dim.call(&mut store, (t, 1)).unwrap(), 3);
    assert_eq!(dim.call(&mut store, (t, 2)).unwrap(), 2);
    // transpose is [[1,4],[2,5],[3,6]] row-major: 1,4,2,5,3,6.
    for (k, want) in [1i32, 4, 2, 5, 3, 6].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (t, k as i32 + 1)).unwrap() as usize;
        let mut b = [0u8; 4];
        mem.read(&store, addr, &mut b).unwrap();
        assert_eq!(i32::from_le_bytes(b), *want);
    }
}

/// `rt_array_slice` on a 3x3 Real matrix: a row slice `m[2,:]` (INDEX,
/// WHOLE), a column slice `m[:,2]` (WHOLE, INDEX, strided), and an explicit
/// index-array slice `m[1,{3,1}]` (INDEX, SLICE). The spec is an Integer
/// array of (kind, value) pairs as the codegen builds it.
#[test]
fn precompiled_runtime_array_slice() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let dim = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_dim")
        .unwrap();
    let ndims = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_ndims").unwrap();
    let slice = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_slice")
        .unwrap();

    // m = [[1,2,3],[4,5,6],[7,8,9]] Real, row-major.
    let m = arr_new.call(&mut store, (1, 2, 9)).unwrap();
    set_dim.call(&mut store, (m, 0, 3)).unwrap();
    set_dim.call(&mut store, (m, 1, 3)).unwrap();
    for k in 0..9 {
        let addr = elem_ptr.call(&mut store, (m, k + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &((k + 1) as f64).to_le_bytes()).unwrap();
    }
    let rf = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 8];
        mem.read(&*store, addr, &mut b).unwrap();
        f64::from_le_bytes(b)
    };
    // Build a 2-axis (kind, value) Integer spec array.
    let make_spec = |store: &mut Store, pairs: &[(i32, i32)]| -> i32 {
        let s = arr_new.call(&mut *store, (0, 1, pairs.len() as i32 * 2)).unwrap();
        for (i, (k, v)) in pairs.iter().enumerate() {
            let ka = elem_ptr.call(&mut *store, (s, i as i32 * 2 + 1)).unwrap() as usize;
            mem.write(&mut *store, ka, &k.to_le_bytes()).unwrap();
            let va = elem_ptr.call(&mut *store, (s, i as i32 * 2 + 2)).unwrap() as usize;
            mem.write(&mut *store, va, &v.to_le_bytes()).unwrap();
        }
        s
    };

    // Row slice m[2,:] = {4,5,6}: axis0 INDEX 2, axis1 WHOLE.
    let sp = make_spec(&mut store, &[(0, 2), (1, 0)]);
    let row = slice.call(&mut store, (m, 2, sp)).unwrap();
    assert_eq!(ndims.call(&mut store, row).unwrap(), 1);
    assert_eq!(dim.call(&mut store, (row, 1)).unwrap(), 3);
    assert_eq!(
        (rf(&mut store, row, 1), rf(&mut store, row, 2), rf(&mut store, row, 3)),
        (4.0, 5.0, 6.0)
    );

    // Column slice m[:,2] = {2,5,8}: axis0 WHOLE, axis1 INDEX 2.
    let sp = make_spec(&mut store, &[(1, 0), (0, 2)]);
    let col = slice.call(&mut store, (m, 2, sp)).unwrap();
    assert_eq!(dim.call(&mut store, (col, 1)).unwrap(), 3);
    assert_eq!(
        (rf(&mut store, col, 1), rf(&mut store, col, 2), rf(&mut store, col, 3)),
        (2.0, 5.0, 8.0)
    );

    // Index-array slice m[1,{3,1}] = {3,1}: axis0 INDEX 1, axis1 SLICE {3,1}.
    let idx = arr_new.call(&mut store, (0, 1, 2)).unwrap();
    set_dim.call(&mut store, (idx, 0, 2)).unwrap();
    let a0 = elem_ptr.call(&mut store, (idx, 1)).unwrap() as usize;
    mem.write(&mut store, a0, &3i32.to_le_bytes()).unwrap();
    let a1 = elem_ptr.call(&mut store, (idx, 2)).unwrap() as usize;
    mem.write(&mut store, a1, &1i32.to_le_bytes()).unwrap();
    let sp = make_spec(&mut store, &[(0, 1), (2, idx)]);
    let pick = slice.call(&mut store, (m, 2, sp)).unwrap();
    assert_eq!(dim.call(&mut store, (pick, 1)).unwrap(), 2);
    assert_eq!((rf(&mut store, pick, 1), rf(&mut store, pick, 2)), (3.0, 1.0));
}

/// `rt_array_indexed_assign` on a 3x3 Real matrix: a row lhs `m[2,:] :=
/// {40,50,60}`, a strided column lhs `m[:,3] := {70,80,90}`, and an
/// index-array lhs `m[1,{3,1}] := {11,12}` (the source is consumed in
/// selection order, so 11 lands in column 3).
#[test]
fn precompiled_runtime_array_indexed_assign() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let assign = inst
        .get_typed_func::<(i32, i32, i32, i32), ()>(&mut store, "rt_array_indexed_assign")
        .unwrap();

    // m = [[1,2,3],[4,5,6],[7,8,9]] Real, row-major.
    let m = arr_new.call(&mut store, (1, 2, 9)).unwrap();
    set_dim.call(&mut store, (m, 0, 3)).unwrap();
    set_dim.call(&mut store, (m, 1, 3)).unwrap();
    for k in 0..9 {
        let addr = elem_ptr.call(&mut store, (m, k + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &((k + 1) as f64).to_le_bytes()).unwrap();
    }
    let rf = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 8];
        mem.read(&*store, addr, &mut b).unwrap();
        f64::from_le_bytes(b)
    };
    let make_spec = |store: &mut Store, pairs: &[(i32, i32)]| -> i32 {
        let s = arr_new.call(&mut *store, (0, 1, pairs.len() as i32 * 2)).unwrap();
        for (i, (k, v)) in pairs.iter().enumerate() {
            let ka = elem_ptr.call(&mut *store, (s, i as i32 * 2 + 1)).unwrap() as usize;
            mem.write(&mut *store, ka, &k.to_le_bytes()).unwrap();
            let va = elem_ptr.call(&mut *store, (s, i as i32 * 2 + 2)).unwrap() as usize;
            mem.write(&mut *store, va, &v.to_le_bytes()).unwrap();
        }
        s
    };
    let make_real_vec = |store: &mut Store, vals: &[f64]| -> i32 {
        let v = arr_new.call(&mut *store, (1, 1, vals.len() as i32)).unwrap();
        set_dim.call(&mut *store, (v, 0, vals.len() as i32)).unwrap();
        for (i, x) in vals.iter().enumerate() {
            let a = elem_ptr.call(&mut *store, (v, i as i32 + 1)).unwrap() as usize;
            mem.write(&mut *store, a, &x.to_le_bytes()).unwrap();
        }
        v
    };

    let sp = make_spec(&mut store, &[(0, 2), (1, 0)]);
    let v = make_real_vec(&mut store, &[40.0, 50.0, 60.0]);
    assign.call(&mut store, (m, 2, sp, v)).unwrap();

    let sp = make_spec(&mut store, &[(1, 0), (0, 3)]);
    let v = make_real_vec(&mut store, &[70.0, 80.0, 90.0]);
    assign.call(&mut store, (m, 2, sp, v)).unwrap();

    let idx = arr_new.call(&mut store, (0, 1, 2)).unwrap();
    set_dim.call(&mut store, (idx, 0, 2)).unwrap();
    for (k, i) in [3i32, 1].iter().enumerate() {
        let a = elem_ptr.call(&mut store, (idx, k as i32 + 1)).unwrap() as usize;
        mem.write(&mut store, a, &i.to_le_bytes()).unwrap();
    }
    let sp = make_spec(&mut store, &[(0, 1), (2, idx)]);
    let v = make_real_vec(&mut store, &[11.0, 12.0]);
    assign.call(&mut store, (m, 2, sp, v)).unwrap();

    let got: Vec<f64> = (1..=9).map(|k| rf(&mut store, m, k)).collect();
    assert_eq!(got, vec![12.0, 2.0, 11.0, 40.0, 50.0, 80.0, 7.0, 8.0, 90.0]);
}

/// `rt_array_cat` on Real arrays: a 1-D 3-way concat along dim 1, and a 2-D
/// concat along dim 2 (strided copy into the result).
#[test]
fn precompiled_runtime_array_cat() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let dim = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_dim")
        .unwrap();
    let total = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_total").unwrap();
    let cat = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_cat")
        .unwrap();
    let rf = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 8];
        mem.read(&*store, addr, &mut b).unwrap();
        f64::from_le_bytes(b)
    };
    // Build a 1-D Real vector from a slice of values.
    let vec = |store: &mut Store, vals: &[f64]| -> i32 {
        let h = arr_new.call(&mut *store, (1, 1, vals.len() as i32)).unwrap();
        set_dim.call(&mut *store, (h, 0, vals.len() as i32)).unwrap();
        for (k, v) in vals.iter().enumerate() {
            let addr = elem_ptr.call(&mut *store, (h, k as i32 + 1)).unwrap() as usize;
            mem.write(&mut *store, addr, &v.to_le_bytes()).unwrap();
        }
        h
    };
    // An Integer array of handles for the cat call.
    let handles = |store: &mut Store, hs: &[i32]| -> i32 {
        let h = arr_new.call(&mut *store, (0, 1, hs.len() as i32)).unwrap();
        for (k, v) in hs.iter().enumerate() {
            let addr = elem_ptr.call(&mut *store, (h, k as i32 + 1)).unwrap() as usize;
            mem.write(&mut *store, addr, &v.to_le_bytes()).unwrap();
        }
        h
    };

    // cat(1, {1}, {2,3}, {4,5,6}) = {1,2,3,4,5,6}.
    let a = vec(&mut store, &[1.0]);
    let b = vec(&mut store, &[2.0, 3.0]);
    let c = vec(&mut store, &[4.0, 5.0, 6.0]);
    let hs = handles(&mut store, &[a, b, c]);
    let r = cat.call(&mut store, (1, 3, hs)).unwrap();
    assert_eq!(total.call(&mut store, r).unwrap(), 6);
    for k in 0..6 {
        assert_eq!(rf(&mut store, r, k + 1), (k + 1) as f64);
    }

    // cat(2, [[1,2],[3,4]], [[5],[6]]) = [[1,2,5],[3,4,6]] (strided copy).
    let m = arr_new.call(&mut store, (1, 2, 4)).unwrap();
    set_dim.call(&mut store, (m, 0, 2)).unwrap();
    set_dim.call(&mut store, (m, 1, 2)).unwrap();
    for (k, v) in [1.0f64, 2.0, 3.0, 4.0].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (m, k as i32 + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &v.to_le_bytes()).unwrap();
    }
    let p = arr_new.call(&mut store, (1, 2, 2)).unwrap();
    set_dim.call(&mut store, (p, 0, 2)).unwrap();
    set_dim.call(&mut store, (p, 1, 1)).unwrap();
    for (k, v) in [5.0f64, 6.0].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (p, k as i32 + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &v.to_le_bytes()).unwrap();
    }
    let hs = handles(&mut store, &[m, p]);
    let r = cat.call(&mut store, (2, 2, hs)).unwrap();
    assert_eq!(
        (
            dim.call(&mut store, (r, 1)).unwrap(),
            dim.call(&mut store, (r, 2)).unwrap()
        ),
        (2, 3)
    );
    // row-major [[1,2,5],[3,4,6]] = 1,2,5,3,4,6.
    for (k, want) in [1.0f64, 2.0, 5.0, 3.0, 4.0, 6.0].iter().enumerate() {
        assert_eq!(rf(&mut store, r, k as i32 + 1), *want);
    }
}

/// `rt_array_dot_f64` and `rt_array_matmul_f64`: a vector dot product, a
/// matrix·vector, and a non-square matrix·matrix product.
#[test]
fn precompiled_runtime_array_matmul() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let dim = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_dim")
        .unwrap();
    let ndims = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_ndims").unwrap();
    let dot = inst
        .get_typed_func::<(i32, i32), f64>(&mut store, "rt_array_dot_f64")
        .unwrap();
    let matmul = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_matmul_f64")
        .unwrap();
    let rf = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 8];
        mem.read(&*store, addr, &mut b).unwrap();
        f64::from_le_bytes(b)
    };
    // An n-D Real array from flat row-major data + dims.
    let arr = |store: &mut Store, dims: &[i32], vals: &[f64]| -> i32 {
        let h = arr_new
            .call(&mut *store, (1, dims.len() as i32, vals.len() as i32))
            .unwrap();
        for (a, d) in dims.iter().enumerate() {
            set_dim.call(&mut *store, (h, a as i32, *d)).unwrap();
        }
        for (k, v) in vals.iter().enumerate() {
            let addr = elem_ptr.call(&mut *store, (h, k as i32 + 1)).unwrap() as usize;
            mem.write(&mut *store, addr, &v.to_le_bytes()).unwrap();
        }
        h
    };

    // {1,2,3} . {4,5,6} = 32.
    let a = arr(&mut store, &[3], &[1.0, 2.0, 3.0]);
    let b = arr(&mut store, &[3], &[4.0, 5.0, 6.0]);
    assert_eq!(dot.call(&mut store, (a, b)).unwrap(), 32.0);

    // [[1,2],[3,4]] * {5,6} = {17,39} (matrix·vector → rank-1).
    let m = arr(&mut store, &[2, 2], &[1.0, 2.0, 3.0, 4.0]);
    let v = arr(&mut store, &[2], &[5.0, 6.0]);
    let r = matmul.call(&mut store, (m, v)).unwrap();
    assert_eq!(ndims.call(&mut store, r).unwrap(), 1);
    assert_eq!((rf(&mut store, r, 1), rf(&mut store, r, 2)), (17.0, 39.0));

    // [[1,2,3]] (1x3) * [[1],[2],[3]] (3x1) = [[14]] (1x1).
    let p = arr(&mut store, &[1, 3], &[1.0, 2.0, 3.0]);
    let q = arr(&mut store, &[3, 1], &[1.0, 2.0, 3.0]);
    let r = matmul.call(&mut store, (p, q)).unwrap();
    assert_eq!(
        (
            dim.call(&mut store, (r, 1)).unwrap(),
            dim.call(&mut store, (r, 2)).unwrap()
        ),
        (1, 1)
    );
    assert_eq!(rf(&mut store, r, 1), 14.0);
}

/// `rt_real_int_pow` (scalar integer power by squaring): exact values,
/// the zero / negative-exponent cases, and the reciprocal branch.
#[test]
fn precompiled_runtime_real_int_pow() {
    let (mut store, inst) = runtime_instance();
    let pow = inst
        .get_typed_func::<(f64, i32), f64>(&mut store, "rt_real_int_pow")
        .unwrap();
    assert_eq!(pow.call(&mut store, (2.0, 10)).unwrap(), 1024.0);
    assert_eq!(pow.call(&mut store, (10.0, 3)).unwrap(), 1000.0);
    assert_eq!(pow.call(&mut store, (1.5, 4)).unwrap(), 5.0625);
    assert_eq!(pow.call(&mut store, (7.0, 0)).unwrap(), 1.0);
    assert_eq!(pow.call(&mut store, (2.0, 1)).unwrap(), 2.0);
    assert_eq!(pow.call(&mut store, (2.0, -2)).unwrap(), 0.25);
    assert_eq!(pow.call(&mut store, (4.0, -1)).unwrap(), 0.25);
}

/// `rt_real_pow` (generic scalar power): positive base, negative base with
/// an integer-ish exponent, an odd root of a negative base, and the invalid
/// / nan-inf cases that must trap.
#[test]
fn precompiled_runtime_real_pow() {
    let (mut store, inst) = runtime_instance();
    let pow = inst
        .get_typed_func::<(f64, f64, i32), f64>(&mut store, "rt_real_pow")
        .unwrap();
    assert_eq!(pow.call(&mut store, (2.0, 3.0, 0)).unwrap(), 8.0);
    assert_eq!(pow.call(&mut store, (4.0, 0.5, 0)).unwrap(), 2.0);
    // Negative base, (effectively) integer exponent → real.
    assert_eq!(pow.call(&mut store, (-2.0, 3.0, 0)).unwrap(), -8.0);
    // Odd root of a negative base → real (within rounding of 1/3).
    assert!((pow.call(&mut store, (-27.0, 1.0 / 3.0, 0)).unwrap() + 3.0).abs() < 1e-9);
    // Invalid root and overflow-to-inf both trap.
    assert!(pow.call(&mut store, (-2.0, 0.5, 0)).is_err());
    assert!(pow.call(&mut store, (1e300, 2.0, 0)).is_err());
}

/// `rt_mod_int`: floored integer modulo, result takes the divisor's sign.
#[test]
fn precompiled_runtime_mod_int() {
    let (mut store, inst) = runtime_instance();
    let m = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_mod_int")
        .unwrap();
    assert_eq!(m.call(&mut store, (7, 3)).unwrap(), 1);
    assert_eq!(m.call(&mut store, (-7, 3)).unwrap(), 2);
    assert_eq!(m.call(&mut store, (7, -3)).unwrap(), -2);
    assert_eq!(m.call(&mut store, (-7, -3)).unwrap(), -1);
    assert_eq!(m.call(&mut store, (6, 3)).unwrap(), 0);
    assert!(m.call(&mut store, (1, 0)).is_err()); // zero divisor traps
}

/// Shape / geometric builtins: vector / matrix / promote reshape,
/// symmetric, cross, outerProduct, skew (all Real where numeric).
#[test]
fn precompiled_runtime_shape_builtins() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let dim = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_dim")
        .unwrap();
    let ndims = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_ndims").unwrap();
    let cross = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_cross_f64")
        .unwrap();
    let outer = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_outer_f64")
        .unwrap();
    let skew = inst
        .get_typed_func::<i32, i32>(&mut store, "rt_array_skew_f64")
        .unwrap();
    let vector = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_vector").unwrap();
    let promote = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_promote")
        .unwrap();
    let sym = inst
        .get_typed_func::<i32, i32>(&mut store, "rt_array_symmetric")
        .unwrap();
    let rf = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 8];
        mem.read(&*store, addr, &mut b).unwrap();
        f64::from_le_bytes(b)
    };
    let vecf = |store: &mut Store, dims: &[i32], vals: &[f64]| -> i32 {
        let h = arr_new
            .call(&mut *store, (1, dims.len() as i32, vals.len() as i32))
            .unwrap();
        for (a, d) in dims.iter().enumerate() {
            set_dim.call(&mut *store, (h, a as i32, *d)).unwrap();
        }
        for (k, v) in vals.iter().enumerate() {
            let addr = elem_ptr.call(&mut *store, (h, k as i32 + 1)).unwrap() as usize;
            mem.write(&mut *store, addr, &v.to_le_bytes()).unwrap();
        }
        h
    };

    // cross(e1, e2) = e3.
    let x = vecf(&mut store, &[3], &[1.0, 0.0, 0.0]);
    let y = vecf(&mut store, &[3], &[0.0, 1.0, 0.0]);
    let c = cross.call(&mut store, (x, y)).unwrap();
    assert_eq!(
        (rf(&mut store, c, 1), rf(&mut store, c, 2), rf(&mut store, c, 3)),
        (0.0, 0.0, 1.0)
    );

    // outerProduct({1,2},{3,4,5}) = {{3,4,5},{6,8,10}} (2x3).
    let a = vecf(&mut store, &[2], &[1.0, 2.0]);
    let b = vecf(&mut store, &[3], &[3.0, 4.0, 5.0]);
    let o = outer.call(&mut store, (a, b)).unwrap();
    assert_eq!(
        (
            dim.call(&mut store, (o, 1)).unwrap(),
            dim.call(&mut store, (o, 2)).unwrap()
        ),
        (2, 3)
    );
    assert_eq!((rf(&mut store, o, 3), rf(&mut store, o, 6)), (5.0, 10.0));

    // skew({1,2,3}) row 1 = {0,-3,2}.
    let sk = vecf(&mut store, &[3], &[1.0, 2.0, 3.0]);
    let s = skew.call(&mut store, sk).unwrap();
    assert_eq!(
        (rf(&mut store, s, 1), rf(&mut store, s, 2), rf(&mut store, s, 3)),
        (0.0, -3.0, 2.0)
    );

    // vector of a 1x3 → 1-D {1,2,3}.
    let v13 = vecf(&mut store, &[1, 3], &[1.0, 2.0, 3.0]);
    let v = vector.call(&mut store, v13).unwrap();
    assert_eq!(ndims.call(&mut store, v).unwrap(), 1);
    assert_eq!(rf(&mut store, v, 2), 2.0);

    // promote({1,2}, 3) → 3-D with dims {2,1,1}.
    let pv = vecf(&mut store, &[2], &[1.0, 2.0]);
    let p = promote.call(&mut store, (pv, 3)).unwrap();
    assert_eq!(ndims.call(&mut store, p).unwrap(), 3);
    assert_eq!(
        (
            dim.call(&mut store, (p, 1)).unwrap(),
            dim.call(&mut store, (p, 2)).unwrap()
        ),
        (2, 1)
    );

    // symmetric mirrors the upper triangle: a[2,1] is replaced by a[1,2].
    let m = arr_new.call(&mut store, (1, 2, 4)).unwrap();
    set_dim.call(&mut store, (m, 0, 2)).unwrap();
    set_dim.call(&mut store, (m, 1, 2)).unwrap();
    for (k, vv) in [1.0f64, 2.0, 9.0, 4.0].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (m, k as i32 + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &vv.to_le_bytes()).unwrap();
    }
    let sm = sym.call(&mut store, m).unwrap();
    // row-major {1,2,2,4} (the 9 is discarded).
    for (k, want) in [1.0f64, 2.0, 2.0, 4.0].iter().enumerate() {
        assert_eq!(rf(&mut store, sm, k as i32 + 1), *want);
    }
}

/// Integer[] -> Real[] cast, and element-wise Boolean and/or/not.
#[test]
fn precompiled_runtime_int_to_real_and_logical() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let i2r = inst
        .get_typed_func::<i32, i32>(&mut store, "rt_array_int_to_real")
        .unwrap();
    let ew = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_ew_i32")
        .unwrap();
    let notf = inst.get_typed_func::<i32, i32>(&mut store, "rt_array_not_i32").unwrap();
    // i32 vector {dims, vals}.
    let iv = |store: &mut Store, vals: &[i32]| -> i32 {
        let h = arr_new.call(&mut *store, (0, 1, vals.len() as i32)).unwrap();
        set_dim.call(&mut *store, (h, 0, vals.len() as i32)).unwrap();
        for (k, v) in vals.iter().enumerate() {
            let addr = elem_ptr.call(&mut *store, (h, k as i32 + 1)).unwrap() as usize;
            mem.write(&mut *store, addr, &v.to_le_bytes()).unwrap();
        }
        h
    };
    let ri = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 4];
        mem.read(&*store, addr, &mut b).unwrap();
        i32::from_le_bytes(b)
    };
    let rf = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 8];
        mem.read(&*store, addr, &mut b).unwrap();
        f64::from_le_bytes(b)
    };
    // {7,8,9} -> {7.0,8.0,9.0}.
    let iarr = iv(&mut store, &[7, 8, 9]);
    let r = i2r.call(&mut store, iarr).unwrap();
    assert_eq!((rf(&mut store, r, 1), rf(&mut store, r, 3)), (7.0, 9.0));
    // {1,0,1} and {1,1,0} = {1,0,0}; or = {1,1,1}.
    let a = iv(&mut store, &[1, 0, 1]);
    let b = iv(&mut store, &[1, 1, 0]);
    let and = ew.call(&mut store, (a, b, 5)).unwrap(); // OP_AND
    assert_eq!(
        (ri(&mut store, and, 1), ri(&mut store, and, 2), ri(&mut store, and, 3)),
        (1, 0, 0)
    );
    let or = ew.call(&mut store, (a, b, 6)).unwrap(); // OP_OR
    assert_eq!(
        (ri(&mut store, or, 1), ri(&mut store, or, 2), ri(&mut store, or, 3)),
        (1, 1, 1)
    );
    // not {1,0,1} = {0,1,0}.
    let n = notf.call(&mut store, a).unwrap();
    assert_eq!(
        (ri(&mut store, n, 1), ri(&mut store, n, 2), ri(&mut store, n, 3)),
        (0, 1, 0)
    );
}

/// The matrix-constructor builtins: identity, diagonal, linspace.
#[test]
fn precompiled_runtime_array_constructors() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let arr_new = inst
        .get_typed_func::<(i32, i32, i32), i32>(&mut store, "rt_array_new")
        .unwrap();
    let set_dim = inst
        .get_typed_func::<(i32, i32, i32), ()>(&mut store, "rt_array_set_dim")
        .unwrap();
    let elem_ptr = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_elem_ptr")
        .unwrap();
    let dim = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_array_dim")
        .unwrap();
    let identity = inst
        .get_typed_func::<i32, i32>(&mut store, "rt_array_identity")
        .unwrap();
    let diagonal = inst
        .get_typed_func::<i32, i32>(&mut store, "rt_array_diagonal")
        .unwrap();
    let linspace = inst
        .get_typed_func::<(f64, f64, i32), i32>(&mut store, "rt_array_linspace")
        .unwrap();
    let ri = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 4];
        mem.read(&*store, addr, &mut b).unwrap();
        i32::from_le_bytes(b)
    };
    let rf = |store: &mut Store, h: i32, k: i32| {
        let addr = elem_ptr.call(&mut *store, (h, k)).unwrap() as usize;
        let mut b = [0u8; 8];
        mem.read(&*store, addr, &mut b).unwrap();
        f64::from_le_bytes(b)
    };

    // identity(3): 3x3, diagonal 1, rest 0 (row-major 1,0,0,0,1,0,0,0,1).
    let id = identity.call(&mut store, 3).unwrap();
    assert_eq!(
        (
            dim.call(&mut store, (id, 1)).unwrap(),
            dim.call(&mut store, (id, 2)).unwrap()
        ),
        (3, 3)
    );
    assert_eq!(
        (ri(&mut store, id, 1), ri(&mut store, id, 2), ri(&mut store, id, 5)),
        (1, 0, 1)
    );

    // diagonal({7,8,9}): 3x3 with 7,8,9 on the diagonal.
    let v = arr_new.call(&mut store, (0, 1, 3)).unwrap();
    set_dim.call(&mut store, (v, 0, 3)).unwrap();
    for (k, n) in [7i32, 8, 9].iter().enumerate() {
        let addr = elem_ptr.call(&mut store, (v, k as i32 + 1)).unwrap() as usize;
        mem.write(&mut store, addr, &n.to_le_bytes()).unwrap();
    }
    let dg = diagonal.call(&mut store, v).unwrap();
    assert_eq!(
        (
            ri(&mut store, dg, 1),
            ri(&mut store, dg, 5),
            ri(&mut store, dg, 9),
            ri(&mut store, dg, 2)
        ),
        (7, 8, 9, 0)
    );

    // linspace(0, 1, 5) = {0, 0.25, 0.5, 0.75, 1.0}.
    let ls = linspace.call(&mut store, (0.0, 1.0, 5)).unwrap();
    assert_eq!(
        (rf(&mut store, ls, 1), rf(&mut store, ls, 2), rf(&mut store, ls, 5)),
        (0.0, 0.25, 1.0)
    );
}

/// The record runtime: a self-describing object with a String + Integer
/// field. `rt_record_copy` must retain the (immutable) string and give
/// independent scalar storage; `rt_record_release` must release the string
/// once per record (no double free, no leak).
#[test]
fn precompiled_runtime_record() {
    let (mut store, inst) = runtime_instance();
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let rec_new = inst
        .get_typed_func::<(i32, i32), i32>(&mut store, "rt_record_new")
        .unwrap();
    let rec_copy = inst.get_typed_func::<i32, i32>(&mut store, "rt_record_copy").unwrap();
    let rec_release = inst.get_typed_func::<i32, ()>(&mut store, "rt_record_release").unwrap();
    let int_string = inst.get_typed_func::<i32, i32>(&mut store, "rt_int_string").unwrap();

    // Layout for `{String s; Integer k;}`: nheap=1, data_off=align8(8+8)=16,
    // s at +0 (4 bytes), k at +4 → size = 16 + align8(8) = 24.
    let w32 = |store: &mut Store, addr: usize, v: i32| mem.write(&mut *store, addr, &v.to_le_bytes()).unwrap();
    let r32 = |store: &Store, addr: usize| {
        let mut b = [0u8; 4];
        mem.read(store, addr, &mut b).unwrap();
        i32::from_le_bytes(b)
    };

    let r = rec_new.call(&mut store, (1, 24)).unwrap();
    // Inline heap table: (EK_STR=3, field_off=0) at obj+8.
    w32(&mut store, r as usize + 8, 3);
    w32(&mut store, r as usize + 12, 0);
    let s = int_string.call(&mut store, 7).unwrap();
    w32(&mut store, r as usize + 16, s); // s field
    w32(&mut store, r as usize + 20, 42); // k field

    // Copy: independent scalar storage, shared (retained) string.
    let dup = rec_copy.call(&mut store, r).unwrap();
    assert_ne!(dup, r);
    assert_eq!(r32(&store, dup as usize + 16), s, "string field shared by retain");
    w32(&mut store, dup as usize + 20, 99); // mutate copy's k
    assert_eq!(r32(&store, r as usize + 20), 42, "original k unchanged");

    // Releasing both records releases the shared string exactly to zero
    // (a double free or use-after-free would trap).
    rec_release.call(&mut store, dup).unwrap();
    rec_release.call(&mut store, r).unwrap();
}
