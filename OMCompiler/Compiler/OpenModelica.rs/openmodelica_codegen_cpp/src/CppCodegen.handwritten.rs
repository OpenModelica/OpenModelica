// mmtorust-replaces: translateModel translateModelFMU

use super::*;
use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_codegen_util::SimCodeCodegenUtil;
use openmodelica_simcode_types::{SimCode, SimCodeFunction};
use openmodelica_tpl::Tpl;
use openmodelica_util::{Config, Flags};
use std::format;

/// Writes template text: string literals and `concat!` with `lit`, other
/// values with `Put` (strings with `s`, integers with `int`).
macro_rules! wr {
    ($w:expr;) => {};
    ($w:expr; $l:literal $(, $($rest:tt)*)?) => {{
        $w.lit($l);
        wr!($w; $($($rest)*)?);
    }};
    ($w:expr; concat!($($c:tt)*) $(, $($rest:tt)*)?) => {{
        $w.lit(concat!($($c)*));
        wr!($w; $($($rest)*)?);
    }};
    ($w:expr; $e:expr $(, $($rest:tt)*)?) => {{
        crate::CppCodegen::handwritten::common::Put::put_to(&$e, $w);
        wr!($w; $($($rest)*)?);
    }};
}

#[path = "CppCodegen/algloop.rs"]
mod algloop;
#[path = "CppCodegen/common.rs"]
mod common;
#[path = "CppCodegen/dump.rs"]
mod dump;
#[path = "CppCodegen/eq.rs"]
mod eq;
#[path = "CppCodegen/exp.rs"]
mod exp;
#[path = "CppCodegen/files.rs"]
mod files;
#[path = "CppCodegen/fmu.rs"]
mod fmu;
#[path = "CppCodegen/functions.rs"]
mod functions;
#[path = "CppCodegen/init.rs"]
mod init;
#[path = "CppCodegen/initcpp.rs"]
mod initcpp;
#[path = "CppCodegen/jacobian.rs"]
mod jacobian;
#[path = "CppCodegen/mixed.rs"]
mod mixed;
#[path = "CppCodegen/model.rs"]
mod model;
#[path = "CppCodegen/simulation.rs"]
mod simulation;
#[path = "CppCodegen/stmt.rs"]
mod stmt;
#[path = "CppCodegen/vars.rs"]
mod vars;

pub(crate) fn write(name: &str, text: String) -> Result<()> {
    openmodelica_codegen_fmu::FMUExport::write_file(name, text)
}

fn translate(sc: &Ref<SimCode::SimCode>) -> Result<()> {
    let mut g = common::Gen::new(sc)?;
    let prefix = &sc.fileNamePrefix;
    let target = Config::simulationCodeTarget()?;
    write(&format!("OMCpp{prefix}Main.cpp"), g.main_file("", "")?)?;
    let mut complex_start = Tpl::TextWriter::buffer();
    write(
        &format!("{prefix}_init.xml"),
        g.model_init_xml_file(&mut complex_start)?,
    )?;
    let mut init = g.with_buffers(&format!("{}Initialize", g.class_name()));
    if model::flag(&Flags::HARDCODED_START_VALUES)? || model::flag(&Flags::GEN_DEBUG_SYMBOLS)? {
        write(
            &format!("OMCpp{prefix}InitializeParameter.cpp"),
            init.init_parameter_file()?,
        )?;
        write(
            &format!("OMCpp{prefix}InitializeAlgVars.cpp"),
            init.init_alg_vars_file()?,
        )?;
    }
    write(
        &format!("OMCpp{prefix}Initialize.cpp"),
        init.init_cpp_file(&complex_start)?,
    )?;
    write(&format!("OMCpp{prefix}Initialize.h"), g.init_header_file(&init)?)?;
    write(&format!("OMCpp{prefix}Types.h"), g.types_header_file()?)?;
    write(&format!("{prefix}.makefile"), g.makefile(&target, "", "", false)?)?;
    let mut fun = g.with_buffers("Functions");
    write(&format!("OMCpp{prefix}Functions.cpp"), fun.functions_file()?)?;
    write(&format!("OMCpp{prefix}Functions.h"), fun.functions_header_file()?)?;
    write(&format!("OMCpp{prefix}Jacobian.h"), g.jacobian_header_file()?)?;
    write(&format!("OMCpp{prefix}Jacobian.cpp"), g.jacobian_cpp_file()?)?;
    write(
        &format!("OMCpp{prefix}StateSelection.cpp"),
        g.state_selection_cpp_file()?,
    )?;
    write(
        &format!("OMCpp{prefix}StateSelection.h"),
        g.state_selection_header_file(),
    )?;
    let mut res = g.with_buffers(g.class_name());
    let residuals = res.update_residuals()?;
    write(&format!("OMCpp{prefix}Mixed.cpp"), g.mixed_cpp_file(&residuals)?)?;
    write(&format!("OMCpp{prefix}Mixed.h"), res.mixed_header_file()?)?;
    write(&format!("OMCpp{prefix}WriteOutput.cpp"), g.write_output_cpp_file()?)?;
    write(&format!("OMCpp{prefix}WriteOutput.h"), g.write_output_header_file())?;
    write(&format!("OMCpp{prefix}FactoryExport.cpp"), g.factory_file())?;
    write(
        &format!("{prefix}{}", g.run_script_suffix()),
        g.run_script("", "", "exec")?,
    )?;
    let algloop = SimCodeFunction::contextAlgloop();
    for m in sc.jacobianMatrices.iter() {
        for c in m.columns.iter() {
            g.algloop_files(
                c.columnEqns.iter(),
                &SimCodeFunction::contextAlgloopJacobian(),
                m.partitionIndex,
            )?;
        }
    }
    g.algloop_files(sc.allEquations.iter().chain(sc.initialEquations.iter()), &algloop, 0)?;
    for (i, part) in SimCodeCodegenUtil::getSubPartitions(sc.clockedPartitions.clone())?
        .iter()
        .enumerate()
    {
        g.algloop_files(
            part.equations.iter().chain(part.removedEquations.iter()),
            &algloop,
            i as i32 + 1,
        )?;
    }
    write(&format!("OMCpp{prefix}AlgLoopMain.cpp"), g.algloop_main_file()?)?;
    write(&format!("OMCpp{prefix}CalcHelperMain.cpp"), g.calc_helper_main_file()?)?;
    let update = g.update()?;
    write(&format!("OMCpp{prefix}.cpp"), g.simulation_cpp_file(&update)?)?;
    let members = g.member_variable_define()?;
    write(&format!("OMCpp{prefix}.h"), g.simulation_header_file(&members)?)?;
    Ok(())
}

pub fn translateModel(simCode: Ref<SimCode::SimCode>) -> Result<()> {
    translate(&simCode)
}

pub fn translateModelFMU(
    simCode: Ref<SimCode::SimCode>,
    FMUVersion: ArcStr,
    FMUType: ArcStr,
    sourceFiles: List<ArcStr>,
) -> Result<()> {
    fmu::translate_fmu(&simCode, &FMUVersion, &FMUType, &sourceFiles)
}
