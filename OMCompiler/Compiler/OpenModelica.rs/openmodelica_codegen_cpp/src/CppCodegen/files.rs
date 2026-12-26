//! `Main.cpp`, the makefile, the run script and `CalcHelperMain.cpp`.

use super::common::*;
use super::model::flag;
use metamodelica::Result;
use openmodelica_ast::Absyn;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_simcode_types::SimCode;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::{Config, Flags, System, Testsuite};

type W = TextWriter;

fn profiling() -> Result<arcstr::ArcStr> {
    Flags::getConfigString(Flags::PROFILING_LEVEL.clone())
}

pub(crate) fn measure_time_start(w: &mut W, start: &str, section: &str, define: &str) -> Result<()> {
    if profiling()? == "none" {
        return Ok(());
    }
    if !define.is_empty() {
        wr!(w; "#ifdef ", define);
    }
    w.soft_nl();
    w.indent(2, |w| {
        wr!(w; "MEASURETIME_REGION_DEFINE(", section, ", \"", section, "\");\nMEASURETIME_START(", start, ", ", section,
            ", \"", section, "\");\n");
    });
    if !define.is_empty() {
        w.lit("#endif");
    }
    Ok(())
}

pub(crate) fn measure_time_end(
    w: &mut W,
    start: &str,
    end: &str,
    target: &str,
    section: &str,
    define: &str,
) -> Result<()> {
    if profiling()? == "none" {
        return Ok(());
    }
    if !define.is_empty() {
        wr!(w; "#ifdef ", define);
    }
    w.soft_nl();
    w.indent(2, |w| {
        wr!(w; "MEASURETIME_END(", start, ",", end, ",", target, ", ", section, ");\n");
    });
    if !define.is_empty() {
        w.lit("#endif");
    }
    Ok(())
}

fn ident_of_path_dot(p: &Absyn::Path) -> String {
    match p {
        Absyn::Path::QUALIFIED { name, path } => format!("{name}.{}", last_ident(path)),
        Absyn::Path::IDENT { name } => name.to_string(),
        Absyn::Path::FULLYQUALIFIED { path } => last_ident(path).to_string(),
    }
}

fn is_windows(platform: &str) -> bool {
    platform == "win32" || platform == "win64"
}

impl Gen<'_> {
    fn lib_dir(&self) -> Result<String> {
        Ok(format!(
            "{}/lib/{}/omc/cpp/",
            self.sc.makefileParams.omhome,
            Config::targetTriple()?
        ))
    }

    fn results_file(&self, settings: &SimCode::SimulationSettings) -> Result<String> {
        let sc = &**self.sc;
        let dir = if Testsuite::isRunning()? {
            ""
        } else {
            &sc.makefileParams.compileDir
        };
        Ok(format!("{dir}{}_res.{}", sc.fileNamePrefix, settings.outputFormat))
    }

    /// The numbers of real, integer, boolean, string and pre variables.
    pub(crate) fn var_counts(&self) -> [i32; 5] {
        let vi = &self.sc.modelInfo.varInfo;
        let real = 2 * vi.numStateVars + vi.numAlgVars + vi.numParams + vi.numDiscreteReal;
        let int = vi.numIntAlgVars + vi.numIntParams;
        let boolean = vi.numBoolAlgVars + vi.numBoolParams;
        let string = vi.numStringAlgVars + vi.numStringParamVars;
        [real, int, boolean, string, real + int + boolean]
    }

    pub(crate) fn state_var_index(&self) -> Result<i32> {
        let mi = &self.sc.modelInfo;
        Ok(if U::hasResizableVars(mi) {
            U::resizableFixedSize(mi, 1)?
        } else {
            0
        })
    }

    pub(crate) fn main_file(&self, includes: &str, pre_run: &str) -> Result<String> {
        let sc = &**self.sc;
        let Some(st) = &sc.simulationSettingsOpt else {
            return Ok(String::new());
        };
        let mp = &sc.makefileParams;
        let name = &sc.modelInfo.name;
        let class = last_ident(name);
        let prof = profiling()?;
        let counts = self.var_counts();
        let mut w = W::with_capacity(8192);
        let w = &mut w;
        w.lit(concat!(
            "#include <Core/ModelicaDefine.h>\n",
            "#include <Core/Modelica.h>\n",
            "#include <Core/SimController/ISimController.h>\n",
            "#include <Core/System/FactoryExport.h>\n",
            "#include <Core/Utils/extension/logger.hpp>\n",
            "\n"
        ));
        let timer = |kind: &str| {
            format!(
                "#ifdef USE_SCOREP\n  #include <Core/Utils/extension/measure_time_scorep.hpp>\n#else\n  #include <Core/Utils/extension/measure_time_{kind}.hpp>\n#endif"
            )
        };
        match prof.as_str() {
            "none" => {}
            "all_perf" => w.lit(&timer("papi")),
            "all_stat" => w.lit(&timer("statistic")),
            _ => w.lit(&timer("rdtsc")),
        }
        w.soft_nl();
        w.s(includes);
        w.soft_nl();
        w.lit("#ifdef RUNTIME_STATIC_LINKING\n");
        w.indent(2, |w| {
            wr!(w; "#include \"OMCpp", sc.fileNamePrefix,
                "CalcHelperMain.cpp\"\n#include <SimCoreFactory/OMCFactory/StaticOMCFactory.h>\n");
        });
        w.lit(concat!(
            "#endif\n",
            "\n",
            "static long unsigned int getThreadNumber()\n",
            "{\n",
            "   return 0;\n",
            "}\n",
            "\n",
            "#if defined(_MSC_VER) || defined(__MINGW32__)\n",
            "#include <tchar.h>\n",
            "int _tmain(int argc, const _TCHAR* argv[])\n",
            "#else\n",
            "int main(int argc, const char* argv[])\n",
            "#endif\n",
            "{\n",
            "    // default program options\n",
            "    std::map<std::string, std::string> opts;\n"
        ));
        w.indent(4, |w| -> Result<()> {
            w.lit("opts[\"-S\"] = \"");
            w.real(st.startTime);
            w.lit("\";\nopts[\"-E\"] = \"");
            w.real(st.stopTime);
            w.lit("\";\nopts[\"-H\"] = \"");
            w.real(st.stepSize);
            wr!(w; "\";\nopts[\"-G\"] = \"", st.numberOfIntervals, "\";\nopts[\"-T\"] = \"");
            w.real(st.tolerance);
            wr!(w; "\";\nopts[\"-I\"] = \"", st.method, "\";\nopts[\"-P\"] = \"", st.outputFormat, "\";\nopts[\"-R\"] = \"",
                self.lib_dir()?, "\";\nopts[\"-M\"] = \"", mp.compileDir, "\";\nopts[\"-F\"] = \"", self.results_file(st)?,
                "\";\nopts[\"-B\"] = \"", st.variableFilter, "\";\nopts[\"--solver-threads\"] = \"");
            let nproc = Flags::getConfigInt(Flags::NUM_PROC.clone())?;
            if nproc > 0 {
                w.int(nproc);
            } else {
                w.lit("1");
            }
            w.lit("\";\n");
            if st.outputFormat == "empty" {
                w.lit("opts[\"-O\"] = \"none\";");
            }
            w.soft_nl();
            match prof.as_str() {
                "none" => w.lit("//no profiling used"),
                "all_perf" => w.lit(
                    "#ifdef USE_SCOREP\n  MeasureTimeScoreP::initialize();\n#else\n  MeasureTimePAPI::initialize(getThreadNumber);\n#endif",
                ),
                "all_stat" => w.lit(
                    " #ifdef USE_SCOREP\n   MeasureTimeScoreP::initialize();\n #else\n   MeasureTimeStatistic::initialize();\n #endif",
                ),
                _ => w.lit(
                    "#ifdef USE_SCOREP\n  MeasureTimeScoreP::initialize();\n#else\n  MeasureTimeRDTSC::initialize();\n#endif",
                ),
            }
            w.soft_nl();
            w.lit("try\n{\n      Logger::initialize();\n      Logger::setEnabled(true);\n");
            w.indent(6, |w| -> Result<()> {
                if prof != "none" {
                    w.lit(concat!(
                        "std::vector<MeasureTimeData*> *measureTimeArraySimulation = new std::vector<MeasureTimeData*>(size_t(2), NULL); //0 all, 1 setup\n",
                        "(*measureTimeArraySimulation)[0] = new MeasureTimeData(\"all\");\n",
                        "(*measureTimeArraySimulation)[1] = new MeasureTimeData(\"setup\");\n",
                        "MeasureTimeValues *measuredSimStartValues, *measuredSimEndValues, *measuredSetupStartValues, *measuredSetupEndValues;\n",
                        "\n",
                        "MeasureTime::addResultContentBlock(\""
                    ));
                    w.s(&dot_path(name));
                    w.lit(concat!(
                        "\",\"main\",measureTimeArraySimulation);\n",
                        "\n",
                        "measuredSimStartValues = MeasureTime::getZeroValues();\n",
                        "measuredSimEndValues = MeasureTime::getZeroValues();\n",
                        "measuredSetupStartValues = MeasureTime::getZeroValues();\n",
                        "measuredSetupEndValues = MeasureTime::getZeroValues();\n",
                        "\n"
                    ));
                    measure_time_start(w, "measuredSimStartValues", "all", "")?;
                    w.soft_nl();
                    measure_time_start(w, "measuredSetupStartValues", "setup", "")?;
                    w.soft_nl();
                    w.nl();
                }
                w.soft_nl();
                w.s(pre_run);
                w.soft_nl();
                w.lit(concat!(
                    "\n",
                    "#ifdef RUNTIME_STATIC_LINKING\n",
                    "  shared_ptr<StaticOMCFactory>  _factory =  shared_ptr<StaticOMCFactory>(new StaticOMCFactory());\n",
                    "#else\n",
                    "  shared_ptr<OMCFactory>  _factory =  shared_ptr<OMCFactory>(new OMCFactory());\n",
                    "#endif //RUNTIME_STATIC_LINKING\n",
                    "//SimController to start simulation\n",
                    "\n",
                    "std::pair<shared_ptr<ISimController>, SimSettings> simulation = _factory->createSimulation(argc, argv, opts);\n",
                    "\n",
                    "//create Modelica system\n",
                    "shared_ptr<ISimObjects> simObjects= simulation.first->getSimObjects();\n",
                    "weak_ptr<ISimData> simData = simObjects->LoadSimData(\""
                ));
                wr!(w; class, "\");\nweak_ptr<ISimVars> simVars = simObjects->LoadSimVars(\"", class, "\",", counts[0], ",",
                    counts[1], ",", counts[2], ",", counts[3], ",", counts[4], ",", sc.modelInfo.varInfo.numStateVars, ",",
                    self.state_var_index()?, ");\nweak_ptr<IMixedSystem> system = simulation.first->LoadSystem(\"OMCpp",
                    sc.fileNamePrefix, mp.dllext, "\",\"", class, "\");\n");
                if prof != "none" {
                    measure_time_end(
                        w,
                        "measuredSetupStartValues",
                        "measuredSetupEndValues",
                        "(*measureTimeArraySimulation)[1]",
                        "setup",
                        "",
                    )?;
                }
                w.soft_nl();
                if Flags::getConfigBool(Flags::LABELED_REDUCTION.clone())? {
                    wr!(w; "simulation.first->StartReduceDAE(simulation.second,\"", ident_of_path_dot(name), "\", \"", class,
                        "\", ");
                    w.bool(Flags::getConfigBool(Flags::LOAD_MSL_MODEL.clone())?);
                    w.lit(",");
                    w.bool(Flags::getConfigBool(Flags::LOAD_PACKAGE_FILE.clone())?);
                    w.lit(");");
                } else {
                    wr!(w; "simulation.first->Start(simulation.second, \"", class, "\");");
                }
                w.soft_nl();
                if prof != "none" {
                    measure_time_end(
                        w,
                        "measuredSimStartValues",
                        "measuredSimEndValues",
                        "(*measureTimeArraySimulation)[0]",
                        "all",
                        "",
                    )?;
                    w.soft_nl();
                    w.lit(concat!(
                        "MeasureTime::getInstance()->writeToJson();\n",
                        "MeasureTime::deinitialize();\n",
                        "\n",
                        "delete measuredSimStartValues;\n",
                        "delete measuredSimEndValues;\n",
                        "delete measuredSetupStartValues;\n",
                        "delete measuredSetupEndValues;"
                    ));
                }
                w.soft_nl();
                w.lit("\nLogger::finalize();\nreturn 0;\n");
                Ok(())
            })?;
            w.lit(concat!(
                "}\n",
                "catch (ModelicaSimulationError& ex)\n",
                "{\n",
                "    if (!ex.isSuppressed())\n",
                "        std::cerr << \"Simulation stopped with error in \" << error_id_string(ex.getErrorID()) << \": \"  << ex.what() << std::endl;\n",
                "    Logger::finalize();\n",
                "    return 1;\n",
                "}\n"
            ));
            Ok(())
        })?;
        w.lit("}");
        Ok(std::mem::take(&mut w.out))
    }

    pub(crate) fn run_script_suffix(&self) -> &'static str {
        if is_windows(&self.sc.makefileParams.platform) {
            ".bat"
        } else {
            ".sh"
        }
    }

    pub(crate) fn run_script(&self, pre_linux: &str, pre_windows: &str, exec_linux: &str) -> Result<String> {
        let sc = &**self.sc;
        let Some(st) = &sc.simulationSettingsOpt else {
            return Ok(String::new());
        };
        let mp = &sc.makefileParams;
        let real = |r| metamodelica::realString(r);
        let exec_params = format!(
            "-S {} -E {} -H {} -G {} -P {} -T {} -I {} -R \"{}\" -M \"{}\" -r \"{}\"",
            real(st.startTime),
            real(st.stopTime),
            real(st.stepSize),
            st.numberOfIntervals,
            st.outputFormat,
            real(st.tolerance),
            st.method,
            self.lib_dir()?,
            mp.compileDir,
            self.results_file(st)?
        );
        let output_param = if st.outputFormat == "empty" { "-O none" } else { "" };
        let lib_folder = self.lib_dir()?;
        let mut lib_paths = String::new();
        push_sep(&mut lib_paths, mp.libPaths.iter(), ";", |o, p| {
            o.push_str(p);
            Ok(())
        })?;
        let prefix = &sc.fileNamePrefix;
        let mut w = W::with_capacity(1024);
        let w = &mut w;
        match mp.platform.as_str() {
            "linux32" | "linux64" => {
                w.lit("#!/bin/sh\n");
                w.s(pre_linux);
                w.soft_nl();
                wr!(w; exec_linux, " ./", prefix, " ", exec_params, " ", output_param, " $*");
            }
            "win32" | "win64" => {
                let om_platform = System::openModelicaPlatform();
                let mingw = !om_platform.contains("msvc");
                w.lit("@echo off\nsetlocal\n");
                if mingw {
                    wr!(w; "if defined OMDEV set OMC_MSYS=%OMDEV%\\\\tools\\\\msys\\\\", om_platform);
                    w.nl();
                    wr!(w; "if not defined OMDEV set OMC_MSYS=", mp.omhome, "\\\\tools\\\\msys\\\\", om_platform);
                }
                w.soft_nl();
                wr!(w; "SET PATH=", mp.omhome, "/bin;", lib_folder, ";", lib_paths);
                if mingw {
                    wr!(w; ";%OMC_MSYS%\\\\bin;%OMC_MSYS%\\\\lib\\\\gcc\\\\", System::gccDumpMachine(), "\\\\",
                        System::gccVersion(), ";%OMC_MSYS%\\\\..\\\\usr\\\\bin");
                }
                wr!(w; ";%PATH%\nREM ::export PATH=", lib_folder, ":$PATH REPLACE C: with /C/\n");
                w.s(pre_windows);
                w.soft_nl();
                wr!(w; "\"", mp.compileDir, "/", prefix, ".exe\" ", exec_params, " ", output_param);
                w.soft_nl();
                w.lit("endlocal");
            }
            _ => {}
        }
        Ok(std::mem::take(&mut w.out))
    }

    pub(crate) fn calc_helper_main_file(&self) -> Result<String> {
        let p = &self.sc.fileNamePrefix;
        let mut w = W::with_capacity(2048);
        let w = &mut w;
        w.lit(concat!(
            "/*****************************************************************************\n",
            "*\n",
            "* Helper file that includes all generated calculation files, except the alg loops.\n",
            "* This file is generated by the OpenModelica Compiler and produced to speed-up the compile time.\n",
            "*\n",
            "*****************************************************************************/\n",
            "#include <Core/ModelicaDefine.h>\n",
            "#include <Core/Modelica.h>\n",
            "#include <Core/System/FactoryExport.h>\n",
            "#include <Core/System/DiscreteEvents.h>\n",
            "#include <Core/System/EventHandling.h>\n",
            "#include <Core/DataExchange/XmlPropertyReader.h>\n",
            "#include <Core/Utils/extension/logger.hpp>\n",
            "\n"
        ));
        for (i, f) in [
            "Types.h",
            "Functions.h",
            ".h",
            "Jacobian.h",
            "Mixed.h",
            "StateSelection.h",
            "WriteOutput.h",
            "Initialize.h",
            "AlgLoopMain.cpp",
            "FactoryExport.cpp",
            "Mixed.cpp",
            "Functions.cpp",
        ]
        .iter()
        .enumerate()
        {
            if i == 3 || i == 8 {
                w.lit("\n");
            }
            wr!(w; "#include \"OMCpp", p, *f, "\"\n");
        }
        if flag(&Flags::HARDCODED_START_VALUES)? || flag(&Flags::GEN_DEBUG_SYMBOLS)? {
            wr!(w; "#include \"OMCpp", p, "InitializeParameter.cpp\"\n#include \"OMCpp", p, "InitializeAlgVars.cpp\"");
        }
        w.soft_nl();
        wr!(w; "#include \"OMCpp", p, "Initialize.cpp\"\n#include \"OMCpp", p, "WriteOutput.cpp\"\n#include \"OMCpp", p,
            "Jacobian.cpp\"\n#include \"OMCpp", p, "StateSelection.cpp\"\n#include \"OMCpp", p, ".cpp\"");
        Ok(std::mem::take(&mut w.out))
    }

    pub(crate) fn makefile(&self, target: &str, ldflags: &str, cflags: &str, mpi: bool) -> Result<String> {
        match target {
            "msvc" => self.makefile_msvc(),
            "clang" => self.makefile_gcc(ldflags, cflags, mpi),
            _ => Ok(String::new()),
        }
    }

    fn makefile_msvc(&self) -> Result<String> {
        let sc = &**self.sc;
        let mp = &sc.makefileParams;
        let mut libs = String::new();
        push_sep(&mut libs, mp.libs.iter(), " ", |o, l| {
            o.push_str(l);
            Ok(())
        })?;
        let jac = match &sc.simulationSettingsOpt {
            Some(s) if s.method == "dassljac" => "/D_OMC_JACOBIAN ",
            _ => "",
        };
        let triple = Config::targetTriple()?;
        let p = &sc.fileNamePrefix;
        let time_link = "OMCppExtensionUtilities.lib";
        let mut w = W::with_capacity(4096);
        let w = &mut w;
        wr!(w; "# Makefile generated by OpenModelica\n# Platform: ", mp.platform);
        w.soft_nl();
        wr!(w; "#\n# For nmake. share/omc/scripts/Compile.bat sets the toolchain up.\n\nCXX=", mp.cxxcompiler);
        w.soft_nl();
        wr!(w; "EXEEXT=.exe\nDLLEXT=.dll\nOMHOME=", mp.omhome);
        w.soft_nl();
        wr!(w; "OMLIB=$(OMHOME)/lib/", triple, "/omc\nOMCPPLIB=$(OMLIB)/cpp\n!INCLUDE \"", mp.omhome, "/include/", triple,
            "/omc/cpp/ModelicaConfig_msvc.inc\"\n!INCLUDE \"", mp.omhome, "/include/", triple, concat!(
                "/omc/cpp/ModelicaLibraryConfig_msvc.inc\"\n",
                "\n",
                "# SYSTEM_CFLAGS comes from ModelicaConfig_msvc.inc, so the generated code and\n",
                "# the runtime libraries agree on the defines shaping their shared structs.\n",
                "OMC_CFLAGS_OPTIMIZATION=/O2\n",
                "CFLAGS=/nologo /MD $(OMC_CFLAGS_OPTIMIZATION) /EHsc /fp:except /wd4068 /DNOMINMAX /DNO_INTERACTIVE_DEPENDENCY $(SYSTEM_CFLAGS) "
            ), jac, "/I\"$(OMHOME)/include/", triple, "/omc/cpp/\" /I\"$(OMHOME)/include/omc/cpp/\" /I. /I\"$(OMHOME)/include/",
            triple, "/omc/sundials\" /I\"$(SUNDIALS_INCLUDE)\" ");
        w.iter(mp.includes.iter(), " ", |w, i| w.s(i));
        w.soft_nl();
        w.lit(concat!(
            "!IF \"$(USE_LOGGER)\" == \"ON\"\n",
            "CFLAGS=$(CFLAGS) /DUSE_LOGGER\n",
            "!ENDIF\n",
            "CPPFLAGS=$(CFLAGS)\n",
            "\n",
            "LDSYSTEMFLAGS=/link /DLL /LIBPATH:\"$(OMCPPLIB)\" /LIBPATH:\"$(OMLIB)\" "
        ));
        if !sc.modelInfo.directory.is_empty() {
            wr!(w; "/LIBPATH:\"", sc.modelInfo.directory, "\"");
        }
        wr!(w; " ", libs, " OMCppSystem.lib OMCppModelicaUtilities.lib OMCppDataExchange.lib OMCppMath.lib OMCppOMCFactory.lib ",
            time_link, " WSock32.lib Ws2_32.lib\nLDMAINFLAGS=/link /LIBPATH:\"$(OMCPPLIB)\" /LIBPATH:\"$(OMLIB)\" OMCppOMCFactory.lib OMCppModelicaUtilities.lib ",
            time_link, " WSock32.lib Ws2_32.lib\n\nFILEPREFIX=", p);
        w.soft_nl();
        let processes = Flags::getConfigInt(Flags::NUM_PROC.clone())?;
        let mp = if processes > 0 {
            ["/MP", processes.to_string().as_str()].concat()
        } else {
            "/MP".to_string()
        };
        wr!(w; "MAINFILE=OMCpp", p, "Main.cpp\nMAINOBJ=$(FILEPREFIX)$(EXEEXT)\nSYSTEMOBJ=OMCpp$(FILEPREFIX)$(DLLEXT)\nCALCHELPERMAINFILE=OMCpp",
        p, "CalcHelperMain.cpp\nALGLOOPMAINFILE=OMCpp", p, concat!(
            "AlgLoopMain.cpp\n",
            "GENERATEDFILES=$(MAINFILE) $(CALCHELPERMAINFILE) $(ALGLOOPMAINFILE)\n",
            "\n",
            "omc_main_target:\n",
            "\t$(CXX) "), &mp, " $(CFLAGS) /Fe$(SYSTEMOBJ) $(CALCHELPERMAINFILE) $(LDSYSTEMFLAGS)\n\t$(CXX) ", &mp, concat!(
            " $(CFLAGS) /Fe$(MAINOBJ) $(MAINFILE) $(LDMAINFLAGS)\n",
            "\n",
            "clean:\n",
            "\t@del /q *.obj $(FILEPREFIX).pdb $(FILEPREFIX).ilk 2>NUL"
        ));
        Ok(std::mem::take(&mut w.out))
    }

    fn makefile_gcc(&self, ldflags: &str, cflags: &str, mpi: bool) -> Result<String> {
        let sc = &**self.sc;
        let mp = &sc.makefileParams;
        let mut libs = String::new();
        push_sep(&mut libs, mp.libs.iter(), " ", |o, l| {
            o.push_str(l);
            Ok(())
        })?;
        let dir = &sc.modelInfo.directory;
        let (libs1, libs2) = if dir.is_empty() {
            (libs.as_str(), "")
        } else {
            ("", libs.as_str())
        };
        const STATIC_LIBS: &str = "-Wl,--start-group -lOMCppOMCFactory_static -lOMCppSystem_static -lOMCppSimController_static -Wl,--end-group -lOMCppSimulationSettings_static -lOMCppDataExchange_static -lOMCppDgesvSolver_static -lOMCppNewton_static -lOMCppLinearSolver_static -lOMCppEuler_static -lOMCppKinsol_static -lOMCppCVode_static -lOMCppIDA_static -lOMCppSolver_static -lOMCppMath_static -lOMCppModelicaUtilities_static -lOMCppExtensionUtilities_static -L$(SUNDIALS_LIBS) -L$(LAPACK_LIBS)";
        const PAPI_LIBS: &str = " -lOMCppExtensionUtilities_papi -lpapi";
        let extra_cflags = if flag(&Flags::GEN_DEBUG_SYMBOLS)? { " -g" } else { "" };
        let cc: &str = if mpi { "mpicc" } else { &mp.ccompiler };
        let cxx: &str = if mpi { "mpicxx" } else { &mp.cxxcompiler };
        let mut cpp_flags = String::new();
        push_sep(
            &mut cpp_flags,
            Flags::getConfigStringList(Flags::CPP_FLAGS.clone())?.iter(),
            " ",
            |o, f| {
                o.push_str(f);
                Ok(())
            },
        )?;
        let windows = is_windows(&mp.platform);
        let triple = Config::targetTriple()?;
        let p = &sc.fileNamePrefix;
        let mut w = W::with_capacity(8192);
        let w = &mut w;
        w.lit(concat!(
            "# Makefile generated by OpenModelica\n",
            "# escape spaces for make\n",
            "empty :=\n",
            "space := $(empty) $(empty)\n",
            "OMHOME="
        ));
        if windows {
            w.lit("$(OPENMODELICAHOME)");
        } else {
            w.s(&mp.omhome);
        }
        w.soft_nl();
        wr!(w; "OMHOME_ESCAPED:=$(subst $(space),\\$(space),$(OMHOME))\ninclude $(OMHOME_ESCAPED)/include/", triple,
            "/omc/cpp/ModelicaConfig_gcc.inc\ninclude $(OMHOME_ESCAPED)/include/", triple,
            "/omc/cpp/ModelicaLibraryConfig_gcc.inc\n\n# Simulations use -O0 by default\nSIM_OR_DYNLOAD_OPT_LEVEL=-O0\nCC=", cc);
        w.soft_nl();
        wr!(w; "CXX=", cxx);
        w.soft_nl();
        w.lit("RUNTIME_STATIC_LINKING=");
        w.lit(if flag(&Flags::RUNTIME_STATIC_LINKING)? {
            "ON"
        } else {
            "OFF"
        });
        w.soft_nl();
        w.lit(concat!(
            "\n",
            "ifeq ($(CXX),g++)\n",
            "  $(eval OPENMP_FLAGS=$(if $(findstring libomp,$(OPENMP_FLAGS)),-fopenmp,$(OPENMP_FLAGS)))\n",
            "endif\n",
            "\n"
        ));
        if mpi {
            wr!(w; "OMPI_MPICC=", mp.ccompiler, " ");
            w.nl();
            wr!(w; "OMPI_MPICXX=", mp.cxxcompiler);
        }
        w.soft_nl();
        wr!(w; "\nEXEEXT=", mp.exeext);
        w.soft_nl();
        wr!(w; "DLLEXT=", mp.dllext);
        w.soft_nl();
        wr!(w; "\nCFLAGS_COMMON=$(OPENMP_FLAGS) ", extra_cflags,
            " -Winvalid-pch $(SYSTEM_CFLAGS) -I\"$(SCOREP_INCLUDE)\" -I\"$(OMHOME)/include/", triple,
            "/omc/cpp/\" -I\"$(OMHOME)/include/omc/cpp/\" -I. ");
        for i in mp.includes.iter() {
            w.s(i);
        }
        wr!(w; " -I\"$(OMHOME)/include/", triple, "/omc/sundials\" -I\"$(SUNDIALS_INCLUDE)\" ");
        w.iter(mp.includes.iter(), " ", |w, i| w.s(i));
        w.lit(" ");
        if let Some(s) = &sc.simulationSettingsOpt {
            w.s(&s.cflags);
        }
        wr!(w; " ", cflags, " ", cpp_flags);
        w.soft_nl();
        wr!(w; concat!(
            "\n",
            "ifeq ($(USE_SCOREP),ON)\n",
            "$(eval CC=scorep --user --nocompiler $(CC))\n",
            "$(eval CXX=scorep --user --nocompiler $(CXX))\n",
            "else\n",
            "$(eval CFLAGS_COMMON=$(CFLAGS_COMMON) -DMEASURETIME_PROFILEBLOCKS)\n",
            "endif\n",
            "\n",
            "ifeq ($(USE_LOGGER),ON)\n",
            "$(eval CFLAGS_COMMON=$(CFLAGS_COMMON) -DUSE_LOGGER)\n",
            "endif\n",
            "\n",
            "CFLAGS_DYNAMIC=$(CFLAGS_COMMON)\n",
            "CFLAGS_STATIC=$(CFLAGS_COMMON) -I\"$(SUNDIALS_INCLUDE)\" -I\"$(SUNDIALS_INCLUDE)/kinsol\" -I\"$(SUNDIALS_INCLUDE)/nvector\" -DRUNTIME_STATIC_LINKING -DENABLE_SUNDIALS_STATIC\n",
            "\n",
            "MINGW_EXTRA_LIBS="
        ));
        if windows {
            w.lit(" -lz -lhdf5 ");
        }
        w.soft_nl();
        wr!(w; "MODELICA_EXTERNAL_LIBS=-L$(LAPACK_LIBS) $(LAPACK_LIBRARIES) $(MINGW_EXTRA_LIBS)\n\nLDSYSTEMFLAGS_COMMON=-L\"$(OMHOME)/lib/",
            triple, "/omc/cpp\" $(BASE_LIB) ", ldflags, "  $(SYSTEM_LDFLAGS) -Wl,-rpath,\"$(OMHOME)/lib/", triple,
            "/omc/cpp\"  $(THREAD_LIBRARIES) $(LINUX_LIB_DL)\nLDMAINFLAGS_COMMON=-L\"$(OMHOME)/lib/", triple,
            "/omc/cpp\" -L\"$(OMHOME)/bin\" $(THREAD_LIBRARIES) $(LINUX_LIB_DL) ", ldflags,
            "  $(SYSTEM_LDFLAGS) -Wl,-rpath,\"$(OMHOME)/lib/", triple, "/omc/cpp\" ");
        if windows {
            w.lit(" -lwsock32 -lws2_32 ");
        }
        w.soft_nl();
        wr!(w; "\nifeq ($(USE_PAPI),ON)\n$(eval LDMAINFLAGS_COMMON=$(LDMAINFLAGS_COMMON) ", PAPI_LIBS,
            ")\n$(eval LDSYSTEMFLAGS_COMMON=$(LDSYSTEMFLAGS_COMMON) ", PAPI_LIBS, concat!(
                ")\n",
                "endif\n",
                "\n",
                "LDSYSTEMFLAGS_DYNAMIC=-lOMCppSystem -lOMCppModelicaUtilities -lOMCppDataExchange -lOMCppMath -lOMCppExtensionUtilities -lOMCppOMCFactory $(LDSYSTEMFLAGS_COMMON)\n",
                "LDSYSTEMFLAGS_STATIC=$(LDSYSTEMFLAGS_COMMON) "
            ), STATIC_LIBS);
        w.soft_nl();
        wr!(w; "\nLDMAINFLAGS_DYNAMIC= -lOMCppOMCFactory -lOMCppModelicaUtilities -lOMCppExtensionUtilities $(LDMAINFLAGS_COMMON)\nLDMAINFLAGS_STATIC=$(LDMAINFLAGS_COMMON) ",
        STATIC_LIBS, concat!(
            " $(SUNDIALS_LIBRARIES) $(LAPACK_LIBRARIES)\n",
            "\n",
            "ifeq ($(RUNTIME_STATIC_LINKING),ON)\n",
            "$(eval CFLAGS=$(CFLAGS_STATIC))\n",
            "$(eval LDSYSTEMFLAGS=$(LDSYSTEMFLAGS_STATIC))\n",
            "$(eval LDMAINFLAGS=$(LDMAINFLAGS_STATIC))\n",
            "else\n",
            "$(eval CFLAGS=$(CFLAGS_DYNAMIC))\n",
            "$(eval LDSYSTEMFLAGS=$(LDSYSTEMFLAGS_DYNAMIC))\n",
            "$(eval LDMAINFLAGS=$(LDMAINFLAGS_DYNAMIC))\n",
            "endif\n",
            "\n",
            "CPPFLAGS=$(CFLAGS)\n",
            "\n",
            "SYSTEMFILE=OMCpp"
        ), p, ".cpp\nMAINFILE = OMCpp", p, "Main.cpp\nMAINOBJ=", p, "$(EXEEXT)\nSYSTEMOBJ=OMCpp", p,
        "$(DLLEXT)\n\nCALCHELPERMAINFILE=OMCpp", p, "CalcHelperMain.cpp\nALGLOOPSMAINFILE=OMCpp", p,
        "AlgLoopMain.cpp\n\nCPPFILES=$(CALCHELPERMAINFILE)\nOFILES=$(CPPFILES:.cpp=.o)\n\n.PHONY: ",
        last_ident(&sc.modelInfo.name), " $(CPPFILES)\n\n", p, concat!(
            ": $(MAINFILE) $(OFILES)\n",
            "\n",
            "ifeq ($(RUNTIME_STATIC_LINKING),ON)\n",
            "\t$(CXX) $(CFLAGS) -I. -o $(MAINOBJ) $(MAINFILE) $(LDMAINFLAGS) $(MODELICA_EXTERNAL_LIBS)\n",
            "else\n",
            "\t$(CXX) $(OPENMP_FLAGS) -shared -o $(SYSTEMOBJ) $(OFILES) "
        ));
        if !dir.is_empty() {
            wr!(w; "-L\"", dir, "\"");
        }
        wr!(w; " ", libs1, " ", libs2, concat!(
            " $(LDSYSTEMFLAGS) $(MODELICA_EXTERNAL_LIBS)\n",
            "\t$(CXX) $(CFLAGS) -I. -o $(MAINOBJ) $(MAINFILE) $(LDMAINFLAGS)\n",
            "endif\n",
            "\n"
        ));
        if !windows {
            wr!(w; "\tchmod +x ", p, ".sh");
        }
        Ok(std::mem::take(&mut w.out))
    }
}
