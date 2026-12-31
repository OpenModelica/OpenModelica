//! The buffers of the C code generator.

use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_ast::Absyn::Path;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_dump::ExpressionBasics;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCode;
use openmodelica_text_writer::{TextWriter, cat};
use openmodelica_util::{Error, Flags, System};
use std::borrow::Cow;

pub(crate) type W = TextWriter;
/// The text of a name or a type, which is often a constant.
pub(crate) type Str = Cow<'static, str>;

/// The buffers for what the code of an expression or a statement needs in its
/// function.
pub(crate) struct Decls<'a> {
    /// Declarations at the start of the function.
    pub vars: &'a mut W,
    /// Code at the end of the function that frees them.
    pub frees: &'a mut W,
    /// Definitions before the function.
    pub aux: &'a mut W,
}

impl<'a> Decls<'a> {
    pub fn new(vars: &'a mut W, frees: &'a mut W, aux: &'a mut W) -> Self {
        Decls { vars, frees, aux }
    }
}

/// The buffers of `Decls` for a new function.
pub(crate) struct Locals {
    pub vars: W,
    pub frees: W,
    pub aux: W,
}

impl Default for Locals {
    fn default() -> Self {
        Locals {
            vars: W::buffer(),
            frees: W::buffer(),
            aux: W::buffer(),
        }
    }
}

impl Locals {
    pub fn d(&mut self) -> Decls<'_> {
        Decls::new(&mut self.vars, &mut self.frees, &mut self.aux)
    }
}

/// Reports an error in the code generation. The text makes the C code fail to
/// compile if the error message is lost.
#[track_caller]
pub(crate) fn error(msg: &str) -> Result<String> {
    let loc = std::panic::Location::caller();
    let info = metamodelica::SourceInfo {
        fileName: ArcStr::from(loc.file()),
        isReadOnly: false,
        lineNumberStart: loc.line() as i32,
        columnNumberStart: loc.column() as i32,
        lineNumberEnd: loc.line() as i32,
        columnNumberEnd: loc.column() as i32,
        lastModification: metamodelica::OrderedFloat(0.0),
    };
    Error::addInternalError(ArcStr::from(msg), info.clone())?;
    Ok(cat!("\n#error \"", Error::infoStr(&info)?, " ", msg, "\"\n"))
}

/// The elements of a list of the length N.
pub(crate) fn elems<T: Clone, const N: usize>(l: &List<T>) -> Option<[&T; N]> {
    let mut it = l.iter();
    let mut r = [None; N];
    for e in &mut r {
        *e = Some(it.next()?);
    }
    if it.next().is_some() {
        return None;
    }
    Some(r.map(|e| e.unwrap()))
}

pub(crate) fn any<T>(items: impl IntoIterator<Item = T>, mut f: impl FnMut(T) -> Result<bool>) -> Result<bool> {
    for item in items {
        if f(item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn dot_path(path: &Path) -> String {
    let mut s = String::new();
    U::push_dot_path(&mut s, path);
    s
}

pub(crate) fn symbol_name(prefix: &str, name: &str) -> String {
    cat!(prefix, "_", name)
}

pub(crate) fn model_name_prefix(sc: &SimCode::SimCode) -> ArcStr {
    System::makeC89Identifier(sc.fileNamePrefix.clone())
}

pub(crate) fn function_name_part(name: &str) -> ArcStr {
    let name = if name.starts_with('\'') {
        name.replace('_', "__")
    } else {
        name.replace('.', "_").replace('_', "__")
    };
    System::unquoteIdentifier(name.into())
}

/// The path with underscores between the components. Dots in a component
/// become underscores, except in a quoted one: there they are part of the
/// name and unquoteIdentifier replaces them.
pub(crate) fn underscore_path(mut path: &Path) -> String {
    let mut s = String::new();
    loop {
        match path {
            Path::QUALIFIED { name, path: p } => {
                s.push_str(&function_name_part(name));
                s.push('_');
                path = p;
            }
            Path::IDENT { name } => {
                s.push_str(&function_name_part(name));
                return s;
            }
            Path::FULLYQUALIFIED { path: p } => path = p,
        }
    }
}

/// A member of a record in C.
pub(crate) fn record_member(record: &str, name: &ArcStr) -> String {
    cat!(record, "._", System::unquoteIdentifier(name.clone()))
}

pub(crate) fn flag(f: &Flags::DebugFlag) -> Result<bool> {
    Flags::isSet(f.clone())
}

pub(crate) fn config_bool(f: &Flags::ConfigFlag) -> Result<bool> {
    Flags::with_config(f, |d| match d {
        Flags::FlagData::BOOL_FLAG { data } => Ok(*data),
        _ => Err("not a Boolean flag"),
    })
}

pub(crate) fn config_int(f: &Flags::ConfigFlag) -> Result<i32> {
    Flags::getConfigInt(f.clone())
}

/// Whether a String flag has this value.
pub(crate) fn config_is(f: &Flags::ConfigFlag, value: &str) -> Result<bool> {
    Flags::with_config(f, |d| match d {
        Flags::FlagData::STRING_FLAG { data } => Ok(data == value),
        _ => Err("not a String flag"),
    })
}

pub(crate) fn config_string(f: &Flags::ConfigFlag) -> Result<ArcStr> {
    Flags::getConfigString(f.clone())
}

pub(crate) fn exp_str(e: &Ref<DAE::Exp>) -> Result<ArcStr> {
    ExpressionBasics::dumpExpStr(e.clone(), arcstr::literal!("\""))
}
