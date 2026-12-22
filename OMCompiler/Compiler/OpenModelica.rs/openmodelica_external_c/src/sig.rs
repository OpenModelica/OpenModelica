//! Frontend-free wasm-signature types shared by the function codegen and the
//! simulation host: how a Modelica value type maps to wasm value types and to
//! its text encoding, plus the external-"C" call shape.

use std::sync::Arc;

use arcstr::ArcStr;
use wasm_encoder as we;

pub use openmodelica_sim_meta::WTy;

pub trait WTyVal {
    fn val(self) -> we::ValType;
}
impl WTyVal for WTy {
    fn val(self) -> we::ValType {
        match self {
            WTy::I32 => we::ValType::I32,
            WTy::F64 => we::ValType::F64,
        }
    }
}

/// One Modelica value type, as the wasm-jit models it. It tells apart what the
/// wasm value type cannot: an `i32` is an Integer, a Boolean or a pointer.
///
/// Scalars map to a wasm value type ([`SigTy::wty`]); the other types are
/// pointers to C's data types in linear memory. Modelica arrays are
/// rectangular, so `Array` carries the scalar element type and the rank.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SigTy {
    Int,
    Real,
    Bool,
    /// A `modelica_string`.
    Str,
    /// A `base_array_t` of `elem` with `rank` dimensions.
    Array {
        elem: Arc<SigTy>,
        rank: u32,
    },
    /// A record. `path` is the record's class name (for `Values.RECORD`);
    /// `fields` are its components in declaration order (name + type).
    Record {
        path: ArcStr,
        fields: Arc<Vec<(ArcStr, SigTy)>>,
    },
    /// An external object or another C pointer.
    Ptr,
    /// A function reference (`function f(w=3)`). The signature is what the
    /// holder may call, fixing the `call_indirect` type at every call site.
    Func {
        params: Arc<Vec<SigTy>>,
        results: Arc<Vec<SigTy>>,
    },
}

impl SigTy {
    /// Append this type's text encoding to `out` (for the natives table).
    /// Scalars are a single
    /// letter; a rank-`k` array is `k` `'['`s followed by its scalar element
    /// encoding (e.g. `"[R"` for `Real[:]`, `"[[I"` for `Integer[:,:]`). The
    /// `'['` prefix lets the reader consume one whole type without separators.
    pub fn write_code(&self, out: &mut String) {
        match self {
            SigTy::Int => out.push('I'),
            SigTy::Real => out.push('R'),
            SigTy::Bool => out.push('B'),
            SigTy::Str => out.push('S'),
            SigTy::Array { elem, rank } => {
                for _ in 0..*rank {
                    out.push('[');
                }
                elem.write_code(out);
            }
            // `{path;name:code;name:code…}` — a record, brace-delimited so the
            // reader can consume one whole (possibly nested) record type. Names
            // and dotted paths never contain `{};:` so those are safe delimiters.
            SigTy::Record { path, fields } => {
                out.push('{');
                out.push_str(path);
                for (name, code) in fields.iter() {
                    out.push(';');
                    out.push_str(name);
                    out.push(':');
                    code.write_code(out);
                }
                out.push('}');
            }
            SigTy::Ptr => out.push('P'),
            // `<params|results>` — a function reference, angle-delimited so the
            // reader can consume one whole (possibly nested) signature.
            SigTy::Func { params, results } => {
                out.push('<');
                for p in params.iter() {
                    p.write_code(out);
                }
                out.push('|');
                for r in results.iter() {
                    r.write_code(out);
                }
                out.push('>');
            }
        }
    }
    pub fn wty(&self) -> WTy {
        match self {
            SigTy::Real => WTy::F64,
            _ => WTy::I32,
        }
    }
    /// Whether this is a String, array, record or function reference rather
    /// than a scalar.
    pub fn is_heap(&self) -> bool {
        matches!(
            self,
            SigTy::Str | SigTy::Array { .. } | SigTy::Record { .. } | SigTy::Func { .. }
        )
    }
}

#[derive(Clone)]
pub struct FnSig {
    pub params: Vec<SigTy>,
    pub results: Vec<SigTy>,
}

/// The calling convention of an external function's `extArgs`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExtLang {
    /// `external "C"` / `external "builtin"`: scalars by value, arrays row-major.
    C,
    /// `external "FORTRAN 77"`: every argument by reference, arrays column-major.
    Fortran77,
}

/// The C-call shape of an external function. `args` is the C argument list in
/// `extArgs` order, each flagged as an `_Out_` pointer or not; `ret` is the C
/// return-value type (`None` for a `void` function).
#[derive(Clone)]
pub struct ExtCallSig {
    /// The linker symbol; already `_`-suffixed for [`ExtLang::Fortran77`].
    pub name: String,
    pub lang: ExtLang,
    pub args: Vec<(SigTy, bool)>,
    /// Per argument: a C input scalar passed by pointer, as a protected variable
    /// is (MLS 3.7, section 12.9.1). Empty when there is none.
    pub by_ref: Vec<bool>,
    pub ret: Option<SigTy>,
    /// The function carried no `Include`, so a unit calling it must declare it
    /// itself (C's `extFunDef`).
    pub declare: bool,
}

impl ExtCallSig {
    /// Whether input argument `j` of type `ty` goes as a pointer to a cell that
    /// holds its value: every FORTRAN 77 scalar, and a `by_ref` C scalar.
    pub fn passes_by_ref(&self, j: usize, ty: &SigTy) -> bool {
        matches!(ty, SigTy::Real | SigTy::Int | SigTy::Bool)
            && (self.lang == ExtLang::Fortran77 || self.by_ref.get(j) == Some(&true))
    }
    /// An `_Out_` scalar or String, which the callee writes through a pointer.
    fn as_result(ty: &SigTy, is_out: bool) -> bool {
        is_out && !matches!(ty, SigTy::Array { .. })
    }
    /// The signature of a [`ExtLang::Fortran77`] import: every argument by
    /// reference, and only a function's return value (`DLANGE`) as a result.
    pub fn wasm_sig_f77_shared(&self) -> FnSig {
        FnSig {
            params: vec![SigTy::Ptr; self.args.len()],
            results: self.ret.iter().cloned().collect(),
        }
    }
    /// The signature of a C import: the C prototype itself, which is what a
    /// library beside the model exports. An `_Out_`
    /// scalar or String is a pointer to a cell the generated code allocates and
    /// reads back, a `by_ref` scalar one it fills; only the C return value comes
    /// back as a result.
    pub fn wasm_sig_c_shared(&self) -> FnSig {
        let mut params: Vec<SigTy> = self
            .args
            .iter()
            .enumerate()
            .map(|(j, (t, is_out))| {
                if Self::as_result(t, *is_out) || self.passes_by_ref(j, t) {
                    SigTy::Ptr
                } else {
                    t.clone()
                }
            })
            .collect();
        let mut results: Vec<SigTy> = self.ret.iter().cloned().collect();
        // A struct returned by value: through an `sret` pointer ahead of the
        // arguments, or as the scalar of its single member.
        if let Some(ret @ SigTy::Record { .. }) = &self.ret {
            results.clear();
            match abi_of(ret) {
                Abi::Indirect => params.insert(0, SigTy::Ptr),
                Abi::Scalar(leaf) => results.push(leaf),
                Abi::Dropped => {}
            }
        }
        FnSig { params, results }
    }
}

/// How the wasm C ABI passes a value.
pub enum Abi {
    /// No members: no argument, no result.
    Dropped,
    /// A struct with exactly one member passes and returns as that member,
    /// recursively: clang lowers `struct One { double x; } f(double)` to
    /// `(f64) -> f64`.
    Scalar(SigTy),
    /// By pointer; a return value gets a prepended `sret` pointer.
    Indirect,
}

pub fn abi_of(t: &SigTy) -> Abi {
    match t {
        SigTy::Record { fields, .. } => match fields.len() {
            0 => Abi::Dropped,
            1 => abi_of(&fields[0].1),
            _ => Abi::Indirect,
        },
        other => Abi::Scalar(other.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ModelicaRandom_xorshift64star(const int*, int*, double*)` and a String
    /// result: the C prototype.
    #[test]
    fn c_import_is_the_c_prototype() {
        let ints = SigTy::Array {
            elem: Arc::new(SigTy::Int),
            rank: 1,
        };
        let sig = ExtCallSig {
            name: "ModelicaRandom_xorshift64star".into(),
            lang: ExtLang::C,
            args: vec![(ints.clone(), false), (ints.clone(), true), (SigTy::Real, true)],
            by_ref: Vec::new(),
            ret: None,
            declare: false,
        };
        let shared = sig.wasm_sig_c_shared();
        assert_eq!(shared.params, vec![ints.clone(), ints, SigTy::Ptr]);
        assert!(shared.results.is_empty());

        let ret = ExtCallSig {
            name: "ModelicaStrings_substring".into(),
            lang: ExtLang::C,
            args: vec![(SigTy::Str, false), (SigTy::Int, false), (SigTy::Int, false)],
            by_ref: Vec::new(),
            ret: Some(SigTy::Str),
            declare: false,
        };
        assert_eq!(ret.wasm_sig_c_shared().params, vec![SigTy::Str, SigTy::Int, SigTy::Int]);
        assert_eq!(ret.wasm_sig_c_shared().results, vec![SigTy::Str]);
    }

    /// `void f(double *y, int *n)` with `n` protected: a value in, not a result.
    #[test]
    fn by_ref_scalar_is_an_input_pointer() {
        let reals = SigTy::Array {
            elem: Arc::new(SigTy::Real),
            rank: 1,
        };
        let sig = ExtCallSig {
            name: "f".into(),
            lang: ExtLang::C,
            args: vec![(reals.clone(), true), (SigTy::Int, false)],
            by_ref: vec![false, true],
            ret: None,
            declare: false,
        };
        assert!(sig.passes_by_ref(1, &SigTy::Int) && !sig.passes_by_ref(0, &reals));
        assert_eq!(sig.wasm_sig_c_shared().params, vec![reals, SigTy::Ptr]);
        assert!(sig.wasm_sig_c_shared().results.is_empty());
    }

    /// FORTRAN 77: every argument by reference.
    #[test]
    fn fortran_passes_everything_by_reference() {
        let sig = ExtCallSig {
            name: "dlange_".into(),
            lang: ExtLang::Fortran77,
            args: vec![(SigTy::Str, false), (SigTy::Int, false), (SigTy::Real, true)],
            by_ref: Vec::new(),
            ret: Some(SigTy::Real),
            declare: false,
        };
        assert_eq!(sig.wasm_sig_f77_shared().params, vec![SigTy::Ptr; 3]);
        assert_eq!(sig.wasm_sig_f77_shared().results, vec![SigTy::Real]);
    }
}
