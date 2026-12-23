// mmtorust-replaces: writeDeclarations modelFiles writeModelFile writeMakefile linearModelCode
// mmtorust-exports: MODEL_FILES literals functions_header functions includes records
// mmtorust-exports: mixed_systems main_file model_file

use self::prelude::*;
use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_simcode_types::SimCode;
use openmodelica_text_writer::{TextWriter, cat, write_c_file, write_file};
use openmodelica_util::{Config, Error, System};

#[path = "CCodegen/asserts.rs"]
mod asserts;
#[path = "CCodegen/common.rs"]
mod common;
#[path = "CCodegen/cref.rs"]
mod cref;
#[path = "CCodegen/dae_mode.rs"]
mod dae_mode;
#[path = "CCodegen/delay.rs"]
mod delay;
#[path = "CCodegen/dump.rs"]
mod dump;
#[path = "CCodegen/entwined.rs"]
mod entwined;
#[path = "CCodegen/equation.rs"]
mod equation;
#[path = "CCodegen/evaluation.rs"]
mod evaluation;
#[path = "CCodegen/events.rs"]
mod events;
#[path = "CCodegen/exp.rs"]
mod exp;
#[path = "CCodegen/exp_array.rs"]
mod exp_array;
#[path = "CCodegen/exp_call.rs"]
mod exp_call;
#[path = "CCodegen/exp_cref.rs"]
mod exp_cref;
#[path = "CCodegen/external.rs"]
mod external;
#[path = "CCodegen/files.rs"]
mod files;
#[path = "CCodegen/functions.rs"]
mod functions;
#[path = "CCodegen/generic_calls.rs"]
mod generic_calls;
#[path = "CCodegen/headers.rs"]
mod headers;
#[path = "CCodegen/initial.rs"]
mod initial;
#[path = "CCodegen/inputs.rs"]
mod inputs;
#[path = "CCodegen/jacobian.rs"]
mod jacobian;
#[path = "CCodegen/linear.rs"]
mod linear;
#[path = "CCodegen/linearization.rs"]
mod linearization;
#[path = "CCodegen/literals.rs"]
mod literals;
#[path = "CCodegen/main_file.rs"]
mod main_file;
#[path = "CCodegen/makefile.rs"]
mod makefile;
#[path = "CCodegen/nonlinear.rs"]
mod nonlinear;
#[path = "CCodegen/optimization.rs"]
mod optimization;
#[path = "CCodegen/parmodelica.rs"]
mod parmodelica;
#[path = "CCodegen/prelude.rs"]
mod prelude;
#[path = "CCodegen/records.rs"]
mod records;
#[path = "CCodegen/reduction.rs"]
mod reduction;
#[path = "CCodegen/resizable.rs"]
mod resizable;
#[path = "CCodegen/sparsity.rs"]
mod sparsity;
#[path = "CCodegen/start_array.rs"]
mod start_array;
#[path = "CCodegen/stmt.rs"]
mod stmt;
#[path = "CCodegen/synchronous.rs"]
mod synchronous;
#[path = "CCodegen/temps.rs"]
mod temps;
#[path = "CCodegen/types.rs"]
mod types;
#[path = "CCodegen/vars.rs"]
mod vars;

type Part = fn(&mut TextWriter, &Ref<SimCode::SimCode>) -> Result<()>;

/// The files of the model that depend on the SimCode only, in the order in
/// which one thread writes them.
pub const MODEL_FILES: [(&str, Part); 20] = [
    ("_01exo.c", simulation_file_exo),
    ("_02nls.c", simulation_file_nls),
    ("_03lsy.c", simulation_file_lsy),
    ("_04set.c", simulation_file_set),
    ("_05evt.c", simulation_file_evt),
    ("_06inz.c", simulation_file_inz),
    ("_07dly.c", simulation_file_dly),
    ("_08bnd.c", simulation_file_bnd),
    ("_09alg.c", simulation_file_alg),
    ("_10asr.c", simulation_file_asr),
    ("_12jac.c", simulation_file_jac),
    ("_12jac.h", simulation_file_jac_header),
    ("_13opt.c", simulation_file_opt),
    ("_13opt.h", simulation_file_opt_header),
    ("_14lnz.c", simulation_file_lnz),
    ("_15syn.c", simulation_file_syn),
    ("_16dae.c", simulation_file_dae),
    ("_16dae.h", simulation_file_dae_header),
    ("_18spd.c", simulation_file_spd),
    ("_model.h", simulation_header_file),
];
const MIXED: &str = "_11mix.c";
const MAIN: &str = ".c";
const FUNCTIONS: &str = "_functions.c";

/// Fails if the code has errors, which `error` reports as messages.
fn checked<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    let errors = Error::getNumErrorMessages();
    let r = f()?;
    if Error::getNumErrorMessages() > errors {
        return Err("C code generation failed");
    }
    Ok(r)
}

fn code(f: impl FnOnce(&mut TextWriter) -> Result<()>) -> Result<String> {
    let mut w = TextWriter::new();
    f(&mut w)?;
    Ok(w.out)
}

/// `_literals.h`
pub fn literals(sc: &Ref<SimCode::SimCode>) -> Result<String> {
    code(|w| simulation_literals_file(w, &sc.literals))
}

/// `_functions.h`
pub fn functions_header(sc: &Ref<SimCode::SimCode>) -> Result<String> {
    let functions = &sc.modelInfo.functions;
    code(|w| {
        simulation_functions_header_file(
            w,
            &sc.fileNamePrefix,
            functions,
            &sc.recordDecls,
            &sc.generic_loop_calls,
        )
    })
}

/// `_functions.c`. Also writes the names of the external functions.
pub fn functions(sc: &Ref<SimCode::SimCode>) -> Result<String> {
    let functions = &sc.modelInfo.functions;
    let names = code(|w| external_function_names(w, functions))?;
    write_file(&cat!(&sc.fileNamePrefix, "_external_functions.json"), &names)?;
    code(|w| simulation_functions_file(w, &sc.fileNamePrefix, functions, &sc.generic_loop_calls))
}

/// `_includes.h`
pub fn includes(sc: &Ref<SimCode::SimCode>) -> Result<String> {
    code(|w| external_function_includes(w, &sc.externalFunctionIncludes))
}

/// `_records.c`
pub fn records(sc: &Ref<SimCode::SimCode>) -> Result<String> {
    code(|w| records_file(w, &sc.fileNamePrefix, &sc.recordDecls, true))
}

/// `_11mix.c` and `_11mix.h`
pub fn mixed_systems(sc: &Ref<SimCode::SimCode>) -> Result<(String, String)> {
    let mut header = TextWriter::buffer();
    let text = code(|w| simulation_file_mix(w, sc, &mut header))?;
    Ok((text, header.out))
}

/// The main file of the model.
pub fn main_file(sc: &Ref<SimCode::SimCode>, guid: &str, is_fmu: bool) -> Result<String> {
    code(|w| simulation_file(w, sc, guid, is_fmu))
}

pub fn model_file(sc: &Ref<SimCode::SimCode>, part: Part) -> Result<String> {
    code(|w| part(w, sc))
}

pub fn writeDeclarations(simCode: Ref<SimCode::SimCode>) -> Result<()> {
    let sc = &simCode;
    let prefix = &sc.fileNamePrefix;
    System::tmpTickResetIndex(0, 2);
    System::tmpTickResetIndex(0, 20);
    write_file(&cat!(prefix, "_literals.h"), &literals(sc)?)?;
    write_file(&cat!(prefix, "_functions.h"), &functions_header(sc)?)?;
    write_file(&cat!(prefix, "_includes.h"), &includes(sc)?)?;
    write_file(&cat!(prefix, "_records.c"), &records(sc)?)?;
    if Config::acceptParModelicaGrammar()? {
        let kernels = code(|w| simulation_par_modelica_kernels_file(w, prefix, &sc.modelInfo.functions))?;
        write_file(&cat!(prefix, "_kernels.cl"), &kernels)?;
    }
    Ok(())
}

pub fn modelFiles() -> List<ArcStr> {
    let parts = MODEL_FILES.iter().map(|(suffix, _)| *suffix);
    parts.chain([MIXED, MAIN, FUNCTIONS]).map(ArcStr::from).collect()
}

pub fn writeModelFile(simCode: Ref<SimCode::SimCode>, guid: ArcStr, suffix: ArcStr) -> Result<()> {
    let sc = &simCode;
    let prefix = &sc.fileNamePrefix;
    let text = checked(|| match suffix.as_str() {
        MIXED => {
            let (text, header) = mixed_systems(sc)?;
            write_file(&cat!(prefix, "_11mix.h"), &header)?;
            Ok(text)
        }
        MAIN => main_file(sc, &guid, false),
        FUNCTIONS => functions(sc),
        s => {
            let (_, part) = MODEL_FILES.iter().find(|(f, _)| *f == s).ok_or("unknown file")?;
            model_file(sc, *part)
        }
    })?;
    write_c_file(&cat!(prefix, &suffix), &text)
}

pub fn writeMakefile(
    simCode: Ref<SimCode::SimCode>,
    target: ArcStr,
    extraFiles: List<ArcStr>,
    nativeObjects: List<ArcStr>,
) -> Result<()> {
    let sc = &simCode;
    let text = checked(|| code(|w| simulation_makefile(w, &target, sc, &extraFiles, &nativeObjects)))?;
    write_file(&cat!(&sc.fileNamePrefix, ".makefile"), &text)
}

pub fn linearModelCode(simCode: Ref<SimCode::SimCode>) -> Result<ArcStr> {
    checked(|| model_file(&simCode, simulation_file_lnz)).map(ArcStr::from)
}
