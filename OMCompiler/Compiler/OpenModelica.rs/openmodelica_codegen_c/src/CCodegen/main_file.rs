//! The main file of the model.

use super::prelude::*;

pub(crate) fn simulation_file(w: &mut W, sc: &Ref<SimCode::SimCode>, guid: &str, is_fmu: bool) -> Result<()> {
    match sc.fileNamePrefix.as_str() {
        file_name_prefix_ => {
            let prefix = model_name_prefix(sc);
            let main_init = if !is_fmu {
                txt!("OMC_INIT(0);\n" "omc_alloc_interface.init();")
            } else {
                txt!("mmc_init_nogc();\n" "omc_alloc_interface.init();")
            };
            let pminit = if config_bool(&Flags::PARMODAUTO)? {
                txt!(
                    "int num_threads = 0;\n"
                    "if(omc_flag[FLAG_PARMODNUMTHREADS]) {\n"
                    "  num_threads = atoi(omc_flagValue[FLAG_PARMODNUMTHREADS]);\n"
                    "}\n"
                    "pm_model = PM_Model_create(\"", file_name_prefix_, "\", &data, threadData, num_threads);\n"
                    "PM_Model_load_ODE_system(pm_model, functionODE_systems);\n"
                    "\n"
                )
            } else {
                W::buffer()
            };
            let main_body = txt!(
                symbol_name(&prefix, "setupDataStruc"), "(&data, threadData);\n"
                "res = _main_initRuntimeAndSimulation(argc, newargv, &data, threadData);\n"
                "if(res == 0) {\n"
                "  if (omc_flag[FLAG_MOO_OPTIMIZATION]) {\n"
                "    res = _main_OptimizationRuntime(argc, newargv, &data, threadData);\n"
                "  } else {\n",
                in 4 {
                    &pminit, SNL,
                    "res = _main_SimulationRuntime(argc, newargv, &data, threadData);\n"
                },
                "  }\n"
                "}"
            );
            wr!(w;
                "/* Main Simulation File */\n"
                "\n"
                "#if defined(__cplusplus)\n"
                "extern \"C\" {\n"
                "#endif\n"
                "\n",
                @simulation_file_header(&sc.fileNamePrefix), SNL,
                "#include \"simulation/solver/events.h\"\n"
                "#include \"simulation/arrayIndex.h\"\n"
                "\n",
                when (!is_fmu) {
                    "/* FIXME these defines are ugly and hard to read, why not use direct function pointers "
                    "instead? */\n"
                    "#define prefixedName_performSimulation ", symbol_name(&prefix, "performSimulation"), SNL,
                    "#define prefixedName_updateContinuousSystem ", symbol_name(&prefix, "updateContinuousSystem"),
                    SNL,
                    "#include <simulation/solver/perform_simulation.c.inc>"
                },
                SNL,
                NL,
                if config_bool(&Flags::PARMODAUTO)? { "void* pm_model = NULL;" } else { "" }, SNL,
                "\n"
                "/* dummy VARINFO and FILEINFO */\n"
                "const VAR_INFO dummyVAR_INFO = omc_dummyVarInfo;\n"
                "\n",
                @function_input(sc, &U::numericInputVars(sc.modelInfo.vars.inputVars.clone()), &prefix), SNL,
                NL,
                @function_data_input(sc, &sc.modelInfo, &prefix), SNL,
                NL,
                @function_output(&sc.modelInfo, &prefix), SNL,
                NL,
                @function_set_c(&sc.modelInfo, &prefix), SNL,
                NL,
                @function_set_b(&sc.modelInfo, &prefix), SNL,
                NL,
                @function_dae(&sc.allEquations, &prefix), SNL,
                NL,
                @function_local_known_vars(&sc.localKnownVars, &prefix), SNL,
                NL,
                @function_ode(&sc.odeEquations, &prefix), SNL,
                NL,
                @eval_dag_function(
                    &cat!(symbol_name(&prefix, "ODE_DAG"), "(DATA* data, threadData_t* threadData)"),
                    "data->modelData->dag", &U::ode_eval_dag(sc)?
                ), SNL,
                "\n"
                "/* forward the main in the simulation runtime */\n"
                "extern int _main_SimulationRuntime(int argc, char **argv, DATA *data, threadData_t *threadData);\n"
                "extern int _main_OptimizationRuntime(int argc, char **argv, DATA *data, threadData_t "
                "*threadData);\n"
                "\n"
                "#include \"", &sc.fileNamePrefix, "_12jac.h\"\n"
                "#include \"", &sc.fileNamePrefix, "_13opt.h\"\n"
                "\n",
                @fmi_alias_index_tables(sc, &sc.modelInfo, &prefix), SNL,
                NL,
                @function_update_structural_parameters(
                    &sc.modelInfo.vars.intParamVars, &U::numericInputVars(sc.modelInfo.vars.inputVars.clone()),
                    &prefix
                ),
                SNL,
                "\n"
                "struct OpenModelicaGeneratedFunctionCallbacks ", symbol_name(&prefix, "callback"), " = {\n"
            );
            w.try_indent(2, |w| {
                if !is_fmu {
                    wr!(w;
                        "(int (*)(DATA *, threadData_t *, void *)) ", symbol_name(&prefix, "performSimulation")
                    );
                } else {
                    w.lit("NULL");
                }
                w.lit(",    /* performSimulation */\n");
                if !is_fmu {
                    wr!(w; symbol_name(&prefix, "updateContinuousSystem"));
                } else {
                    w.lit("NULL");
                }
                wr!(w;
                    ",    /* updateContinuousSystem */\n",
                    symbol_name(&prefix, "callExternalObjectDestructors"),
                    ",    /* callExternalObjectDestructors */\n"
                );
                if sc.modelInfo.varInfo.numNonLinearSystems == 0 {
                    w.lit("NULL");
                } else {
                    wr!(w; symbol_name(&prefix, "nonlinearSystemFunctions"));
                }
                w.lit(",\n");
                if sc.modelInfo.varInfo.numLinearSystems == 0 {
                    w.lit("NULL");
                } else {
                    wr!(w; symbol_name(&prefix, "linearSystemFunctions"));
                }
                w.lit(",\n");
                if sc.modelInfo.varInfo.numMixedSystems == 0 {
                    w.lit("NULL");
                } else {
                    wr!(w; symbol_name(&prefix, "initialMixedSystem"));
                }
                wr!(w;
                    ",    /* initialMixedSystem */\n"
                    "#if !defined(OMC_NO_STATESELECTION)\n",
                    symbol_name(&prefix, "initializeStateSets"), ",\n"
                    "#else\n"
                    "NULL,\n"
                    "#endif    /* initializeStateSets */\n",
                    symbol_name(&prefix, "initializeDAEmodeData"), ",\n",
                    symbol_name(&prefix, "ODE_DAG"), ",\n",
                    symbol_name(&prefix, "functionODE"), ",\n",
                    symbol_name(&prefix, "functionAlgebraics"), ",\n",
                    symbol_name(&prefix, "functionDAE"), ",\n",
                    symbol_name(&prefix, "functionLocalKnownVars"), ",\n",
                    symbol_name(&prefix, "input_function"), ",\n",
                    symbol_name(&prefix, "input_function_init"), ",\n",
                    symbol_name(&prefix, "input_function_updateStartValues"), ",\n",
                    symbol_name(&prefix, "data_function"), ",\n",
                    symbol_name(&prefix, "output_function"), ",\n",
                    symbol_name(&prefix, "setc_function"), ",\n",
                    symbol_name(&prefix, "setb_function"), ",\n",
                    symbol_name(&prefix, "function_storeDelayed"), ",\n",
                    symbol_name(&prefix, "function_storeSpatialDistribution"), ",\n",
                    symbol_name(&prefix, "function_initSpatialDistribution"), ",\n",
                    symbol_name(&prefix, "updateBoundVariableAttributes"), ",\n",
                    symbol_name(&prefix, "functionInitialEquations"), ",\n",
                    homotopy_method()?,
                    ",\n"
                );
                if sc.initialEquations_lambda0.len() == 0 {
                    w.lit("NULL");
                } else {
                    wr!(w; symbol_name(&prefix, "functionInitialEquations_lambda0"));
                }
                wr!(w;
                    ",\n",
                    symbol_name(&prefix, "functionRemovedInitialEquations"), ",\n",
                    symbol_name(&prefix, "updateBoundParameters"), ",\n",
                    symbol_name(&prefix, "updateTunableParameters"), ",\n",
                    symbol_name(&prefix, "checkForAsserts"), ",\n",
                    symbol_name(&prefix, "function_ZeroCrossingsEquations"), ",\n",
                    symbol_name(&prefix, "function_ZeroCrossings"), ",\n",
                    symbol_name(&prefix, "function_updateRelations"), ",\n",
                    symbol_name(&prefix, "function_initSample"), ",\n",
                    symbol_name(&prefix, "INDEX_JAC_A"), ",\n",
                    symbol_name(&prefix, "INDEX_JAC_ADJ"), ",\n",
                    symbol_name(&prefix, "INDEX_JAC_B"), ",\n",
                    symbol_name(&prefix, "INDEX_JAC_C"), ",\n",
                    symbol_name(&prefix, "INDEX_JAC_D"), ",\n",
                    symbol_name(&prefix, "INDEX_JAC_F"), ",\n",
                    symbol_name(&prefix, "INDEX_JAC_H"), ",\n",
                    symbol_name(&prefix, "initialAnalyticJacobianA"), ",\n",
                    symbol_name(&prefix, "initialAnalyticJacobianADJ"), ",\n",
                    symbol_name(&prefix, "initialAnalyticJacobianB"), ",\n",
                    symbol_name(&prefix, "initialAnalyticJacobianC"), ",\n",
                    symbol_name(&prefix, "initialAnalyticJacobianD"), ",\n",
                    symbol_name(&prefix, "initialAnalyticJacobianF"), ",\n",
                    symbol_name(&prefix, "initialAnalyticJacobianH"), ",\n",
                    symbol_name(&prefix, "functionJacA_column"), ",\n",
                    symbol_name(&prefix, "functionJacADJ_column"), ",\n",
                    symbol_name(&prefix, "functionJacB_column"), ",\n",
                    symbol_name(&prefix, "functionJacC_column"), ",\n",
                    symbol_name(&prefix, "functionJacD_column"), ",\n",
                    symbol_name(&prefix, "functionJacF_column"), ",\n",
                    symbol_name(&prefix, "functionJacH_column"), ",\n",
                    symbol_name(&prefix, "JacA_DAG"), ",\n",
                    symbol_name(&prefix, "linear_model_frame"), ",\n",
                    symbol_name(&prefix, "linear_model_datarecovery_frame"), ",\n",
                    symbol_name(&prefix, "mayer"), ",\n",
                    symbol_name(&prefix, "lagrange"), ",\n",
                    symbol_name(&prefix, "getInputVarIndicesInOptimization"), ",\n",
                    symbol_name(&prefix, "pickUpBoundsForInputsInOptimization"), ",\n",
                    symbol_name(&prefix, "setInputData"), ",\n",
                    symbol_name(&prefix, "getTimeGrid"), ",\n",
                    symbol_name(&prefix, "function_initSynchronous"), ",\n",
                    symbol_name(&prefix, "function_updateSynchronous"), ",\n",
                    symbol_name(&prefix, "function_equationsSynchronous"), ",\n",
                    symbol_name(&prefix, "inputNames"), ",\n",
                    symbol_name(&prefix, "dataReconciliationInputNames"), ",\n",
                    symbol_name(&prefix, "dataReconciliationUnmeasuredVariables"), ",\n"
                );
                if let Some(x) = &sc.modelStructure
                    && let Some(_) = &x.continuousPartialDerivatives
                {
                    wr!(w; symbol_name(&prefix, "initialAnalyticJacobianFMIDER"));
                } else {
                    w.lit("NULL");
                }
                w.lit(",\n");
                if let Some(x) = &sc.modelStructure
                    && let Some(_) = &x.continuousPartialDerivatives
                {
                    wr!(w; symbol_name(&prefix, "functionJacFMIDER_column"));
                } else {
                    w.lit("NULL");
                }
                w.lit(",\n");
                if let Some(x) = &sc.modelStructure
                    && let Some(_) = &x.continuousPartialDerivatives
                {
                    wr!(w; symbol_name(&prefix, "INDEX_JAC_FMIDER"));
                } else {
                    w.lit("-1");
                }
                w.lit(",\n");
                if let Some(x) = &sc.modelStructure
                    && let Some(_) = &x.initialPartialDerivatives
                {
                    wr!(w; symbol_name(&prefix, "initialAnalyticJacobianFMIDERINIT"));
                } else {
                    w.lit("NULL");
                }
                w.lit(",\n");
                if let Some(x) = &sc.modelStructure
                    && let Some(_) = &x.initialPartialDerivatives
                {
                    wr!(w; symbol_name(&prefix, "functionJacFMIDERINIT_column"));
                } else {
                    w.lit("NULL");
                }
                w.lit(",\n");
                if let Some(x) = &sc.modelStructure
                    && let Some(_) = &x.initialPartialDerivatives
                {
                    wr!(w; symbol_name(&prefix, "INDEX_JAC_FMIDERINIT"));
                } else {
                    w.lit("-1");
                }
                wr!(w;
                    ",\n",
                    @fmi_alias_index_table_refs(sc, &sc.modelInfo, &prefix), ",\n"
                );
                if has_structural_update(
                    &sc.modelInfo.vars.intParamVars,
                    &U::numericInputVars(sc.modelInfo.vars.inputVars.clone()),
                )? {
                    wr!(w; symbol_name(&prefix, "updateStructuralParameters"));
                } else {
                    w.lit("NULL");
                }
                wr!(w;
                    ",    /* updateStructuralParameters */\n",
                    symbol_name(&prefix, "function_nextTimeEvent"), SNL
                );
                Ok(())
            })?;
            wr!(w;
                "\n"
                "};\n"
                "\n",
                @function_initialize_data_struc(
                    &sc.modelInfo, file_name_prefix_, guid, &prefix, is_fmu
                ),
                SNL,
                "\n"
                "static int rml_execution_failed(void)\n"
                "{\n"
                "  fflush(NULL);\n"
                "  fprintf(stderr, \"Execution failed!\\n\");\n"
                "  fflush(NULL);\n"
                "  return 1;\n"
                "}\n"
                "\n",
                when (!is_fmu) {
                    "\n"
                    "#if defined(__MINGW32__) || defined(_MSC_VER)\n"
                    "\n"
                    "#if !defined(_UNICODE)\n"
                    "#define _UNICODE\n"
                    "#endif\n"
                    "#if !defined(UNICODE)\n"
                    "#define UNICODE\n"
                    "#endif\n"
                    "\n"
                    "#include <windows.h>\n"
                    "char** omc_fixWindowsArgv(int argc, wchar_t **wargv)\n"
                    "{\n"
                    "  char** newargv;\n"
                    "  /* Support for non-ASCII characters\n"
                    "  * Read the unicode command line arguments and translate it to char*\n"
                    "  */\n"
                    "  newargv = (char**)malloc(argc*sizeof(char*));\n"
                    "  for (int i = 0; i < argc; i++) {\n"
                    "    newargv[i] = omc_wchar_to_multibyte_str(wargv[i]);\n"
                    "  }\n"
                    "  return newargv;\n"
                    "}\n"
                    "\n"
                    "#define OMC_MAIN wmain\n"
                    "#define OMC_CHAR wchar_t\n"
                    "#define OMC_EXPORT __declspec(dllexport) extern\n"
                    "\n"
                    "#else\n"
                    "#define omc_fixWindowsArgv(N, A) (A)\n"
                    "#define OMC_MAIN main\n"
                    "#define OMC_CHAR char\n"
                    "#define OMC_EXPORT extern\n"
                    "#endif\n"
                    "\n"
                    "#if defined(threadData)\n"
                    "#undef threadData\n"
                    "#endif\n"
                    "/* call the simulation runtime main from our main! */\n"
                    "#if defined(OMC_DLL_MAIN_DEFINE)\n"
                    "OMC_EXPORT int omcDllMain(int argc, OMC_CHAR **argv)\n"
                    "#else\n"
                    "int OMC_MAIN(int argc, OMC_CHAR** argv)\n"
                    "#endif\n"
                    "{\n"
                    "  char** newargv = omc_fixWindowsArgv(argc, argv);\n"
                    "  /*\n"
                    "    Set the error functions to be used for simulation.\n"
                    "    The default value for them is 'functions' version. Change it here to 'simulation' "
                    "versions\n"
                    "  */\n"
                    "  omc_assert = omc_assert_simulation;\n"
                    "  omc_assert_withEquationIndexes = omc_assert_simulation_withEquationIndexes;\n"
                    "\n"
                    "  omc_assert_warning_withEquationIndexes = "
                    "omc_assert_warning_simulation_withEquationIndexes;\n"
                    "  omc_assert_warning = omc_assert_warning_simulation;\n"
                    "  omc_terminate = omc_terminate_simulation;\n"
                    "\n"
                    "  int res;\n"
                    "  DATA data;\n"
                    "  MODEL_DATA modelData;\n"
                    "  SIMULATION_INFO simInfo;\n"
                    "  data.modelData = &modelData;\n"
                    "  data.simulationInfo = &simInfo;\n",
                    in 2 {
                        "measure_time_flag = ",
                        measure_time_flag()?,
                        ";\n"
                        "compiledInDAEMode = ", if config_bool(&Flags::DAE_MODE)? { "1" } else { "0" }, ";\n",
                        &main_init, SNL,
                        @main_top(&main_body, "https://trac.openmodelica.org/OpenModelica/newticket"), SNL,
                        NL,
                        if config_bool(&Flags::PARMODAUTO)? { "dump_times(pm_model);" } else { "" }, SNL,
                        "fflush(NULL);\n"
                        "return res;\n"
                    },
                    "}\n"
                    "\n"
                    "#ifdef __cplusplus\n"
                    "}\n"
                    "#endif\n"
                    "\n",
                    NL
                }
            );
        }
    }
    Ok(())
}

pub(crate) fn simulation_file_header(w: &mut W, file_name_prefix_: &str) -> Result<()> {
    let dae_header = if config_bool(&Flags::DAE_MODE)? {
        cat!("#include \"", file_name_prefix_, "_16dae.h\"")
    } else {
        String::new()
    };
    wr!(w; "#include \"", file_name_prefix_, "_model.h\"\n", &dae_header);
    Ok(())
}

pub(crate) fn populate_model_info(
    w: &mut W,
    model_info: &SimCode::ModelInfo,
    file_name_prefix_: &str,
    guid: &str,
    is_fmu: bool,
) -> Result<()> {
    wr!(w;
        "OpenModelica_updateUriMapping(threadData, OMC_REFBOXLIT(_OMC_LIT_RESOURCES));\n"
        "data->modelData->modelName = \"", dot_path(&model_info.name), "\";\n"
        "data->modelData->modelFilePrefix = \"", file_name_prefix_, "\";\n"
        "data->modelData->modelFileName = \"", &model_info.fileName, "\";\n"
        "data->modelData->resultFileName = NULL;\n"
        "data->modelData->modelDir = \"", &model_info.directory, "\";\n"
        "data->modelData->modelGUID = \"{", guid, "}\";\n"
    );
    if !is_fmu {
        wr!(w;
            "#if defined(OPENMODELICA_XML_FROM_FILE_AT_RUNTIME)\n"
            "data->modelData->modelDataXml.infoXMLData = NULL;\n"
            "#else\n"
            "#if defined(_MSC_VER) /* handle joke compilers */\n"
            "{\n"
            "/* for MSVC we encode a string like char x[] = {'a', 'b', 'c', '\\0'} */\n"
            "/* because the string constant limit is 65535 bytes */\n"
            "static const char contents_info[] =\n",
            in 2 {
                "#include \"", file_name_prefix_, "_info.c\"\n"
                ";\n"
                "data->modelData->modelDataXml.infoXMLData = contents_info;\n"
            },
            "}\n"
            "#else /* handle real compilers */\n"
            "data->modelData->modelDataXml.infoXMLData =\n"
            "#include \"", file_name_prefix_, "_info.c\"\n"
            "  ;\n"
            "#endif /* defined(_MSC_VER) */\n"
            "#endif /* defined(OPENMODELICA_XML_FROM_FILE_AT_RUNTIME) */\n"
            "/* Freed with the model data, like the one the resources branch builds. */\n"
            "data->modelData->modelDataXml.fileName = GC_strdup(\"", file_name_prefix_, "_info.json\");\n"
            "data->modelData->resourcesDir = NULL;"
        );
    } else {
        wr!(w;
            "data->modelData->modelDataXml.infoXMLData = NULL;\n"
            "GC_asprintf(&data->modelData->modelDataXml.fileName, \"%s/", file_name_prefix_,
            "_info.json\", data->modelData->resourcesDir);"
        );
    }
    wr!(w;
        SNL,
        "data->modelData->runTestsuite = ", if Testsuite::isRunning()? { "1" } else { "0" }, ";\n"
        "{\n",
        in 2 {
            "static const long discreteChangeRanges[] = {",
            join(U::discreteChangeRanges(&model_info.vars)?.iter(), ", ", |it| Ok(istr(*it)))?, "};\n"
            "data->modelData->discreteChangeRanges = discreteChangeRanges;\n"
        },
        "}\n"
        "data->modelData->modelDataXml.modelInfoXmlLength = 0;\n"
        "data->modelData->modelDataXml.nProfileBlocks = 0;\n"
        "data->modelData->linearizationDumpLanguage = ",
        linearization_dump_language()?, ";"
    );
    Ok(())
}

fn homotopy_method() -> Result<&'static str> {
    Ok(if Config::replacedHomotopy()? {
        "NO_HOMOTOPY"
    } else {
        match (Config::adaptiveHomotopy()?, Config::globalHomotopy()?) {
            (true, true) => "GLOBAL_ADAPTIVE_HOMOTOPY",
            (true, false) => "LOCAL_ADAPTIVE_HOMOTOPY",
            (false, true) => "GLOBAL_EQUIDISTANT_HOMOTOPY",
            (false, false) => "LOCAL_EQUIDISTANT_HOMOTOPY",
        }
    })
}

fn measure_time_flag() -> Result<&'static str> {
    Ok(if Config::profileHtml()? {
        "5"
    } else if Config::profileSome()? {
        "1"
    } else if Config::profileAll()? {
        "2"
    } else {
        "0"
    })
}

fn linearization_dump_language() -> Result<&'static str> {
    Ok(match config_string(&Flags::LINEARIZATION_DUMP_LANGUAGE)?.as_str() {
        "none" | "modelica" => "OMC_LINEARIZE_DUMP_LANGUAGE_MODELICA",
        "matlab" => "OMC_LINEARIZE_DUMP_LANGUAGE_MATLAB",
        "julia" => "OMC_LINEARIZE_DUMP_LANGUAGE_JULIA",
        "python" => "OMC_LINEARIZE_DUMP_LANGUAGE_PYTHON",
        _ => "",
    })
}

pub(crate) fn function_initialize_data_struc(
    w: &mut W,
    model_info: &SimCode::ModelInfo,
    file_name_prefix_: &str,
    guid: &str,
    prefix: &str,
    is_fmu: bool,
) -> Result<()> {
    w.try_iter_idx(model_info.sortedClasses.iter(), 0, None, |w, index0, it| {
        let esc_name = Util::escapeModelicaStringToCString(it.name.clone());
        let esc_dir = Util::escapeModelicaStringToCString(System::dirname(it.info.fileName.clone()));
        wr!(w;
            "#define _OMC_LIT_RESOURCE_", index0, "_name_data \"", &esc_name, "\"\n"
            "#define _OMC_LIT_RESOURCE_", index0, "_dir_data \"", &esc_dir, "\"\n"
            "static const OMC_DEFSTRINGLIT(_OMC_LIT_RESOURCE_", index0, "_name,",
            System::unescapedStringLength(esc_name.clone()), ",_OMC_LIT_RESOURCE_", index0, "_name_data);\n"
            "static const OMC_DEFSTRINGLIT(_OMC_LIT_RESOURCE_", index0, "_dir,",
            System::unescapedStringLength(esc_dir.clone()), ",_OMC_LIT_RESOURCE_", index0, "_dir_data);\n",
            NL
        );
        Ok(())
    })?;
    wr!(w;
        SNL,
        "static const OMC_DEFBOXLIT(_OMC_LIT_RESOURCES,", 2 * model_info.sortedClasses.len(), ",OMC_BOX_ARRAY_TAG(",
        2 * model_info.sortedClasses.len(), ")) {"
    );
    w.try_iter_idx(model_info.sortedClasses.iter(), 0, ", ", |w, index0, _| {
        wr!(w;
            "OMC_REFSTRINGLIT(_OMC_LIT_RESOURCE_", index0, "_name), OMC_REFSTRINGLIT(_OMC_LIT_RESOURCE_", index0,
            "_dir)"
        );
        Ok(())
    })?;
    wr!(w;
        "}};", SNL,
        "void ", symbol_name(prefix, "setupDataStruc"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  threadData->simulationData = data;\n",
        in 2 {
            "data->callback = &", symbol_name(prefix, "callback"), ";\n",
            @populate_model_info(model_info, file_name_prefix_, guid, is_fmu), SNL
        },
        "}"
    );
    Ok(())
}

pub(crate) fn variable_definitions(w: &mut W, model_info: &SimCode::ModelInfo) -> Result<()> {
    if !true {
        System::tmpTickReset(1000);
        w.lit("/* States */\n");
        w.try_lines(model_info.vars.stateVars.iter(), |w, var| {
            global_data_var_define(w, var, "realVars")
        })?;
        wr!(w; SNL, "\n" "/* StatesDerivatives */\n");
        w.try_lines(model_info.vars.derivativeVars.iter(), |w, var| {
            global_data_var_define(w, var, "realVars")
        })?;
        wr!(w; SNL, "\n" "/* Non Discrete Real Algebraic Vars */\n");
        w.try_lines(model_info.vars.algVars.iter(), |w, var| {
            global_data_var_define(w, var, "realVars")
        })?;
        wr!(w; SNL, "\n" "/* Discrete Real Algebraic Vars */\n");
        w.try_lines(model_info.vars.discreteAlgVars.iter(), |w, var| {
            global_data_var_define(w, var, "realVars")
        })?;
        wr!(w;
            SNL,
            "\n"
            "/* Nonlinear Constraints For Dyn. Optimization */\n"
        );
        w.try_lines(model_info.vars.realOptimizeConstraintsVars.iter(), |w, var| {
            global_data_var_define(w, var, "realVars")
        })?;
        wr!(w;
            SNL,
            "\n"
            "/* Nonlinear Final Constraints For Dyn. Optimization */\n"
        );
        w.try_lines(model_info.vars.realOptimizeFinalConstraintsVars.iter(), |w, var| {
            global_data_var_define(w, var, "realVars")
        })?;
        wr!(w; SNL, "\n" "/* Algebraic Parameter */\n");
        w.try_lines(model_info.vars.paramVars.iter(), |w, var| {
            global_data_par_define(w, var, "realParameter")
        })?;
        wr!(w; SNL, "\n" "/* External Objects */\n");
        w.try_lines(model_info.vars.extObjVars.iter(), |w, var| {
            global_data_par_define(w, var, "extObjs")
        })?;
        wr!(w; SNL, "\n" "/* Algebraic Integer Vars */\n");
        w.try_lines(model_info.vars.intAlgVars.iter(), |w, var| {
            global_data_var_define(w, var, "integerVars")
        })?;
        wr!(w; SNL, "\n" "/* Algebraic Integer Parameter */\n");
        w.try_lines(model_info.vars.intParamVars.iter(), |w, var| {
            global_data_par_define(w, var, "integerParameter")
        })?;
        wr!(w; SNL, "\n" "/* Algebraic Boolean Vars */\n");
        w.try_lines(model_info.vars.boolAlgVars.iter(), |w, var| {
            global_data_var_define(w, var, "booleanVars")
        })?;
        wr!(w; SNL, "\n" "/* Algebraic Boolean Parameters */\n");
        w.try_lines(model_info.vars.boolParamVars.iter(), |w, var| {
            global_data_par_define(w, var, "booleanParameter")
        })?;
        wr!(w; SNL, "\n" "/* Algebraic String Variables */\n");
        w.try_lines(model_info.vars.stringAlgVars.iter(), |w, var| {
            global_data_var_define(w, var, "stringVars")
        })?;
        wr!(w; SNL, "\n" "/* Algebraic String Parameter */\n");
        w.try_lines(model_info.vars.stringParamVars.iter(), |w, var| {
            global_data_par_define(w, var, "stringParameter")
        })?;
        wr!(w; SNL, NL);
    }
    Ok(())
}

pub(crate) fn global_data_par_define(w: &mut W, sim_var: &Ref<SimVar>, array_name: &str) -> Result<()> {
    if let Some(c) = &sim_var.arrayCref
        && let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar
    {
        wr!(w;
            "/* ", U::crefStrNoUnderscore(c.clone())?, " */\n"
            "#define ", cref(c, "")?, " data->simulationInfo->", array_name, "[", sim_var.index, "]\n"
            "\n"
            "/* ", U::crefStrNoUnderscore(sim_var.name.clone())?, " */\n"
            "#define ", cref(&sim_var.name, "")?, " data->simulationInfo->", array_name, "[", sim_var.index, "]\n"
            "#define _", cref(&sim_var.name, "")?, "(i) ", cref(&sim_var.name, "")?, SNL,
            NL
        );
    } else if let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar {
        wr!(w;
            "/* ", U::crefStrNoUnderscore(sim_var.name.clone())?, " */\n"
            "#define ", cref(&sim_var.name, "")?, " data->simulationInfo->", array_name, "[", sim_var.index, "]\n"
            "#define _", cref(&sim_var.name, "")?, "(i) ", cref(&sim_var.name, "")?, SNL,
            NL
        );
    }
    Ok(())
}

pub(crate) fn global_data_var_define(w: &mut W, sim_var: &Ref<SimVar>, array_name: &str) -> Result<()> {
    if let Some(c) = &sim_var.arrayCref
        && let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar
    {
        wr!(w;
            "/* ", U::crefStrNoUnderscore(c.clone())?, " */\n"
            "#define _", cref(c, "")?, "(i) data->localData[i]->", array_name, "[", sim_var.index, "]\n"
            "#define ", cref(c, "")?, " _", cref(c, "")?, "(0)\n"
            "#define ", cref(&CR::crefPrefixPre(c.clone()), "")?, " data->simulationInfo->", array_name, "Pre[",
            sim_var.index, "]\n"
            "\n"
            "/* ", U::crefStrNoUnderscore(sim_var.name.clone())?, " */\n"
            "#define _", cref(&sim_var.name, "")?, "(i) data->localData[i]->", array_name, "[", sim_var.index, "]\n"
            "#define ", cref(&sim_var.name, "")?, " _", cref(&sim_var.name, "")?, "(0)\n"
            "#define ", cref(&CR::crefPrefixPre(sim_var.name.clone()), "")?, " data->simulationInfo->", array_name,
            "Pre[", sim_var.index, "]\n"
            "\n"
        );
    } else if let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar {
        wr!(w;
            "/* ", U::crefStrNoUnderscore(sim_var.name.clone())?, " */\n"
            "#define _", cref(&sim_var.name, "")?, "(i) data->localData[i]->", array_name, "[", sim_var.index, "]\n"
            "#define ", cref(&sim_var.name, "")?, " _", cref(&sim_var.name, "")?, "(0)\n"
            "#define ", cref(&CR::crefPrefixPre(sim_var.name.clone()), "")?, " data->simulationInfo->", array_name,
            "Pre[", sim_var.index, "]\n"
            "#define _", cref(&CR::crefPrefixPre(sim_var.name.clone()), "")?, "(i) ",
            cref(&CR::crefPrefixPre(sim_var.name.clone()), "")?, SNL,
            NL
        );
    }
    Ok(())
}

pub(crate) fn sym_jac_definition(
    w: &mut W,
    jacobian_matrices: &List<Ref<SimCode::JacobianMatrix>>,
    prefix: &str,
) -> Result<()> {
    let symbolic_jacs_define = text(|w| {
        w.try_iter_empty(jacobian_matrices.iter(), "\n\n", |w, it| {
            wr!(w;
                "#define ", symbol_name(prefix, "INDEX_JAC_"), &it.matrixName, " ", it.jacobianIndex, SNL,
                "int ", symbol_name(prefix, "functionJac"), &it.matrixName,
                "_column(DATA* data, threadData_t *threadData, JACOBIAN *thisJacobian, JACOBIAN *parentJacobian);\n"
                "int ", symbol_name(prefix, "initialResizableAnalyticJacobian"), &it.matrixName,
                "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian);\n"
                "int ", symbol_name(prefix, "initialAnalyticJacobian"), &it.matrixName,
                "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian);\n",
                when (it.matrixName == "A") {
                    "void ", symbol_name(prefix, "JacA_DAG"),
                    "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian);\n"
                }
            );
            generic_call_headers(
                w,
                &it.generic_loop_calls,
                &U::createJacContext(it.matrixName.clone(), it.crefsHT.clone()),
            )
        })
    })?;
    wr!(w;
        "#if defined(__cplusplus)\n"
        "extern \"C\" {\n"
        "#endif\n"
        "\n"
        "/* Jacobian Variables */\n",
        &symbolic_jacs_define, SNL,
        "\n"
        "#if defined(__cplusplus)\n"
        "}\n"
        "#endif"
    );
    Ok(())
}

pub(crate) fn function_call_external_object_destructors(
    w: &mut W,
    ext_obj_info: &SimCode::ExtObjInfo,
    prefix: &str,
) -> Result<()> {
    wr!(w;
        "void ", symbol_name(prefix, "callExternalObjectDestructors"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  if(data->simulationInfo->extObjs)\n"
        "  {\n"
    );
    w.try_indent(4, |w| {
        w.try_lines(ext_obj_info.vars.clone().reverse().iter(), |w, it| {
            if let VarKind::EXTOBJ { fullClassName } = &it.varKind {
                wr!(w;
                    "if (", cref(&it.name, "")?, ") { omc_", underscore_path(fullClassName),
                    "_destructor(threadData,", cref(&it.name, "")?, "); }"
                );
            }
            Ok(())
        })?;
        wr!(w;
            SNL,
            "free(data->simulationInfo->extObjs);\n"
            "data->simulationInfo->extObjs = 0;\n"
        );
        Ok(())
    })?;
    wr!(w; "  }\n" "}");
    Ok(())
}
