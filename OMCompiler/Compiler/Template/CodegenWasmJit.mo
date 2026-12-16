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

encapsulated package CodegenWasmJit
" Code generator target `wasm-jit`, the simulation half of the WebAssembly
  pipeline (counterpart of CodegenC for the C target).

  Lowers the SimCode equation systems to a single WebAssembly model module (the
  numerical right-hand sides) that is JIT-compiled and run in-process with
  wasmtime, integrating with a forward-Euler solver and writing the MATLAB v4
  result file. Unlike the C target, no metadata is serialized to XML/JSON: the
  host holds the SimCode-derived data in memory.

  The implementation is hand-written in Rust (openmodelica_codegen_wasm_jit);
  the declarations below exist only so the calls type-check in the MetaModelica
  sources. "

import SimCode;
import Error;

function translateModel
  " Lower the model in `simCode` to a WebAssembly module written to
    <simCode.fileNamePrefix>.wasm and stash the prepared model in-process for the
    later runSimulation. Counterpart of CodegenC.translateModel for the C target.
    Implemented in Rust. "
  input SimCode.SimCode simCode;
  input String guid;
  input String linearization "The C code of simulationFile_lnz.";
algorithm
  Error.addInternalError("CodegenWasmJit.translateModel: the wasm-jit target is only implemented in the Rust omc build", sourceInfo());
  fail();
end translateModel;

function runSimulation
  " Run the prepared model (built by translateModel) in-process with a
    forward-Euler solver and write the result file. Returns 0 on success, 1 on
    failure (matching the exit code of the C target's executable). Implemented in
    Rust. "
  input String fileNamePrefix;
  input String resultFile;
  input String simflags;
  input String logFile;
  output Integer status;
algorithm
  status := 0;
end runSimulation;

function initFileJson
  " The output of the simulation flag -listVariables for the init file
    fileName, with the -override and -overrideFile flags of simflags.
    Implemented in Rust. "
  input String fileName;
  input String simflags;
  output String json;
algorithm
  Error.addInternalError("CodegenWasmJit.initFileJson: only implemented in the Rust omc build", sourceInfo());
  fail();
end initFileJson;

function finishCompile
  " Force the model's wasm modules to finish JIT-compiling and resolve its
    external \"C\" implementations, building the Include C sources. Called from
    buildModel's compile phase (the wasm-jit counterpart of compiling the C
    executable) so the compile cost is attributed to timeCompile rather than
    timeSimulation. Implemented in Rust; fails if an external \"C\"
    implementation is unavailable. "
  input String fileNamePrefix;
algorithm
  Error.addInternalError("CodegenWasmJit.finishCompile: the wasm-jit target is only implemented in the Rust omc build", sourceInfo());
  fail();
end finishCompile;

function emitFmu
  " The wasm FMU: the model compiled for the wasm runtime, linked with it into an
    fmi-ls-wasm component that serves Model Exchange and Co-Simulation, written
    with `resourcesDir` as resources/ to `fmuPath`. Implemented in Rust. "
  input SimCode.SimCode simCode;
  input String fmuPath;
  input String guid;
  input String modelDescription;
  input String lsDaeManifest "fmi-ls-dae's manifest for a --daeMode model, empty for none";
  input String documentationDir "directory shipped as documentation/ (index.html and the images it references); empty for none";
  input String terminalsDir "directory shipped as terminalsAndIcons/ (the XML and the rendered icons); empty for none";
  input String modelIcon "file shipped as model.png, the FMI 2.0 icon; empty for none";
  input String simulationFlagsJson "--fmiFlags as CodegenFMU renders it, empty when there are none";
  input String resourcesDir "directory shipped as resources/";
  input String linearization "CodegenC.simulationFile_lnz";
algorithm
  Error.addInternalError("CodegenWasmJit.emitFmu: the wasm FMU target is only implemented in the Rust omc build", sourceInfo());
  fail();
end emitFmu;

function fmuCsSolvers
  " The `method=` values a Co-Simulation wasm FMU can integrate with: the solvers
    the driver linked into the component carries. `buildModelFMU` folds an accepted
    method into the FMU's `resources/<prefix>_flags.json`, the only channel the
    component reads its solver from. Empty without the Rust export. Implemented in Rust. "
  output list<String> methods;
algorithm
  methods := {};
end fmuCsSolvers;

function nativeEquations
  " Compile the model to object files for --simCodeTarget=cranelift or llvm,
    or to C source files for C.new. A part that cannot be compiled is an error.
    The result names the files to build: objects, and C sources to compile
    (the Include code also for cranelift). Implemented in Rust. "
  input SimCode.SimCode simCode;
  input String guid;
  input String linearization "The C code of simulationFile_lnz.";
  input String target "The value of --simCodeTarget.";
  output list<String> objects;
algorithm
  Error.addInternalError("CodegenWasmJit.nativeEquations: native code is only implemented in the Rust omc build", sourceInfo());
  fail();
end nativeEquations;

function nativeFmu
  " The binaries of the FMU in fmuDir for the platforms of buildModelFMU
    (--fmuNativePlatforms), compiled for each platform with
    --simCodeTarget=cranelift or llvm and linked with lld. Returns the platforms
    it built. Implemented in Rust. "
  input SimCode.SimCode simCode;
  input String guid;
  input String linearization "The C code of simulationFile_lnz.";
  input String fmuType;
  input String fmuDir;
  output list<String> platforms;
algorithm
  Error.addInternalError("CodegenWasmJit.nativeFmu: native code is only implemented in the Rust omc build", sourceInfo());
  fail();
end nativeFmu;

function fmuPlatform
  " The FMI 3.0 platform tuple of a platform name of buildModelFMU, e.g.
    x86_64-linux for linux64; native, static and dynamic are the platform omc
    runs on. Empty for other names. Implemented in Rust. "
  input String name;
  output String platform = "";
end fmuPlatform;

function linkModel
  " Link the objects of the last nativeEquations with the lld of the
    installation. Returns 0 when linked, 1 when the makefile must build the
    model, 2 when lld failed (logFile has its messages). Implemented in Rust. "
  input String fileNamePrefix;
  input String workingDir;
  input String logFile;
  output Integer status = 1;
end linkModel;

function nativeCompileTick
  " Ticks the build model clock as if it had started when the last
    nativeEquations began to compile on this thread (with -n=1), and returns
    the seconds of that compile. Implemented in Rust. "
  output Real seconds;
algorithm
  Error.addInternalError("CodegenWasmJit.nativeCompileTick: native code is only implemented in the Rust omc build", sourceInfo());
  fail();
end nativeCompileTick;

function nativeCompileAccumulate
  " Accumulates the time the last nativeEquations spent compiling on this
    thread (with -n=1) on the clock, and returns it. Implemented in Rust. "
  input Integer clockIndex;
  output Real seconds;
algorithm
  Error.addInternalError("CodegenWasmJit.nativeCompileAccumulate: native code is only implemented in the Rust omc build", sourceInfo());
  fail();
end nativeCompileAccumulate;

function fmuAcceptsFlag
  " Whether a wasm FMU can honour the simulation flag `-name=value` (an empty
    value for a flag that takes none). One it cannot is dropped rather than baked
    into `resources/<prefix>_flags.json`, where it would only surface at the
    importer's first instantiate. False without the Rust export. Implemented in Rust. "
  input String name;
  input String value;
  output Boolean accepted;
algorithm
  accepted := false;
end fmuAcceptsFlag;

annotation(__OpenModelica_Interface="codegen_wasm_jit");
end CodegenWasmJit;
