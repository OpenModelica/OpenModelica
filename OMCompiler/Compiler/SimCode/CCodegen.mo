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

encapsulated package CCodegen
" file:        CCodegen.mo
  package:     CCodegen
  description: The C code of a model. Implemented in
               OpenModelica.rs/openmodelica_codegen_c/src/CCodegen.handwritten.rs."

public import SimCode;

public function writeDeclarations
  "Writes the literals, the function and record declarations and the includes
   of external functions."
  input SimCode.SimCode simCode;
  external "C" CCodegen_writeDeclarations(simCode);
end writeDeclarations;

public function modelFiles
  "The files that writeModelFile writes, without the fileNamePrefix."
  output list<String> suffixes;
  external "C" suffixes = CCodegen_modelFiles();
end modelFiles;

public function writeModelFile
  input SimCode.SimCode simCode;
  input String guid;
  input String suffix;
  external "C" CCodegen_writeModelFile(simCode, guid, suffix);
end writeModelFile;

public function writeMakefile
  input SimCode.SimCode simCode;
  input String target;
  input list<String> extraFiles;
  input list<String> nativeObjects;
  external "C" CCodegen_writeMakefile(simCode, target, extraFiles, nativeObjects);
end writeMakefile;

public function linearModelCode
  "The code of the file _14lnz.c."
  input SimCode.SimCode simCode;
  output String code;
  external "C" code = CCodegen_linearModelCode(simCode);
end linearModelCode;

annotation(__OpenModelica_Interface="codegen_c");
end CCodegen;
