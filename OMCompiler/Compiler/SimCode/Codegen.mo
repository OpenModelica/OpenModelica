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

encapsulated package Codegen
" The code generator of --simCodeTarget=cranelift, llvm and C.new, whose lowering
  the wasm-jit target shares (CodegenWasmJit). CCodegen writes the code of the C
  target.

  The implementation is hand-written in Rust (openmodelica_codegen); the
  declarations below exist only so the calls type-check in the MetaModelica
  sources. "

import SimCode;
import Error;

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
  Error.addInternalError("Codegen.nativeEquations: native code is only implemented in the Rust omc build", sourceInfo());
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
  Error.addInternalError("Codegen.nativeFmu: native code is only implemented in the Rust omc build", sourceInfo());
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
  Error.addInternalError("Codegen.nativeCompileTick: native code is only implemented in the Rust omc build", sourceInfo());
  fail();
end nativeCompileTick;

function nativeCompileAccumulate
  " Accumulates the time the last nativeEquations spent compiling on this
    thread (with -n=1) on the clock, and returns it. Implemented in Rust. "
  input Integer clockIndex;
  output Real seconds;
algorithm
  Error.addInternalError("Codegen.nativeCompileAccumulate: native code is only implemented in the Rust omc build", sourceInfo());
  fail();
end nativeCompileAccumulate;

annotation(__OpenModelica_Interface="codegen");
end Codegen;
