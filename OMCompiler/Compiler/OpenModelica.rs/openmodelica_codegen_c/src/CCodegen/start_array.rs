//! Start attributes of whole arrays.

use super::prelude::*;

/// A whole-array start attribute whose dimension is not constant, so it was not expanded into one
/// term per element. The start values live one per scalar VarsData entry, not contiguously like
/// the value slots, so there is no first element to build the array from: gather them instead.
pub(crate) fn start_array_gather(
    w: &mut W,
    cr: &Ref<Cr>,
    ty: &str,
    arr: &str,
    ndims: &str,
    dims: &str,
    d: &mut Decls,
) -> Result<()> {
    let idx = temp_decl("modelica_integer", d)?;
    wr!(w;
        "alloc_", ty, "_array(&", arr, ", ", ndims, ", ", dims, ");\n"
        "for (", &idx, " = 0; ", &idx, " < base_array_nr_of_elements(", arr, "); ", &idx, "++) {\n"
    );
    w.try_indent(2, |w| {
        if ty == "string" {
            wr!(w;
                "omc_string_store(((modelica_string*)", arr, ".data) + ", &idx, ", ",
                start_array_element(cr, ty, &idx)?, ");"
            );
        } else {
            wr!(w;
                "((modelica_", ty, "*)", arr, ".data)[", &idx, "] = ", start_array_element(cr, ty, &idx)?, ";"
            );
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("}\n");
    Ok(())
}

/// The dual of start_array_gather. Each scalar owns its start attribute, so there is no array to
/// copy into: write them one at a time.
pub(crate) fn start_array_scatter(w: &mut W, cr: &Ref<Cr>, ty: &str, arr: &str, d: &mut Decls) -> Result<()> {
    let idx = temp_decl("modelica_integer", d)?;
    wr!(w;
        start_array_scatter_ensure_size(cr, ty, arr)?, SNL,
        "for (", &idx, " = 0; ", &idx, " < base_array_nr_of_elements(", arr, "); ", &idx, "++) {\n"
    );
    w.try_indent(2, |w| {
        if ty == "string" {
            wr!(w;
                "omc_string_store(&(", start_array_element(cr, ty, &idx)?, "), ((modelica_string*)", arr, ".data)[",
                &idx, "]);"
            );
        } else {
            wr!(w; start_array_element(cr, ty, &idx)?, " = ((modelica_", ty, "*)", arr, ".data)[", &idx, "];");
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("}\n");
    Ok(())
}

/// The start attribute of an array variable might only hold a broadcast value or the values of an
/// inner dimension. Before start values of the whole array are written into it, it has to hold
/// one element per array element.
pub(crate) fn start_array_ensure_size(cr: &Ref<Cr>) -> Result<String> {
    if !Types::getDimensionSizes(&CR::crefTypeFull(&CR::crefStripSubs(&CR::popCref(cr.clone()))?)?)?.is_empty() {
        let simvar = U::cref2simvar(CR::crefStripSubs(&CR::popCref(cr.clone()))?, &U::getSimCode()?)?;
        let ty = cref_short_type(&simvar.name)?;
        match &*ty {
            "real" | "integer" | "boolean" => {
                let size = if U::isSymbolicArrayVar(&simvar)? {
                    var_size_runtime(&simvar)?
                } else {
                    type_size_runtime(&CR::crefTypeFull(&CR::crefStripSubs(&CR::popCref(cr.clone()))?)?)?
                };
                Ok(cat!(
                    &ty,
                    "_array_ensure_size(&",
                    var_attributes(&simvar, "")?,
                    ".start, ",
                    &size,
                    ");"
                ))
            }
            _ => Ok(String::new()),
        }
    } else {
        Ok(String::new())
    }
}

/// The number of elements of an array variable at runtime (resizable arrays).
pub(crate) fn var_size_runtime(var: &Ref<SimVar>) -> Result<String> {
    let mut pre = W::buffer();
    let mut l = Locals::default();
    Ok(cat!(
        "(",
        dae_exp(
            &U::simVarSizeExp(var)?,
            &SimCodeFunction::contextSimulationNonDiscrete(),
            &mut pre,
            &mut l.d()
        )?,
        ")"
    ))
}

/// The number of elements of an array type at runtime.
pub(crate) fn type_size_runtime(ty: &Ref<T>) -> Result<String> {
    let mut pre = W::buffer();
    let mut l = Locals::default();
    Ok(cat!(
        "(",
        dae_exp(
            &U::typeSizeExp(ty)?,
            &SimCodeFunction::contextSimulationNonDiscrete(),
            &mut pre,
            &mut l.d()
        )?,
        ")"
    ))
}

/// Without --simCodeScalarize the array is one VarsData entry. Its start attribute may hold a
/// single value for all elements (each), so it gets one per element before they are written.
pub(crate) fn start_array_scatter_ensure_size(cr: &Ref<Cr>, ty: &str, arr: &str) -> Result<String> {
    let sim_code = U::getSimCode()?;
    if !sim_code.scalarized {
        if ty != "string" {
            let simvar = U::cref2simvar(CR::crefStripSubs(&CR::popCref(cr.clone()))?, &U::getSimCode()?)?;
            Ok(cat!(
                ty,
                "_array_ensure_size(&data->modelData->",
                var_array_name(&simvar)?,
                "Data[",
                simvar.index,
                "].attribute.start, base_array_nr_of_elements(",
                arr,
                "));"
            ))
        } else {
            Ok(String::new())
        }
    } else {
        Ok(String::new())
    }
}

/// Element `idx`'s start attribute. With --simCodeScalarize the array's elements are consecutive
/// VarsData entries, each holding its own. Without, the array is one entry whose start attribute
/// holds one value per element, or a single value for all of them (each).
pub(crate) fn start_array_element(cr: &Ref<Cr>, ty: &str, idx: &str) -> Result<String> {
    let simvar = U::cref2simvar(CR::crefStripSubs(&CR::popCref(cr.clone()))?, &U::getSimCode()?)?;
    if simvar.index < 0 {
        error(&cat!(
            "startArrayElement got negative index=",
            simvar.index,
            " for ",
            U::cref_str(&simvar.name)?
        ))
    } else {
        let sim_code = U::getSimCode()?;
        if !sim_code.scalarized {
            let entry = cat!(
                "data->modelData->",
                var_array_name(&simvar)?,
                "Data[",
                simvar.index,
                "].attribute.start"
            );
            Ok(cat!(
                "((modelica_",
                ty,
                "*)(",
                &entry,
                ".data))[(",
                idx,
                ") % base_array_nr_of_elements(",
                &entry,
                ")]"
            ))
        } else {
            let entry = cat!(
                "data->modelData->",
                var_array_name(&simvar)?,
                "Data[",
                simvar.index,
                " + ",
                idx,
                "].attribute.start"
            );
            Ok(cat!("((modelica_", ty, "*)(", &entry, ".data))[0]"))
        }
    }
}
