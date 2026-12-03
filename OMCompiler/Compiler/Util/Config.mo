/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
 * c/o Linköpings universitet, Department of Computer and Information Science,
 * SE-58183 Linköping, Sweden.
 *
 * All rights reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
 * THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
 * ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
 * RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium)
 * Public License (OSMC-PL) are obtained from OSMC, either from the above
 * address, from the URLs:
 * http://www.openmodelica.org or
 * https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica,
 * and in the OpenModelica distribution.
 *
 * GNU AGPL version 3 is obtained from:
 * https://www.gnu.org/licenses/licenses.html#GPL
 *
 * This program is distributed WITHOUT ANY WARRANTY; without
 * even the implied warranty of MERCHANTABILITY or FITNESS
 * FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
 * IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
 *
 * See the full OSMC Public License conditions for more details.
 *
 */

encapsulated package Config
" file:        Config.mo
  package:     Config
  description: Functions for configurating the compiler.


  This module contains functions which are mostly just wrappers for the Flags
  module, which makes it easier to manipulate the configuration of the compiler."

public import Flags;
protected

import Autoconf;
import Error;
import FlagsUtil;
import StringUtil;
import System;

public

type LanguageStandard = enumeration(_1_x, _2_x, _3_0, _3_1, _3_2, _3_3, _3_4, _3_5, _3_6, _3_7, latest, experimental)
  "Defines the various modelica language versions that OMC can use.";

public function typeinfo "+t"
  output Boolean outBoolean;
algorithm
  outBoolean := Flags.getConfigBool(Flags.TYPE_INFO);
end typeinfo;

public function splitArrays
  output Boolean outBoolean;
algorithm
  outBoolean := not Flags.getConfigBool(Flags.KEEP_ARRAYS);
end splitArrays;

public function modelicaOutput
  output Boolean outBoolean;
algorithm
  outBoolean := Flags.getConfigBool(Flags.MODELICA_OUTPUT);
end modelicaOutput;

public function noProc
  output Integer outInteger;
algorithm
  outInteger := noProcWork(Flags.getConfigInt(Flags.NUM_PROC));
end noProc;

protected function noProcWork
  input Integer inProc;
  output Integer outInteger;
algorithm
  outInteger := match inProc
    case 0  then System.numProcessors();
    else inProc;
  end match;
end noProcWork;

public function simulationCg
  output Boolean outBoolean;
algorithm
  outBoolean := Flags.getConfigBool(Flags.SIMULATION_CG);
end simulationCg;

public function simulation
  output Boolean outBoolean;
algorithm
  outBoolean := Flags.getConfigBool(Flags.SIMULATION);
end simulation;

public function simulationCodeTarget
"@author: adrpo
 returns: 'gcc' or 'msvc'
 usage: omc [+target=gcc|msvc], default to 'gcc'."
  output String outCodeTarget;
algorithm
  outCodeTarget := Flags.getConfigString(Flags.TARGET);
end simulationCodeTarget;

public function classToInstantiate
  output String modelName;
algorithm
  modelName := Flags.getConfigString(Flags.INST_CLASS);
end classToInstantiate;

public function silent
  output Boolean outBoolean;
algorithm
  outBoolean := Flags.getConfigBool(Flags.SILENT);
end silent;

public function versionRequest
  output Boolean outBoolean;
algorithm
  outBoolean := Flags.getConfigBool(Flags.SHOW_VERSION);
end versionRequest;

public function helpRequest
  output Boolean outBoolean;
algorithm
  outBoolean := not stringEq(Flags.getConfigString(Flags.HELP), "");
end helpRequest;

public function acceptedGrammar
"returns: the flag number representing the accepted grammer. Instead of using
 booleans. This way more extensions can be added easily.
 usage: omc [-g=Modelica|MetaModelica|ParModelica|Optimica], default to 'Modelica'."
  output Integer outGrammer;
algorithm
  outGrammer := Flags.getConfigEnum(Flags.GRAMMAR);
end acceptedGrammar;

public function acceptMetaModelicaGrammar
"returns: true if MetaModelica grammar is accepted or false otherwise
 usage: omc [-g=Modelica|MetaModelica|ParModelica|Optimica], default to 'Modelica'."
  output Boolean outBoolean;
algorithm
  outBoolean := intEq(Flags.getConfigEnum(Flags.GRAMMAR), Flags.METAMODELICA);
end acceptMetaModelicaGrammar;

public function acceptParModelicaGrammar
"returns: true if ParModelica grammar is accepted or false otherwise
 usage: omc [-g=Modelica|MetaModelica|ParModelica|Optimica], default to 'Modelica'."
  output Boolean outBoolean;
algorithm
  outBoolean := intEq(Flags.getConfigEnum(Flags.GRAMMAR), Flags.PARMODELICA);
end acceptParModelicaGrammar;

public function acceptOptimicaGrammar
"returns: true if Optimica grammar is accepted or false otherwise
 usage: omc [-g=Modelica|MetaModelica|ParModelica|Optimica], default to 'Modelica'."
  output Boolean outBoolean;
algorithm
  outBoolean := intEq(Flags.getConfigEnum(Flags.GRAMMAR), Flags.OPTIMICA);
end acceptOptimicaGrammar;

public function acceptPDEModelicaGrammar
"returns: true if Optimica grammar is accepted or false otherwise
 usage: omc [-g=Modelica|MetaModelica|ParModelica|Optimica], default to 'Modelica'."
  output Boolean outBoolean;
algorithm
  outBoolean := intEq(Flags.getConfigEnum(Flags.GRAMMAR), Flags.PDEMODELICA);
end acceptPDEModelicaGrammar;

public function getAnnotationVersion
"returns what flag was given at start
     omc [+annotationVersion=3.x]
   or via the API
     setAnnotationVersion(\"3.x\");
   for annotations: 1.x or 2.x or 3.x"
  output String annotationVersion;
algorithm
  annotationVersion := Flags.getConfigString(Flags.ANNOTATION_VERSION);
end getAnnotationVersion;

public function setAnnotationVersion
"setAnnotationVersion(\"3.x\");
   for annotations: 1.x or 2.x or 3.x"
  input String annotationVersion;
algorithm
  FlagsUtil.setConfigString(Flags.ANNOTATION_VERSION, annotationVersion);
end setAnnotationVersion;

public function getNoSimplify
"returns what flag was given at start
   omc [+noSimplify]
 or via the API
   setNoSimplify(true|false);"
  output Boolean noSimplify;
algorithm
  noSimplify := Flags.getConfigBool(Flags.NO_SIMPLIFY);
end getNoSimplify;

public function setNoSimplify
  input Boolean noSimplify;
algorithm
  FlagsUtil.setConfigBool(Flags.NO_SIMPLIFY, noSimplify);
end setNoSimplify;

public function vectorizationLimit
  "Returns the vectorization limit that is used to determine how large an array
  can be before it no longer is expanded by Static.crefVectorize."
  output Integer limit;
algorithm
  limit := Flags.getConfigInt(Flags.VECTORIZATION_LIMIT);
end vectorizationLimit;

public function setVectorizationLimit
  "Sets the vectorization limit, see vectorizationLimit above."
  input Integer limit;
algorithm
  FlagsUtil.setConfigInt(Flags.VECTORIZATION_LIMIT, limit);
end setVectorizationLimit;

public function getDefaultOpenCLDevice
  "Returns the id for the default OpenCL device to be used."
  output Integer defdevid;
algorithm
  defdevid := Flags.getConfigInt(Flags.DEFAULT_OPENCL_DEVICE);
end getDefaultOpenCLDevice;

public function setDefaultOpenCLDevice
  "Sets the default OpenCL device to be used."
  input Integer defdevid;
algorithm
  FlagsUtil.setConfigInt(Flags.DEFAULT_OPENCL_DEVICE, defdevid);
end setDefaultOpenCLDevice;

public function showAnnotations
  output Boolean show;
algorithm
  show := Flags.getConfigBool(Flags.SHOW_ANNOTATIONS);
end showAnnotations;

public function setShowAnnotations
  input Boolean show;
algorithm
  FlagsUtil.setConfigBool(Flags.SHOW_ANNOTATIONS, show);
end setShowAnnotations;

public function showStructuralAnnotations
  output Boolean show;
algorithm
  show := Flags.getConfigBool(Flags.SHOW_STRUCTURAL_ANNOTATIONS);
end showStructuralAnnotations;

public function showStartOrigin
  output Boolean show;
algorithm
  show := Flags.isSet(Flags.SHOW_START_ORIGIN);
end showStartOrigin;

public function getEvaluateParametersInAnnotations
"@author: adrpo
  flag to tell us if we should evaluate parameters in annotations"
  output Boolean shouldEvaluate;
algorithm
  shouldEvaluate := Flags.getConfigBool(Flags.EVAL_PARAMS_IN_ANNOTATIONS);
end getEvaluateParametersInAnnotations;

public function setEvaluateParametersInAnnotations
"@author: adrpo
  flag to tell us if we should evaluate parameters in annotations"
  input Boolean shouldEvaluate;
algorithm
  FlagsUtil.setConfigBool(Flags.EVAL_PARAMS_IN_ANNOTATIONS, shouldEvaluate);
end setEvaluateParametersInAnnotations;

public function getGraphicsExpMode
  "flag to tell us if we should ignore some errors (when evaluating icons)"
  output Boolean graphicsExpMode;
algorithm
  graphicsExpMode := Flags.getConfigBool(Flags.GRAPHICS_EXP_MODE);
end getGraphicsExpMode;

public function setGraphicsExpMode
  "flag to tell us if we should ignore some errors (when evaluating icons)"
  input Boolean graphicsExpMode;
algorithm
  FlagsUtil.setConfigBool(Flags.GRAPHICS_EXP_MODE, graphicsExpMode);
end setGraphicsExpMode;

public function orderConnections
  output Boolean show;
algorithm
  show := Flags.getConfigBool(Flags.ORDER_CONNECTIONS);
end orderConnections;

public function setOrderConnections
  input Boolean show;
algorithm
  FlagsUtil.setConfigBool(Flags.ORDER_CONNECTIONS, show);
end setOrderConnections;

public function getPreOptModules
  output list<String> outStringLst;
algorithm
  outStringLst := Flags.getConfigStringList(Flags.PRE_OPT_MODULES);
end getPreOptModules;

public function getPostOptModules
  output list<String> outStringLst;
algorithm
  outStringLst := Flags.getConfigStringList(Flags.POST_OPT_MODULES);
end getPostOptModules;

public function getPostOptModulesDAE
  output list<String> outStringLst;
algorithm
  outStringLst := Flags.getConfigStringList(Flags.POST_OPT_MODULES_DAE);
end getPostOptModulesDAE;

public function getInitOptModules
  output list<String> outStringLst;
algorithm
  outStringLst := Flags.getConfigStringList(Flags.INIT_OPT_MODULES);
end getInitOptModules;

public function setPreOptModules
  input list<String> inStringLst;
algorithm
  FlagsUtil.setConfigStringList(Flags.PRE_OPT_MODULES, inStringLst);
end setPreOptModules;

public function setPostOptModules
  input list<String> inStringLst;
algorithm
  FlagsUtil.setConfigStringList(Flags.POST_OPT_MODULES, inStringLst);
end setPostOptModules;

public function getIndexReductionMethod
  output String outString;
algorithm
  outString := Flags.getConfigString(Flags.INDEX_REDUCTION_METHOD);
end getIndexReductionMethod;

public function setIndexReductionMethod
  input String inString;
algorithm
  FlagsUtil.setConfigString(Flags.INDEX_REDUCTION_METHOD, inString);
end setIndexReductionMethod;

public function getCheapMatchingAlgorithm
  output Integer outInteger;
algorithm
  outInteger := Flags.getConfigInt(Flags.CHEAPMATCHING_ALGORITHM);
end getCheapMatchingAlgorithm;

public function setCheapMatchingAlgorithm
  input Integer inInteger;
algorithm
  FlagsUtil.setConfigInt(Flags.CHEAPMATCHING_ALGORITHM, inInteger);
end setCheapMatchingAlgorithm;

public function getMatchingAlgorithm
  output String outString;
algorithm
  outString := Flags.getConfigString(Flags.MATCHING_ALGORITHM);
end getMatchingAlgorithm;

public function setMatchingAlgorithm
  input String inString;
algorithm
  FlagsUtil.setConfigString(Flags.MATCHING_ALGORITHM, inString);
end setMatchingAlgorithm;

public function getTearingMethod
  output String outString;
algorithm
  outString := Flags.getConfigString(Flags.TEARING_METHOD);
end getTearingMethod;

public function setTearingMethod
  input String inString;
algorithm
  FlagsUtil.setConfigString(Flags.TEARING_METHOD, inString);
end setTearingMethod;

public function getTearingHeuristic
  output String outString;
algorithm
  outString := Flags.getConfigString(Flags.TEARING_HEURISTIC);
end getTearingHeuristic;

public function setTearingHeuristic
  input String inString;
algorithm
  FlagsUtil.setConfigString(Flags.TEARING_HEURISTIC, inString);
end setTearingHeuristic;

public function simCodeTarget "Default is set by +simCodeTarget=C.
  \"C+Rust\" generates the same sources as \"C\" and differs only in what the
  makefile links and defines, so every code generator sees \"C\"."
  output String target;
algorithm
  target := Flags.getConfigString(Flags.SIMCODE_TARGET);
  if target == "C+Rust" then
    target := "C";
  end if;
end simCodeTarget;

public function targetTriple
  "The lib/<triple>/omc holding the runtime --target builds against. --target=gcc
   uses the runtime of omc's own build: a MinGW compiler for the UCRT also links
   the MSVC one."
  output String triple;
protected
  String target;
algorithm
  if Autoconf.os <> "Windows_NT" then
    triple := Autoconf.triple;
    return;
  end if;
  target := Flags.getConfigString(Flags.TARGET);
  if target == "wsl" then
    triple := listHead(System.strtok(Autoconf.triple, "-")) + "-linux-gnu";
  elseif StringUtil.startsWith(target, "msvc") then
    triple := listHead(System.strtok(Autoconf.triple, "-")) + "-windows-msvc";
  else
    triple := Autoconf.triple;
  end if;
end targetTriple;

public function targetUsesToolchainFile
  "Whether --target compiles with another toolchain than the runtime it links was
   built with: wsl, or gcc with an MSVC omc. lib/<triple>/omc/toolchain.txt then
   gives the flags."
  output Boolean b;
protected
  String target = Flags.getConfigString(Flags.TARGET);
algorithm
  b := Autoconf.os == "Windows_NT" and
       (target == "wsl" or (target == "gcc" and hostTarget() == "msvc"));
end targetUsesToolchainFile;

public function hostTarget
  "The --target that builds code for the platform omc runs on, e.g. an FMU under --target=wsl."
  output String target;
algorithm
  target := if StringUtil.startsWith(System.openModelicaPlatform(), "msvc") then "msvc" else "gcc";
end hostTarget;

public function targetIsWindows
  "Whether the code --target builds runs on Windows."
  output Boolean b = Autoconf.os == "Windows_NT" and Flags.getConfigString(Flags.TARGET) <> "wsl";
end targetIsWindows;

public function targetIsWSL
  "Whether --target builds and runs the code in the Windows Subsystem for Linux."
  output Boolean b = Autoconf.os == "Windows_NT" and Flags.getConfigString(Flags.TARGET) == "wsl";
end targetIsWSL;

public function targetModelicaPlatform
  "The Resources/Library/<platform> of --target, as System.modelicaPlatform() is omc's own."
  output String platform = if Autoconf.os == "Windows_NT" and Flags.getConfigString(Flags.TARGET) == "wsl"
                           then "linux64" else System.modelicaPlatform();
end targetModelicaPlatform;

public function simCodeRustRuntime "+simCodeTarget=C+Rust: link libSimulationRuntimeRust instead of libSimulationRuntimeC."
  output Boolean rust;
algorithm
  rust := Flags.getConfigString(Flags.SIMCODE_TARGET) == "C+Rust";
end simCodeRustRuntime;

public function setsimCodeTarget
  input String inString;
algorithm
  FlagsUtil.setConfigString(Flags.SIMCODE_TARGET, inString);
end setsimCodeTarget;

public function getLanguageStandard
  output LanguageStandard outStandard;
algorithm
  outStandard := intLanguageStandard(Flags.getConfigEnum(Flags.LANGUAGE_STANDARD));
end getLanguageStandard;

public function setLanguageStandard
  input LanguageStandard inStandard;
algorithm
  FlagsUtil.setConfigEnum(Flags.LANGUAGE_STANDARD, languageStandardInt(inStandard));
end setLanguageStandard;

public function languageStandardAtLeast
  input LanguageStandard inStandard;
  output Boolean outRes;
protected
  LanguageStandard std;
algorithm
  std := getLanguageStandard();
  outRes := intGe(languageStandardInt(std), languageStandardInt(inStandard));
end languageStandardAtLeast;

public function languageStandardAtMost
  input LanguageStandard inStandard;
  output Boolean outRes;
protected
  LanguageStandard std;
algorithm
  std := getLanguageStandard();
  outRes := intLe(languageStandardInt(std), languageStandardInt(inStandard));
end languageStandardAtMost;

protected function languageStandardInt
  input LanguageStandard inStandard;
  output Integer outValue;
protected
  constant array<Integer> lookup = MetaModelica.Dangerous.listArrayLiteral({10, 20, 30, 31, 32, 33, 34, 35, 36, 37, 1000, 9999});
algorithm
  outValue := arrayGet(lookup, Integer(inStandard));
end languageStandardInt;

protected function intLanguageStandard
  input Integer inValue;
  output LanguageStandard outStandard;
algorithm
  outStandard := match inValue
    case 10 then LanguageStandard._1_x;
    case 20 then LanguageStandard._2_x;
    case 30 then LanguageStandard._3_0;
    case 31 then LanguageStandard._3_1;
    case 32 then LanguageStandard._3_2;
    case 33 then LanguageStandard._3_3;
    case 34 then LanguageStandard._3_4;
    case 35 then LanguageStandard._3_5;
    case 36 then LanguageStandard._3_6;
    case 37 then LanguageStandard._3_7;
    case 1000 then LanguageStandard.latest;
    case 9999 then LanguageStandard.experimental;
  end match;
end intLanguageStandard;

public function languageStandardString
  input LanguageStandard inStandard;
  output String outString;
protected
  constant array<String> lookup = MetaModelica.Dangerous.listArrayLiteral({"1.x","2.x","3.0","3.1","3.2","3.3","3.4","3.5","3.6","3.7","3.7","experimental" /*Change this to latest version if you add more versions!*/});
algorithm
  outString := arrayGet(lookup, Integer(inStandard));
end languageStandardString;

public function setLanguageStandardFromMSL
  input String inLibraryName;
  input Boolean force = false "Set the standard even if it was already set";
protected
  LanguageStandard current_std;
algorithm
  current_std := getLanguageStandard();
  if not force and current_std <> LanguageStandard.latest then
    // If we selected an MSL version manually, we respect that choice.
    return;
  end if;

  () := matchcontinue inLibraryName
    local
      String version;
      LanguageStandard new_std;

    case _
      algorithm
        "Modelica" :: version :: _ := System.strtok(inLibraryName, " ");
        new_std := versionStringToStd(version);

        if new_std <> current_std then
          setLanguageStandard(new_std);

          if hasLanguageStandardChanged(current_std) then
            Error.addMessage(Error.CHANGED_STD_VERSION,
              {languageStandardString(new_std), version});
          end if;
        end if;
      then ();

    else ();
  end matchcontinue;
end setLanguageStandardFromMSL;

protected function hasLanguageStandardChanged
  input LanguageStandard inOldStandard;
  output Boolean outHasChanged;
algorithm
  // If the old standard wasn't set by the user, then we consider it to have
  // changed only if the new standard is 3.0 or less. This is to avoid
  // printing a notice if the user loads e.g. MSL 3.1.
  outHasChanged := languageStandardAtMost(LanguageStandard._3_0);
end hasLanguageStandardChanged;

public function versionStringToStd
  input String inVersion;
  output LanguageStandard outStandard;
protected
  list<String> version;
algorithm
  version := System.strtok(inVersion, ".");
  outStandard := versionStringToStd2(version);
end versionStringToStd;

protected function versionStringToStd2
  input list<String> inVersion;
  output LanguageStandard outStandard;
algorithm
  outStandard := match inVersion
    case "1" :: _ then LanguageStandard._1_x;
    case "2" :: _ then LanguageStandard._2_x;
    case "3" :: "0" :: _ then LanguageStandard._3_0;
    case "3" :: "1" :: _ then LanguageStandard._3_1;
    case "3" :: _ then LanguageStandard._3_2;
    case "4" :: "0" :: _ then LanguageStandard._3_4;
    case "4" :: "1" :: _ then LanguageStandard._3_6;
    case _ then LanguageStandard.latest;
  end match;
end versionStringToStd2;

public function showErrorMessages
  output Boolean outShowErrorMessages;
algorithm
  outShowErrorMessages := Flags.getConfigBool(Flags.SHOW_ERROR_MESSAGES);
end showErrorMessages;

public function scalarizeMinMax
  output Boolean outScalarizeMinMax;
algorithm
  outScalarizeMinMax := Flags.getConfigBool(Flags.SCALARIZE_MINMAX);
end scalarizeMinMax;

public function scalarizeBindings
  output Boolean outScalarizeBindings;
algorithm
  outScalarizeBindings := Flags.getConfigBool(Flags.SCALARIZE_BINDINGS);
end scalarizeBindings;

public function profileSome
  output Boolean outBoolean;
algorithm
  outBoolean := 0==System.strncmp(Flags.getConfigString(Flags.PROFILING_LEVEL), "blocks", 6);
end profileSome;

public function profileAll
  output Boolean outBoolean;
algorithm
  outBoolean := stringEq(Flags.getConfigString(Flags.PROFILING_LEVEL), "all");
end profileAll;

public function profileHtml
  output Boolean outBoolean;
algorithm
  outBoolean := stringEq(Flags.getConfigString(Flags.PROFILING_LEVEL), "blocks+html");
end profileHtml;

public function profileFunctions
  output Boolean outBoolean;
algorithm
  outBoolean := not stringEq(Flags.getConfigString(Flags.PROFILING_LEVEL), "none");
end profileFunctions;

public function dynamicTearing
  output String outString;
algorithm
  outString := Flags.getConfigString(Flags.DYNAMIC_TEARING);
end dynamicTearing;

public function ignoreCommandLineOptionsAnnotation
  output Boolean outBoolean;
algorithm
  outBoolean := Flags.getConfigBool(Flags.IGNORE_COMMAND_LINE_OPTIONS_ANNOTATION);
end ignoreCommandLineOptionsAnnotation;

public function globalHomotopy
  output Boolean outBoolean;
algorithm
  outBoolean := match Flags.getConfigString(Flags.HOMOTOPY_APPROACH)
    case "equidistantLocal" then false;
    case "adaptiveLocal" then false;
    case "equidistantGlobal" then true;
    case "adaptiveGlobal" then true;
  end match;
end globalHomotopy;

public function adaptiveHomotopy
  output Boolean outBoolean;
algorithm
  outBoolean := match Flags.getConfigString(Flags.HOMOTOPY_APPROACH)
    case "equidistantLocal" then false;
    case "adaptiveLocal" then true;
    case "equidistantGlobal" then false;
    case "adaptiveGlobal" then true;
  end match;
end adaptiveHomotopy;

public function replacedHomotopy
  output Boolean outBoolean;
protected
  String replaceHomotopy;
algorithm
  replaceHomotopy := Flags.getConfigString(Flags.REPLACE_HOMOTOPY);
  outBoolean := replaceHomotopy == "actual" or replaceHomotopy == "simplified";
end replacedHomotopy;

public function synchronousFeaturesAllowed
"@autor: adrpo
 checks returns true if language standard is above or equal to Modelica 3.3"
  output Boolean outRes = getLanguageStandard() >= LanguageStandard._3_3;
end synchronousFeaturesAllowed;

public function flatModelica
  output Boolean value;
algorithm
  value := Flags.getConfigBool(Flags.BASE_MODELICA);
end flatModelica;

annotation(__OpenModelica_Interface="util");
end Config;
