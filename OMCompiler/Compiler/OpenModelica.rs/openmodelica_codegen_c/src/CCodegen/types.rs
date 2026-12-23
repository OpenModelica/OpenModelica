//! The C types of variables and expressions.

use super::prelude::*;

pub(crate) fn var_type(var: &Ref<Variable>) -> Result<Str> {
    match &**var {
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::NON_PARALLEL { .. },
            instDims,
            ty,
            ..
        } => {
            if instDims.is_empty() {
                exp_type_array_if(ty)
            } else {
                exp_type_array(ty)
            }
        }
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            ..
        } if let T::T_ARRAY { .. } = &**ty => Ok(cat!("device_", exp_type_array(ty)?).into()),
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            instDims,
            ty,
            ..
        } => {
            if instDims.is_empty() {
                exp_type_array_if(ty)
            } else {
                Ok(cat!("device_", exp_type_array(ty)?).into())
            }
        }
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARLOCAL { .. },
            ..
        } if let T::T_ARRAY { .. } = &**ty => Ok(cat!("device_local_", exp_type_array(ty)?).into()),
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::PARLOCAL { .. },
            instDims,
            ty,
            ..
        } => {
            if instDims.is_empty() {
                exp_type_array_if(ty)
            } else {
                Ok(cat!("device_local_", exp_type_array(ty)?).into())
            }
        }
        _ => Ok("".into()),
    }
}

pub(crate) fn var_type_boxed(var: &Ref<Variable>) -> Result<&'static str> {
    match &**var {
        Variable::VARIABLE { .. } => Ok("modelica_metatype"),
        Variable::FUNCTION_PTR { .. } => Ok("modelica_fnptr"),
    }
}

/// The type of the first output as the unboxed prototype returns it: var_type has no FUNCTION_PTR
/// case, so it alone would declare the variable typeless.
pub(crate) fn ret_var_type(var: &Ref<Variable>) -> Result<Str> {
    match &**var {
        Variable::VARIABLE { .. } => var_type(var),
        Variable::FUNCTION_PTR { .. } => Ok("modelica_fnptr".into()),
    }
}

/// Picks the fixed-arity element accessor for a fully subscripted 1-D or 2-D array. The variadic
/// one walks a va_list on every access but is the only one that expands its subscripts just once.
pub(crate) fn array_get_suffix(array_type: &Ref<T>, subs: &List<Ref<Sub>>) -> Result<&'static str> {
    if let T::T_ARRAY { dims, .. } = &**array_type {
        if dims.len() == subs.len() && !unsafe_subs(subs)? {
            match subs.len() {
                1 => Ok("1"),
                2 => Ok("2"),
                _ => Ok(""),
            }
        } else {
            Ok("")
        }
    } else {
        Ok("")
    }
}

/// Whether it is not safe to expand one of the subscripts more than once.
pub(crate) fn unsafe_subs(subs: &List<Ref<Sub>>) -> Result<bool> {
    any(subs.iter(), |sub| match &**sub {
        Sub::INDEX { exp } => Expression::containsAnyCall(exp.clone()),
        _ => Ok(true),
    })
}

pub(crate) fn exp_type_short(ty: &Ref<T>) -> Result<Str> {
    match &**ty {
        T::T_INTEGER { .. } => Ok("integer".into()),
        T::T_REAL { .. } => Ok("real".into()),
        T::T_STRING { .. } => Ok("string".into()),
        T::T_BOOL { .. } => Ok("boolean".into()),
        T::T_ENUMERATION { .. } => Ok("integer".into()),
        T::T_SUBTYPE_BASIC { complexType, .. } => exp_type_short(complexType),
        T::T_ARRAY { ty, .. } => exp_type_short(ty),
        T::T_COMPLEX {
            complexClassType: State::EXTERNAL_OBJ { .. },
            ..
        } => Ok("complex".into()),
        T::T_COMPLEX { complexClassType, .. } => {
            Ok(underscore_path(&ClassInfUtil::getStateName(complexClassType)).into())
        }
        T::T_METAPOLYMORPHIC { .. } | T::T_METABOXED { .. } => Ok("metatype".into()),
        T::T_FUNCTION { .. } | T::T_FUNCTION_REFERENCE_FUNC { .. } | T::T_FUNCTION_REFERENCE_VAR { .. } => {
            Ok("fnptr".into())
        }
        T::T_UNKNOWN { .. } => Ok("real /* assuming real for unknown type! */".into()),
        T::T_ANYTYPE { .. } => Ok("complex".into()),
        _ => Ok(error(&cat!("expTypeShort: ", TypesDump::unparseType(ty.clone())?))?.into()),
    }
}

pub(crate) fn mmc_type_short(ty: &Ref<T>) -> Result<Str> {
    match &**ty {
        T::T_INTEGER { .. } => Ok("integer".into()),
        T::T_REAL { .. } => Ok("real".into()),
        T::T_STRING { .. } => Ok("string".into()),
        T::T_BOOL { .. } | T::T_ENUMERATION { .. } => Ok("integer".into()),
        T::T_ARRAY { .. } => Ok("array".into()),
        T::T_METAPOLYMORPHIC { .. } | T::T_METABOXED { .. } => Ok("metatype".into()),
        T::T_FUNCTION_REFERENCE_VAR { .. } => Ok("fnptr".into()),
        T::T_COMPLEX { .. } => Ok("metatype".into()),
        _ => Ok(error(&cat!("mmcTypeShort:ERROR ", TypesDump::unparseType(ty.clone())?))?.into()),
    }
}

pub(crate) fn exp_type(ty: &Ref<T>, array: bool) -> Result<Str> {
    match array {
        true => exp_type_array(ty),
        false => exp_type_modelica(ty),
    }
}

pub(crate) fn exp_type_modelica(ty: &Ref<T>) -> Result<Str> {
    exp_type_flag(ty, 2)
}

pub(crate) fn exp_type_array(ty: &Ref<T>) -> Result<Str> {
    exp_type_flag(ty, 3)
}

pub(crate) fn exp_type_array_if(ty: &Ref<T>) -> Result<Str> {
    exp_type_flag(ty, 4)
}

pub(crate) fn exp_type_from_exp_short(exp: &Ref<E>) -> Result<Str> {
    exp_type_from_exp_flag(exp, 1)
}

pub(crate) fn exp_type_from_exp_modelica(exp: &Ref<E>) -> Result<Str> {
    exp_type_from_exp_flag(exp, 2)
}

pub(crate) fn exp_type_from_exp_array(exp: &Ref<E>) -> Result<Str> {
    exp_type_from_exp_flag(exp, 3)
}

pub(crate) fn exp_type_from_exp_array_if(exp: &Ref<E>) -> Result<Str> {
    exp_type_from_exp_flag(exp, 4)
}

pub(crate) fn exp_type_flag(ty: &Ref<T>, flag_: i32) -> Result<Str> {
    match flag_ {
        1 => exp_type_short(ty),
        2 => {
            if let T::T_COMPLEX {
                complexClassType: State::EXTERNAL_OBJ { .. },
                ..
            } = &**ty
            {
                Ok(cat!("modelica_", exp_type_short(ty)?).into())
            } else if let T::T_COMPLEX { complexClassType, .. } = &**ty {
                Ok(underscore_path(&ClassInfUtil::getStateName(complexClassType)).into())
            } else if let T::T_ARRAY { ty: t, .. } = &**ty
                && let T::T_COMPLEX { .. } = &**t
            {
                exp_type_short(t)
            } else {
                Ok(cat!("modelica_", exp_type_short(ty)?).into())
            }
        }
        3 => Ok(cat!(exp_type_short(ty)?, "_array").into()),
        4 => {
            if let T::T_ARRAY { ty, .. } = &**ty {
                Ok(cat!(exp_type_short(ty)?, "_array").into())
            } else {
                exp_type_flag(ty, 2)
            }
        }
        8 => match &**ty {
            T::T_ARRAY { ty, .. } => Ok(cat!(exp_type_flag(ty, 8)?, "*").into()),
            T::T_INTEGER { .. } | T::T_BOOL { .. } => Ok("int".into()),
            T::T_REAL { .. } => Ok("double".into()),
            T::T_STRING { .. } => Ok("const char*".into()),
            T::T_SUBTYPE_BASIC { complexType, .. } => Ok(cat!(exp_type_flag(complexType, 8)?, "*").into()),
            _ => Ok(error(&cat!(
                "I do not know the external type of ",
                TypesDump::unparseType(ty.clone())?
            ))?
            .into()),
        },
        _ => Ok("".into()),
    }
}

pub(crate) fn exp_type_from_exp_flag(exp: &Ref<E>, flag_: i32) -> Result<Str> {
    match &**exp {
        E::ICONST { .. } => match flag_ {
            8 => Ok("int".into()),
            1 => Ok("integer".into()),
            _ => Ok("modelica_integer".into()),
        },
        E::RCONST { .. } => match flag_ {
            1 => Ok("real".into()),
            _ => Ok("modelica_real".into()),
        },
        E::SCONST { .. } => match flag_ {
            1 => Ok("string".into()),
            _ => Ok("modelica_string".into()),
        },
        E::BCONST { .. } => match flag_ {
            1 => Ok("boolean".into()),
            _ => Ok("modelica_boolean".into()),
        },
        E::ENUM_LITERAL { .. } => match flag_ {
            8 => Ok("int".into()),
            1 => Ok("integer".into()),
            _ => Ok("modelica_integer".into()),
        },
        E::BINARY { operator, .. }
        | E::UNARY { operator, .. }
        | E::LBINARY { operator, .. }
        | E::LUNARY { operator, .. } => exp_type_from_op_flag(operator, flag_),
        E::RELATION { .. } => match flag_ {
            1 => Ok("boolean".into()),
            _ => Ok("modelica_boolean".into()),
        },
        E::IFEXP { expThen, .. } => exp_type_from_exp_flag(expThen, flag_),
        E::CALL { attr, .. } => exp_type_flag(&attr.ty, flag_),
        E::RECORD { ty, .. }
        | E::ARRAY { ty, .. }
        | E::MATRIX { ty, .. }
        | E::RANGE { ty, .. }
        | E::CAST { ty, .. }
        | E::TSUB { ty, .. }
        | E::CREF { ty, .. } => exp_type_flag(ty, flag_),
        E::ASUB { .. } | E::REDUCTION { .. } | E::SIZE { .. } => {
            exp_type_flag(&Expression::r#typeof(exp.clone())?, flag_)
        }
        E::RSUB { ix: -1, ty, .. } => exp_type_flag(ty, flag_),
        E::METARECORDCALL { .. } | E::RSUB { .. } | E::BOX { .. } => match flag_ {
            1 => Ok("metatype".into()),
            _ => Ok("modelica_metatype".into()),
        },
        E::UNBOX { ty, .. } => exp_type_flag(ty, flag_),
        E::SHARED_LITERAL { exp, .. } => exp_type_from_exp_flag(exp, flag_),
        _ => Ok(error(&cat!("expTypeFromExpFlag(flag=", flag_, "):", exp_str(exp)?))?.into()),
    }
}

pub(crate) fn exp_type_from_op_flag(op: &Op, flag_: i32) -> Result<Str> {
    match op {
        Op::ADD { ty }
        | Op::SUB { ty }
        | Op::MUL { ty }
        | Op::DIV { ty }
        | Op::POW { ty, .. }
        | Op::UMINUS { ty }
        | Op::UMINUS_ARR { ty }
        | Op::ADD_ARR { ty }
        | Op::SUB_ARR { ty }
        | Op::MUL_ARR { ty }
        | Op::DIV_ARR { ty }
        | Op::MUL_ARRAY_SCALAR { ty }
        | Op::ADD_ARRAY_SCALAR { ty }
        | Op::SUB_SCALAR_ARRAY { ty }
        | Op::MUL_SCALAR_PRODUCT { ty }
        | Op::MUL_MATRIX_PRODUCT { ty }
        | Op::DIV_ARRAY_SCALAR { ty }
        | Op::DIV_SCALAR_ARRAY { ty }
        | Op::POW_ARRAY_SCALAR { ty, .. }
        | Op::POW_SCALAR_ARRAY { ty, .. }
        | Op::POW_ARR { ty }
        | Op::POW_ARR2 { ty, .. }
        | Op::LESS { ty }
        | Op::LESSEQ { ty }
        | Op::GREATER { ty }
        | Op::GREATEREQ { ty }
        | Op::EQUAL { ty }
        | Op::NEQUAL { ty } => exp_type_flag(ty, flag_),
        Op::AND { .. } | Op::OR { .. } | Op::NOT { .. } => match flag_ {
            1 => Ok("boolean".into()),
            _ => Ok("modelica_boolean".into()),
        },
        _ => Ok(error("expTypeFromOpFlag:ERROR")?.into()),
    }
}
