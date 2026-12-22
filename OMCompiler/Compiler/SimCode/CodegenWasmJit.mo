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
" The target `wasm-jit`: Codegen compiles the model to a WebAssembly module, which
  is JIT-compiled here and run in-process, or linked into a wasm FMU.

  The implementation is hand-written in Rust (openmodelica_codegen_wasm_jit);
  the declarations below exist only so the calls type-check in the MetaModelica
  sources. "

import SimCode;
import Error;

function translateModel
  " Lower the model in `simCode` to a WebAssembly module written to
    <simCode.fileNamePrefix>.wasm and stash the prepared model in-process for the
    later runSimulation. Counterpart of CCodegen for the C target.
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
  input String simulationFlagsJson "--fmiFlags as FMUExport renders it, empty when there are none";
  input String resourcesDir "directory shipped as resources/";
  input String linearization "CCodegen.linearModelCode";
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

function prebuiltExternalsABI
  " The ABI of the prebuilt external \"C\" modules installPackage fetches: for
    the wasm-jit target, or when this omc cannot compile Include sources;
    otherwise 0. Implemented in Rust. "
  output Integer abi = 0;
algorithm
end prebuiltExternalsABI;

function precompilePrebuiltModules
  " Compiles the prebuilt external \"C\" modules of these libraries into the
    wasm-jit cache, so that no simulation has to. Implemented in Rust. "
  input list<String> libraryDirs;
algorithm
end precompilePrebuiltModules;

annotation(__OpenModelica_Interface="codegen_wasm_jit");
end CodegenWasmJit;
