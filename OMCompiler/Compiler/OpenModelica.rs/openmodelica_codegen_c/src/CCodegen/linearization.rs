//! The linear model.

use super::prelude::*;

pub(crate) fn function_linear_model(w: &mut W, model_info: &SimCode::ModelInfo, prefix: &str) -> Result<()> {
    let matrix_a = gen_matrix(
        "A",
        "n",
        "n",
        model_info.varInfo.numStateVars,
        model_info.varInfo.numStateVars,
    )?;
    let matrix_b = gen_matrix(
        "B",
        "n",
        "m",
        model_info.varInfo.numStateVars,
        model_info.varInfo.numInVars,
    )?;
    let matrix_c = gen_matrix(
        "C",
        "p",
        "n",
        model_info.varInfo.numOutVars,
        model_info.varInfo.numStateVars,
    )?;
    let matrix_d = gen_matrix(
        "D",
        "p",
        "m",
        model_info.varInfo.numOutVars,
        model_info.varInfo.numInVars,
    )?;
    let matrix_cz = gen_matrix(
        "Cz",
        "nz",
        "n",
        model_info.varInfo.numAlgVars,
        model_info.varInfo.numStateVars,
    )?;
    let matrix_dz = gen_matrix(
        "Dz",
        "nz",
        "m",
        model_info.varInfo.numAlgVars,
        model_info.varInfo.numInVars,
    )?;
    let vector_x = gen_vector("x", "n", model_info.varInfo.numStateVars, 0)?;
    let vector_u = gen_vector("u", "m", model_info.varInfo.numInVars, 1)?;
    let vector_y = gen_vector("y", "p", model_info.varInfo.numOutVars, 2)?;
    let vector_z = gen_vector("z", "nz", model_info.varInfo.numAlgVars, 2)?;
    let var_name_x = text(|w| get_var_name_c(w, &model_info.vars.stateVars, "x"))?;
    let var_name_u = text(|w| get_var_name_c(w, &model_info.vars.inputVars, "u"))?;
    let var_name_y = text(|w| get_var_name_c(w, &model_info.vars.outputVars, "y"))?;
    let var_name_z = text(|w| get_var_name_c(w, &model_info.vars.algVars, "z"))?;
    wr!(w;
        "const char *", symbol_name(prefix, "linear_model_frame"), "(void)\n"
        "{\n",
        in 2 {
            "return \"model linearized_model \\\"", prefix, "\\\"\\n\"\n"
            "\"  parameter Integer n = ", model_info.varInfo.numStateVars, " \\\"number of states\\\";\\n\"\n"
            "\"  parameter Integer m = ", model_info.varInfo.numInVars, " \\\"number of inputs\\\";\\n\"\n"
            "\"  parameter Integer p = ", model_info.varInfo.numOutVars, " \\\"number of outputs\\\";\\n\"\n"
            "\"\\n\"\n"
            "\"  parameter Real x0[n] = %s;\\n\"\n"
            "\"  parameter Real u0[m] = %s;\\n\"\n"
            "\"\\n\"\n",
            &matrix_a, SNL,
            &matrix_b, SNL,
            &matrix_c, SNL,
            &matrix_d, SNL,
            "\"\\n\"\n",
            &vector_x, SNL,
            &vector_u, SNL,
            &vector_y, SNL,
            "\"\\n\"\n",
            &var_name_x, SNL,
            &var_name_u, SNL,
            &var_name_y, SNL,
            "\"equation\\n\"\n"
            "\"  der(x) = A * x + B * u;\\n\"\n"
            "\"  y = C * x + D * u;\\n\"\n"
            "\"end linearized_model;\\n\";\n"
        },
        "}\n"
        "const char *", symbol_name(prefix, "linear_model_datarecovery_frame"), "(void)\n"
        "{\n",
        in 2 {
            "return \"model linearized_model \\\"", prefix, "\\\"\\n\"\n"
            "\"  parameter Integer n = ", model_info.varInfo.numStateVars, " \\\"number of states\\\";\\n\"\n"
            "\"  parameter Integer m = ", model_info.varInfo.numInVars, " \\\"number of inputs\\\";\\n\"\n"
            "\"  parameter Integer p = ", model_info.varInfo.numOutVars, " \\\"number of outputs\\\";\\n\"\n"
            "\"  parameter Integer nz = ", model_info.varInfo.numAlgVars, " \\\"data recovery variables\\\";\\n\"\n"
            "\"\\n\"\n"
            "\"  parameter Real x0[n] = %s;\\n\"\n"
            "\"  parameter Real u0[m] = %s;\\n\"\n"
            "\"  parameter Real z0[nz] = %s;\\n\"\n"
            "\"\\n\"\n",
            &matrix_a, SNL,
            &matrix_b, SNL,
            &matrix_c, SNL,
            &matrix_d, SNL,
            &matrix_cz, SNL,
            &matrix_dz, SNL,
            "\"\\n\"\n",
            &vector_x, SNL,
            &vector_u, SNL,
            &vector_y, SNL,
            &vector_z, SNL,
            "\"\\n\"\n",
            &var_name_x, SNL,
            &var_name_u, SNL,
            &var_name_y, SNL,
            &var_name_z, SNL,
            "\"equation\\n\"\n"
            "\"  der(x) = A * x + B * u;\\n\"\n"
            "\"  y = C * x + D * u;\\n\"\n"
            "\"  z = Cz * x + Dz * u;\\n\"\n"
            "\"end linearized_model;\\n\";\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn function_linear_model_matlab(w: &mut W, model_info: &SimCode::ModelInfo, prefix: &str) -> Result<()> {
    let matrix_a = gen_matrix_matlab(
        "A",
        "n",
        "n",
        model_info.varInfo.numStateVars,
        model_info.varInfo.numStateVars,
    )?;
    let matrix_b = gen_matrix_matlab(
        "B",
        "n",
        "m",
        model_info.varInfo.numStateVars,
        model_info.varInfo.numInVars,
    )?;
    let matrix_c = gen_matrix_matlab(
        "C",
        "p",
        "n",
        model_info.varInfo.numOutVars,
        model_info.varInfo.numStateVars,
    )?;
    let matrix_d = gen_matrix_matlab(
        "D",
        "p",
        "m",
        model_info.varInfo.numOutVars,
        model_info.varInfo.numInVars,
    )?;
    wr!(w;
        "const char *", symbol_name(prefix, "linear_model_frame"), "(void)\n"
        "{\n"
        "  return \"function [A, B, C, D, stateVars, inputVars, outputVars] = linearized_model()\\n\"\n",
        in 2 {
            "\"%% ", prefix, "\\n\"\n"
            "\"%% der(x) = A * x + B * u\\n\"\n"
            "\"%% y = C * x + D * u\\n\"\n"
            "\"  n = ", model_info.varInfo.numStateVars, "; %% number of states\\n\"\n"
            "\"  m = ", model_info.varInfo.numInVars, "; %% number of inputs\\n\"\n"
            "\"  p = ", model_info.varInfo.numOutVars, "; %% number of outputs\\n\"\n"
            "\"\\n\"\n"
            "\"  x0 = %s;\\n\"\n"
            "\"  u0 = %s;\\n\"\n"
            "\"\\n\"\n",
            &matrix_a, SNL,
            &matrix_b, SNL,
            &matrix_c, SNL,
            &matrix_d, SNL,
            "\"  stateVars  = {", get_var_name_matlab(&model_info.vars.stateVars)?, "};\\n\"\n"
            "\"  inputVars  = {", get_var_name_matlab(&model_info.vars.inputVars)?, "};\\n\"\n"
            "\"  outputVars = {", get_var_name_matlab(&model_info.vars.outputVars)?, "};\\n\"\n"
            "\"  Ts = %g; %% stop time\\n\\n\"\n"
            "\"end\";\n"
        },
        "}\n"
        "const char *", symbol_name(prefix, "linear_model_datarecovery_frame"), "(void)\n"
        "{\n"
        "  errorStreamPrint(OMC_LOG_STDOUT, 0, \"Linearization with data recovery not implemented for Matlab.\");\n"
        "  return \"\";\n"
        "}"
    );
    Ok(())
}

pub(crate) fn function_linear_model_julia(w: &mut W, model_info: &SimCode::ModelInfo, prefix: &str) -> Result<()> {
    let matrix_a = gen_matrix_julia(
        "A",
        "n",
        "n",
        model_info.varInfo.numStateVars,
        model_info.varInfo.numStateVars,
    )?;
    let matrix_b = gen_matrix_julia(
        "B",
        "n",
        "m",
        model_info.varInfo.numStateVars,
        model_info.varInfo.numInVars,
    )?;
    let matrix_c = gen_matrix_julia(
        "C",
        "p",
        "n",
        model_info.varInfo.numOutVars,
        model_info.varInfo.numStateVars,
    )?;
    let matrix_d = gen_matrix_julia(
        "D",
        "p",
        "m",
        model_info.varInfo.numOutVars,
        model_info.varInfo.numInVars,
    )?;
    wr!(w;
        "const char *", symbol_name(prefix, "linear_model_frame"), "(void)\n"
        "{\n"
        "  return \"function linearized_model()\\n\"\n",
        in 2 {
            "\"  # ", prefix, " #\\n\"\n"
            "\"  local n = ", model_info.varInfo.numStateVars, " # number of states\\n\"\n"
            "\"  local m = ", model_info.varInfo.numInVars, " # number of inputs\\n\"\n"
            "\"  local p = ", model_info.varInfo.numOutVars, " # number of outputs\\n\"\n"
            "\"\\n\"\n"
            "\"  local x0 = %s\\n\"\n"
            "\"  local u0 = %s\\n\"\n"
            "\"\\n\"\n",
            &matrix_a, SNL,
            &matrix_b, SNL,
            &matrix_c, SNL,
            &matrix_d, SNL,
            "\"  stateVars  = [", get_var_name_julia(&model_info.vars.stateVars)?, "]\\n\"\n"
            "\"  inputVars  = [", get_var_name_julia(&model_info.vars.inputVars)?, "]\\n\"\n"
            "\"  outputVars = [", get_var_name_julia(&model_info.vars.outputVars)?, "]\\n\"\n"
            "\"  Ts = %g; #stop time\\n\\n\"\n"
            "\"\\n\"\n"
            "\"  return (n, m, p, x0, u0, A, B, C, D, stateVars, inputVars, outputVars)\\n\"\n"
            "\"end\";\n"
        },
        "}\n"
        "const char *", symbol_name(prefix, "linear_model_datarecovery_frame"), "(void)\n"
        "{\n"
        "  errorStreamPrint(OMC_LOG_STDOUT, 0, \"Linearization with data recovery not implemented for Julia.\");\n"
        "  return \"\";\n"
        "}"
    );
    Ok(())
}

pub(crate) fn function_linear_model_python(w: &mut W, model_info: &SimCode::ModelInfo, prefix: &str) -> Result<()> {
    let matrix_a = gen_matrix_python("A", model_info.varInfo.numStateVars, model_info.varInfo.numStateVars)?;
    let matrix_b = gen_matrix_python("B", model_info.varInfo.numStateVars, model_info.varInfo.numInVars)?;
    let matrix_c = gen_matrix_python("C", model_info.varInfo.numOutVars, model_info.varInfo.numStateVars)?;
    let matrix_d = gen_matrix_python("D", model_info.varInfo.numOutVars, model_info.varInfo.numInVars)?;
    wr!(w;
        "const char *", symbol_name(prefix, "linear_model_frame"), "(void)\n"
        "{\n"
        "  return \"def linearized_model():\\n\"\n",
        in 2 {
            "\"    # ", prefix, "\\n\"\n"
            "\"    # der(x) = A * x + B * u\\n\"\n"
            "\"    # y = C * x + D * u\\n\"\n"
            "\"    n = ", model_info.varInfo.numStateVars, " # number of states\\n\"\n"
            "\"    m = ", model_info.varInfo.numInVars, " # number of inputs\\n\"\n"
            "\"    p = ", model_info.varInfo.numOutVars, " # number of outputs\\n\"\n"
            "\"\\n\"\n"
            "\"    x0 = %s\\n\"\n"
            "\"    u0 = %s\\n\"\n"
            "\"\\n\"\n",
            &matrix_a, SNL,
            &matrix_b, SNL,
            &matrix_c, SNL,
            &matrix_d, SNL,
            "\"    stateVars  = [", get_var_name_python(&model_info.vars.stateVars)?, "]\\n\"\n"
            "\"    inputVars  = [", get_var_name_python(&model_info.vars.inputVars)?, "]\\n\"\n"
            "\"    outputVars = [", get_var_name_python(&model_info.vars.outputVars)?, "]\\n\"\n"
            "\"\\n\"\n"
            "\"    return (n, m, p, x0, u0, A, B, C, D, stateVars, inputVars, outputVars)\\n\";\n"
        },
        "}\n"
        "const char *", symbol_name(prefix, "linear_model_datarecovery_frame"), "(void)\n"
        "{\n"
        "  errorStreamPrint(OMC_LOG_STDOUT, 0, \"Linearization with data recovery not implemented for Python.\");\n"
        "  return \"\";\n"
        "}"
    );
    Ok(())
}

pub(crate) fn get_var_name_c(w: &mut W, sim_vars: &List<Ref<SimVar>>, array_name: &str) -> Result<()> {
    w.try_iter_idx(sim_vars.iter(), 1, "\n", |w, arrindex, var| {
        wr!(w;
            "\"  Real '", array_name, "_",
            Util::escapeModelicaStringToCString(
                escape_single_quote_ident(&U::crefStrNoUnderscore(var.name.clone())?)?
            ),
            "' = ", array_name, "[", arrindex, "];\\n\""
        );
        Ok(())
    })
}

pub(crate) fn get_var_name_matlab(sim_vars: &List<Ref<SimVar>>) -> Result<String> {
    join(sim_vars.iter(), ",", |var| {
        Ok(cat!("'", U::crefStrMatlabSafe(var.name.clone())?, "'"))
    })
}

pub(crate) fn get_var_name_python(sim_vars: &List<Ref<SimVar>>) -> Result<String> {
    join(sim_vars.iter(), ",", |var| {
        Ok(cat!("'", U::crefStrMatlabSafe(var.name.clone())?, "'"))
    })
}

pub(crate) fn get_var_name_julia(sim_vars: &List<Ref<SimVar>>) -> Result<String> {
    join(sim_vars.iter(), ",", |var| {
        Ok(cat!("\\\"", U::crefStrMatlabSafe(var.name.clone())?, "\\\""))
    })
}

pub(crate) fn gen_matrix(name: &str, row: &str, col: &str, row_i: i32, col_i: i32) -> Result<String> {
    match row_i {
        0 => Ok(cat!(
            "\"  parameter Real ",
            name,
            "[",
            row,
            ", ",
            col,
            "] = zeros(",
            row,
            ", ",
            col,
            ");%s\\n\\n\""
        )),
        _ => match col_i {
            0 => Ok(cat!(
                "\"  parameter Real ",
                name,
                "[",
                row,
                ", ",
                col,
                "] = zeros(",
                row,
                ", ",
                col,
                ");%s\\n\\n\""
            )),
            _ => Ok(cat!(
                "\"  parameter Real ",
                name,
                "[",
                row,
                ", ",
                col,
                "] =\\n\\t[%s];\\n\\n\""
            )),
        },
    }
}

pub(crate) fn gen_matrix_matlab(name: &str, row: &str, col: &str, row_i: i32, col_i: i32) -> Result<String> {
    match row_i {
        0 => Ok(cat!("\"  ", name, " = zeros(", row, ", ", col, ");%s\\n\\n\"")),
        _ => match col_i {
            0 => Ok(cat!("\"  ", name, " = zeros(", row, ", ", col, ");%s\\n\\n\"")),
            _ => Ok(cat!("\"  ", name, " =\\t[%s];\\n\\n\"")),
        },
    }
}

pub(crate) fn gen_matrix_python(name: &str, row_i: i32, col_i: i32) -> Result<String> {
    match row_i {
        0 => Ok(cat!("\"    ", name, " = %s\\n\\n\"")),
        _ => match col_i {
            0 => Ok(cat!("\"    ", name, " = %s\\n\\n\"")),
            _ => Ok(cat!("\"    ", name, " = %s\\n\\n\"")),
        },
    }
}

pub(crate) fn gen_matrix_julia(name: &str, row: &str, col: &str, row_i: i32, col_i: i32) -> Result<String> {
    match row_i {
        0 => Ok(cat!("\"  local ", name, " = zeros(", row, ", ", col, ")%s\\n\"")),
        _ => match col_i {
            0 => Ok(cat!("\"  local ", name, " = zeros(", row, ", ", col, ")%s\\n\"")),
            _ => Ok(cat!("\"  local ", name, " = [%s]\\n\\n\"")),
        },
    }
}

pub(crate) fn gen_vector(name: &str, num: &str, num_i: i32, flag_: i32) -> Result<String> {
    match flag_ {
        0 => match num_i {
            0 => Ok(cat!("\"  Real ", name, "[", num, "];\\n\"")),
            _ => Ok(cat!("\"  Real ", name, "[", num, "](start=", name, "0);\\n\"")),
        },
        1 => match num_i {
            0 => Ok(cat!("\"  input Real ", name, "[", num, "];\\n\"")),
            _ => Ok(cat!("\"  input Real ", name, "[", num, "](start=", name, "0);\\n\"")),
        },
        2 => match num_i {
            0 => Ok(cat!("\"  output Real ", name, "[", num, "];\\n\"")),
            _ => Ok(cat!("\"  output Real ", name, "[", num, "];\\n\"")),
        },
        _ => Ok(String::new()),
    }
}
