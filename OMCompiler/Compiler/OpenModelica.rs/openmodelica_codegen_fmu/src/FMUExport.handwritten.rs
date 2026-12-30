// mmtorust-replaces: modelDescription translateModelDescription lsDaeManifest terminalsAndIcons
// mmtorust-replaces: simulationFlagsJson defFile
// mmtorust-replaces: numberOfEventIndicators
// mmtorust-exports: buildDescription model_name_prefix

use super::*;
use arcstr::ArcStr;
use metamodelica::{List, Real, Ref, Result};
use openmodelica_ast::Absyn;
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_types::{ClassInf, DAE};
use openmodelica_simcode_types::{SimCode, SimCodeFunction, SimCodeVar};
use openmodelica_text_writer::{TextWriter, push_int, write_file};
use openmodelica_util::{Config, FMI, Flags, MMath, Settings, System, Util};
use std::collections::{HashMap, HashSet};
use std::format;

type Var = Ref<SimCodeVar::SimVar>;

const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

pub fn modelDescription(
    simCode: Ref<SimCode::SimCode>,
    guid: ArcStr,
    FMUVersion: ArcStr,
    FMUType: ArcStr,
    sourceFiles: List<ArcStr>,
) -> Result<ArcStr> {
    Ok(model_description(&simCode, &guid, &FMUVersion, &FMUType, &sourceFiles)?.into())
}

pub fn translateModelDescription(
    simCode: Ref<SimCode::SimCode>,
    guid: ArcStr,
    FMUVersion: ArcStr,
    FMUType: ArcStr,
    sourceFiles: List<ArcStr>,
) -> Result<()> {
    let sc = &simCode;
    let dir = format!("{}.fmutmp/", Util::hashFileNamePrefix(&sc.fileNamePrefix)?);
    if Flags::getConfigBool(Flags::FMU_WITH_FMI2.clone())? {
        let md = model_description(sc, &guid, "2.0", &FMUType, &sourceFiles)?;
        write_file(&format!("{dir}modelDescription.fmi2.xml"), md)?;
    }
    let md = model_description(sc, &guid, &FMUVersion, &FMUType, &sourceFiles)?;
    write_file(&format!("{dir}modelDescription.xml"), md)?;
    if FMUVersion == "3.0" && sc.daeModeData.is_some() && FMI::isFMIMEType(&FMUType) {
        write_file(
            &format!("{dir}extra/org.fmi-standard.fmi-ls-dae/fmi-ls-manifest.xml"),
            ls_dae_manifest(sc)?,
        )?;
        if Flags::getConfigBool(Flags::FMU_ACAUSAL_COMPONENT.clone())? {
            write_file(
                &format!("{dir}extra/{}/fmi-ls-manifest.xml", U::fmiLsDaeAcausalName()),
                ls_dae_acausal_manifest(sc)?,
            )?;
        }
    }
    let terminals = U::getFMI3Terminals(sc, FMI::isFMIVersion20(&FMUVersion)?)?;
    if !terminals.is_empty() {
        write_file(
            &format!("{dir}terminalsAndIcons/terminalsAndIcons.xml"),
            terminals_and_icons(&terminals)?,
        )?;
    }
    if let Some(flags @ SimCode::FmiSimulationFlags::FMI_SIMULATION_FLAGS { .. }) = &sc.fmiSimulationFlags {
        write_file(
            &format!("{dir}resources/{}_flags.json", sc.fileNamePrefix),
            simulation_flags_json(flags),
        )?;
    }
    Ok(())
}

pub fn lsDaeManifest(simCode: Ref<SimCode::SimCode>) -> Result<ArcStr> {
    Ok(ls_dae_manifest(&simCode)?.into())
}

pub fn terminalsAndIcons(terminals: List<SimCode::FmiTerminal>) -> Result<ArcStr> {
    Ok(terminals_and_icons(&terminals)?.into())
}

pub fn simulationFlagsJson(flags: SimCode::FmiSimulationFlags) -> Result<ArcStr> {
    Ok(simulation_flags_json(&flags).into())
}

pub fn defFile(simCode: Ref<SimCode::SimCode>, FMUVersion: ArcStr) -> Result<ArcStr> {
    let prefix = &simCode.fileNamePrefix;
    let mut w = TextWriter::new();
    w.lit("EXPORTS\n  ;***************************************************\n  ;Common Functions\n  ;****************************************************\n");
    let fmi3 = FMI::isFMIVersion30(&FMUVersion)?;
    let experimental = !fmi3 && Flags::isSet(Flags::FMU_EXPERIMENTAL.clone())?;
    w.indent(2, |w| {
        for f in if fmi3 { &DEF_EXPORTS_3[..] } else { &DEF_EXPORTS_2[..] } {
            w.s(prefix);
            w.lit(f);
        }
        if experimental {
            w.lit(";***************************************************\n; Experimetnal function for FMI for ModelExchange\n;****************************************************\n");
            w.s(prefix);
            w.lit("_fmiGetSpecificDerivatives @45");
        }
    });
    Ok(w.out.into())
}

pub fn numberOfEventIndicators(simCode: Ref<SimCode::SimCode>) -> Result<i32> {
    event_indicators(&simCode)
}

/// buildDescription.xml of an FMU with C sources. FMI 2.0.4 uses the format of FMI 3.0.
pub fn buildDescription(sc: &Ref<SimCode::SimCode>, source_files: &List<ArcStr>) -> Result<String> {
    let id = model_name_prefix(sc);
    let zlib = source_files.iter().any(|f| f == "ModelicaExternalC/ModelicaMatIO.c");
    let mut w = TextWriter::new();
    w.lit(XML_DECLARATION);
    w.lit("<fmiBuildDescription fmiVersion=\"3.0\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"https://raw.githubusercontent.com/modelica/fmi-standard/v3.0.2/schema/fmi3BuildDescription.xsd\">\n");
    w.indent(2, |w| -> Result<()> {
        w.lit("<BuildConfiguration modelIdentifier=\"");
        w.s(&id);
        w.lit("\">\n  <SourceFileSet language=\"C17\">\n");
        w.indent(4, |w| {
            w.lines(source_files.iter().filter(|f| !f.ends_with(".rs")), |w, f| {
                w.lit("<SourceFile name=\"");
                w.s(f);
                w.lit("\"/>");
            });
            w.soft_nl();
            w.lit("<PreprocessorDefinition name=\"FMI2_OVERRIDE_FUNCTION_PREFIX\"/>\n<PreprocessorDefinition name=\"FMI3_OVERRIDE_FUNCTION_PREFIX\"/>\n");
            if zlib {
                w.lit("<PreprocessorDefinition name=\"HAVE_ZLIB\" value=\"1\"/>");
            }
            w.soft_nl();
            w.lit("<IncludeDirectory name=\".\"/>\n<IncludeDirectory name=\"fmi\"/>\n");
            if zlib {
                w.lit("<IncludeDirectory name=\"ModelicaExternalC/zlib\"/>");
            }
            w.soft_nl();
        });
        w.lit("  </SourceFileSet>\n");
        w.indent(2, |w| -> Result<()> {
            if source_files.iter().any(|f| f.ends_with(".rs")) {
                w.lit("<SourceFileSet language=\"Rust2024\" compiler=\"cargo\" compilerOptions=\"rustc --release --manifest-path rust/SimulationRuntime/rust/Cargo.toml -p openmodelica_simulation_runtime --lib --crate-type staticlib\">\n");
                w.indent(2, |w| {
                    w.lines(source_files.iter().filter(|f| f.ends_with(".rs")), |w, f| {
                        w.lit("<SourceFile name=\"");
                        w.s(f);
                        w.lit("\"/>");
                    });
                    w.soft_nl();
                });
                w.lit("</SourceFileSet>");
            }
            w.soft_nl();
            w.lines(U::fmuExternalLibraries(&sc.makefileParams.libs)?.iter(), |w, lib| {
                w.lit("<Library name=\"");
                w.xml(lib);
                w.lit("\" external=\"true\"/>");
            });
            w.soft_nl();
            Ok(())
        })?;
        w.lit("</BuildConfiguration>\n");
        Ok(())
    })?;
    w.lit("</fmiBuildDescription>");
    Ok(w.out)
}

pub fn model_name_prefix(sc: &Ref<SimCode::SimCode>) -> ArcStr {
    System::makeC89Identifier(sc.fileNamePrefix.clone())
}

fn model_description(
    sc: &Ref<SimCode::SimCode>,
    guid: &str,
    version: &str,
    fmu_type: &ArcStr,
    files: &List<ArcStr>,
) -> Result<String> {
    let vars = &sc.modelInfo.vars;
    let n = vars.stateVars.len() * 2 + vars.algVars.len() + vars.paramVars.len() + vars.aliasVars.len();
    let mut w = TextWriter::with_capacity(4096 + 400 * n as usize);
    w.lit(XML_DECLARATION);
    if version == "3.0" {
        fmi3_model_description(&mut w, sc, guid, fmu_type)?;
    } else {
        fmi2_model_description(&mut w, sc, guid, fmu_type, files)?;
    }
    Ok(w.out)
}

fn fmi2_model_description(
    w: &mut TextWriter,
    sc: &Ref<SimCode::SimCode>,
    guid: &str,
    fmu_type: &ArcStr,
    files: &List<ArcStr>,
) -> Result<()> {
    let md = Md::new(sc)?;
    w.lit("<fmiModelDescription\n");
    w.indent(2, |w| -> Result<()> {
        attributes(w, sc, guid, false)?;
        w.lit(">\n");
        if FMI::isFMIMEType(fmu_type) {
            w.lit("<ModelExchange\n");
            w.indent(2, |w| {
                w.lit("modelIdentifier=\"");
                w.s(&model_name_prefix(sc));
                w.lit("\"\nneedsExecutionTool=\"false\"\ncompletedIntegratorStepNotNeeded=\"false\"\ncanBeInstantiatedOnlyOncePerProcess=\"false\"\ncanNotUseMemoryManagementFunctions=\"true\"\ncanGetAndSetFMUstate=\"true\"\ncanSerializeFMUstate=\"true\"\n");
                w.lit(if U::providesDirectionalDerivative(sc) {
                    "providesDirectionalDerivative=\"true\""
                } else {
                    "providesDirectionalDerivative=\"false\""
                });
                w.lit(">\n");
                source_files(w, files);
                w.soft_nl();
            });
            w.lit("</ModelExchange>");
        }
        w.soft_nl();
        if FMI::isFMICSType(fmu_type) {
            w.lit("<CoSimulation\n");
            w.indent(2, |w| -> Result<()> {
                w.lit("modelIdentifier=\"");
                w.xml(&model_name_prefix(sc));
                w.lit("\"\nneedsExecutionTool=\"false\"\ncanHandleVariableCommunicationStepSize=\"true\"\ncanInterpolateInputs=\"true\"\nmaxOutputDerivativeOrder=\"");
                w.int(U::maxOutputDerivativeOrder(sc, fmu_type)?);
                w.lit("\"\ncanRunAsynchronuously=\"false\"\ncanBeInstantiatedOnlyOncePerProcess=\"false\"\ncanNotUseMemoryManagementFunctions=\"true\"\ncanGetAndSetFMUstate=\"true\"\ncanSerializeFMUstate=\"true\"\n");
                w.lit(if U::providesDirectionalDerivative(sc) {
                    "providesDirectionalDerivative=\"true\""
                } else {
                    "providesDirectionalDerivative=\"false\""
                });
                w.lit(">\n");
                source_files(w, files);
                w.soft_nl();
                Ok(())
            })?;
            w.lit("</CoSimulation>");
        }
        w.soft_nl();
        md.unit_definitions(w)?;
        w.soft_nl();
        md.type_definitions2(w)?;
        w.soft_nl();
        w.lit(log_categories(md.experimental, false));
        w.soft_nl();
        if let Some(s) = &sc.simulationSettingsOpt {
            w.lit("<DefaultExperiment ");
            default_experiment(w, s);
            w.lit("/>");
        }
        w.soft_nl();
        md.model_variables2(w)?;
        w.soft_nl();
        md.model_structure2(w);
        w.soft_nl();
        Ok(())
    })?;
    w.lit("</fmiModelDescription>");
    Ok(())
}

fn fmi3_model_description(w: &mut TextWriter, sc: &Ref<SimCode::SimCode>, guid: &str, fmu_type: &ArcStr) -> Result<()> {
    let md = Md::new(sc)?;
    w.lit("<fmiModelDescription\n");
    w.indent(2, |w| -> Result<()> {
        attributes(w, sc, guid, true)?;
        w.lit(">\n");
        let directional = if U::providesDirectionalDerivative(sc) {
            "providesDirectionalDerivatives=\"true\""
        } else {
            "providesDirectionalDerivatives=\"false\""
        };
        if FMI::isFMIMEType(fmu_type) {
            w.lit("<ModelExchange\n");
            w.indent(2, |w| {
                w.lit("modelIdentifier=\"");
                w.s(&model_name_prefix(sc));
                w.lit("\"\nneedsExecutionTool=\"false\"\ncanBeInstantiatedOnlyOncePerProcess=\"false\"\ncanGetAndSetFMUState=\"true\"\ncanSerializeFMUState=\"true\"\n");
                w.lit(directional);
                w.soft_nl();
                w.lit("providesAdjointDerivatives=\"false\"\nprovidesPerElementDependencies=\"false\"\nneedsCompletedIntegratorStep=\"true\"/>");
            });
        }
        w.soft_nl();
        if FMI::isFMICSType(fmu_type) {
            w.lit("<CoSimulation\n");
            w.indent(2, |w| -> Result<()> {
                w.lit("modelIdentifier=\"");
                w.xml(&model_name_prefix(sc));
                w.lit("\"\nneedsExecutionTool=\"false\"\ncanHandleVariableCommunicationStepSize=\"true\"\ncanBeInstantiatedOnlyOncePerProcess=\"false\"\nmaxOutputDerivativeOrder=\"");
                w.int(U::maxOutputDerivativeOrder(sc, fmu_type)?);
                w.lit("\"\nprovidesIntermediateUpdate=\"false\"\nmightReturnEarlyFromDoStep=\"true\"\ncanReturnEarlyAfterIntermediateUpdate=\"false\"\nhasEventMode=\"true\"\nprovidesEvaluateDiscreteStates=\"false\"\nrecommendedIntermediateInputSmoothness=\"0\"\ncanGetAndSetFMUState=\"true\"\ncanSerializeFMUState=\"true\"\n");
                w.lit(directional);
                w.soft_nl();
                w.lit("providesAdjointDerivatives=\"false\"\nprovidesPerElementDependencies=\"false\"/>");
                Ok(())
            })?;
        }
        w.soft_nl();
        if FMI::isFMISEType(fmu_type) {
            w.lit("<ScheduledExecution\n");
            w.indent(2, |w| {
                w.lit("modelIdentifier=\"");
                w.xml(&model_name_prefix(sc));
                w.lit("\"\nneedsExecutionTool=\"false\"\ncanBeInstantiatedOnlyOncePerProcess=\"false\"\ncanGetAndSetFMUState=\"true\"\ncanSerializeFMUState=\"true\"\n");
                w.lit(directional);
                w.soft_nl();
                w.lit("providesAdjointDerivatives=\"false\"\nprovidesPerElementDependencies=\"false\"/>");
            });
        }
        w.soft_nl();
        md.unit_definitions(w)?;
        w.soft_nl();
        md.type_definitions3(w)?;
        w.soft_nl();
        w.lit(log_categories(md.experimental, true));
        w.soft_nl();
        if let Some(s) = &sc.simulationSettingsOpt {
            w.lit("<DefaultExperiment ");
            default_experiment(w, s);
            w.lit("/>");
        }
        w.soft_nl();
        U::cacheFMI3VariableAliases(sc)?;
        let view = U::fmi3ArrayView(sc.clone())?;
        let mv = Md::new(&view)?;
        let res = (|| -> Result<()> {
            mv.model_variables3(w, fmu_type)?;
            w.soft_nl();
            mv.model_structure3(w)
        })();
        U::clearFMI3VariableAliases();
        res?;
        w.soft_nl();
        md.annotations(w)?;
        w.soft_nl();
        Ok(())
    })?;
    w.lit("</fmiModelDescription>");
    Ok(())
}

fn attributes(w: &mut TextWriter, sc: &Ref<SimCode::SimCode>, guid: &str, fmi3: bool) -> Result<()> {
    let info = &sc.modelInfo;
    w.lit(if fmi3 {
        "fmiVersion=\"3.0\"\nmodelName=\""
    } else {
        "fmiVersion=\"2.0\"\nmodelName=\""
    });
    let mut name = String::new();
    push_path(&mut name, &info.name);
    w.xml(&name);
    w.lit(if fmi3 {
        "\"\ninstantiationToken=\"{"
    } else {
        "\"\nguid=\"{"
    });
    w.s(guid);
    w.lit("}\"\ndescription=\"");
    xml_text(w, &info.description);
    w.lit("\"\nversion=\"");
    xml_text(w, &info.version);
    w.lit("\"\n");
    for (attr, value) in [
        ("author=\"", &info.author),
        ("copyright=\"", &info.copyright),
        ("license=\"", &info.license),
    ] {
        if !value.is_empty() {
            w.lit(attr);
            xml_text(w, value);
            w.lit("\"");
        }
        w.soft_nl();
    }
    w.lit("generationTool=\"OpenModelica Compiler ");
    w.xml(&Settings::getVersionNr());
    w.lit("\"\ngenerationDateAndTime=\"");
    let dt = Util::getCurrentDateTime();
    w.int(dt.year);
    for (sep, v) in [
        ("-", dt.mon),
        ("-", dt.mday),
        ("T", dt.hour),
        (":", dt.min),
        (":", dt.sec),
    ] {
        w.lit(sep);
        if v < 10 {
            w.lit("0");
        }
        w.int(v);
    }
    w.lit("Z\"\nvariableNamingConvention=\"structured");
    if fmi3 {
        w.lit("\"\nxmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"\nxsi:noNamespaceSchemaLocation=\"https://raw.githubusercontent.com/modelica/fmi-standard/main/schema/fmi3ModelDescription.xsd\"");
    } else {
        w.lit("\"\nnumberOfEventIndicators=\"");
        w.int(event_indicators(sc)?);
        w.lit("\"");
    }
    Ok(())
}

/// A string that the template printed into a text before it escaped it:
/// "\r\n" is "\n".
fn xml_text(w: &mut TextWriter, s: &str) {
    if s.contains("\r\n") {
        w.xml(&s.replace("\r\n", "\n"));
    } else {
        w.xml(s);
    }
}

fn event_indicators(sc: &Ref<SimCode::SimCode>) -> Result<i32> {
    Ok(if Config::simCodeTarget()? == "Cpp" {
        sc.zeroCrossings.len() as i32
    } else {
        sc.modelInfo.varInfo.numZeroCrossings
    })
}

fn source_files(w: &mut TextWriter, files: &List<ArcStr>) {
    if files.is_empty() {
        return;
    }
    w.lit("<SourceFiles>\n");
    w.indent(2, |w| {
        w.lines(files.iter(), |w, f| {
            w.lit("<File name=\"");
            w.s(f);
            w.lit("\" />");
        });
        w.soft_nl();
    });
    w.lit("</SourceFiles>");
}

fn log_categories(experimental: bool, fmi3: bool) -> &'static str {
    match (experimental, fmi3) {
        (false, false) => {
            "<LogCategories>\n  <Category name=\"logEvents\" />\n  <Category name=\"logSingularLinearSystems\" />\n  <Category name=\"logNonlinearSystems\" />\n  <Category name=\"logDynamicStateSelection\" />\n  <Category name=\"logStatusWarning\" />\n  <Category name=\"logStatusDiscard\" />\n  <Category name=\"logStatusError\" />\n  <Category name=\"logStatusFatal\" />\n  <Category name=\"logStatusPending\" />\n  <Category name=\"logAll\" />\n  <Category name=\"logFmi2Call\" />\n</LogCategories>"
        }
        (false, true) => {
            "<LogCategories>\n  <Category name=\"logEvents\" />\n  <Category name=\"logSingularLinearSystems\" />\n  <Category name=\"logNonlinearSystems\" />\n  <Category name=\"logDynamicStateSelection\" />\n  <Category name=\"logStatusWarning\" />\n  <Category name=\"logStatusDiscard\" />\n  <Category name=\"logStatusError\" />\n  <Category name=\"logStatusFatal\" />\n  <Category name=\"logStatusPending\" />\n  <Category name=\"logAll\" />\n  <Category name=\"logFmi3Call\" />\n</LogCategories>"
        }
        (true, false) => {
            "<LogCategories>\n  <Category name=\"logEvents\" description=\"logEvents\" />\n  <Category name=\"logSingularLinearSystems\" description=\"logSingularLinearSystems\" />\n  <Category name=\"logNonlinearSystems\" description=\"logNonlinearSystems\" />\n  <Category name=\"logDynamicStateSelection\" description=\"logDynamicStateSelection\" />\n  <Category name=\"logStatusWarning\" description=\"logStatusWarning\" />\n  <Category name=\"logStatusDiscard\" description=\"logStatusDiscard\" />\n  <Category name=\"logStatusError\" description=\"logStatusError\" />\n  <Category name=\"logStatusFatal\" description=\"logStatusFatal\" />\n  <Category name=\"logStatusPending\" description=\"logStatusPending\" />\n  <Category name=\"logAll\" description=\"logAll\" />\n  <Category name=\"logFmi2Call\" description=\"logFmi2Call\" />\n</LogCategories>"
        }
        (true, true) => {
            "<LogCategories>\n  <Category name=\"logEvents\" description=\"logEvents\" />\n  <Category name=\"logSingularLinearSystems\" description=\"logSingularLinearSystems\" />\n  <Category name=\"logNonlinearSystems\" description=\"logNonlinearSystems\" />\n  <Category name=\"logDynamicStateSelection\" description=\"logDynamicStateSelection\" />\n  <Category name=\"logStatusWarning\" description=\"logStatusWarning\" />\n  <Category name=\"logStatusDiscard\" description=\"logStatusDiscard\" />\n  <Category name=\"logStatusError\" description=\"logStatusError\" />\n  <Category name=\"logStatusFatal\" description=\"logStatusFatal\" />\n  <Category name=\"logStatusPending\" description=\"logStatusPending\" />\n  <Category name=\"logAll\" description=\"logAll\" />\n  <Category name=\"logFmi3Call\" description=\"logFmi3Call\" />\n</LogCategories>"
        }
    }
}

fn default_experiment(w: &mut TextWriter, s: &SimCode::SimulationSettings) {
    w.lit("startTime=\"");
    w.real(s.startTime);
    w.lit("\" stopTime=\"");
    w.real(s.stopTime);
    w.lit("\" tolerance=\"");
    w.real(s.tolerance);
    w.lit("\" stepSize=\"");
    w.real(s.stepSize);
    w.lit("\"");
}

fn push_path(out: &mut String, mut p: &Absyn::Path) {
    loop {
        match p {
            Absyn::Path::QUALIFIED { name, path } => {
                out.push_str(name);
                out.push('.');
                p = path;
            }
            Absyn::Path::IDENT { name } => return out.push_str(name),
            Absyn::Path::FULLYQUALIFIED { path } => p = path,
        }
    }
}

fn path(w: &mut TextWriter, p: &Absyn::Path) {
    w.begin();
    push_path(&mut w.out, p);
}

/// The name of a variable, with "_D_" for "$", XML-escaped.
fn fmi_name(w: &mut TextWriter, cr: &DAE::ComponentRef) -> Result<()> {
    w.begin();
    U::push_fmi_name(&mut w.out, cr)
}

fn export_name(w: &mut TextWriter, v: &SimCodeVar::SimVar) -> Result<()> {
    match &v.exportVar {
        Some(cr) => fmi_name(w, cr),
        None => Err("exportVar"),
    }
}

/// `$dummy` or `der($dummy)`, which the model descriptions leave out.
fn is_dummy(cr: &DAE::ComponentRef) -> bool {
    match cr {
        DAE::ComponentRef::CREF_QUAL {
            ident, componentRef, ..
        } => ident == "$DER" && is_dummy_ident(componentRef),
        _ => is_dummy_ident(cr),
    }
}

fn is_dummy_ident(cr: &DAE::ComponentRef) -> bool {
    matches!(cr, DAE::ComponentRef::CREF_IDENT { ident, subscriptLst, .. } if ident == "$dummy" && subscriptLst.is_empty())
}

/// ` name="value"` for a constant, a Real one if
/// `real_only`.
fn constant_attr(w: &mut TextWriter, name: &str, e: &Option<Ref<DAE::Exp>>, real_only: bool) {
    use DAE::Exp as E;
    let Some(e) = e.as_deref() else { return };
    let constant = match e {
        E::RCONST { .. } => true,
        E::ICONST { .. } | E::SCONST { .. } | E::BCONST { .. } | E::ENUM_LITERAL { .. } => !real_only,
        _ => false,
    };
    if !constant {
        return;
    }
    w.lit(" ");
    w.lit(name);
    w.lit("=\"");
    match e {
        E::RCONST { real } => w.real(*real),
        E::ICONST { integer } => w.int(*integer),
        E::SCONST { string } => w.xml(string),
        E::BCONST { bool } => w.bool(*bool),
        E::ENUM_LITERAL { index, .. } => w.int(*index),
        _ => {}
    }
    w.lit("\"");
}

/// ` name="value"` if `value` is not empty.
fn attr(w: &mut TextWriter, name: &str, value: &str) {
    if !value.is_empty() {
        w.lit(" ");
        w.lit(name);
        w.lit("=\"");
        w.s(value);
        w.lit("\"");
    }
}

fn xml_attr(w: &mut TextWriter, name: &str, value: &str) {
    if !value.is_empty() {
        w.lit(" ");
        w.lit(name);
        w.lit("=\"");
        w.xml(value);
        w.lit("\"");
    }
}

fn variability(v: &Option<SimCodeVar::Variability>, force: bool) -> &'static str {
    use SimCodeVar::Variability as V;
    match v {
        Some(V::DISCRETE) => "discrete",
        Some(V::FIXED) => "fixed",
        Some(V::CONSTANT) => "constant",
        Some(V::CONTINUOUS) if force => "continuous",
        Some(V::TUNABLE) => "tunable",
        _ => "",
    }
}

fn causality(c: &Option<SimCodeVar::Causality>, force: bool) -> &'static str {
    use SimCodeVar::Causality as C;
    match c {
        Some(C::NONECAUS) => "none",
        Some(C::OUTPUT) => "output",
        Some(C::INPUT) => "input",
        Some(C::LOCAL) if force => "local",
        Some(C::PARAMETER) => "parameter",
        Some(C::CALCULATED_PARAMETER) => "calculatedParameter",
        _ => "",
    }
}

fn is_input(v: &SimCodeVar::SimVar) -> bool {
    matches!(v.causality, Some(SimCodeVar::Causality::INPUT))
}

fn is_alias(v: &SimCodeVar::SimVar) -> bool {
    matches!(v.aliasvar, SimCodeVar::AliasVariable::ALIAS { .. })
}

fn exact_or_approx(v: &SimCodeVar::SimVar) -> bool {
    matches!(
        v.initial_,
        Some(SimCodeVar::Initial::EXACT | SimCodeVar::Initial::APPROX)
    )
}

fn int_attr(w: &mut TextWriter, name: &str, value: i64) {
    w.lit(" ");
    w.lit(name);
    w.lit("=\"");
    w.int(value);
    w.lit("\"");
}

fn str_int(s: ArcStr) -> Result<i64> {
    Ok(metamodelica::stringInt(s)? as i64)
}

/// The name of the variable that `v` is an alias of, or of `v`.
fn alias_set(v: &SimCodeVar::SimVar) -> Result<String> {
    let mut name = String::new();
    U::push_fmi_name(
        &mut name,
        match &v.aliasvar {
            SimCodeVar::AliasVariable::ALIAS { varName } => varName,
            _ => &v.name,
        },
    )?;
    Ok(name)
}

fn alias_units(vars: &SimCodeVar::SimVars) -> Result<HashMap<String, &str>> {
    let mut units: HashMap<String, &str> = HashMap::new();
    for v in vars.aliasVars.iter() {
        if let SimCodeVar::AliasVariable::ALIAS { .. } = &v.aliasvar {
            let unit = units.entry(alias_set(v)?).or_default();
            if unit.is_empty() {
                *unit = &v.unit;
            }
        }
    }
    if !units.is_empty() {
        for vars in [
            &vars.stateVars,
            &vars.derivativeVars,
            &vars.algVars,
            &vars.discreteAlgVars,
            &vars.paramVars,
        ] {
            for v in vars.iter().filter(|v| !v.unit.is_empty()) {
                if let Some(unit) = units.get_mut(&alias_set(v)?) {
                    *unit = &v.unit;
                }
            }
        }
    }
    units.retain(|_, unit| !unit.is_empty());
    Ok(units)
}

/// What the variables of one modelDescription.xml share.
struct Md<'a> {
    sc: &'a Ref<SimCode::SimCode>,
    experimental: bool,
    force_attributes: bool,
    export_clocks: bool,
    /// Each unit definition and its dimensions.
    units: HashMap<&'a str, (&'a SimCode::UnitDefinition, String)>,
    /// The unit of each set of Real alias variables, by the name of its variable.
    alias_units: HashMap<String, &'a str>,
    states: Vec<&'a Var>,
}

impl<'a> Md<'a> {
    fn new(sc: &'a Ref<SimCode::SimCode>) -> Result<Self> {
        let info = &sc.modelInfo;
        let mut units = HashMap::with_capacity(info.unitDefinitions.len() as usize);
        for u in info.unitDefinitions.iter() {
            units
                .entry(u.name.as_str())
                .or_insert_with(|| (u, dimensions(&u.baseUnit)));
        }
        Ok(Md {
            sc,
            experimental: Flags::isSet(Flags::FMU_EXPERIMENTAL.clone())?,
            force_attributes: Flags::isSet(Flags::DUMP_FORCE_FMI_ATTRIBUTES.clone())?,
            export_clocks: Flags::getConfigBool(Flags::EXPORT_CLOCKS_IN_MODELDESCRIPTION.clone())?,
            units,
            alias_units: alias_units(&info.vars)?,
            states: info.vars.stateVars.iter().collect(),
        })
    }

    fn unit_definitions(&self, w: &mut TextWriter) -> Result<()> {
        let units = &self.sc.modelInfo.unitDefinitions;
        if units.is_empty() {
            return Ok(());
        }
        w.lit("<UnitDefinitions>\n");
        w.indent(2, |w| -> Result<()> {
            w.try_lines(units.iter(), |w, u| {
                w.lit("<Unit ");
                if !u.name.is_empty() {
                    w.lit("name=\"");
                    w.s(&u.name);
                    w.lit("\"");
                }
                w.lit(">\n");
                w.indent(2, |w| -> Result<()> {
                    if let SimCode::BaseUnit::BASEUNIT { factor, offset, .. } = &u.baseUnit {
                        base_unit(w, &u.baseUnit);
                        let dims = dimensions(&u.baseUnit);
                        for other in units.iter() {
                            if let SimCode::BaseUnit::BASEUNIT {
                                factor: other_factor,
                                offset: other_offset,
                                ..
                            } = &other.baseUnit
                                && u.name != other.name
                                && dims == dimensions(&other.baseUnit)
                            {
                                w.nl();
                                w.lit("<DisplayUnit name=\"");
                                w.xml(&other.name);
                                w.lit("\" factor=\"");
                                w.real(metamodelica::realDiv(*factor, *other_factor)?);
                                w.lit("\" offset=\"");
                                w.real(metamodelica::realDiv(*offset - *other_offset, *other_factor)?);
                                w.lit("\"/>");
                            }
                        }
                    }
                    for d in u.displayUnits.iter() {
                        w.nl();
                        w.lit("<DisplayUnit name=\"");
                        w.xml(&d.name);
                        w.lit("\" factor=\"");
                        w.real(d.factor);
                        w.lit("\" offset=\"");
                        w.real(d.offset);
                        w.lit("\"/>");
                    }
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("</Unit>");
                Ok(())
            })?;
            w.soft_nl();
            Ok(())
        })?;
        w.lit("</UnitDefinitions>");
        Ok(())
    }

    fn type_definitions2(&self, w: &mut TextWriter) -> Result<()> {
        let types = U::getEnumerationTypes(&self.sc.modelInfo.vars)?;
        let saved = w.save();
        w.lit("<TypeDefinitions>\n");
        let empty = w.indent(2, |w| -> Result<bool> {
            let start = w.out.len();
            w.lines(types.iter(), |w, v| {
                if let DAE::Type::T_ENUMERATION { path: p, names, .. } = &*v.type_ {
                    w.lit("<SimpleType name=\"");
                    path(w, p);
                    w.lit("\">\n  <Enumeration>\n");
                    w.indent(4, |w| {
                        enumeration_items(w, names);
                        w.soft_nl();
                    });
                    w.lit("  </Enumeration>\n</SimpleType>");
                }
            });
            w.soft_nl();
            if self.export_clocks {
                self.clocks(w)?;
            }
            w.soft_nl();
            Ok(w.out.len() == start)
        })?;
        if empty && types.is_empty() {
            w.restore(saved);
        } else {
            w.lit("</TypeDefinitions>");
        }
        Ok(())
    }

    fn type_definitions3(&self, w: &mut TextWriter) -> Result<()> {
        let types = U::getEnumerationTypes(&self.sc.modelInfo.vars)?;
        let saved = w.save();
        w.lit("<TypeDefinitions>\n");
        let empty = w.indent(2, |w| {
            let start = w.out.len();
            w.lines(types.iter(), |w, v| {
                if let DAE::Type::T_ENUMERATION { path: p, names, .. } = &*v.type_ {
                    w.lit("<EnumerationType name=\"");
                    path(w, p);
                    w.lit("\" quantity=\"");
                    path(w, p);
                    w.lit("\">\n");
                    w.indent(2, |w| {
                        enumeration_items(w, names);
                        w.soft_nl();
                    });
                    w.lit("</EnumerationType>");
                }
            });
            let empty = w.out.len() == start;
            w.soft_nl();
            empty
        });
        if empty {
            w.restore(saved);
        } else {
            w.lit("</TypeDefinitions>");
        }
        Ok(())
    }

    /// The clocks of the clocked partitions, in TypeDefinitions.
    fn clocks(&self, w: &mut TextWriter) -> Result<()> {
        let saved = w.save();
        w.lit("<Clocks>\n");
        let empty = w.indent(2, |w| -> Result<bool> {
            let start = w.out.len();
            w.try_lines(self.sc.clockedPartitions.iter(), |w, p| partition_clocks(w, p))?;
            let empty = w.out.len() == start;
            w.soft_nl();
            Ok(empty)
        })?;
        if empty {
            w.restore(saved);
        } else {
            w.lit("</Clocks>");
        }
        Ok(())
    }

    fn model_variables2(&self, w: &mut TextWriter) -> Result<()> {
        let vars = &self.sc.modelInfo.vars;
        w.lit("<ModelVariables>\n");
        let start = w.out.len();
        w.text(|w| -> Result<()> {
            for group in [
                &vars.stateVars,
                &vars.derivativeVars,
                &vars.algVars,
                &vars.discreteAlgVars,
                &vars.paramVars,
                &vars.aliasVars,
                &vars.intAlgVars,
                &vars.intParamVars,
                &vars.intAliasVars,
                &vars.boolAlgVars,
                &vars.boolParamVars,
                &vars.boolAliasVars,
                &vars.stringAlgVars,
                &vars.stringParamVars,
                &vars.stringAliasVars,
            ] {
                w.try_lines(group.iter(), |w, v| self.scalar_variable(w, v, 0))?;
                w.soft_nl();
            }
            System::tmpTickReset(0);
            w.lines(self.sc.modelInfo.functions.iter(), |w, f| {
                if let SimCodeFunction::Function::Function::EXTERNAL_FUNCTION {
                    dynamicLoad: true,
                    extName,
                    language,
                    ..
                } = &**f
                {
                    w.lit("<ExternalFunction\n");
                    w.indent(2, |w| {
                        w.lit("name=\"");
                        ext_function_name(w, extName, language);
                        w.lit("\"\nvalueReference=\"");
                        w.int(System::tmpTick());
                        w.lit("\"/>");
                    });
                }
            });
            Ok(())
        })?;
        if w.out.len() == start {
            w.lit("<!-- Index of variable = \"1\" -->\n<ScalarVariable\n  name=\"time\"\n");
            w.indent(2, |w| -> Result<()> {
                w.lit("valueReference=\"");
                w.s(&U::getFMI3TimeValueReference(self.sc)?);
                w.lit("\"\ndescription=\"Simulation time\"\ncausality=\"independent\"\nvariability=\"continuous\">\n<Real/>\n");
                Ok(())
            })?;
            w.lit("</ScalarVariable>");
        }
        w.soft_nl();
        w.lit("</ModelVariables>");
        Ok(())
    }

    /// `element`: the position of `v` in its array variable.
    fn scalar_variable(&self, w: &mut TextWriter, v: &Var, element: i32) -> Result<()> {
        if let DAE::Type::T_ARRAY { .. } = &*v.type_ {
            return w.try_lines((0..).zip(U::getScalarElements(v.clone())?.iter()), |w, (i, v)| {
                self.scalar_variable(w, v, i)
            });
        }
        if is_dummy(&v.name) || v.exportVar.is_none() {
            return Ok(());
        }
        w.lit("<!-- Index of variable = \"");
        w.int(U::getVariableFMIIndex(v));
        w.lit("\" -->\n<ScalarVariable\n");
        w.indent(2, |w| -> Result<()> {
            self.scalar_variable_attributes(w, v)?;
            w.lit(">\n");
            match &*v.type_ {
                DAE::Type::T_REAL { .. } => self.scalar_type(w, v, "<Real", element)?,
                DAE::Type::T_INTEGER { .. } => self.scalar_type(w, v, "<Integer", element)?,
                DAE::Type::T_BOOL { .. } => self.scalar_type(w, v, "<Boolean", element)?,
                DAE::Type::T_STRING { .. } => self.scalar_type(w, v, "<String", element)?,
                DAE::Type::T_ENUMERATION { path: p, .. } => {
                    w.lit("<Enumeration declaredType=\"");
                    path(w, p);
                    self.scalar_type(w, v, "\"", element)?;
                }
                _ => w.lit("UNKOWN_TYPE"),
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit("</ScalarVariable>");
        Ok(())
    }

    fn scalar_variable_attributes(&self, w: &mut TextWriter, v: &Var) -> Result<()> {
        let clock_index = U::getClockIndex(v, self.sc)?;
        w.lit("name=\"");
        export_name(w, v)?;
        w.lit("\"\nvalueReference=\"");
        w.s(&U::getValueReference(v.clone(), self.sc, false)?);
        w.lit("\"\n");
        if !v.comment.is_empty() {
            w.lit("description=\"");
            w.xml(&v.comment);
            w.lit("\"");
        }
        w.soft_nl();
        let var = if clock_index.is_some() {
            "discrete"
        } else if matches!(&*v.type_, DAE::Type::T_REAL { .. }) {
            variability(&v.variability, self.force_attributes)
        } else {
            match &v.variability {
                Some(SimCodeVar::Variability::CONTINUOUS) | None => "discrete",
                var => variability(var, self.force_attributes),
            }
        };
        if !var.is_empty() {
            w.lit("variability=\"");
            w.lit(var);
            w.lit("\"");
        }
        w.soft_nl();
        let caus = causality(&v.causality, self.force_attributes);
        if !caus.is_empty() {
            w.lit("causality=\"");
            w.lit(caus);
            w.lit("\"");
        }
        w.soft_nl();
        if let Some(i) = clock_index
            && self.export_clocks
        {
            w.lit("clockIndex=\"");
            w.int(i);
            w.lit("\"");
        }
        w.soft_nl();
        if let BackendDAE::VarKind::CLOCKED_STATE { previousName, .. } = &v.varKind {
            let previous = U::getVariableFMIIndex(&U::cref2simvar(previousName.clone(), self.sc)?);
            if self.export_clocks {
                w.lit("previous=\"");
                w.int(previous);
                w.lit("\"");
            }
        }
        w.soft_nl();
        let initial = U::getFmiInitialAttributeStr(v)?;
        if !initial.is_empty() {
            w.lit("initial=\"");
            w.s(&initial);
            w.lit("\"");
        }
        Ok(())
    }

    /// The type element of a ScalarVariable, from `open` to "/>".
    fn scalar_type(&self, w: &mut TextWriter, v: &Var, open: &str, element: i32) -> Result<()> {
        w.lit(open);
        self.start2(w, v);
        if let BackendDAE::VarKind::STATE_DER { .. } = &v.varKind {
            w.lit(" derivative=\"");
            w.int(self.state_index(v.index)? + element);
            w.lit("\"");
        }
        constant_attr(w, "min", &v.minValue, false);
        constant_attr(w, "max", &v.maxValue, false);
        constant_attr(w, "nominal", &v.nominalValue, true);
        self.unit2(w, v)?;
        if v.relativeQuantity {
            w.lit(" relativeQuantity=\"true\"");
        }
        w.lit("/>");
        Ok(())
    }

    /// FMI 2.0: all variables of an alias set have the same unit.
    fn unit2(&self, w: &mut TextWriter, v: &SimCodeVar::SimVar) -> Result<()> {
        if v.unit.is_empty()
            && !self.alias_units.is_empty()
            && let DAE::Type::T_REAL { .. } = &*v.type_
            && let Some(unit) = self.alias_units.get(&alias_set(v)?)
        {
            xml_attr(w, "unit", unit);
        } else {
            self.unit(w, v);
        }
        Ok(())
    }

    /// The index of the state whose derivative has SimVar index `index`.
    fn state_index(&self, index: i32) -> Result<i32> {
        let offset = if Config::simCodeTarget()? == "Cpp" {
            0
        } else {
            self.states.len() as i32
        };
        match usize::try_from(index - offset).ok().and_then(|i| self.states.get(i)) {
            Some(s) => Ok(s.variable_index.unwrap_or(0)),
            None => Err("listGet"),
        }
    }

    fn start2(&self, w: &mut TextWriter, v: &SimCodeVar::SimVar) {
        if is_alias(v) || v.initialValue.is_none() {
            return;
        }
        if is_input(v) || exact_or_approx(v) {
            constant_attr(w, "start", &v.initialValue, false);
        }
    }

    fn unit(&self, w: &mut TextWriter, v: &SimCodeVar::SimVar) {
        xml_attr(w, "unit", &v.unit);
        if self.declared_display_unit(&v.unit, &v.displayUnit) {
            w.lit(" displayUnit=\"");
            w.xml(&v.displayUnit);
            w.lit("\"");
        }
    }

    /// The display unit is declared in UnitDefinitions.
    fn declared_display_unit(&self, unit: &str, display_unit: &str) -> bool {
        let Some((u, dims)) = self.units.get(unit) else {
            return false;
        };
        u.displayUnits.iter().any(|d| d.name == display_unit)
            || (!dims.is_empty()
                && unit != display_unit
                && self.units.get(display_unit).is_some_and(|(_, d)| d == dims))
    }

    fn model_structure2(&self, w: &mut TextWriter) {
        let Some(ms) = &self.sc.modelStructure else {
            w.lit("<ModelStructure>\n</ModelStructure>");
            return;
        };
        let vars = &self.sc.modelInfo.vars;
        let mut sizes = HashMap::new();
        for group in [
            &vars.stateVars,
            &vars.derivativeVars,
            &vars.algVars,
            &vars.discreteAlgVars,
            &vars.paramVars,
            &vars.aliasVars,
            &vars.intAlgVars,
            &vars.intParamVars,
            &vars.intAliasVars,
            &vars.boolAlgVars,
            &vars.boolParamVars,
            &vars.boolAliasVars,
        ] {
            for v in group.iter() {
                if let (DAE::Type::T_ARRAY { .. }, Some(i)) = (&*v.type_, v.fmi_index) {
                    sizes.insert(
                        i,
                        v.numArrayElement.iter().filter_map(|d| d.parse::<i32>().ok()).product(),
                    );
                }
            }
        }
        w.lit("<ModelStructure>\n");
        w.indent(2, |w| {
            let deps = ms.hasDependencies;
            unknowns2(w, "Outputs", &ms.fmiOutputs.fmiUnknownsList, deps, &sizes);
            w.soft_nl();
            unknowns2(w, "Derivatives", &ms.fmiDerivatives.fmiUnknownsList, deps, &sizes);
            w.soft_nl();
            if self.export_clocks {
                unknowns2(w, "DiscreteStates", &ms.fmiDiscreteStates.fmiUnknownsList, deps, &sizes);
            }
            w.soft_nl();
            unknowns2(
                w,
                "InitialUnknowns",
                &ms.fmiInitialUnknowns.fmiUnknownsList,
                deps,
                &sizes,
            );
            w.soft_nl();
        });
        w.lit("</ModelStructure>");
    }

    fn model_variables3(&self, w: &mut TextWriter, fmu_type: &ArcStr) -> Result<()> {
        let vars = &self.sc.modelInfo.vars;
        let num_states = U::numScalarElems(&vars.stateVars)?;
        w.text(|w| -> Result<()> {
            w.lit("<ModelVariables>\n");
            w.indent(2, |w| -> Result<()> {
                w.lit("<Float64 name=\"time\" valueReference=\"");
                w.s(&U::getFMI3TimeValueReference(self.sc)?);
                w.lit("\" causality=\"independent\" variability=\"continuous\" description=\"Simulation time\"/>");
                w.soft_nl();
                for group in [
                    &vars.stateVars,
                    &vars.derivativeVars,
                    &vars.algVars,
                    &vars.discreteAlgVars,
                    &vars.paramVars,
                    &vars.aliasVars,
                    &vars.intAlgVars,
                    &vars.intParamVars,
                    &vars.intAliasVars,
                    &vars.boolAlgVars,
                    &vars.boolParamVars,
                    &vars.boolAliasVars,
                    &vars.stringAlgVars,
                    &vars.stringParamVars,
                    &vars.stringAliasVars,
                    &vars.extObjVars,
                ] {
                    w.try_lines(group.iter(), |w, v| self.variable3(w, v, num_states))?;
                    w.soft_nl();
                }
                let se = FMI::isFMISEType(fmu_type);
                w.try_lines(U::getFMI3Clocks(self.sc)?.iter(), |w, c| {
                    clock3(w, c, se);
                    Ok(())
                })?;
                w.soft_nl();
                let n = event_indicators(self.sc)?;
                if n > 0 {
                    let time_vr = str_int(U::getFMI3TimeValueReference(self.sc)?)?;
                    w.lines(1..=n as i64, |w, i| {
                        w.lit("<Float64 name=\"__zc_");
                        w.int(i - 1);
                        w.lit("\" valueReference=\"");
                        w.int(time_vr + i);
                        w.lit("\" causality=\"local\" variability=\"continuous\" initial=\"calculated\" description=\"event indicator ");
                        w.int(i - 1);
                        w.lit("\"/>");
                    });
                }
                w.soft_nl();
                if FMI::isFMIMEType(fmu_type)
                    && let Some(dae) = &self.sc.daeModeData
                {
                    let vr = U::getFMI3DaeModeValueReference(self.sc)?;
                    w.lit("<Boolean name=\"_D_daeMode\" valueReference=\"");
                    w.s(&vr);
                    w.lit("\" causality=\"structuralParameter\" variability=\"fixed\" start=\"false\" description=\"Set to true to enable DAE mode as defined by FMI-LS-DAE.\"/>\n");
                    let vr = str_int(vr)?;
                    w.try_lines(dae.residualVars.iter(), |w, v| -> Result<()> {
                        w.lit("<Float64 name=\"");
                        fmi_name(w, &v.name)?;
                        w.lit("\" valueReference=\"");
                        w.int(vr + 1 + v.index as i64);
                        w.lit("\" causality=\"local\" variability=\"continuous\" initial=\"calculated\" description=\"DAE-mode residual ");
                        w.int(v.index);
                        w.lit("\"/>");
                        Ok(())
                    })?;
                }
                w.soft_nl();
                Ok(())
            })?;
            w.lit("</ModelVariables>");
            Ok(())
        })
    }

    fn variable3(&self, w: &mut TextWriter, v: &Var, num_states: i32) -> Result<()> {
        let ty = match &*v.type_ {
            DAE::Type::T_COMPLEX {
                complexClassType: ClassInf::State::EXTERNAL_OBJ { .. },
                ..
            } => {
                w.lit("<Binary name=\"");
                fmi_name(w, &v.name)?;
                w.lit("\" valueReference=\"");
                w.s(&U::getFMI3ValueReference(v, self.sc)?);
                w.lit("\" ");
                description3(w, &v.comment);
                w.lit("causality=\"local\" variability=\"fixed\"/>");
                return Ok(());
            }
            DAE::Type::T_ARRAY { ty, .. } => {
                if v.exportVar.is_some() {
                    self.array_variable3(w, v, ty, num_states)?;
                }
                return Ok(());
            }
            ty => ty,
        };
        if (U::isFMI3NestableAlias(v) && !U::isFMI3AliasOfHiddenVariable(v, self.sc))
            || is_dummy(&v.name)
            || v.exportVar.is_none()
        {
            return Ok(());
        }
        match ty {
            DAE::Type::T_REAL { .. } => {
                w.lit("<Float64 ");
                let vr = self.common3(w, v)?;
                self.derivative3(w, v, vr, num_states)?;
                match &v.varKind {
                    _ if is_alias(v) => {}
                    BackendDAE::VarKind::STATE { .. } => start_attr(w, U::getFMI3StateStart(v)?),
                    _ => self.start2(w, v),
                }
                constant_attr(w, "min", &v.minValue, false);
                constant_attr(w, "max", &v.maxValue, false);
                constant_attr(w, "nominal", &v.nominalValue, true);
                self.unit(w, v);
                if v.relativeQuantity {
                    w.lit(" relativeQuantity=\"true\"");
                }
                self.close_with_aliases3(w, "Float64", v)?;
            }
            DAE::Type::T_INTEGER { .. } => {
                w.lit("<Int32 ");
                self.common3(w, v)?;
                self.start2(w, v);
                constant_attr(w, "min", &v.minValue, false);
                constant_attr(w, "max", &v.maxValue, false);
                self.close_with_aliases3(w, "Int32", v)?;
            }
            DAE::Type::T_BOOL { .. } => {
                w.lit("<Boolean ");
                self.common3(w, v)?;
                self.start2(w, v);
                self.close_with_aliases3(w, "Boolean", v)?;
            }
            DAE::Type::T_STRING { .. } => {
                w.lit("<String ");
                self.common3(w, v)?;
                w.lit(">");
                if !is_alias(v)
                    && (is_input(v)
                        || (exact_or_approx(v) && matches!(v.initialValue.as_deref(), Some(DAE::Exp::SCONST { .. }))))
                {
                    w.lit("<Start value=\"");
                    if let Some(DAE::Exp::SCONST { string }) = v.initialValue.as_deref() {
                        w.xml(string);
                    }
                    w.lit("\"/>");
                }
                self.aliases3(w, v)?;
                w.lit("</String>");
            }
            DAE::Type::T_ENUMERATION { path: p, .. } => {
                w.lit("<Enumeration ");
                self.common3(w, v)?;
                w.lit("declaredType=\"");
                path(w, p);
                w.lit("\"");
                self.start2(w, v);
                constant_attr(w, "min", &v.minValue, false);
                constant_attr(w, "max", &v.maxValue, false);
                self.close_with_aliases3(w, "Enumeration", v)?;
            }
            _ => {
                w.lit("<!-- UNKNOWN_TYPE ");
                w.s(&U::cref_str(&v.name)?);
                w.lit(" -->");
            }
        }
        Ok(())
    }

    fn array_variable3(&self, w: &mut TextWriter, v: &Var, ty: &DAE::Type, num_states: i32) -> Result<()> {
        let tag = match ty {
            DAE::Type::T_REAL { .. } => "Float64",
            DAE::Type::T_INTEGER { .. } => "Int32",
            DAE::Type::T_BOOL { .. } => "Boolean",
            DAE::Type::T_STRING { .. } => "String",
            DAE::Type::T_ENUMERATION { .. } => "Enumeration",
            _ => {
                w.lit("<!-- UNKNOWN_ARRAY_TYPE ");
                w.s(&U::cref_str(&v.name)?);
                w.lit(" -->");
                return Ok(());
            }
        };
        w.lit("<");
        w.lit(tag);
        w.lit(" ");
        let vr = self.common3(w, v)?;
        if let DAE::Type::T_REAL { .. } = ty {
            self.derivative3(w, v, vr, num_states)?;
        }
        if let DAE::Type::T_ENUMERATION { path: p, .. } = ty {
            w.lit("declaredType=\"");
            path(w, p);
            w.lit("\"");
        }
        if !matches!(ty, DAE::Type::T_STRING { .. }) && !is_alias(v) {
            match &v.varKind {
                BackendDAE::VarKind::STATE { .. } => start_attr(w, U::getFMI3StateStart(v)?),
                _ if exact_or_approx(v) || is_input(v) => start_attr(w, U::getFMI3ArrayStart(v)?),
                _ => {}
            }
        }
        if matches!(ty, DAE::Type::T_REAL { .. } | DAE::Type::T_INTEGER { .. }) {
            constant_attr(w, "min", &v.minValue, false);
            constant_attr(w, "max", &v.maxValue, false);
        }
        if let DAE::Type::T_REAL { .. } = ty {
            constant_attr(w, "nominal", &v.nominalValue, true);
            self.unit(w, v);
            if v.relativeQuantity {
                w.lit(" relativeQuantity=\"true\"");
            }
        }
        w.lit(">");
        for d in v.numArrayElement.iter() {
            w.lit("<Dimension start=\"");
            w.s(d);
            w.lit("\"/>");
        }
        w.lit("</");
        w.lit(tag);
        w.lit(">");
        Ok(())
    }

    fn common3(&self, w: &mut TextWriter, v: &Var) -> Result<ArcStr> {
        w.lit("name=\"");
        export_name(w, v)?;
        w.lit("\" valueReference=\"");
        let vr = U::getFMI3ValueReference(v, self.sc)?;
        w.s(&vr);
        w.lit("\" ");
        description3(w, &v.comment);
        let caus = causality(&v.causality, self.force_attributes);
        if !caus.is_empty() {
            w.lit("causality=\"");
            w.lit(caus);
            w.lit("\" ");
        }
        let var = variability(&v.variability, self.force_attributes);
        if !var.is_empty() {
            w.lit("variability=\"");
            w.lit(var);
            w.lit("\" ");
        }
        let initial = match &v.varKind {
            BackendDAE::VarKind::STATE { .. } => U::getFMI3StateInitialStr(v)?,
            _ => U::getFmiInitialAttributeStr(v)?,
        };
        if !initial.is_empty() {
            w.lit("initial=\"");
            w.s(&initial);
            w.lit("\" ");
        }
        Ok(vr)
    }

    fn derivative3(&self, w: &mut TextWriter, v: &Var, vr: ArcStr, num_states: i32) -> Result<()> {
        if let BackendDAE::VarKind::STATE_DER { .. } = &v.varKind {
            let vr = str_int(vr)?;
            int_attr(w, "derivative", vr - num_states as i64);
        }
        Ok(())
    }

    fn close_with_aliases3(&self, w: &mut TextWriter, tag: &str, v: &Var) -> Result<()> {
        let saved = w.save();
        w.lit(">");
        w.nl();
        let start = w.out.len();
        self.aliases3(w, v)?;
        if w.out.len() == start {
            w.restore(saved);
            w.lit("/>");
        } else {
            w.nl();
            w.lit("  </");
            w.lit(tag);
            w.lit(">");
        }
        Ok(())
    }

    fn aliases3(&self, w: &mut TextWriter, v: &Var) -> Result<()> {
        w.try_lines(U::getFMI3VariableAliases(self.sc, v)?.iter(), |w, a| {
            w.indent(4, |w| -> Result<()> {
                w.lit("<Alias name=\"");
                export_name(w, a)?;
                w.lit("\"");
                xml_attr(w, "description", &a.comment);
                w.lit("/>");
                Ok(())
            })
        })
    }

    fn model_structure3(&self, w: &mut TextWriter) -> Result<()> {
        U::cacheFMI3ValueReferences(self.sc)?;
        let res = w.text(|w| -> Result<()> {
            w.lit("<ModelStructure>\n");
            w.indent(2, |w| -> Result<()> {
                if let Some(ms) = &self.sc.modelStructure {
                    self.unknowns3(w, "Output", &ms.fmiOutputs.fmiUnknownsList)?;
                    w.soft_nl();
                    self.unknowns3(w, "ContinuousStateDerivative", &ms.fmiDerivatives.fmiUnknownsList)?;
                    w.soft_nl();
                    self.unknowns3(w, "InitialUnknown", &ms.fmiInitialUnknowns.fmiUnknownsList)?;
                    w.soft_nl();
                }
                self.event_indicators3(w)?;
                w.soft_nl();
                Ok(())
            })?;
            w.lit("</ModelStructure>");
            Ok(())
        });
        U::clearFMI3ValueReferences();
        res
    }

    fn unknowns3(&self, w: &mut TextWriter, element: &str, unknowns: &List<SimCode::FmiUnknown>) -> Result<()> {
        w.try_lines(unknowns.iter(), |w, u| {
            w.lit("<");
            w.lit(element);
            w.lit(" valueReference=\"");
            w.s(&U::getFMI3ValueReferenceFromFMIIndex(self.sc, u.index)?);
            w.lit("\"");
            w.s(&U::fmi3UnknownDependencyAttributes(self.sc, u)?);
            w.lit("/>");
            Ok(())
        })
    }

    fn event_indicators3(&self, w: &mut TextWriter) -> Result<()> {
        let n = event_indicators(self.sc)?;
        if n > 0 {
            let time_vr = str_int(U::getFMI3TimeValueReference(self.sc)?)?;
            w.lines(1..=n as i64, |w, i| {
                w.lit("<EventIndicator valueReference=\"");
                w.int(time_vr + i);
                w.lit("\"/>");
            });
        }
        Ok(())
    }

    fn annotations(&self, w: &mut TextWriter) -> Result<()> {
        let saved = w.save();
        w.lit("<Annotations>\n  <Annotation type=\"org.openmodelica\">\n");
        let empty = w.indent(4, |w| -> Result<bool> {
            let start = w.out.len();
            let figures = &self.sc.fmiFigures;
            if !figures.is_empty() {
                w.lit("<Figures version=\"1\">\n");
                w.indent(2, |w| -> Result<()> {
                    w.try_lines(figures.iter(), figure3)?;
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("</Figures>");
            }
            w.soft_nl();
            let resource = U::getFMI3VisualizationResource(self.sc)?;
            if !resource.is_empty() {
                w.lit("<Visualization version=\"1\" file=\"");
                xml_text(w, &resource);
                w.lit("\"/>");
            }
            let empty = w.out.len() == start;
            w.soft_nl();
            Ok(empty)
        })?;
        if empty {
            w.restore(saved);
        } else {
            w.lit("  </Annotation>\n</Annotations>");
        }
        Ok(())
    }
}

fn enumeration_items(w: &mut TextWriter, names: &List<ArcStr>) {
    w.lines(names.iter().enumerate(), |w, (i, name)| {
        w.lit("<Item name=\"");
        w.s(name);
        w.lit("\" value=\"");
        w.int(i as i64 + 1);
        w.lit("\"/>");
    });
}

fn base_unit(w: &mut TextWriter, u: &SimCode::BaseUnit) {
    let SimCode::BaseUnit::BASEUNIT {
        s,
        m,
        kg,
        A,
        K,
        mol,
        cd,
        rad,
        factor,
        offset,
    } = u
    else {
        return;
    };
    w.lit("<BaseUnit ");
    for (name, e) in [
        ("mol", mol),
        ("cd", cd),
        ("m", m),
        ("s", s),
        ("A", A),
        ("K", K),
        ("kg", kg),
        ("rad", rad),
    ] {
        if *e != 0 {
            w.lit(name);
            w.lit("=\"");
            w.int(*e);
            w.lit("\" ");
        }
    }
    let one = metamodelica::OrderedFloat(1.0);
    let zero = metamodelica::OrderedFloat(0.0);
    let tol = metamodelica::OrderedFloat(1e-6);
    if !metamodelica::realAlmostEq(*factor, one, tol) {
        w.lit("factor=\"");
        w.real(*factor);
        w.lit("\" ");
    }
    if !metamodelica::realAlmostEq(*offset, zero, tol) {
        w.lit("offset=\"");
        w.real(*offset);
        w.lit("\" ");
    }
    w.lit("/>");
}

/// The exponents of the base unit, "s.m.kg.A.K.mol.cd.rad".
fn dimensions(u: &SimCode::BaseUnit) -> String {
    let mut out = String::new();
    if let SimCode::BaseUnit::BASEUNIT {
        s,
        m,
        kg,
        A,
        K,
        mol,
        cd,
        rad,
        ..
    } = u
    {
        for (i, e) in [s, m, kg, A, K, mol, cd, rad].into_iter().enumerate() {
            if i > 0 {
                out.push('.');
            }
            push_int(&mut out, *e as i64);
        }
    }
    out
}

fn partition_clocks(w: &mut TextWriter, p: &SimCode::ClockedPartition) -> Result<()> {
    use DAE::ClockKind as K;
    use DAE::Exp as E;
    match &*p.baseClock {
        K::REAL_CLOCK { interval } => match &**interval {
            E::RCONST { real } => real_sub_clocks(w, p, *real)?,
            _ => w.lit("<Clock><Inferred/></Clock>"),
        },
        K::RATIONAL_CLOCK {
            intervalCounter,
            resolution,
        } => match (&**intervalCounter, &**resolution) {
            (E::ICONST { integer: counter }, E::ICONST { integer: resolution }) => {
                rational_sub_clocks(w, p, *counter, *resolution)
            }
            _ => w.lit("<Clock><Inferred/></Clock>"),
        },
        K::INFERRED_CLOCK => w.lit("<Clock><Inferred/></Clock>"),
        _ => w.lit("<Clock><Triggered/></Clock>"),
    }
    Ok(())
}

fn real_sub_clocks(w: &mut TextWriter, p: &SimCode::ClockedPartition, interval: Real) -> Result<()> {
    w.try_lines(p.subPartitions.iter(), |w, sp| {
        let Some((fsub, fsuper, snom, sres)) = sub_clock(sp) else {
            return Ok(());
        };
        w.lit("<Clock><Inferred\n");
        w.indent(8, |w| -> Result<()> {
            w.lit("interval=\"");
            let factor = metamodelica::realDiv(
                metamodelica::OrderedFloat(fsub as f64),
                metamodelica::OrderedFloat(fsuper as f64),
            )?;
            w.real(interval * factor);
            w.lit("\"\n");
            if snom > 0 {
                w.lit("shiftCounter=\"");
                w.int(snom);
                w.lit("\"");
            }
            w.soft_nl();
            if sres > 1 {
                w.lit("resolution=\"");
                w.int(sres);
                w.lit("\"");
            }
            w.soft_nl();
            w.lit("/></Clock>");
            Ok(())
        })
    })
}

fn rational_sub_clocks(w: &mut TextWriter, p: &SimCode::ClockedPartition, counter: i32, resolution: i32) {
    w.lines(p.subPartitions.iter(), |w, sp| {
        let Some((fsub, fsuper, snom, sres)) = sub_clock(sp) else {
            return;
        };
        w.lit("<Clock><Inferred\n");
        w.indent(8, |w| {
            w.lit("intervalCounter=\"");
            w.int(counter.wrapping_mul(fsub).wrapping_mul(sres));
            w.lit("\"\n");
            if snom > 0 {
                w.lit("shiftCounter=\"");
                w.int(snom.wrapping_mul(resolution).wrapping_mul(fsuper));
                w.lit("\"");
            }
            w.soft_nl();
            w.lit("resolution=\"");
            w.int(resolution.wrapping_mul(sres).wrapping_mul(fsuper));
            w.lit("\"\n/></Clock>");
        });
    });
}

/// The factor of a sub-clock and its shift in intervals of the sub-clock.
fn sub_clock(sp: &SimCode::SubPartition) -> Option<(i32, i32, i32, i32)> {
    match &sp.subClock {
        BackendDAE::SubClock::SUBCLOCK { factor, shift, .. } => {
            let shift = MMath::divRational(shift.clone(), factor.clone()).ok()?;
            Some((factor.nom, factor.denom, shift.nom, shift.denom))
        }
        _ => None,
    }
}

/// `sizes`: the number of elements of the variables that are arrays, by their index.
fn unknowns2(
    w: &mut TextWriter,
    element: &str,
    unknowns: &List<SimCode::FmiUnknown>,
    deps: bool,
    sizes: &HashMap<i32, i32>,
) {
    if unknowns.is_empty() {
        return;
    }
    w.lit("<");
    w.lit(element);
    w.lit(">\n");
    w.indent(2, |w| {
        let listed: HashSet<i32> = unknowns.iter().map(|u| u.index).collect();
        let elements = unknowns
            .iter()
            .flat_map(|u| (0..sizes.get(&u.index).copied().unwrap_or(1)).map(move |i| (u, u.index + i)))
            .filter(|(u, index)| *index == u.index || !listed.contains(index));
        w.lines(elements, |w, (u, index)| {
            w.lit("<Unknown index=\"");
            w.int(index);
            w.lit("\"");
            if deps {
                w.lit(" dependencies=\"");
                w.s(&U::fmiDependenciesString(u.dependencies.clone()));
                w.lit("\" dependenciesKind=\"");
                w.s(&U::fmiDependenciesKindString(u.dependenciesKind.clone()));
                w.lit("\"");
            }
            w.lit(" />");
        });
        w.soft_nl();
    });
    w.lit("</");
    w.lit(element);
    w.lit(">");
}

fn description3(w: &mut TextWriter, comment: &str) {
    if !comment.is_empty() {
        w.lit("description=\"");
        w.xml(comment);
        w.lit("\" ");
    }
}

fn start_attr(w: &mut TextWriter, start: ArcStr) {
    attr(w, "start", &start);
}

fn clock3(w: &mut TextWriter, c: &SimCode::FmiClock, se: bool) {
    w.lit("<Clock name=\"");
    if c.name.contains('$') {
        w.xml(&c.name.replace('$', "_D_"));
    } else {
        w.xml(&c.name);
    }
    w.lit("\" valueReference=\"");
    w.int(c.valueReference);
    w.lit(if se {
        "\" causality=\"input"
    } else {
        "\" causality=\"output"
    });
    w.lit("\" intervalVariability=\"");
    w.s(&c.intervalVariability);
    w.lit("\"");
    attr(w, "intervalDecimal", &c.intervalDecimal);
    if c.supportsFraction {
        w.lit(" supportsFraction=\"true\"");
    }
    attr(w, "intervalCounter", &c.intervalCounter);
    attr(w, "resolution", &c.resolution);
    w.lit("/>");
}

fn ext_function_name(w: &mut TextWriter, name: &str, language: &str) {
    w.s(name);
    if language == "FORTRAN 77" {
        w.lit("_");
    }
}

fn figure3(w: &mut TextWriter, f: &SimCode::FmiFigure) -> Result<()> {
    w.lit("<Figure");
    xml_attr(w, "title", &f.title);
    xml_attr(w, "group", &f.group);
    if f.preferred {
        w.lit(" preferred=\"true\"");
    }
    w.lit(">\n");
    w.indent(2, |w| -> Result<()> {
        w.try_lines(f.plots.iter(), plot3)?;
        if !f.caption.is_empty() {
            w.nl();
            w.lit("  <Caption>");
            w.xml(&f.caption);
            w.lit("</Caption>");
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("</Figure>");
    Ok(())
}

fn plot3(w: &mut TextWriter, p: &SimCode::FmiPlot) -> Result<()> {
    w.lit("<Plot");
    xml_attr(w, "title", &p.title);
    w.lit(">\n");
    w.indent(2, |w| -> Result<()> {
        axis3(w, "x", &p.xAxis);
        axis3(w, "y", &p.yAxis);
        w.text(|w| {
            w.try_lines(p.curves.iter(), |w, c| {
                w.lit("<Curve y=\"");
                fmi_name(w, &c.yVariable)?;
                w.lit("\"");
                if let Some(x) = &c.xVariable {
                    w.lit(" x=\"");
                    fmi_name(w, x)?;
                    w.lit("\"");
                }
                xml_attr(w, "legend", &c.legend);
                w.lit("/>");
                Ok(())
            })
        })?;
        if let Some(t) = &p.terminal {
            w.nl();
            w.lit("  <TerminalRef terminal=\"");
            w.xml(t);
            w.lit("\"/>");
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("</Plot>");
    Ok(())
}

fn axis3(w: &mut TextWriter, role: &str, a: &SimCode::FmiFigureAxis) {
    if a.label.is_empty() && a.unit.is_empty() && a.min.is_none() && a.max.is_none() && !a.logScale {
        return;
    }
    w.lit("<Axis role=\"");
    w.lit(role);
    w.lit("\"");
    xml_attr(w, "label", &a.label);
    xml_attr(w, "unit", &a.unit);
    for (name, value) in [("min", a.min), ("max", a.max)] {
        if let Some(r) = value {
            w.lit(" ");
            w.lit(name);
            w.lit("=\"");
            w.real(r);
            w.lit("\"");
        }
    }
    if a.logScale {
        w.lit(" scale=\"Log\"");
    }
    w.lit("/>");
    w.nl();
    w.lit("  ");
}

fn ls_dae_manifest(sc: &Ref<SimCode::SimCode>) -> Result<String> {
    let Some(dae) = &sc.daeModeData else {
        return Ok(XML_DECLARATION.to_owned());
    };
    let md = Md::new(sc)?;
    let mut w = TextWriter::new();
    w.lit(XML_DECLARATION);
    U::cacheFMI3ValueReferences(sc)?;
    let res = (|| -> Result<()> {
        w.lit("<fmiDAEManifest\n  xmlns:fmi-ls=\"http://fmi-standard.org/fmi-ls-manifest\"\n  fmi-ls:fmi-ls-name=\"org.fmi-standard.fmi-ls-dae\"\n");
        w.indent(2, |w| -> Result<()> {
            w.lit("fmi-ls:fmi-ls-version=\"");
            w.s(&U::fmiLsDaeVersion());
            w.lit("\"\nfmi-ls:fmi-ls-description=\"Layered standard for DAE support in FMI.\">\n<EnableDAEParameter valueReference=\"");
            w.s(&U::getFMI3DaeModeValueReference(sc)?);
            w.lit("\"/>\n<AlgebraicVariables>\n");
            w.indent(2, |w| -> Result<()> {
                w.try_lines(dae.algebraicVars.iter(), |w, v| {
                    w.lit("<AlgebraicVariable valueReference=\"");
                    w.s(&U::getFMI3ValueReference(v, sc)?);
                    w.lit("\"/>");
                    Ok(())
                })?;
                w.soft_nl();
                Ok(())
            })?;
            w.lit("</AlgebraicVariables>\n<ModelStructure>\n");
            w.indent(2, |w| -> Result<()> {
                w.text(|w| -> Result<()> {
                    if let Some(ms) = &sc.modelStructure {
                        md.unknowns3(w, "Output", &ms.fmiOutputs.fmiUnknownsList)?;
                        w.soft_nl();
                        md.unknowns3(w, "InitialUnknown", &ms.fmiInitialUnknowns.fmiUnknownsList)?;
                    }
                    Ok(())
                })?;
                w.soft_nl();
                w.text(|w| md.event_indicators3(w))?;
                w.soft_nl();
                w.try_lines(U::fmi3DaeResiduals(sc)?.iter(), |w, (vr, deps)| {
                    w.lit("<Residual valueReference=\"");
                    w.s(vr);
                    w.lit("\"");
                    w.s(deps);
                    w.lit("/>");
                    Ok(())
                })?;
                w.soft_nl();
                Ok(())
            })?;
            w.lit("</ModelStructure>\n");
            Ok(())
        })?;
        w.lit("</fmiDAEManifest>");
        Ok(())
    })();
    U::clearFMI3ValueReferences();
    res?;
    Ok(w.out)
}

/// --fmuAcausalComponent: OpenModelica's extension of fmi-ls-dae for a component
/// that is connected through its terminals after it is compiled. A
/// ConnectorResidual stands for the connection equation of one flow variable
/// (on its own: flow = 0), a StreamResidual for inStream of one stream variable
/// (on its own: inStream(stream) = stream). An importer that connects the
/// terminal replaces them by the equations of the connection.
fn ls_dae_acausal_manifest(sc: &Ref<SimCode::SimCode>) -> Result<String> {
    let mut w = TextWriter::new();
    w.lit(XML_DECLARATION);
    U::cacheFMI3ValueReferences(sc)?;
    let res = (|| -> Result<()> {
        w.lit("<fmiDAEAcausalManifest\n  xmlns:fmi-ls=\"http://fmi-standard.org/fmi-ls-manifest\"\n  fmi-ls:fmi-ls-name=\"");
        w.s(&U::fmiLsDaeAcausalName());
        w.lit("\"\n  fmi-ls:fmi-ls-version=\"");
        w.s(&U::fmiLsDaeAcausalVersion());
        w.lit("\"\n  fmi-ls:fmi-ls-description=\"OpenModelica extension of fmi-ls-dae: a component connected through its terminals.\">\n  <ConnectorResiduals>\n");
        w.indent(4, |w| -> Result<()> {
            for (tag, residuals) in [
                ("ConnectorResidual", U::fmi3ConnectorResiduals(sc)?),
                ("StreamResidual", U::fmi3StreamResiduals(sc)?),
            ] {
                w.try_lines(residuals.iter(), |w, (vr, name)| {
                    w.lit("<");
                    w.lit(tag);
                    w.lit(" valueReference=\"");
                    w.s(vr);
                    w.lit("\" terminal=\"");
                    w.xml(&U::connectorResidualTerminal(name.clone())?);
                    w.lit("\" variableName=\"");
                    w.xml(name);
                    w.lit("\"/>");
                    Ok(())
                })?;
                w.soft_nl();
            }
            Ok(())
        })?;
        w.lit("  </ConnectorResiduals>\n</fmiDAEAcausalManifest>");
        Ok(())
    })();
    U::clearFMI3ValueReferences();
    res?;
    Ok(w.out)
}

fn terminals_and_icons(terminals: &List<SimCode::FmiTerminal>) -> Result<String> {
    let mut w = TextWriter::new();
    w.lit(XML_DECLARATION);
    w.lit("<fmiTerminalsAndIcons fmiVersion=\"3.0\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"https://raw.githubusercontent.com/modelica/fmi-standard/v3.0.2/schema/fmi3TerminalsAndIcons.xsd\">\n  <Terminals>\n");
    w.indent(4, |w| -> Result<()> {
        w.try_lines(terminals.iter(), |w, t| {
            w.lit("<Terminal name=\"");
            w.xml(&t.name);
            w.lit(if t.isExpandable {
                "\" matchingRule=\"bus\""
            } else {
                "\" matchingRule=\"plug\""
            });
            xml_attr(w, "terminalKind", &t.terminalKind);
            w.lit(">\n");
            w.indent(2, |w| -> Result<()> {
                w.try_lines(t.members.iter(), |w, m| {
                    w.lit("<TerminalMemberVariable variableName=\"");
                    fmi_name(w, &m.variable)?;
                    w.lit("\" memberName=\"");
                    w.xml(&m.memberName);
                    w.lit("\" variableKind=\"");
                    w.s(&m.variableKind);
                    w.lit("\"/>");
                    Ok(())
                })?;
                w.soft_nl();
                w.try_lines(t.streamMembers.iter(), |w, m| {
                    w.lit("<TerminalStreamMemberVariable inStreamMemberName=\"");
                    w.xml(&m.inStreamMemberName);
                    w.lit("\" outStreamMemberName=\"");
                    w.xml(&m.outStreamMemberName);
                    w.lit("\" inStreamVariableName=\"");
                    fmi_name(w, &m.inStreamVariable)?;
                    w.lit("\" outStreamVariableName=\"");
                    fmi_name(w, &m.outStreamVariable)?;
                    w.lit("\"/>");
                    Ok(())
                })?;
                w.soft_nl();
                Ok(())
            })?;
            w.lit("</Terminal>");
            Ok(())
        })?;
        w.soft_nl();
        Ok(())
    })?;
    w.lit("  </Terminals>\n</fmiTerminalsAndIcons>");
    Ok(w.out)
}

fn simulation_flags_json(flags: &SimCode::FmiSimulationFlags) -> String {
    let mut w = TextWriter::new();
    if let SimCode::FmiSimulationFlags::FMI_SIMULATION_FLAGS { nameValueTuples } = flags {
        w.lit("{\n");
        w.indent(2, |w| {
            w.iter(nameValueTuples.iter(), ",\n", |w, (name, value)| {
                w.lit("\"");
                w.s(name);
                w.lit("\" : \"");
                w.s(value);
                w.lit("\"");
            });
            w.soft_nl();
        });
        w.lit("}");
    }
    w.out
}

const DEF_EXPORTS_2: [&str; 44] = [
    "_fmiGetTypesPlatform @1\n",
    "_fmiGetVersion @2\n",
    "_fmiSetDebugLogging @3\n",
    "_fmiInstantiate @4\n",
    "_fmiFreeInstance @5\n",
    "_fmiSetupExperiment @6\n",
    "_fmiEnterInitializationMode @7\n",
    "_fmiExitInitializationMode @8\n",
    "_fmiTerminate @9\n",
    "_fmiReset @10\n",
    "_fmiGetReal @11\n",
    "_fmiGetInteger @12\n",
    "_fmiGetBoolean @13\n",
    "_fmiGetString @14\n",
    "_fmiSetReal @15\n",
    "_fmiSetInteger @16\n",
    "_fmiSetBoolean @17\n",
    "_fmiSetString @18\n",
    "_fmiGetFMUstate @19\n",
    "_fmiSetFMUstate @20\n",
    "_fmiFreeFMUstate @21\n",
    "_fmiSerializedFMUstateSize @22\n",
    "_fmiSerializeFMUstate @23\n",
    "_fmiDeSerializeFMUstate @24\n",
    "_fmiGetDirectionalDerivative @25\n;***************************************************\n;Functions for FMI for Model Exchange\n;****************************************************\n",
    "_fmiEnterEventMode @26\n",
    "_fmiNewDiscreteStates @27\n",
    "_fmiEnterContinuousTimeMode @28\n",
    "_fmiCompletedIntegratorStep @29\n",
    "_fmiSetTime @30\n",
    "_fmiSetContinuousStates @31\n",
    "_fmiGetDerivatives @32\n",
    "_fmiGetEventIndicators @33\n",
    "_fmiGetContinuousStates @34\n",
    "_fmiGetNominalsOfContinuousStates @35\n;***************************************************\n;Functions for FMI for Co-Simulation\n;****************************************************\n",
    "_fmiSetRealInputDerivatives @36\n",
    "_fmiGetRealOutputDerivatives @37\n",
    "_fmiDoStep @38\n",
    "_fmiCancelStep @39\n",
    "_fmiGetStatus @40\n",
    "_fmiGetRealStatus @41\n",
    "_fmiGetIntegerStatus @42\n",
    "_fmiGetBooleanStatus @43\n",
    "_fmiGetStringStatus @44\n",
];

const DEF_EXPORTS_3: [&str; 75] = [
    "_fmi3GetVersion\n",
    "_fmi3SetDebugLogging\n",
    "_fmi3InstantiateModelExchange\n",
    "_fmi3InstantiateCoSimulation\n",
    "_fmi3InstantiateScheduledExecution\n",
    "_fmi3FreeInstance\n",
    "_fmi3EnterInitializationMode\n",
    "_fmi3ExitInitializationMode\n",
    "_fmi3EnterEventMode\n",
    "_fmi3Terminate\n",
    "_fmi3Reset\n",
    "_fmi3GetFloat32\n",
    "_fmi3GetFloat64\n",
    "_fmi3GetInt8\n",
    "_fmi3GetUInt8\n",
    "_fmi3GetInt16\n",
    "_fmi3GetUInt16\n",
    "_fmi3GetInt32\n",
    "_fmi3GetUInt32\n",
    "_fmi3GetInt64\n",
    "_fmi3GetUInt64\n",
    "_fmi3GetBoolean\n",
    "_fmi3GetString\n",
    "_fmi3GetBinary\n",
    "_fmi3GetClock\n",
    "_fmi3SetFloat32\n",
    "_fmi3SetFloat64\n",
    "_fmi3SetInt8\n",
    "_fmi3SetUInt8\n",
    "_fmi3SetInt16\n",
    "_fmi3SetUInt16\n",
    "_fmi3SetInt32\n",
    "_fmi3SetUInt32\n",
    "_fmi3SetInt64\n",
    "_fmi3SetUInt64\n",
    "_fmi3SetBoolean\n",
    "_fmi3SetString\n",
    "_fmi3SetBinary\n",
    "_fmi3SetClock\n",
    "_fmi3GetNumberOfVariableDependencies\n",
    "_fmi3GetVariableDependencies\n",
    "_fmi3GetFMUState\n",
    "_fmi3SetFMUState\n",
    "_fmi3FreeFMUState\n",
    "_fmi3SerializedFMUStateSize\n",
    "_fmi3SerializeFMUState\n",
    "_fmi3DeserializeFMUState\n",
    "_fmi3GetDirectionalDerivative\n",
    "_fmi3GetAdjointDerivative\n",
    "_fmi3EnterConfigurationMode\n",
    "_fmi3ExitConfigurationMode\n",
    "_fmi3GetIntervalDecimal\n",
    "_fmi3GetIntervalFraction\n",
    "_fmi3GetShiftDecimal\n",
    "_fmi3GetShiftFraction\n",
    "_fmi3SetIntervalDecimal\n",
    "_fmi3SetIntervalFraction\n",
    "_fmi3SetShiftDecimal\n",
    "_fmi3SetShiftFraction\n",
    "_fmi3EvaluateDiscreteStates\n",
    "_fmi3UpdateDiscreteStates\n;***************************************************\n;Functions for Model Exchange\n;****************************************************\n",
    "_fmi3EnterContinuousTimeMode\n",
    "_fmi3CompletedIntegratorStep\n",
    "_fmi3SetTime\n",
    "_fmi3SetContinuousStates\n",
    "_fmi3GetContinuousStateDerivatives\n",
    "_fmi3GetEventIndicators\n",
    "_fmi3GetContinuousStates\n",
    "_fmi3GetNominalsOfContinuousStates\n",
    "_fmi3GetNumberOfEventIndicators\n",
    "_fmi3GetNumberOfContinuousStates\n;***************************************************\n;Functions for Co-Simulation\n;****************************************************\n",
    "_fmi3EnterStepMode\n",
    "_fmi3GetOutputDerivatives\n",
    "_fmi3DoStep\n;***************************************************\n;Functions for Scheduled Execution\n;****************************************************\n",
    "_fmi3ActivateModelPartition",
];
