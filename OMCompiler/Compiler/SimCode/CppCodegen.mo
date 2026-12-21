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

encapsulated package CppCodegen
" file:        CppCodegen.mo
  package:     CppCodegen
  description: The C++ code of the Cpp target and of its FMUs. Implemented in
               OpenModelica.rs/openmodelica_codegen_cpp/src/CppCodegen.handwritten.rs."

public import SimCode;

public function translateModel
  "Writes the C++ files and the makefile of the simulation."
  input SimCode.SimCode simCode;
  external "C" CppCodegen_translateModel(simCode);
end translateModel;

public function translateModelFMU
  "Writes the C++ files, the makefile and modelDescription.xml of an FMU."
  input SimCode.SimCode simCode;
  input String FMUVersion;
  input String FMUType;
  input list<String> sourceFiles;
  external "C" CppCodegen_translateModelFMU(simCode, FMUVersion, FMUType, sourceFiles);
end translateModelFMU;

annotation(__OpenModelica_Interface="codegen_cpp");
end CppCodegen;
