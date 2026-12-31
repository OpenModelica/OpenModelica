//! The linear model that `-l` writes: Modelica, Matlab, Julia or Python code.

use super::super::*;
use super::{crefStrMatlabSafe, crefStrNoUnderscore};
use metamodelica::{List, Ref};
use openmodelica_text_writer::{cat, join};
use openmodelica_util::Flags;

/// What `linear_model_frame` or `linear_model_datarecovery_frame` does.
pub enum LinearModelFrame {
    /// Returns a printf format, to which linearize.c gives the values.
    Format(String),
    /// Prints a message and returns "".
    Message(&'static str),
}

/// `linear_model_frame` and `linear_model_datarecovery_frame` of the model.
pub fn linear_model_frames(sim_code: &SimCode::SimCode, prefix: &str) -> Result<[LinearModelFrame; 2]> {
    use LinearModelFrame::{Format, Message};
    let model = &sim_code.modelInfo;
    let info = &model.varInfo;
    let language = Flags::getConfigString(Flags::LINEARIZATION_DUMP_LANGUAGE.clone())?;
    let both = |msg| Ok([Message(msg), Message(msg)]);
    if language == "none" {
        return both(
            "Linearization disabled. Use compiler flag `--linearizationDumpLanguage` to change target language.",
        );
    }
    if Flags::getConfigInt(Flags::MAX_SIZE_LINEARIZATION.clone())?
        < info.numStateVars + info.numInVars + info.numOutVars + info.numAlgVars
    {
        return both("System too big. Use compiler flag `--maxSizeLinearization` to change threshold.");
    }
    if Flags::getConfigBool(Flags::DAE_MODE.clone())? {
        return both("Linearization not available with `--daeMode`.");
    }
    Ok(match language.as_str() {
        "modelica" => [
            Format(modelica(model, prefix, false)?),
            Format(modelica(model, prefix, true)?),
        ],
        "matlab" => [
            Format(matlab(model, prefix)?),
            Message("Linearization with data recovery not implemented for Matlab."),
        ],
        "julia" => [
            Format(julia(model, prefix)?),
            Message("Linearization with data recovery not implemented for Julia."),
        ],
        "python" => [
            Format(python(model, prefix)?),
            Message("Linearization with data recovery not implemented for Python."),
        ],
        _ => return Err("unknown linearization language"),
    })
}

/// A number of variables and its name in the linear model.
type Size<'a> = (&'a str, i32);

/// The code of a matrix; `empty` if it has no elements.
fn matrix(name: &str, rows: Size, cols: Size, code: impl Fn(&str, &str, &str, bool) -> String) -> String {
    code(name, rows.0, cols.0, rows.1 == 0 || cols.1 == 0)
}

fn matrices(info: &SimCode::VarInfo, code: impl Fn(&str, &str, &str, bool) -> String) -> String {
    let (n, m, p) = (("n", info.numStateVars), ("m", info.numInVars), ("p", info.numOutVars));
    [("A", n, n), ("B", n, m), ("C", p, n), ("D", p, m)]
        .map(|(name, rows, cols)| matrix(name, rows, cols, &code))
        .concat()
}

/// The names of the variables between `quote`s, for a printf format.
fn quoted(vars: &List<Ref<SimCodeVar::SimVar>>, quote: &str) -> Result<String> {
    join(vars.iter(), ",", |var| {
        Ok(cat!(
            quote,
            crefStrMatlabSafe(var.name.clone())?.replace('%', "%%"),
            quote
        ))
    })
}

fn modelica(model: &SimCode::ModelInfo, prefix: &str, data_recovery: bool) -> Result<String> {
    let (info, vars) = (&model.varInfo, &model.vars);
    let (n, m, p, nz) = (info.numStateVars, info.numInVars, info.numOutVars, info.numAlgVars);
    let code = |name: &str, rows: &str, cols: &str, empty: bool| {
        let head = cat!("  parameter Real ", name, "[", rows, ", ", cols, "] =");
        if empty {
            cat!(head, " zeros(", rows, ", ", cols, ");%s\n\n")
        } else {
            cat!(head, "\n\t[%s];\n\n")
        }
    };
    let start = |size: i32, value: &'static str| if size == 0 { "" } else { value };
    let when = |text: String| if data_recovery { text } else { String::new() };
    Ok(cat!(
        "model linearized_model \"", prefix, "\"\n"
        "  parameter Integer n = ", n, " \"number of states\";\n"
        "  parameter Integer m = ", m, " \"number of inputs\";\n"
        "  parameter Integer p = ", p, " \"number of outputs\";\n",
        when(cat!("  parameter Integer nz = ", nz, " \"data recovery variables\";\n")),
        "\n"
        "  parameter Real x0[n] = %s;\n"
        "  parameter Real u0[m] = %s;\n",
        when("  parameter Real z0[nz] = %s;\n".into()),
        "\n",
        matrices(info, code),
        when(matrix("Cz", ("nz", nz), ("n", n), code)),
        when(matrix("Dz", ("nz", nz), ("m", m), code)),
        "\n"
        "  Real x[n]", start(n, "(start=x0)"), ";\n"
        "  input Real u[m]", start(m, "(start=u0)"), ";\n"
        "  output Real y[p];\n",
        when("  output Real z[nz];\n".into()),
        "\n",
        modelica_names(&vars.stateVars, "x")?,
        modelica_names(&vars.inputVars, "u")?,
        modelica_names(&vars.outputVars, "y")?,
        when(modelica_names(&vars.algVars, "z")?),
        "equation\n"
        "  der(x) = A * x + B * u;\n"
        "  y = C * x + D * u;\n",
        when("  z = Cz * x + Dz * u;\n".into()),
        "end linearized_model;\n"
    ))
}

fn modelica_names(vars: &List<Ref<SimCodeVar::SimVar>>, array: &str) -> Result<String> {
    let mut s = String::new();
    for (i, var) in vars.iter().enumerate() {
        let name = crefStrNoUnderscore(var.name.clone())?
            .replace("\\'", "\\\\'")
            .replace('\'', "\\'")
            .replace('%', "%%");
        s.push_str(&cat!("  Real '", array, "_", name, "' = ", array, "[", i + 1, "];\n"));
    }
    Ok(s)
}

fn matlab(model: &SimCode::ModelInfo, prefix: &str) -> Result<String> {
    let (info, vars) = (&model.varInfo, &model.vars);
    Ok(cat!(
        "function [A, B, C, D, stateVars, inputVars, outputVars] = linearized_model()\n"
        "%% ", prefix, "\n"
        "%% der(x) = A * x + B * u\n"
        "%% y = C * x + D * u\n"
        "  n = ", info.numStateVars, "; %% number of states\n"
        "  m = ", info.numInVars, "; %% number of inputs\n"
        "  p = ", info.numOutVars, "; %% number of outputs\n"
        "\n"
        "  x0 = %s;\n"
        "  u0 = %s;\n"
        "\n",
        matrices(info, |name, rows, cols, empty| if empty {
            cat!("  ", name, " = zeros(", rows, ", ", cols, ");%s\n\n")
        } else {
            cat!("  ", name, " =\t[%s];\n\n")
        }),
        "  stateVars  = {", quoted(&vars.stateVars, "'")?, "};\n"
        "  inputVars  = {", quoted(&vars.inputVars, "'")?, "};\n"
        "  outputVars = {", quoted(&vars.outputVars, "'")?, "};\n"
        "  Ts = %g; %% stop time\n"
        "\n"
        "end"
    ))
}

fn julia(model: &SimCode::ModelInfo, prefix: &str) -> Result<String> {
    let (info, vars) = (&model.varInfo, &model.vars);
    Ok(cat!(
        "function linearized_model()\n"
        "  # ", prefix, " #\n"
        "  local n = ", info.numStateVars, " # number of states\n"
        "  local m = ", info.numInVars, " # number of inputs\n"
        "  local p = ", info.numOutVars, " # number of outputs\n"
        "\n"
        "  local x0 = %s\n"
        "  local u0 = %s\n"
        "\n",
        matrices(info, |name, rows, cols, empty| if empty {
            cat!("  local ", name, " = zeros(", rows, ", ", cols, ")%s\n")
        } else {
            cat!("  local ", name, " = [%s]\n\n")
        }),
        "  stateVars  = [", quoted(&vars.stateVars, "\"")?, "]\n"
        "  inputVars  = [", quoted(&vars.inputVars, "\"")?, "]\n"
        "  outputVars = [", quoted(&vars.outputVars, "\"")?, "]\n"
        "  Ts = %g; #stop time\n"
        "\n"
        "\n"
        "  return (n, m, p, x0, u0, A, B, C, D, stateVars, inputVars, outputVars)\n"
        "end"
    ))
}

fn python(model: &SimCode::ModelInfo, prefix: &str) -> Result<String> {
    let (info, vars) = (&model.varInfo, &model.vars);
    Ok(cat!(
        "def linearized_model():\n"
        "    # ", prefix, "\n"
        "    # der(x) = A * x + B * u\n"
        "    # y = C * x + D * u\n"
        "    n = ", info.numStateVars, " # number of states\n"
        "    m = ", info.numInVars, " # number of inputs\n"
        "    p = ", info.numOutVars, " # number of outputs\n"
        "\n"
        "    x0 = %s\n"
        "    u0 = %s\n"
        "\n",
        matrices(info, |name, _, _, _| cat!("    ", name, " = %s\n\n")),
        "    stateVars  = [", quoted(&vars.stateVars, "'")?, "]\n"
        "    inputVars  = [", quoted(&vars.inputVars, "'")?, "]\n"
        "    outputVars = [", quoted(&vars.outputVars, "'")?, "]\n"
        "\n"
        "    return (n, m, p, x0, u0, A, B, C, D, stateVars, inputVars, outputVars)\n"
    ))
}
