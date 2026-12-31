//! C source for function bodies of `Op`s, which the makefile compiles in place
//! of the objects of `clif`. A value is a C expression of its type, put in a
//! variable only before something can change what it reads; a pointer is a
//! `char *`, so that adding an `i32` moves it by bytes.
//!
//! The source is for the target omc generates code for: the offsets in it are
//! that target's, which `_Static_assert`s on the widths check.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;

use wasm_encoder as we;

use metamodelica::Result;

use super::native::{Def, Field};
use crate::Codegen::lower::c_layout::{long_size, ptr_size};
use crate::Codegen::lower::{BUILTINS, CAgg, CAggSig, CArray, CFn, HashMap, HashSet, Op, VTy};

const UNSUPPORTED: &str = "Codegen: operation not lowered to C";
const BAD_TYPE: &str = "Codegen: operand type not lowered to C";
const INTERNAL: &str = "Codegen: malformed function body (internal error)";

const PRELUDE: &str = r#"#include <stddef.h>
#include <stdint.h>
#if defined(__GNUC__) || defined(__clang__)
#define OMC_C_ALIAS __attribute__((may_alias))
#define OMC_C_UNLIKELY(c) __builtin_expect(!!(c), 0)
#else
#define OMC_C_ALIAS
#define OMC_C_UNLIKELY(c) (c)
#endif
/* omc chooses what is fused, the same for all targets. */
#if defined(__clang__)
#pragma STDC FP_CONTRACT OFF
#elif defined(__GNUC__)
#pragma GCC optimize("fp-contract=off")
#elif defined(_MSC_VER)
#pragma fp_contract(off)
#endif
#if defined(__FMA__) || defined(__ARM_FEATURE_FMA)
#define OMC_C_FMA(x, y, z) __builtin_fma(x, y, z)
#else
#define OMC_C_FMA(x, y, z) ((x) * (y) + (z))
#endif
#if defined(_MSC_VER) && defined(IMPORT_INTO)
#define OMC_C_IMPORT __declspec(dllimport)
#else
#define OMC_C_IMPORT
#endif
typedef int32_t OMC_C_ALIAS omc_c_i32;
typedef uint8_t OMC_C_ALIAS omc_c_u8;
typedef double OMC_C_ALIAS omc_c_f64;
typedef char *OMC_C_ALIAS omc_c_ptr;
void *memcpy(void *, const void *, size_t);
void *memset(void *, int, size_t);
void *malloc(size_t);
void *calloc(size_t, size_t);
void free(void *);
void abort(void);
double fmin(double, double);
double fmax(double, double);
double copysign(double, double);
double sqrt(double);
double fabs(double);
double floor(double);
double ceil(double);
double trunc(double);
double nearbyint(double);
static inline int32_t omc_c_trunc_sat(double x)
{
  return x != x ? 0 : x <= -2147483648.0 ? INT32_MIN : x >= 2147483647.0 ? INT32_MAX : (int32_t)x;
}
"#;

/// Functions the prelude declares with their own prototypes.
const DECLARED: &[&str] = &[
    "memcpy",
    "memset",
    "malloc",
    "calloc",
    "free",
    "abort",
    "fmin",
    "fmax",
    "copysign",
    "sqrt",
    "fabs",
    "floor",
    "ceil",
    "trunc",
    "nearbyint",
];

/// The C type of a value on the stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ct {
    I32,
    F64,
    Ptr,
    Long,
    Size,
}

impl Ct {
    fn of(v: VTy) -> Ct {
        match v {
            VTy::I32 => Ct::I32,
            VTy::F64 => Ct::F64,
            VTy::Ptr => Ct::Ptr,
        }
    }

    /// A pointer-sized value, which `clif` gives the same machine type.
    fn wide(self) -> bool {
        match self {
            Ct::Ptr | Ct::Size => true,
            Ct::Long => long_size() == ptr_size(),
            Ct::I32 | Ct::F64 => false,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Ct::I32 => "int32_t",
            Ct::F64 => "double",
            Ct::Ptr => "char *",
            Ct::Long => "long",
            Ct::Size => "size_t",
        }
    }
}

/// `e`, a value of type `from`, as a value of type `to`.
fn conv(e: &str, from: Ct, to: Ct) -> Result<String> {
    Ok(match (from, to) {
        _ if from == to => e.to_string(),
        (Ct::F64, _) | (_, Ct::F64) => return Err(BAD_TYPE),
        (Ct::Ptr, Ct::I32) => format!("(int32_t)(intptr_t)({e})"),
        (Ct::Ptr, _) => format!("({})(uintptr_t)({e})", to.name()),
        (_, Ct::Ptr) => format!("(char *)(intptr_t)({e})"),
        _ => format!("({})({e})", to.name()),
    })
}

/// The C type of a parameter or result of a known C function.
fn known_param(name: &str, i: usize) -> Option<Ct> {
    Some(match (name, i) {
        ("memcpy" | "memset", 2) | ("malloc", 0) | ("calloc", _) => Ct::Size,
        ("memset", 1) => Ct::I32,
        ("memcpy" | "memset" | "free", _) => Ct::Ptr,
        _ => return None,
    })
}

/// A struct passed by value: a C type with its scalar members at their offsets.
fn agg_type(types: &mut BTreeMap<String, String>, agg: &CAgg) -> String {
    let mut fields = agg.fields.clone();
    fields.sort_by_key(|(off, _)| *off);
    let mut body = String::new();
    let mut at = 0;
    for (k, (off, t)) in fields.iter().enumerate() {
        if *off > at {
            let _ = write!(body, " unsigned char p{k}[{}];", off - at);
        }
        let _ = write!(body, " {} m{k};", Ct::of(*t).name());
        at = off + vsize(*t);
    }
    if agg.size > at {
        let _ = write!(body, " unsigned char tail[{}];", agg.size - at);
    }
    let name = format!("omc_c_agg{}", types.len());
    let def = format!("typedef struct {{{body} }}");
    if let Some((n, _)) = types.iter().find(|(_, d)| **d == def) {
        return n.clone();
    }
    types.insert(name.clone(), def);
    name
}

fn vsize(t: VTy) -> u32 {
    match t {
        VTy::I32 => 4,
        VTy::F64 => 8,
        VTy::Ptr => ptr_size(),
    }
}

/// A prototype: `ret name(params)`.
fn prototype(
    types: &mut BTreeMap<String, String>,
    name: &str,
    params: &[VTy],
    result: Option<VTy>,
    agg: Option<&CAggSig>,
    named: bool,
) -> String {
    if name == "main" {
        return match named {
            true => "int main(int a0, char **a1)".to_string(),
            false => "int main(int, char **)".to_string(),
        };
    }
    let struct_result = agg.and_then(|a| a.result.as_ref()).map(|r| agg_type(types, r));
    let ret = match (&struct_result, result) {
        (Some(s), _) => s.clone(),
        (None, Some(r)) => Ct::of(r).name().to_string(),
        (None, None) => "void".to_string(),
    };
    let first = usize::from(struct_result.is_some());
    let ps: Vec<String> = params
        .iter()
        .enumerate()
        .skip(first)
        .map(|(i, p)| {
            let t = match agg.and_then(|a| a.params.get(i)).and_then(|s| s.as_ref()) {
                Some(s) => agg_type(types, s),
                None => Ct::of(*p).name().to_string(),
            };
            match named {
                true => format!("{t} a{i}"),
                false => t,
            }
        })
        .collect();
    let ps = if ps.is_empty() {
        "void".to_string()
    } else {
        ps.join(", ")
    };
    format!("{ret} {name}({ps})")
}

/// The functions and data of one C file.
pub(crate) struct CModule {
    /// Struct types by name.
    types: BTreeMap<String, String>,
    /// Prototypes of the functions that are called or named, by name.
    prototypes: BTreeMap<String, String>,
    defined_fns: HashSet<String>,
    /// The data symbols named, and whether this file defines them.
    data: BTreeMap<String, bool>,
    /// The data of the runtime that `Op::CSymbol` names.
    runtime: BTreeSet<String>,
    /// Forward declarations of the data this file defines.
    data_decls: Vec<String>,
    constants: HashMap<Vec<u8>, String>,
    arrays: HashMap<std::sync::Arc<CArray>, String>,
    constant_defs: Vec<String>,
    statics: HashSet<u32>,
    body: String,
}

impl CModule {
    pub(crate) fn new() -> Self {
        CModule {
            types: BTreeMap::new(),
            prototypes: BTreeMap::new(),
            defined_fns: HashSet::default(),
            data: BTreeMap::new(),
            runtime: BTreeSet::new(),
            data_decls: Vec::new(),
            constants: HashMap::default(),
            arrays: HashMap::default(),
            constant_defs: Vec::new(),
            statics: HashSet::default(),
            body: String::new(),
        }
    }

    /// Define the functions, all or none.
    pub(crate) fn define(&mut self, functions: &[Def]) -> Result<()> {
        let mut texts = Vec::with_capacity(functions.len());
        let mut fresh = Fresh::default();
        for f in functions {
            if self.defined_fns.contains(f.name) {
                return Err("Codegen: duplicate function");
            }
            texts.push(
                Translator::run(self, &mut fresh, f).inspect_err(|_| crate::Codegen::lower::note_decline_in(f.name))?,
            );
        }
        for (f, text) in functions.iter().zip(texts) {
            self.defined_fns.insert(f.name.to_string());
            let proto = prototype(&mut self.types, f.name, f.params, f.result, f.agg, false);
            self.prototypes.insert(f.name.to_string(), proto);
            self.body.push_str(&text);
        }
        fresh.commit(self);
        Ok(())
    }

    /// Define the data `name`: `size` bytes, zero but for `fields` at their
    /// offsets.
    pub(crate) fn define_struct(
        &mut self,
        name: &str,
        size: usize,
        fields: &[(usize, Field)],
        writable: bool,
    ) -> Result<()> {
        if self.data.get(name) == Some(&true) {
            return Err("Codegen: duplicate data symbol");
        }
        let mut fields: Vec<&(usize, Field)> = fields.iter().collect();
        fields.sort_by_key(|(off, _)| *off);
        let (mut members, mut values) = (String::new(), Vec::new());
        let mut at = 0;
        for (k, (off, field)) in fields.iter().enumerate() {
            if *off < at {
                return Err(INTERNAL);
            }
            if *off > at {
                let _ = write!(members, " unsigned char p{k}[{}];", off - at);
                values.push("{0}".to_string());
            }
            match field {
                Field::I32(v) => {
                    let _ = write!(members, " int32_t m{k};");
                    values.push(v.to_string());
                    at = off + 4;
                }
                Field::Function(f) => {
                    self.function_named(f);
                    let _ = write!(members, " void *m{k};");
                    values.push(format!("(void *)&{}", f.name));
                    at = off + ptr_size() as usize;
                }
                Field::Symbol(s) => {
                    self.data.entry(s.clone()).or_insert(false);
                    let _ = write!(members, " void *m{k};");
                    values.push(format!("(void *)&{s}"));
                    at = off + ptr_size() as usize;
                }
                Field::Bytes(bytes, _) => {
                    let c = self.constant(bytes);
                    let _ = write!(members, " const void *m{k};");
                    values.push(c);
                    at = off + ptr_size() as usize;
                }
            }
        }
        if size > at {
            let _ = write!(members, " unsigned char tail[{}];", size - at);
        }
        if members.is_empty() {
            members.push_str(" unsigned char tail[1];");
        }
        let ty = format!("omc_c_data_{name}");
        self.types.insert(ty.clone(), format!("typedef struct {{{members} }}"));
        let q = if writable { "" } else { "const " };
        self.data_decls.push(format!("extern {q}{ty} {name};"));
        let _ = writeln!(self.body, "{q}{ty} {name} = {{{}}};", values.join(", "));
        self.data.insert(name.to_string(), true);
        Ok(())
    }

    fn function_named(&mut self, f: &CFn) {
        if !self.prototypes.contains_key(f.name.as_ref()) && !DECLARED.contains(&f.name.as_ref()) {
            let p = prototype(&mut self.types, &f.name, &f.params, f.result, f.agg.as_deref(), false);
            self.prototypes.insert(f.name.to_string(), p);
        }
    }

    /// The name of read-only bytes, made once for a file.
    /// The union aligns them to 8, as much as any constant needs.
    fn constant(&mut self, bytes: &[u8]) -> String {
        if let Some(name) = self.constants.get(bytes) {
            return name.clone();
        }
        let name = format!("omc_c_const{}", self.constants.len());
        let mut def = format!(
            "static const union {{ uint64_t align; unsigned char b[{}]; }} {name}_u = {{ .b = {{",
            bytes.len().max(1)
        );
        for (i, b) in bytes.iter().enumerate() {
            if i % 32 == 0 {
                def.push('\n');
            }
            let _ = write!(def, "{b},");
        }
        if bytes.is_empty() {
            def.push('0');
        }
        let _ = write!(def, "}} }};\n#define {name} ((char *){name}_u.b)");
        self.constant_defs.push(def);
        self.constants.insert(bytes.to_vec(), name.clone());
        name
    }

    /// The name of the read-only `base_array_t` of a constant array.
    fn array(&mut self, a: &std::sync::Arc<CArray>) -> String {
        if let Some(name) = self.arrays.get(a) {
            return name.clone();
        }
        let [sizes, data] = a
            .addresses()
            .map(|(_, bytes, at)| format!("{} + {at}", self.constant(bytes)));
        let name = format!("omc_c_array{}", self.arrays.len());
        self.constant_defs.push(format!(
            "static const struct {{ int32_t ndims; const char *dim_size, *data; int32_t flexible, owns_data; }} {name} = {{ {}, {sizes}, {data}, 0, 0 }};",
            a.ndims
        ));
        self.arrays.insert(a.clone(), name.clone());
        name
    }

    /// Writes the C file `path`.
    pub(crate) fn write(self, path: &str) -> Result<()> {
        let mut out = String::from(PRELUDE);
        let _ = writeln!(
            out,
            "_Static_assert(sizeof(void *) == {} && sizeof(long) == {}, \"generated for another target\");",
            ptr_size(),
            long_size()
        );
        for (name, def) in &self.types {
            let _ = writeln!(out, "{def} {name};");
        }
        for name in &self.runtime {
            let _ = writeln!(out, "OMC_C_IMPORT extern char {name}[];");
        }
        for (name, defined) in &self.data {
            if !defined && !self.runtime.contains(name) {
                let _ = writeln!(out, "extern char {name}[];");
            }
        }
        for d in &self.data_decls {
            out.push_str(d);
            out.push('\n');
        }
        for p in self.prototypes.values() {
            out.push_str(p);
            out.push_str(";\n");
        }
        for n in &self.statics {
            let _ = writeln!(out, "static int32_t omc_c_static{n};");
        }
        for c in &self.constant_defs {
            out.push_str(c);
            out.push('\n');
        }
        out.push_str(&self.body);
        openmodelica_wasi::fs::write(path, out.as_bytes()).map_err(|_| "Codegen: cannot write the C file")
    }
}

/// What a function adds to the file, kept until the group is defined.
#[derive(Default)]
struct Fresh {
    prototypes: Vec<CFn>,
    /// The data named, and whether it is the runtime's.
    data: Vec<(String, bool)>,
    statics: Vec<u32>,
}

impl Fresh {
    fn commit(self, m: &mut CModule) {
        for f in &self.prototypes {
            m.function_named(f);
        }
        for (name, runtime) in self.data {
            if runtime {
                m.runtime.insert(name.clone());
            }
            m.data.entry(name).or_insert(false);
        }
        m.statics.extend(self.statics);
    }
}

/// Deeper expressions go to a temporary: clang allows 256 nested brackets.
const MAX_DEPTH: u8 = 16;

/// A temporary, a constant or an expression without side effects.
#[derive(Clone)]
struct Val {
    e: String,
    ct: Ct,
    /// A binary or conditional expression: in parentheses as an operand.
    loose: bool,
    reads: Reads,
}

/// What an expression reads, which a store, a call or a `local.set` can change.
#[derive(Clone, Copy, Default)]
struct Reads {
    mem: bool,
    /// The locals, by bit `l % 64`.
    locals: u64,
    depth: u8,
}

impl Reads {
    fn add(&mut self, r: Reads) {
        self.mem |= r.mem;
        self.locals |= r.locals;
        self.depth = self.depth.max(r.depth);
    }

    fn any(self) -> bool {
        self.mem || self.locals != 0
    }
}

impl Val {
    fn atom(e: String, ct: Ct) -> Val {
        Val {
            e,
            ct,
            loose: false,
            reads: Reads::default(),
        }
    }

    fn operand(&self, want: Ct) -> Result<String> {
        let e = conv(&self.e, self.ct, want)?;
        Ok(match self.loose && self.ct == want {
            true => format!("({e})"),
            false => e,
        })
    }
}

fn local_bit(l: u32) -> u64 {
    1 << (l % 64)
}

/// A frame of structured control flow.
struct Frame {
    label: u32,
    is_loop: bool,
    is_if: bool,
    /// The variable of the block's result.
    result: Option<(String, Ct)>,
    height: usize,
    /// A branch targets the end.
    used: bool,
}

struct Translator<'a> {
    m: &'a mut CModule,
    fresh: &'a mut Fresh,
    locals: Vec<Ct>,
    stack: Vec<Val>,
    /// What the operands popped by the current op read.
    popped: Reads,
    frames: Vec<Frame>,
    temps: Vec<Ct>,
    out: String,
    labels: u32,
    reachable: bool,
    dead_depth: usize,
    after_nop: bool,
    /// The function returns a struct, which local 0 points at.
    struct_result: Option<String>,
    result: Option<Ct>,
    scratch: String,
}

impl<'a> Translator<'a> {
    fn run(m: &'a mut CModule, fresh: &'a mut Fresh, f: &Def) -> Result<String> {
        let header = prototype(&mut m.types, f.name, f.params, f.result, f.agg, true);
        let struct_result = f.agg.and_then(|a| a.result.as_ref()).map(|r| agg_type(&mut m.types, r));
        let mut pre = String::new();
        let mut locals = Vec::new();
        for (i, p) in f.params.iter().enumerate() {
            let by_value = f.agg.and_then(|a| a.params.get(i)).is_some_and(|s| s.is_some());
            let init = match (i, &struct_result, by_value) {
                (0, Some(s), _) => {
                    let _ = writeln!(pre, "  {s} result;");
                    "(char *)&result".to_string()
                }
                (_, _, true) => format!("(char *)&a{i}"),
                _ => format!("({})a{i}", Ct::of(*p).name()),
            };
            let _ = writeln!(pre, "  {} l{i} = {init};", Ct::of(*p).name());
            locals.push(Ct::of(*p));
        }
        for (k, l) in f.locals.iter().enumerate() {
            let i = f.params.len() + k;
            let zero = match l {
                VTy::F64 => "0.0",
                _ => "0",
            };
            let _ = writeln!(pre, "  {} l{i} = {zero};", Ct::of(*l).name());
            locals.push(Ct::of(*l));
        }
        let result = match (&struct_result, f.result) {
            (None, Some(r)) => Some(("rv".to_string(), Ct::of(r))),
            _ => None,
        };
        let mut t = Translator {
            m,
            fresh,
            locals,
            stack: Vec::new(),
            popped: Reads::default(),
            frames: vec![Frame {
                label: 0,
                is_loop: false,
                is_if: false,
                result: result.clone(),
                height: 0,
                used: false,
            }],
            temps: Vec::new(),
            out: String::new(),
            labels: 1,
            reachable: true,
            dead_depth: 0,
            after_nop: false,
            struct_result,
            result: result.as_ref().map(|(_, ct)| *ct),
            scratch: String::new(),
        };
        for op in f.ops {
            t.op(op)?;
        }
        if !t.frames.is_empty() {
            return Err(INTERNAL);
        }
        t.emit_return()?;
        let mut text = format!("{header}\n{{\n{pre}");
        if let Some((_, ct)) = &result {
            let _ = writeln!(text, "  {} rv;", ct.name());
        }
        for (k, ct) in t.temps.iter().enumerate() {
            let _ = writeln!(text, "  {} t{k};", ct.name());
        }
        text.push_str(&t.scratch);
        text.push_str(&t.out);
        text.push_str("}\n");
        Ok(text)
    }

    fn line(&mut self, s: &str) {
        self.out.push_str("  ");
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn pop(&mut self) -> Result<Val> {
        let v = self.stack.pop().ok_or(INTERNAL)?;
        self.popped.add(v.reads);
        Ok(v)
    }

    fn pop_as(&mut self, want: Ct) -> Result<String> {
        self.pop()?.operand(want)
    }

    /// Without parentheses: an argument or the right side of an assignment.
    fn pop_whole(&mut self, want: Ct) -> Result<String> {
        let v = self.pop()?;
        conv(&v.e, v.ct, want)
    }

    fn push(&mut self, e: String, ct: Ct, loose: bool) {
        let mut reads = core::mem::take(&mut self.popped);
        reads.depth += 1;
        self.stack.push(Val { e, ct, loose, reads });
        if reads.depth > MAX_DEPTH {
            self.spill(self.stack.len() - 1);
        }
    }

    fn push_load(&mut self, e: String, ct: Ct) {
        self.popped.mem = true;
        self.push(e, ct, false);
    }

    /// A call, which keeps its order with the other side effects.
    fn push_temp(&mut self, e: String, ct: Ct) {
        self.popped = Reads::default();
        let t = self.temps.len();
        self.temps.push(ct);
        self.line(&format!("t{t} = {e};"));
        self.stack.push(Val::atom(format!("t{t}"), ct));
    }

    fn push_const(&mut self, e: String, ct: Ct) {
        self.stack.push(Val::atom(e, ct));
    }

    fn push_local(&mut self, l: u32, ct: Ct) {
        let mut v = Val::atom(format!("l{l}"), ct);
        v.reads.locals = local_bit(l);
        self.stack.push(v);
    }

    fn spill(&mut self, i: usize) {
        let t = self.temps.len();
        let ct = self.stack[i].ct;
        self.temps.push(ct);
        let line = format!("t{t} = {};", self.stack[i].e);
        self.line(&line);
        self.stack[i] = Val::atom(format!("t{t}"), ct);
    }

    /// Evaluate the values that `changes` applies to before the next statement.
    fn spill_if(&mut self, changes: impl Fn(Reads) -> bool) {
        for i in 0..self.stack.len() {
            if changes(self.stack[i].reads) {
                self.spill(i);
            }
        }
    }

    fn settle(&mut self) {
        self.spill_if(Reads::any);
    }

    fn i32_bin(&mut self, loose: bool, f: impl FnOnce(&str, &str) -> String) -> Result<()> {
        let y = self.pop_as(Ct::I32)?;
        let x = self.pop_as(Ct::I32)?;
        self.push(f(&x, &y), Ct::I32, loose);
        Ok(())
    }

    fn f64_bin(&mut self, loose: bool, f: impl FnOnce(&str, &str) -> String) -> Result<()> {
        let (y, x) = match loose {
            true => (self.pop_as(Ct::F64)?, self.pop_as(Ct::F64)?),
            false => (self.pop_whole(Ct::F64)?, self.pop_whole(Ct::F64)?),
        };
        self.push(f(&x, &y), Ct::F64, loose);
        Ok(())
    }

    fn f64_un(&mut self, f: &str) -> Result<()> {
        let x = self.pop_whole(Ct::F64)?;
        self.push(format!("{f}({x})"), Ct::F64, false);
        Ok(())
    }

    fn cmp(&mut self, op: &str, unsigned: bool) -> Result<()> {
        let y = self.pop()?;
        let x = self.pop()?;
        let e = match (x.ct, y.ct) {
            (tx, ty) if tx.wide() && ty.wide() && matches!(op, "==" | "!=") => {
                format!("(uintptr_t)({}) {op} (uintptr_t)({})", x.e, y.e)
            }
            (tx, ty) if tx.wide() || ty.wide() => return Err(BAD_TYPE),
            (Ct::F64, Ct::F64) => format!("{} {op} {}", x.operand(Ct::F64)?, y.operand(Ct::F64)?),
            _ if unsigned => format!(
                "(uint32_t){} {op} (uint32_t){}",
                x.operand(Ct::I32)?,
                y.operand(Ct::I32)?
            ),
            _ => format!("{} {op} {}", x.operand(Ct::I32)?, y.operand(Ct::I32)?),
        };
        self.push(e, Ct::I32, true);
        Ok(())
    }

    fn add_sub(&mut self, op: &str) -> Result<()> {
        let y = self.pop()?;
        let x = self.pop()?;
        let (xo, yo) = (x.operand(x.ct)?, y.operand(y.ct)?);
        match (x.ct, y.ct) {
            // A word-sized count: C assumes that pointer arithmetic never gives null.
            (Ct::Ptr, Ct::I32) if op == "-" => {
                self.push(format!("(char *)((uintptr_t){xo} - (uintptr_t){yo})"), Ct::Ptr, false)
            }
            (Ct::Ptr, Ct::I32) => self.push(format!("{xo} + {yo}"), Ct::Ptr, true),
            (Ct::I32, Ct::Ptr) if op == "+" => self.push(format!("{yo} + {xo}"), Ct::Ptr, true),
            (w, Ct::I32) if w.wide() => self.push(format!("{xo} {op} ({})({})", w.name(), y.e), w, true),
            (Ct::I32, w) if w.wide() && op == "+" => self.push(format!("({})({}) + {yo}", w.name(), x.e), w, true),
            (Ct::I32, Ct::I32) => self.push(format!("(int32_t)((uint32_t){xo} {op} (uint32_t){yo})"), Ct::I32, false),
            _ => return Err(BAD_TYPE),
        }
        Ok(())
    }

    fn place(&mut self, ty: &str, off: u64) -> Result<String> {
        let a = self.pop_as(Ct::Ptr)?;
        Ok(match off {
            0 => format!("*({ty} *){a}"),
            _ => format!("*({ty} *)({a} + {off})"),
        })
    }

    fn load(&mut self, ty: &str, ct: Ct, off: u64) -> Result<()> {
        let p = self.place(ty, off)?;
        self.push_load(p, ct);
        Ok(())
    }

    fn store(&mut self, ty: &str, ct: Ct, off: u64) -> Result<()> {
        let v = self.pop_whole(ct)?;
        let p = self.place(ty, off)?;
        self.spill_if(|r| r.mem);
        self.line(&format!("{p} = {v};"));
        Ok(())
    }

    fn block_result(&mut self, bt: &we::BlockType) -> Result<Option<(String, Ct)>> {
        let ct = match bt {
            we::BlockType::Empty => return Ok(None),
            we::BlockType::Result(we::ValType::I32) => Ct::I32,
            we::BlockType::Result(we::ValType::F64) => Ct::F64,
            _ => return Err(UNSUPPORTED),
        };
        let t = self.temps.len();
        self.temps.push(ct);
        Ok(Some((format!("t{t}"), ct)))
    }

    fn new_frame(&mut self, bt: &we::BlockType, is_loop: bool, is_if: bool) -> Result<Frame> {
        let label = self.labels;
        self.labels += 1;
        Ok(Frame {
            label,
            is_loop,
            is_if,
            result: self.block_result(bt)?,
            height: self.stack.len(),
            used: false,
        })
    }

    /// The jump to the frame `depth` levels out; its result is the top of the
    /// stack, popped unless `keep`.
    fn branch(&mut self, depth: u32, keep: bool) -> Result<String> {
        let i = self.frames.len().checked_sub(1 + depth as usize).ok_or(INTERNAL)?;
        if self.frames[i].is_loop {
            return Ok(format!("goto L{}_top;", self.frames[i].label));
        }
        self.frames[i].used = true;
        let label = self.frames[i].label;
        let set = match self.frames[i].result.clone() {
            None => String::new(),
            Some((var, ct)) => {
                let v = match keep {
                    true => self.stack.last().cloned().ok_or(INTERNAL)?,
                    false => self.pop()?,
                };
                format!("{var} = {}; ", conv(&v.e, v.ct, ct)?)
            }
        };
        Ok(format!("{set}goto L{label}_end;"))
    }

    fn end(&mut self) -> Result<()> {
        let frame = self.frames.pop().ok_or(INTERNAL)?;
        if self.reachable
            && let Some((var, ct)) = &frame.result
        {
            let v = self.pop_whole(*ct)?;
            self.line(&format!("{var} = {v};"));
        }
        if frame.is_if {
            self.line("}");
        }
        if frame.used {
            self.line(&format!("L{}_end:;", frame.label));
        }
        self.stack.truncate(frame.height);
        if let Some((var, ct)) = frame.result {
            self.stack.push(Val::atom(var, ct));
        }
        self.reachable = true;
        Ok(())
    }

    fn emit_return(&mut self) -> Result<()> {
        let s = match (&self.struct_result, self.result) {
            (Some(_), _) => "return result;".to_string(),
            (None, Some(ct)) => format!("return {};", self.pop_whole(ct)?),
            (None, None) => "return;".to_string(),
        };
        self.line(&s);
        Ok(())
    }

    fn op(&mut self, op: &Op) -> Result<()> {
        let types: Vec<Ct> = self.stack.iter().rev().take(3).map(|v| v.ct).collect();
        self.op_inner(op).inspect_err(|e| {
            if *e == BAD_TYPE {
                crate::Codegen::lower::note_decline(|| format!("{op:?} on {types:?}"));
            }
        })
    }

    fn op_inner(&mut self, op: &Op) -> Result<()> {
        use we::Instruction as I;
        if !self.reachable {
            match op {
                Op::Wasm(I::Block(_) | I::Loop(_) | I::If(_)) => self.dead_depth += 1,
                Op::Wasm(I::TryTable(..) | I::Try(_)) => return Err(UNSUPPORTED),
                Op::Wasm(I::Else) if self.dead_depth == 0 => {
                    let frame = self.frames.last().ok_or(INTERNAL)?;
                    if !frame.is_if {
                        return Err(INTERNAL);
                    }
                    let height = frame.height;
                    self.line("} else {");
                    self.stack.truncate(height);
                    self.reachable = true;
                }
                Op::Wasm(I::End) if self.dead_depth == 0 => self.end()?,
                Op::Wasm(I::End) => self.dead_depth -= 1,
                _ => {}
            }
            return Ok(());
        }
        self.popped = Reads::default();
        let unlikely = core::mem::replace(&mut self.after_nop, matches!(op, Op::Wasm(I::Nop)));
        let i = match op {
            Op::Wasm(i) => i,
            Op::PtrLoad(off) => return self.load("omc_c_ptr", Ct::Ptr, u64::from(*off)),
            Op::PtrStore(off) => return self.store("omc_c_ptr", Ct::Ptr, u64::from(*off)),
            Op::CCall(f) => return self.c_call(f, None),
            Op::CCallPtr(f) => {
                let callee = self.pop_as(Ct::Ptr)?;
                let ty = prototype(&mut self.m.types, "(*)", &f.params, f.result, f.agg.as_deref(), false);
                return self.c_call(f, Some(format!("(({ty})(void *){callee})")));
            }
            Op::CStr(s) => {
                let mut bytes = s.as_bytes().to_vec();
                bytes.push(0);
                let c = self.m.constant(&bytes);
                self.push_const(c, Ct::Ptr);
                return Ok(());
            }
            Op::CInts(v) => {
                let c = self
                    .m
                    .constant(&v.iter().flat_map(|i| i.to_ne_bytes()).collect::<Vec<_>>());
                self.push_const(c, Ct::Ptr);
                return Ok(());
            }
            Op::CConst(bytes) => {
                let c = self.m.constant(bytes);
                self.push_const(c, Ct::Ptr);
                return Ok(());
            }
            Op::CArray(a) => {
                let name = self.m.array(a);
                self.push_const(format!("((char *)&{name})"), Ct::Ptr);
                return Ok(());
            }
            Op::CSymbol(name) => {
                self.fresh.data.push((name.to_string(), true));
                self.push_const(format!("((char *)&{name})"), Ct::Ptr);
                return Ok(());
            }
            Op::CNamed(name) => {
                self.fresh.data.push((name.to_string(), false));
                self.push_const(format!("((char *)&{name})"), Ct::Ptr);
                return Ok(());
            }
            Op::CSize(value) => {
                self.push_const(format!("((size_t){value}u)"), Ct::Size);
                return Ok(());
            }
            Op::CLong(value) => {
                self.push_const(format!("((long){value})"), Ct::Long);
                return Ok(());
            }
            Op::CFnAddr(f) => {
                self.fresh.prototypes.push(clone_fn(f));
                self.push_const(format!("((char *)(void *)&{})", f.name), Ct::Ptr);
                return Ok(());
            }
            Op::PtrIndex(scale) => {
                let index = self.pop()?;
                if index.ct == Ct::F64 {
                    return Err(BAD_TYPE);
                }
                let base = self.pop_as(Ct::Ptr)?;
                self.push(format!("{base} + (intptr_t)({}) * {scale}", index.e), Ct::Ptr, true);
                return Ok(());
            }
            Op::F64MulAdd(form) => {
                let mut v = [self.pop_as(Ct::F64)?, self.pop_as(Ct::F64)?, self.pop_as(Ct::F64)?];
                v.reverse();
                if form.addend_first {
                    v.rotate_left(1);
                }
                let [mut x, y, mut z] = v;
                if form.neg_product {
                    x = format!("-({x})");
                }
                if form.neg_addend {
                    z = format!("-({z})");
                }
                let e = format!("OMC_C_FMA({x}, {y}, {z})");
                self.push(e, Ct::F64, false);
                return Ok(());
            }
            Op::CScratch(size) => {
                let n = self.scratch.matches('\n').count();
                let _ = writeln!(self.scratch, "  uint64_t s{n}[{}];", (*size).max(8).div_ceil(8));
                self.push_const(format!("((char *)s{n})"), Ct::Ptr);
                return Ok(());
            }
            Op::CStatic(n) => {
                self.fresh.statics.push(*n);
                self.push_const(format!("((char *)&omc_c_static{n})"), Ct::Ptr);
                return Ok(());
            }
        };
        match i {
            I::Nop => {}
            I::Drop => {
                self.pop()?;
            }
            I::LocalGet(l) => {
                let ct = *self.locals.get(*l as usize).ok_or(INTERNAL)?;
                self.push_local(*l, ct);
            }
            I::LocalSet(l) | I::LocalTee(l) => {
                let ct = *self.locals.get(*l as usize).ok_or(INTERNAL)?;
                let v = self.pop_whole(ct)?;
                self.spill_if(|r| r.locals & local_bit(*l) != 0);
                self.line(&format!("l{l} = {v};"));
                if matches!(i, I::LocalTee(_)) {
                    self.push_local(*l, ct);
                }
            }
            I::I32Const(c) => self.push_const(format!("((int32_t){c})"), Ct::I32),
            I::F64Const(c) => {
                let v = f64::from_bits(c.bits());
                let e = match v {
                    v if v.is_nan() => "(0.0 / 0.0)".to_string(),
                    v if v.is_infinite() && v > 0.0 => "(1.0 / 0.0)".to_string(),
                    v if v.is_infinite() => "(-1.0 / 0.0)".to_string(),
                    v => format!("{v:e}"),
                };
                self.push_const(e, Ct::F64);
            }
            I::I32Add => self.add_sub("+")?,
            I::I32Sub => self.add_sub("-")?,
            I::I32Mul => self.i32_bin(false, |x, y| format!("(int32_t)((uint32_t){x} * (uint32_t){y})"))?,
            I::I32DivS => self.i32_bin(true, |x, y| format!("{x} / {y}"))?,
            I::I32RemS => self.i32_bin(true, |x, y| format!("{x} % {y}"))?,
            I::I32And => self.i32_bin(true, |x, y| format!("{x} & {y}"))?,
            I::I32Or => self.i32_bin(true, |x, y| format!("{x} | {y}"))?,
            I::I32Xor => self.i32_bin(true, |x, y| format!("{x} ^ {y}"))?,
            I::I32DivU => self.i32_bin(false, |x, y| format!("(int32_t)((uint32_t){x} / (uint32_t){y})"))?,
            I::I32RemU => self.i32_bin(false, |x, y| format!("(int32_t)((uint32_t){x} % (uint32_t){y})"))?,
            I::I32Shl => self.i32_bin(false, |x, y| format!("(int32_t)((uint32_t){x} << ({y} & 31))"))?,
            I::I32ShrS => self.i32_bin(true, |x, y| format!("{x} >> ({y} & 31)"))?,
            I::I32ShrU => self.i32_bin(false, |x, y| format!("(int32_t)((uint32_t){x} >> ({y} & 31))"))?,
            I::I32Eqz => {
                let x = self.pop()?;
                self.push(format!("!{}", x.operand(x.ct)?), Ct::I32, false);
            }
            I::I32Eq => self.cmp("==", false)?,
            I::I32Ne => self.cmp("!=", false)?,
            I::I32LtS => self.cmp("<", false)?,
            I::I32LeS => self.cmp("<=", false)?,
            I::I32GtS => self.cmp(">", false)?,
            I::I32GeS => self.cmp(">=", false)?,
            I::I32LtU => self.cmp("<", true)?,
            I::I32LeU => self.cmp("<=", true)?,
            I::I32GtU => self.cmp(">", true)?,
            I::I32GeU => self.cmp(">=", true)?,
            I::F64Add => self.f64_bin(true, |x, y| format!("{x} + {y}"))?,
            I::F64Sub => self.f64_bin(true, |x, y| format!("{x} - {y}"))?,
            I::F64Mul => self.f64_bin(true, |x, y| format!("{x} * {y}"))?,
            I::F64Div => self.f64_bin(true, |x, y| format!("{x} / {y}"))?,
            I::F64Min => self.f64_bin(false, |x, y| format!("fmin({x}, {y})"))?,
            I::F64Max => self.f64_bin(false, |x, y| format!("fmax({x}, {y})"))?,
            I::F64Copysign => self.f64_bin(false, |x, y| format!("copysign({x}, {y})"))?,
            I::F64Neg => self.f64_un("-")?,
            I::F64Abs => self.f64_un("fabs")?,
            I::F64Sqrt => self.f64_un("sqrt")?,
            I::F64Floor => self.f64_un("floor")?,
            I::F64Ceil => self.f64_un("ceil")?,
            I::F64Trunc => self.f64_un("trunc")?,
            I::F64Nearest => self.f64_un("nearbyint")?,
            I::F64Eq => self.cmp("==", false)?,
            I::F64Ne => self.cmp("!=", false)?,
            I::F64Lt => self.cmp("<", false)?,
            I::F64Le => self.cmp("<=", false)?,
            I::F64Gt => self.cmp(">", false)?,
            I::F64Ge => self.cmp(">=", false)?,
            I::F64ConvertI32S => {
                let x = self.pop_as(Ct::I32)?;
                self.push(format!("(double){x}"), Ct::F64, false);
            }
            I::F64ConvertI32U => {
                let x = self.pop_as(Ct::I32)?;
                self.push(format!("(double)(uint32_t){x}"), Ct::F64, false);
            }
            I::I32TruncF64S | I::I32TruncSatF64S => {
                let x = self.pop_whole(Ct::F64)?;
                self.push(format!("omc_c_trunc_sat({x})"), Ct::I32, false);
            }
            I::Select => {
                let c = self.pop_as(Ct::I32)?;
                let y = self.pop()?;
                let x = self.pop()?;
                if x.ct != y.ct {
                    return Err(BAD_TYPE);
                }
                let e = format!("{c} ? {} : {}", x.operand(x.ct)?, y.operand(y.ct)?);
                self.push(e, x.ct, true);
            }
            I::F64Load(m) => self.load("omc_c_f64", Ct::F64, m.offset)?,
            I::I32Load(m) => self.load("omc_c_i32", Ct::I32, m.offset)?,
            I::I32Load8U(m) => self.load("omc_c_u8", Ct::I32, m.offset)?,
            I::F64Store(m) => self.store("omc_c_f64", Ct::F64, m.offset)?,
            I::I32Store(m) => self.store("omc_c_i32", Ct::I32, m.offset)?,
            I::Block(bt) => {
                self.settle();
                let frame = self.new_frame(bt, false, false)?;
                self.frames.push(frame);
            }
            I::Loop(bt) => {
                self.settle();
                let frame = self.new_frame(bt, true, false)?;
                self.line(&format!("L{}_top:;", frame.label));
                self.frames.push(frame);
            }
            I::If(bt) => {
                let c = self.pop_whole(Ct::I32)?;
                self.settle();
                let frame = self.new_frame(bt, false, true)?;
                match unlikely {
                    true => self.line(&format!("if (OMC_C_UNLIKELY({c})) {{")),
                    false => self.line(&format!("if ({c}) {{")),
                }
                self.frames.push(frame);
            }
            I::Else => {
                let frame = self.frames.last().ok_or(INTERNAL)?;
                if !frame.is_if {
                    return Err(INTERNAL);
                }
                let (height, result) = (frame.height, frame.result.clone());
                if let Some((var, ct)) = result {
                    let v = self.pop_whole(ct)?;
                    self.line(&format!("{var} = {v};"));
                }
                self.line("} else {");
                self.stack.truncate(height);
            }
            I::End => self.end()?,
            I::Br(depth) => {
                let s = self.branch(*depth, false)?;
                self.line(&s);
                self.reachable = false;
            }
            I::BrIf(depth) => {
                let c = self.pop_whole(Ct::I32)?;
                self.settle();
                let s = self.branch(*depth, true)?;
                self.line(&format!("if ({c}) {{ {s} }}"));
            }
            I::Return => {
                self.emit_return()?;
                self.reachable = false;
            }
            I::Unreachable => {
                self.line("abort();");
                self.reachable = false;
            }
            I::Call(index) => {
                let (name, params, _) = BUILTINS.get(*index as usize).ok_or_else(|| {
                    crate::Codegen::lower::note_decline(|| "call of a wasm function".to_string());
                    UNSUPPORTED
                })?;
                let f = CFn {
                    name: std::borrow::Cow::Borrowed(name),
                    params: vec![VTy::F64; params.len()].into(),
                    result: Some(VTy::F64),
                    agg: None,
                };
                self.c_call(&f, None)?;
            }
            other => {
                crate::Codegen::lower::note_decline(|| {
                    let text = format!("{other:?}");
                    text.split(['(', ' ', '{']).next().unwrap_or_default().to_string()
                });
                return Err(UNSUPPORTED);
            }
        }
        Ok(())
    }

    /// A call of `f`, or of the function pointer `callee` of its type.
    fn c_call(&mut self, f: &CFn, callee: Option<String>) -> Result<()> {
        let agg = f.agg.as_deref();
        let struct_result = agg
            .and_then(|a| a.result.as_ref())
            .map(|r| agg_type(&mut self.m.types, r));
        let mut args = Vec::with_capacity(f.params.len());
        for (i, p) in f.params.iter().enumerate().rev() {
            let by_value = agg.and_then(|a| a.params.get(i)).and_then(|s| s.as_ref());
            let arg = match (by_value, known_param(&f.name, i)) {
                (Some(s), _) => {
                    let t = agg_type(&mut self.m.types, s);
                    format!("*({t} *)({})", self.pop_whole(Ct::Ptr)?)
                }
                (None, Some(ct)) => self.pop_whole(ct)?,
                (None, None) => self.pop_whole(Ct::of(*p))?,
            };
            args.push(arg);
        }
        args.reverse();
        self.spill_if(|r| r.mem);
        let callee = match callee {
            Some(c) => c,
            None => {
                self.fresh.prototypes.push(clone_fn(f));
                f.name.to_string()
            }
        };
        let first = usize::from(struct_result.is_some());
        let call = format!("{callee}({})", args[first..].join(", "));
        match (&struct_result, f.result) {
            (Some(s), _) => {
                let dest = &args[0];
                self.line(&format!("*({s} *)({dest}) = {call};"));
            }
            (None, Some(r)) => self.push_temp(call, Ct::of(r)),
            (None, None) => self.line(&format!("{call};")),
        }
        Ok(())
    }
}

fn clone_fn(f: &CFn) -> CFn {
    CFn {
        name: f.name.clone(),
        params: f.params.clone(),
        result: f.result,
        agg: f.agg.as_ref().map(Arc::clone),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use we::Instruction as I;

    #[test]
    fn count_of_a_loop_is_not_a_pointer_difference() {
        let ops: Vec<Op> = [I::LocalGet(0), I::I32Const(1), I::I32Sub, I::LocalSet(0), I::End]
            .into_iter()
            .map(Op::Wasm)
            .collect();
        let def = Def {
            name: "f",
            params: &[VTy::Ptr],
            result: None,
            locals: &[],
            ops: &ops,
            agg: None,
        };
        let mut module = CModule::new();
        module.define(&[def]).unwrap();
        assert!(module.body.contains("(uintptr_t)l0 - "), "{}", module.body);
    }
}
