//! Shared literals.

use super::prelude::*;

pub(crate) fn literal_exp_const(w: &mut W, lit: &Ref<E>, litindex: i32) -> Result<()> {
    let name = cat!("_OMC_LIT", litindex);
    let tmp = cat!("_OMC_LIT_STRUCT", litindex);
    match &**lit {
        E::RECORD { exps, ty, .. } => {
            let mut pre = W::buffer();
            let mut l = Locals::default();
            let elements = join(exps.iter(), ", ", |e| {
                dae_exp(e, &SimCodeFunction::contextOther(), &mut pre, &mut l.d())
            })?;
            wr!(w;
                "#if (defined(__clang__)  && __clang_major__ >= 17) || (defined(__GNUC__) && __GNUC__ >= 8)\n"
                "static const ", exp_type_flag(ty, 2)?, " ", &name, " = {", &elements, "};\n"
                "#else\n"
                "/* handle joke compilers */\n"
                "#define ", &name, " (", exp_type_flag(ty, 2)?, "){", &elements, "}\n"
                "#endif"
            );
        }
        E::SCONST { string } => {
            let escstr = Util::escapeModelicaStringToCString(string.clone());
            wr!(w;
                "#define ", &name, "_data \"", &escstr, "\"\n"
                "static const OMC_DEFSTRINGLIT(", &tmp, ",", System::unescapedStringLength(escstr.clone()), ",",
                &name, "_data);\n"
                "#define ", &name, " OMC_REFSTRINGLIT(", &tmp, ")"
            );
        }
        // dim_size is released whatever owns_data says, so its count is immortal.
        E::MATRIX { ty, .. } if let T::T_ARRAY { .. } = &**ty => {
            let ndim = Types::getDimensionSizes(ty)?.len();
            let dims = join(Types::getDimensionSizes(ty)?.iter(), ", ", |dim| Ok(istr(*dim)))?;
            let data = join(Expression::flattenArrayExpToList(lit.clone()).iter(), ", ", |exp| {
                literal_exp_const_array_val(exp)
            })?;
            wr!(w;
                "static struct { mmc_uint_t rc; _index_t d[", ndim, "]; } ", &name,
                "_dims_lit = { OMC_RC_IMMORTAL, {", &dims, "} };\n"
                "#define ", &name, "_dims (", &name, "_dims_lit.d)\n"
            );
            if data.is_empty() {
                wr!(w;
                    "#if (defined(__clang__)  && __clang_major__ >= 17) || (defined(__GNUC__) && __GNUC__ >= 8)\n"
                    "static base_array_t const ", &name, " = {\n",
                    in 2 { ndim, ", ", &name, "_dims, (void*) 0, (modelica_boolean) 0\n" },
                    "};\n"
                    "#else\n"
                    "/* handle joke compilers */\n"
                    "#define ", &name, " (base_array_t){", ndim, ", ", &name,
                    "_dims, (void*) 0, (modelica_boolean) 0}\n"
                    "#endif"
                );
            } else {
                wr!(w;
                    "static const ", exp_type_flag(ty, 2)?, " ", &name, "_data[] = {", &data, "};\n"
                    "#if (defined(__clang__)  && __clang_major__ >= 17) || (defined(__GNUC__) && __GNUC__ >= 8)\n"
                    "static ", exp_type_flag(ty, 4)?, " const ", &name, " = {\n",
                    in 2 { ndim, ", ", &name, "_dims, (void*) ", &name, "_data, (modelica_boolean) 0\n" },
                    "};\n"
                    "#else\n"
                    "/* handle joke compilers */\n"
                    "#define ", &name, " (base_array_t){", ndim, ", ", &name, "_dims, (void*) ", &name,
                    "_data, (modelica_boolean) 0}\n"
                    "#endif"
                );
            }
        }
        E::ARRAY { ty, .. } if let T::T_ARRAY { .. } = &**ty => {
            let ndim = Types::getDimensionSizes(ty)?.len();
            let dims = join(Types::getDimensionSizes(ty)?.iter(), ", ", |dim| Ok(istr(*dim)))?;
            let data = join(Expression::flattenArrayExpToList(lit.clone()).iter(), ", ", |exp| {
                literal_exp_const_array_val(exp)
            })?;
            wr!(w;
                "static struct { mmc_uint_t rc; _index_t d[", ndim, "]; } ", &name,
                "_dims_lit = { OMC_RC_IMMORTAL, {", &dims, "} };\n"
                "#define ", &name, "_dims (", &name, "_dims_lit.d)\n"
            );
            if data.is_empty() {
                wr!(w;
                    "#if (defined(__clang__)  && __clang_major__ >= 17) || (defined(__GNUC__) && __GNUC__ >= 8)\n"
                    "static base_array_t const ", &name, " = {\n",
                    in 2 { ndim, ", ", &name, "_dims, (void*) 0, (modelica_boolean) 0\n" },
                    "};\n"
                    "#else\n"
                    "/* handle joke compilers */\n"
                    "#define ", &name, " (base_array_t){", ndim, ", ", &name,
                    "_dims, (void*) 0, (modelica_boolean) 0}\n"
                    "#endif"
                );
            } else {
                wr!(w;
                    "static const ", exp_type_flag(ty, 2)?, " ", &name, "_data[] = {", &data, "};\n"
                    "#if (defined(__clang__)  && __clang_major__ >= 17) || (defined(__GNUC__) && __GNUC__ >= 8)\n"
                    "static ", exp_type_flag(ty, 4)?, " const ", &name, " = {\n",
                    in 2 { ndim, ", ", &name, "_dims, (void*) ", &name, "_data, (modelica_boolean) 0\n" },
                    "};\n"
                    "#else\n"
                    "/* handle joke compilers */\n"
                    "#define ", &name, " (base_array_t){", ndim, ", ", &name, "_dims, (void*) ", &name,
                    "_data, (modelica_boolean) 0}\n"
                    "#endif"
                );
            }
        }
        E::BOX { exp } if let E::RCONST { real } = &**exp => {
            wr!(w;
                "static const OMC_DEFREALLIT(", &tmp, ",", realString(*real), ");\n"
                "#define ", &name, " OMC_REFREALLIT(", &tmp, ")"
            );
        }
        _ => {
            wr!(w; error(&cat!("literalExpConst failed: ", exp_str(lit)?))?);
        }
    }
    Ok(())
}

pub(crate) fn literal_exp_const_array_val(lit: &Ref<E>) -> Result<String> {
    match &**lit {
        E::SCONST { string } => Ok(cat!("\"", Util::escapeModelicaStringToCString(string.clone()), "\"")),
        E::ICONST { integer } => Ok(istr(*integer)),
        E::BCONST { bool } => Ok(bool_str_c(*bool)?.to_string()),
        E::RCONST { real } => Ok(realString(*real).to_string()),
        E::ENUM_LITERAL { index, .. } => Ok(istr(*index)),
        E::SHARED_LITERAL { index, .. } => Ok(cat!("_OMC_LIT", *index)),
        _ => error(&cat!("literalExpConstArrayVal failed: ", exp_str(lit)?)),
    }
}
