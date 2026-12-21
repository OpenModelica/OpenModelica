// mmtorust-replaces: translateModel settingsFile

use super::*;
use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_codegen_c::CodegenC;
use openmodelica_codegen_cfunctions::CodegenCFunctions;
use openmodelica_codegen_fmu::FMUExport;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_simcode_types::{SimCode, SimCodeFunction};
use openmodelica_tpl::Tpl::{self, TextWriter};
use openmodelica_util::{Config, FMI, Flags, System, Util};
use std::format;

pub fn translateModel(
    simCode: Ref<SimCode::SimCode>,
    guid: ArcStr,
    FMUVersion: ArcStr,
    FMUType: ArcStr,
    sourceFiles: List<ArcStr>,
) -> Result<()> {
    let sc = &simCode;
    let prefix = &sc.fileNamePrefix;
    let functions = &sc.modelInfo.functions;
    let hash = Util::hashFileNamePrefix(prefix)?;
    let dir = format!("{hash}.fmutmp/sources/{prefix}");
    let file = |suffix: &str| ArcStr::from(format!("{dir}{suffix}"));
    Tpl::textFile(
        CodegenC::simulationLiteralsFile(Tpl::emptyTxt(), prefix, &sc.literals)?,
        file("_literals.h"),
    )?;
    Tpl::textFile(
        CodegenC::simulationFunctionsHeaderFile(
            Tpl::emptyTxt(),
            prefix,
            functions,
            &sc.recordDecls,
            &sc.generic_loop_calls,
        )?,
        file("_functions.h"),
    )?;
    Tpl::textFile(
        CodegenC::simulationFunctionsFile(Tpl::emptyTxt(), prefix, functions, &sc.generic_loop_calls)?,
        file("_functions.c"),
    )?;
    Tpl::textFile(
        CodegenCFunctions::externalFunctionIncludes(Tpl::emptyTxt(), &sc.externalFunctionIncludes)?,
        file("_includes.h"),
    )?;
    Tpl::textFile(
        CodegenCFunctions::recordsFile(Tpl::emptyTxt(), prefix, &sc.recordDecls, true)?,
        file("_records.c"),
    )?;
    Tpl::textFile(CodegenC::simulationHeaderFile(Tpl::emptyTxt(), sc)?, file("_model.h"))?;
    simulation_files(sc, &guid, &FMUVersion, &file)?;
    let fmi3 = FMI::isFMIVersion30(&FMUVersion)?;
    FMUExport::write_file(&file("_FMU.h"), model_header(sc, fmi3))?;
    FMUExport::write_file(&file("_FMU.c"), model_file(sc, &guid, fmi3, &FMUType)?)?;
    FMUExport::translateModelDescription(simCode.clone(), guid, FMUVersion.clone(), FMUType, sourceFiles.clone())?;
    if FMUVersion == "3.0" && !sourceFiles.is_empty() {
        FMUExport::write_file(
            &format!("{hash}.fmutmp/sources/buildDescription.xml"),
            FMUExport::buildDescription(sc, &sourceFiles)?,
        )?;
    }
    FMUExport::write_file(
        &file(".def"),
        FMUExport::defFile(simCode.clone(), FMUVersion)?.to_string(),
    )?;
    FMUExport::write_file(&format!("{prefix}_FMU.makefile"), makefile(sc, &hash)?)
}

pub fn settingsFile(simCode: Ref<SimCode::SimCode>, solverDefines: ArcStr, fileName: ArcStr) -> Result<()> {
    let sc = &simCode;
    let info = &sc.modelInfo.varInfo;
    let mut w = TextWriter::new();
    w.lit("#if !defined(OMC_SIM_SETTINGS_CMDLINE)\n#define OMC_SIM_SETTINGS_CMDLINE\n");
    for (define, n) in [
        ("#define OMC_NUM_LINEAR_SYSTEMS ", info.numLinearSystems),
        ("#define OMC_NUM_NONLINEAR_SYSTEMS ", info.numNonLinearSystems),
        ("#define OMC_NUM_MIXED_SYSTEMS ", info.numMixedSystems),
        ("#define OMC_NDELAY_EXPRESSIONS ", sc.delayedExps.maxDelayedIndex),
        ("#define OMC_NVAR_STRING ", info.numStringAlgVars),
    ] {
        w.lit(define);
        w.int(n);
        w.soft_nl();
    }
    if Flags::isSet(Flags::FMU_EXPERIMENTAL.clone())? {
        w.lit("#define FMU_EXPERIMENTAL 1");
    }
    w.soft_nl();
    w.lit("#define OMC_MODEL_PREFIX \"");
    w.s(&FMUExport::model_name_prefix(sc));
    w.lit("\"\n#define OMC_MINIMAL_RUNTIME 1\n#define OMC_FMI_RUNTIME 1\n");
    w.s(&solverDefines);
    w.soft_nl();
    w.lit("#endif");
    FMUExport::write_file(&fileName, w.out)
}

/// The C files of the model, as the C target writes them.
fn simulation_files(
    sc: &Ref<SimCode::SimCode>,
    guid: &ArcStr,
    version: &ArcStr,
    file: &impl Fn(&str) -> ArcStr,
) -> Result<()> {
    type Part = fn(Tpl::Text, &Ref<SimCode::SimCode>) -> Result<Tpl::Text>;
    let reset = || {
        System::tmpTickResetIndex(0, 0);
        System::tmpTickResetIndex(0, 1);
    };
    let parts: [(Part, &str, bool); 10] = [
        (CodegenC::simulationFile_exo, "_01exo.c", true),
        (CodegenC::simulationFile_nls, "_02nls.c", true),
        (CodegenC::simulationFile_lsy, "_03lsy.c", true),
        (CodegenC::simulationFile_set, "_04set.c", true),
        (CodegenC::simulationFile_evt, "_05evt.c", true),
        (CodegenC::simulationFile_inz, "_06inz.c", true),
        (CodegenC::simulationFile_dly, "_07dly.c", false),
        (CodegenC::simulationFile_bnd, "_08bnd.c", true),
        (CodegenC::simulationFile_alg, "_09alg.c", true),
        (CodegenC::simulationFile_asr, "_10asr.c", true),
    ];
    for (part, suffix, reset_ticks) in parts {
        if reset_ticks {
            reset();
        }
        Tpl::textFileConvertLines(part(Tpl::emptyTxt(), sc)?, file(suffix))?;
    }
    reset();
    let (mix, header) = CodegenC::simulationFile_mix(Tpl::emptyTxt(), sc, Tpl::emptyTxt())?;
    Tpl::textFileConvertLines(mix, file("_11mix.c"))?;
    Tpl::textFile(header, file("_11mix.h"))?;
    let parts: [(Part, &str, Option<(Part, &str)>); 5] = [
        (
            CodegenC::simulationFile_jac,
            "_12jac.c",
            Some((CodegenC::simulationFile_jac_header, "_12jac.h")),
        ),
        (
            CodegenC::simulationFile_opt,
            "_13opt.c",
            Some((CodegenC::simulationFile_opt_header, "_13opt.h")),
        ),
        (CodegenC::simulationFile_lnz, "_14lnz.c", None),
        (CodegenC::simulationFile_syn, "_15syn.c", None),
        (
            CodegenC::simulationFile_dae,
            "_16dae.c",
            Some((CodegenC::simulationFile_dae_header, "_16dae.h")),
        ),
    ];
    for (part, suffix, header) in parts {
        reset();
        Tpl::textFileConvertLines(part(Tpl::emptyTxt(), sc)?, file(suffix))?;
        if let Some((header, suffix)) = header {
            Tpl::textFile(header(Tpl::emptyTxt(), sc)?, file(suffix))?;
        }
    }
    reset();
    Tpl::textFileConvertLines(CodegenC::simulationFile_spd(Tpl::emptyTxt(), sc)?, file("_18spd.c"))?;
    reset();
    Tpl::textFileConvertLines(
        CodegenC::simulationFile(Tpl::emptyTxt(), sc, guid, version)?,
        file(".c"),
    )
}

/// <prefix>_FMU.h.
fn model_header(sc: &Ref<SimCode::SimCode>, fmi3: bool) -> String {
    let p = FMUExport::model_name_prefix(sc);
    let mut w = TextWriter::new();
    w.lit("#ifndef ");
    w.s(&p);
    w.lit("_FMU_H\n#define ");
    w.s(&p);
    w.lit("_FMU_H\n\n#include \"simulation_data.h\"\n\n#define MODEL_IDENTIFIER ");
    w.s(&p);
    w.soft_nl();
    w.lit("\n#ifdef __cplusplus\nextern \"C\" {\n#endif\n\nextern void ");
    w.s(&p);
    w.lit("_setupDataStruc(DATA *data, threadData_t *threadData);\n\n#define FMI2_FUNCTION_PREFIX ");
    w.s(&p);
    w.lit("_\n#include \"fmi2Functions.h\"\n");
    if fmi3 {
        w.lit("#define FMI3_FUNCTION_PREFIX ");
        w.s(&p);
        w.lit("_\n#include \"fmi3Functions.h\"");
    }
    w.soft_nl();
    w.lit("#include \"fmi-export/fmu_model.h\"\n\n#ifdef __cplusplus\n}\n#endif\n\n#endif /* ");
    w.s(&p);
    w.lit("_FMU_H */");
    w.out
}

/// <prefix>_FMU.c: the tables of the model for the FMI runtime.
fn model_file(sc: &Ref<SimCode::SimCode>, guid: &str, fmi3: bool, fmu_type: &ArcStr) -> Result<String> {
    let p = FMUExport::model_name_prefix(sc);
    let arrays = if fmi3 { Some(U::fmi3Arrays(sc)?) } else { None };
    let mut w = TextWriter::new();
    w.lit("#include \"");
    w.s(&sc.fileNamePrefix);
    w.lit("_FMU.h\"\n\n// include fmu header files, typedefs and macros\n#include <stdio.h>\n#include <string.h>\n#include <assert.h>\n#include \"openmodelica.h\"\n#include \"openmodelica_func.h\"\n#include \"util/omc_error.h\"\n#include \"");
    w.s(&sc.fileNamePrefix);
    w.lit("_functions.h\"\n\n#include \"simulation/solver/events.h\"\n\nconst size_t omc_fmu_threadDataSize = sizeof(threadData_t);\n");
    match &arrays {
        Some(arrays) => {
            w.lit("const int omc_fmu3_nArrays = ");
            w.int(arrays.len() as i64);
            w.lit(";\nconst unsigned int omc_fmu3_arrayVrs[] = {");
            integers(&mut w, arrays.iter().map(|(vr, _)| *vr), ", ", 0);
            w.lit("};\nconst unsigned int omc_fmu3_arrayLengths[] = {");
            integers(&mut w, arrays.iter().map(|(_, n)| *n), ", ", 0);
            w.lit("};");
        }
        None => w.lit("const int omc_fmu3_nArrays = 0;\nconst unsigned int omc_fmu3_arrayVrs[] = {0};\nconst unsigned int omc_fmu3_arrayLengths[] = {0};"),
    }
    w.soft_nl();
    w.lit("void omc_fmu_setupDataStruc(DATA *data, threadData_t *threadData) {\n");
    w.indent(2, |w| -> Result<()> {
        if Flags::getConfigBool(Flags::DAE_MODE.clone())? {
            w.lit("/* What the generated main says for a simulation: the runtime treats the model\n   as a DAE (fmi-ls-dae, or IDA in Co-Simulation) only when translated with --daeMode. */\ncompiledInDAEMode = 1;");
        }
        w.soft_nl();
        w.s(&p);
        w.lit("_setupDataStruc(data, threadData);\n");
        Ok(())
    })?;
    w.lit(if fmi3 {
        "}\n#if defined(OMC_RUST_SIMULATION_RUNTIME)\n#include \"fmi-export/fmu3_rust_interface.c.inc\"\n"
    } else {
        "}\n#if defined(OMC_RUST_SIMULATION_RUNTIME)\n#include \"fmi-export/fmu2_rust_interface.c.inc\"\n"
    });
    if Flags::getConfigBool(Flags::FMU_WITH_FMI2.clone())? {
        w.lit("#include \"fmi-export/fmu2_rust_interface.c.inc\"");
    }
    w.soft_nl();
    w.lit("#endif\n\n");
    model_tables(&mut w, sc, guid, arrays.as_ref(), fmu_type)?;
    w.soft_nl();
    w.nl();
    Ok(w.out)
}

fn model_tables(
    w: &mut TextWriter,
    sc: &Ref<SimCode::SimCode>,
    guid: &str,
    arrays: Option<&List<(i32, i32)>>,
    fmu_type: &ArcStr,
) -> Result<()> {
    let vars = &sc.modelInfo.vars;
    let n = |v| U::numScalarElems(v);
    let reals = n(&vars.stateVars)? * 2
        + (n(&vars.discreteAlgVars)? + (n(&vars.algVars)? + (n(&vars.paramVars)? + n(&vars.aliasVars)?)));
    let integers_ = n(&vars.intAlgVars)? + (n(&vars.intParamVars)? + n(&vars.intAliasVars)?);
    let strings = n(&vars.stringAlgVars)? + (n(&vars.stringParamVars)? + n(&vars.stringAliasVars)?);
    let booleans = n(&vars.boolAlgVars)? + (n(&vars.boolParamVars)? + n(&vars.boolAliasVars)?);
    let states = U::fmuStateValueReferences(sc, false)?;
    let fmi3 = arrays.is_some();
    let directional_uses_jacobian_map = fmi3 && Flags::getConfigBool(Flags::NEW_BACKEND.clone())?;
    let maps = [
        ("omc_fmu_realInputs", U::fmuRealVariableNumbers(&vars.inputVars, sc)?),
        ("omc_fmu_realOutputs", U::fmuRealVariableNumbers(&vars.outputVars, sc)?),
        ("omc_fmu_outputDerivatives", U::fmuOutputDerivatives(sc, fmu_type)?),
        ("omc_fmu_initialUnknowns", U::fmuInitialUnknowns(sc, false)?),
        ("omc_fmu_initialKnowns", U::fmuInitialUnknowns(sc, true)?),
        (
            "omc_fmu_directionalKnowns",
            jacobian_vr_map(sc, directional_uses_jacobian_map, true, "FMIDER")?,
        ),
        (
            "omc_fmu_directionalUnknowns",
            jacobian_vr_map(sc, directional_uses_jacobian_map, false, "FMIDER")?,
        ),
        ("omc_fmu_adjointKnowns", jacobian_vr_map(sc, fmi3, false, "FMIDERADJ")?),
        ("omc_fmu_adjointUnknowns", jacobian_vr_map(sc, fmi3, true, "FMIDERADJ")?),
    ];
    let functions = &sc.modelInfo.functions;
    let external = U::countDynamicExternalFunctions(functions);
    w.lit("static const unsigned int omc_fmu_vrStates[] = {");
    integers(w, states.iter().copied(), ", ", 20);
    w.lit("};\nstatic const unsigned int omc_fmu_vrStatesDerivatives[] = {");
    integers(w, U::fmuStateValueReferences(sc, true)?.iter().copied(), ", ", 20);
    w.lit("};\n");
    for (name, map) in &maps {
        vr_map_arrays(w, name, map);
        w.soft_nl();
    }
    if let Some(arrays) = arrays {
        vr_map_arrays(w, "omc_fmu_arrays", arrays);
    }
    w.soft_nl();
    if external > 0 {
        set_external_function(w, functions);
    }
    w.soft_nl();
    let co_simulation = FMI::isFMICSType(fmu_type) && !Config::simCodeRustRuntime()?;
    w.lit("\nconst OMC_FMU_MODEL omc_fmu_model = {\n");
    w.indent(2, |w| {
        w.lit("\"{");
        w.s(guid);
        w.lit("}\",\n");
        let info = &sc.modelInfo.varInfo;
        for (n, comment) in [
            (states.len() as i32, ", /* states */\n"),
            (info.numZeroCrossings, ", /* event indicators */\n"),
            (reals, ", /* Reals */\n"),
            (info.numRealInputVars, ", /* Real inputs */\n"),
            (integers_, ", /* Integers */\n"),
            (booleans, ", /* Booleans */\n"),
            (strings, ", /* Strings */\n"),
            (vars.extObjVars.len() as i32, ", /* external objects */\n"),
            (sc.modelInfo.nClocks, ", /* clocks */\n"),
            (
                external,
                ", /* external functions */\nomc_fmu_vrStates,\nomc_fmu_vrStatesDerivatives,\n",
            ),
        ] {
            w.int(n);
            w.lit(comment);
        }
        for (name, map) in &maps {
            vr_map_init(w, name, map);
            w.lit(",\n");
        }
        match arrays {
            Some(arrays) => vr_map_init(w, "omc_fmu_arrays", arrays),
            None => w.lit("{0, NULL, NULL}"),
        }
        w.lit(",\n");
        w.lit(if directional_uses_jacobian_map { "1" } else { "0" });
        w.lit(", /* FMI 3.0 directional Jacobian map */\n");
        w.lit(if external > 0 {
            "omc_fmu_setExternalFunction"
        } else {
            "NULL"
        });
        w.lit(",\n");
        // libSimulationRuntimeRust has its own Co-Simulation solvers.
        w.lit(if co_simulation {
            "&omc_fmu_co_simulation"
        } else {
            "NULL"
        });
        w.soft_nl();
    });
    w.lit("};");
    Ok(())
}

fn jacobian_vr_map(
    sc: &Ref<SimCode::SimCode>,
    enabled: bool,
    seed_vars: bool,
    matrix_name: &str,
) -> Result<List<(i32, i32)>> {
    let mut map = Vec::new();
    if enabled {
        for v in U::fmi3JacobianVariables(sc, seed_vars, &ArcStr::from(matrix_name))?.iter() {
            // v.index is a Jacobian axis index, not a model variable index.
            let vr = metamodelica::stringInt(U::getFMI3ValueReference(v, sc)?)?;
            if vr < 0 {
                return Err("Negative FMI Jacobian value reference");
            }
            map.push((vr, v.index));
        }
    }
    map.sort_unstable_by_key(|&(vr, _)| vr);
    Ok(map.into_iter().collect())
}

/// The integers separated by `sep`, `align` to a line, or "0".
fn integers(w: &mut TextWriter, values: impl Iterator<Item = i32>, sep: &str, align: usize) {
    let mut values = values.peekable();
    if values.peek().is_none() {
        w.lit("0");
        return;
    }
    let _ = w.try_iter_align(values, sep, align, ",\n", |w, v| {
        w.int(v);
        Ok(())
    });
}

fn vr_map_arrays(w: &mut TextWriter, name: &str, map: &List<(i32, i32)>) {
    if map.is_empty() {
        return;
    }
    w.lit("static const unsigned int ");
    w.s(name);
    w.lit("_vrs[] = {\n");
    w.indent(2, |w| {
        integers(w, map.iter().map(|(vr, _)| *vr), ",", 20);
        w.soft_nl();
    });
    w.lit("};\nstatic const int ");
    w.s(name);
    w.lit("_values[] = {\n");
    w.indent(2, |w| {
        integers(w, map.iter().map(|(_, ix)| *ix), ",", 20);
        w.soft_nl();
    });
    w.lit("};");
}

fn vr_map_init(w: &mut TextWriter, name: &str, map: &List<(i32, i32)>) {
    if map.is_empty() {
        w.lit("{0, NULL, NULL}");
        return;
    }
    w.lit("{");
    w.int(map.len() as i64);
    w.lit(", ");
    w.s(name);
    w.lit("_vrs, ");
    w.s(name);
    w.lit("_values}");
}

fn set_external_function(w: &mut TextWriter, functions: &List<Ref<SimCodeFunction::Function::Function>>) {
    let dynamic = || {
        functions.iter().filter_map(|f| match &**f {
            SimCodeFunction::Function::Function::EXTERNAL_FUNCTION {
                dynamicLoad: true,
                extName,
                language,
                ..
            } => Some(if language == "FORTRAN 77" {
                format!("{extName}_")
            } else {
                extName.to_string()
            }),
            _ => None,
        })
    };
    System::tmpTickReset(0);
    w.soft_nl();
    w.lines(dynamic(), |w, name| {
        w.lit("#define $P");
        w.s(&name);
        w.lit(" ");
        w.int(System::tmpTick());
    });
    w.soft_nl();
    w.lit("static int omc_fmu_setExternalFunction(unsigned int vr, const void* value) {\n  switch (vr) {\n");
    w.indent(4, |w| {
        w.lines(dynamic(), |w, name| {
            w.lit("case $P");
            w.s(&name);
            w.lit(" : ptr_");
            w.s(&name);
            w.lit("=(ptrT_");
            w.s(&name);
            w.lit(")value; break;");
        });
        w.soft_nl();
        w.lit("default:\n  return 1;\n");
    });
    w.lit("  }\n  return 0;\n}");
}

fn makefile(sc: &Ref<SimCode::SimCode>, hash: &str) -> Result<String> {
    let params = &sc.makefileParams;
    let prefix = &sc.fileNamePrefix;
    let omhome = &params.omhome;
    let mut w = TextWriter::new();
    w.lit("# FIXME: before you push into master...\nRUNTIMEDIR=");
    w.s(omhome);
    w.lit("/include/omc/c/\n#COPY_RUNTIMEFILES=$(FMI_ME_OBJS:%= && (OMCFILE=% && cp $(RUNTIMEDIR)/$$OMCFILE.c $$OMCFILE.c))\n\nfmu:\n");
    let cmake = openmodelica_util::Config::simulationCodeTarget()? == "msvc"
        || openmodelica_util::Config::targetIsMinGWForMSVC()?;
    let (rm, copy_dir, copy) = if cmake {
        (
            "\tcmake -E rm -f ",
            "/share/omc/runtime/c/fmi/buildproject\" ",
            "\tcmake -E copy ",
        )
    } else {
        ("\trm -f ", "/share/omc/runtime/c/fmi/buildproject/\"* ", "\tcp -a ")
    };
    w.lit(rm);
    w.s(hash);
    w.lit(".fmutmp/sources/");
    w.s(prefix);
    w.lit("_init.xml\n");
    w.lit(if cmake {
        "\tcmake -E copy_directory \""
    } else {
        "\tcp -a \""
    });
    w.s(omhome);
    w.lit(copy_dir);
    w.s(hash);
    w.lit(".fmutmp/sources\n");
    w.lit(copy);
    w.s(prefix);
    w.lit("_FMU.libs ");
    w.s(hash);
    w.lit(".fmutmp/sources/");
    w.soft_nl();
    w.nl();
    Ok(w.out)
}
