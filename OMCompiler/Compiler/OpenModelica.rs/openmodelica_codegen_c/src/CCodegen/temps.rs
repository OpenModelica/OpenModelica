//! Temporary variables and their reference counts.

use super::prelude::*;

pub(crate) fn add_roots_temp_array() -> Result<String> {
    let tmp_tick_maximum = System::tmpTickMaximum(1);
    match tmp_tick_maximum {
        0 => Ok(String::new()),
        _ => Ok(cat!(
            "modelica_metatype tmpMeta[",
            tmp_tick_maximum,
            "] __attribute__((unused)) = {0};"
        )),
    }
}

pub(crate) fn modelica_line(w: &mut W, info: &SourceInfo) -> Result<()> {
    if !info.fileName.as_str().is_empty() {
        if flag(&Flags::GEN_DEBUG_SYMBOLS)? {
            wr!(w; "/*#modelicaLine ", Error::infoStr(info)?, "*/\n");
        }
    }
    Ok(())
}

pub(crate) fn end_modelica_line(w: &mut W) -> Result<()> {
    if flag(&Flags::GEN_DEBUG_SYMBOLS)? {
        w.lit("/*#endModelicaLine*/\n");
    }
    Ok(())
}

pub(crate) fn temp_decl(ty: &str, d: &mut Decls) -> Result<String> {
    let mut new_var = W::buffer();
    match ty {
        "modelica_metatype" | "metamodelica_string" | "metamodelica_string_const" => {
            let new_var_ix = cat!("tmpMeta", System::tmpTick());
            wr!(d.vars; "modelica_metatype ", &new_var_ix, ";\n");
            wr!(new_var; &new_var_ix);
        }
        _ => {
            let new_var_ix = cat!("tmp", System::tmpTick());
            wr!(d.vars; ty, " ", &new_var_ix, rc_zero_init(ty)?, ";\n");
            rc_release(d.frees, ty, &new_var_ix)?;
            wr!(new_var; &new_var_ix);
        }
    }
    Ok(new_var.str().to_string())
}

/// A parallel body (an OpenCL kernel) has no _return: to jump to.
pub(crate) fn error_check(w: &mut W, ctx: &Context) -> Result<()> {
    if !matches!(ctx, Context::FUNCTION_CONTEXT { is_parallel: true, .. }) {
        w.lit("OMC_ERROR_CHECK();\n");
    }
    Ok(())
}

/// How a temporary of this C type is released, or "" for one that owns nothing. An array is
/// always safe: base_array_s.owns_data answers at run time whether the buffer is its own.
/// modelica_metatype is not: the slot may hold an immediate or a borrowed reference.
pub(crate) fn rc_kind(ty: &str) -> Result<&'static str> {
    match ty {
        "modelica_string" => Ok("string"),
        "string_array" => Ok("stringArray"),
        "real_array" | "integer_array" | "boolean_array" | "base_array_t" => Ok("array"),
        "index_spec_t" => Ok("indexSpec"),
        // ParModelica's device arrays are OpenCL buffers, which are not counted.
        _ => Ok(if ty.starts_with("device_") {
            ""
        } else if let Some(record) = ty.strip_suffix("_array").filter(|r| !r.contains("_array")) {
            // A record array is a base_array_t too, but its elements own what their members own.
            if F::isTrivialRecord(ArcStr::from(record)) {
                "array"
            } else {
                "recordArray"
            }
        } else if F::isTrivialRecord(ArcStr::from(ty)) {
            ""
        } else if !is_record_c_type(ty) {
            ""
        } else {
            "record"
        }),
    }
}

/// A record's C type is the underscore_path of its Modelica path. Everything else the generator
/// declares is modelica_*, a ParModelica array or a C spelling with a space, a star or angle
/// brackets. record_create_from_vars_def asks the same question before it writes a counted
/// member.
pub(crate) fn is_record_c_type(ty: &str) -> bool {
    !["modelica_", "device_", "local_", " ", "*", "<", ":"]
        .iter()
        .any(|s| ty.contains(s))
        && !matches!(
            ty,
            "int" | "bool" | "double" | "string" | "state" | "cl_kernel" | "index_spec_t"
        )
}

/// Emitted into varFrees at the declaration and replayed at _return:.
pub(crate) fn rc_release(w: &mut W, ty: &str, name: &str) -> Result<()> {
    match rc_kind(ty)? {
        "string" => {
            wr!(w; "omc_string_move(&", name, ", NULL);\n");
        }
        "stringArray" => {
            wr!(w; "omc_string_array_release(&", name, ");\n");
        }
        "array" => {
            wr!(w; "omc_array_release(&", name, ");\n");
        }
        "indexSpec" => {
            wr!(w; "omc_index_spec_release(&", name, ");\n");
        }
        "record" | "recordArray" => {
            wr!(w; ty, "_release(", name, ");\n");
        }
        _ => {}
    }
    Ok(())
}

/// One more owner of what the slot holds.
pub(crate) fn rc_retain(w: &mut W, ty: &str, name: &str) -> Result<()> {
    match rc_kind(ty)? {
        "string" => {
            wr!(w; "omc_string_retain(", name, ");\n");
        }
        "stringArray" | "array" | "recordArray" => {
            wr!(w; "omc_array_retain(&", name, ");\n");
        }
        "record" => {
            wr!(w; ty, "_retain(", name, ");\n");
        }
        _ => {}
    }
    Ok(())
}

/// Hands what the slot holds to whoever took it, so the release finds nothing.
pub(crate) fn rc_disown(w: &mut W, ty: &str, name: &str) -> Result<()> {
    match rc_kind(ty)? {
        "string" => {
            wr!(w; "omc_string_disown(", name, ");\n");
        }
        "stringArray" | "array" | "recordArray" => {
            wr!(w; "omc_array_disown(&", name, ");\n");
        }
        "record" => {
            wr!(w; ty, "_disown(", name, ");\n");
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn rc_array_retain(w: &mut W, ty: &str, name: &str) -> Result<()> {
    match rc_kind(ty)? {
        "stringArray" | "array" | "recordArray" => {
            wr!(w; NL, "omc_array_retain(&", name, ");");
        }
        _ => {}
    }
    Ok(())
}

/// The caller takes the output, so clear the local before the frees run.
pub(crate) fn rc_retain_out(w: &mut W, var: &Ref<Variable>) -> Result<()> {
    if let Variable::VARIABLE { .. } = &**var {
        rc_disown(w, &var_type(var)?, &fun_arg_name(var)?)?;
    }
    Ok(())
}

/// The C type of a call result that carries a reference, else "".
pub(crate) fn rc_call_result_type(ty: &Ref<T>) -> Result<Str> {
    match &**ty {
        T::T_TUPLE { types, .. } if let Some(t) = types.iter().next() => rc_call_result_type(t),
        T::T_STRING { .. } => Ok((if rc_kind("modelica_string")?.is_empty() {
            ""
        } else {
            "modelica_string"
        })
        .into()),
        T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            ..
        } => {
            let rec_ty = exp_type_modelica(ty)?;
            if !rc_kind(&rec_ty)?.is_empty() {
                Ok(rec_ty)
            } else {
                Ok("".into())
            }
        }
        _ => {
            if Expression::isArrayType(ty) {
                let arr_ty = exp_type_array(ty)?;
                if !rc_kind(&arr_ty)?.is_empty() {
                    Ok(arr_ty)
                } else {
                    Ok("".into())
                }
            } else {
                Ok("".into())
            }
        }
    }
}

/// Lhs takes a reference to rhs, which the frame that produced it still owns. A record shares its
/// members here; <R>_copy is the value copy.
pub(crate) fn rc_assign_retain(w: &mut W, ty: &str, lhs: &str, rhs: &str) -> Result<()> {
    match rc_kind(ty)? {
        "string" => {
            wr!(w; "omc_string_store(&", lhs, ", ", rhs, ");\n");
            Ok(())
        }
        "stringArray" | "array" | "recordArray" | "record" => {
            wr!(w; @rc_release(ty, lhs), lhs, " = ", rhs, ";\n");
            rc_retain(w, ty, lhs)
        }
        _ => {
            wr!(w; lhs, " = ", rhs, ";\n");
            Ok(())
        }
    }
}

/// <type>_array_create, with the sizes in a local next to the wrapper instead of a heap block.
pub(crate) fn array_view(
    w: &mut W,
    ty: &str,
    wrapper_array: &str,
    data: &str,
    ndims: i32,
    dims: &str,
    var_decls: &mut W,
) -> Result<()> {
    if ndims == 0 {
        wr!(w;
            @rc_release_before(&cat!(ty, "_array"), wrapper_array), ty, "_array_create(&", wrapper_array, ", ",
            data, ", 0);\n"
        );
    } else {
        wr!(var_decls;
            "struct ", wrapper_array, "_dims_s { mmc_uint_t rc; _index_t d[", ndims, "]; } ", wrapper_array,
            "_dims;\n"
        );
        wr!(w;
            @rc_release_before(&cat!(ty, "_array"), wrapper_array), wrapper_array, "_dims = (struct ",
            wrapper_array, "_dims_s){OMC_RC_IMMORTAL, {", dims, "}};\n",
            wrapper_array, " = (", ty, "_array){.ndims = ", ndims, ", .dim_size = ", wrapper_array,
            "_dims.d, .data = ", data, ", .flexible = 0, .owns_data = 0};\n"
        );
    }
    Ok(())
}

/// alloc_<type>_array(ptr, ndims, dims), without varargs for Real, Integer, Boolean and String
/// elements.
pub(crate) fn array_alloc(ty: &str, ptr: &str, ndims: i32, dims: &str) -> Result<String> {
    match ty {
        "real" | "integer" | "boolean" | "string" => {
            if ndims == 0 {
                Ok(cat!("alloc_", ty, "_array(", ptr, ", 0);"))
            } else {
                Ok(cat!(
                    "omc_array_alloc_dims(",
                    ptr,
                    ", ",
                    ndims,
                    ", (const _index_t[]){",
                    dims,
                    "}, sizeof(modelica_",
                    ty,
                    "));"
                ))
            }
        }
        _ => Ok(cat!("alloc_", ty, "_array(", ptr, ", ", ndims, ", ", dims, ");")),
    }
}

/// A temporary in a loop is re-evaluated each pass but declared once, so what it held has to go
/// before it is built over. Only valid on a zeroed temp_decl.
pub(crate) fn rc_release_before(w: &mut W, ty: &str, name: &str) -> Result<()> {
    rc_release(w, ty, name)
}

/// Checks that the operands of an element-wise operation have the same size, when that is not
/// known at compile time.
pub(crate) fn array_size_check(w: &mut W, exp: &Ref<E>, e1: &str, e2: &str, ctx: &Context) -> Result<()> {
    if let E::BINARY { exp1, exp2, .. } = &**exp {
        if !Expression::sameArraySize(exp1.clone(), exp2.clone())? {
            wr!(w;
                "check_base_array_same_size(threadData, ", e1, ", ", e2, ", \"",
                Util::escapeModelicaStringToCString(exp_str(exp)?), "\");\n",
                @error_check(ctx)
            );
        }
    }
    Ok(())
}

/// Array, after call wrote an element-wise operation into it. array is the fresh result of
/// another such operation, which nothing else reads, see SimCodeCodegenUtil.isInPlaceArrayOp.
pub(crate) fn in_place_array(call: &str, array: &str, pre: &mut W) -> Result<String> {
    wr!(pre; call, ";\n");
    Ok(array.to_string())
}

/// An array built as an rvalue would have no owner to release it.
pub(crate) fn rc_spill_array(ty: &str, call: &str, pre: &mut W, d: &mut Decls) -> Result<String> {
    let tvar = temp_decl(ty, d)?;
    wr!(pre; @rc_release_before(ty, &tvar), &tvar, " = ", call, ";\n");
    Ok(tvar)
}

/// Released on every exit path, including one taken before it is assigned.
pub(crate) fn rc_zero_init(ty: &str) -> Result<&'static str> {
    match rc_kind(ty)? {
        "" => Ok(""),
        "string" => Ok(" = NULL"),
        // A record without members is an aggregate without elements, where {0} is an error.
        "record" => Ok(" = {}"),
        _ => Ok(" = {0}"),
    }
}

/// rc_zero_init as a statement, for a slot that is declared elsewhere.
pub(crate) fn rc_zero_assign(w: &mut W, ty: &str, name: &str) -> Result<()> {
    if rc_kind(ty)? == "string" {
        wr!(w; name, " = NULL;\n");
    }
    Ok(())
}

pub(crate) fn temp_decl_array(ty: &str, len: &str, elts: &str, var_decls: &mut W) -> Result<String> {
    let new_var_ix = cat!("tmp", System::tmpTick());
    wr!(var_decls; ty, " ", &new_var_ix, "[", len, "] = {", elts, "};\n");
    Ok(new_var_ix)
}

pub(crate) fn temp_decl_zero(ty: &str, var_decls: &mut W) -> Result<String> {
    let mut new_var = W::buffer();
    match ty {
        "modelica_metatype" | "metamodelica_string" | "metamodelica_string_const" => {
            let new_var_ix = cat!("tmpMeta", System::tmpTick());
            wr!(var_decls; "modelica_metatype ", &new_var_ix, ";\n");
            wr!(new_var; &new_var_ix);
        }
        _ => {
            let new_var_ix = cat!("tmp", System::tmpTick());
            wr!(var_decls; ty, " ", &new_var_ix, " = 0;\n");
            wr!(new_var; &new_var_ix);
        }
    }
    Ok(new_var.str().to_string())
}
