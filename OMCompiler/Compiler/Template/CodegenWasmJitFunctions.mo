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

encapsulated package CodegenWasmJitFunctions
" Code generator target `wasm-jit` (selected with +simCodeTarget=wasm-jit),
  the parts that the scripting API calls.

  This package is a placeholder: the real implementation is hand-written in Rust
  (openmodelica_codegen_wasm_jit). The bodies below exist only so the
  declarations type-check in the MetaModelica sources. "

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
end CodegenWasmJitFunctions;
