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

encapsulated package SerializeFmuInit
"Writes resources/<prefix>_paramdeps.bin of a C FMU 2.0 or 3.0. Its
 <prefix>_init.bin is written by SerializeInitBin."

import SimCode;

protected
import File;
import Util;

constant Integer PARAM_DEPS_VERSION = 1;

public

function writeParamDeps
  "Writes resources/<prefix>_paramdeps.bin, see SimCode.ParamDeps. The format
   is described in SimulationRuntime/c/util/omc_fmu_paramdeps.h."
  input SimCode.ParamDeps deps;
  input String fileName;
protected
  File.File file = File.File();
algorithm
  File.open(file, fileName, File.Mode.Write);
  File.write(file, "OMCFMUP");
  File.writeBinaryInteger(file, 0, 1);
  File.writeBinaryInteger(file, PARAM_DEPS_VERSION, 4);
  File.writeBinaryInteger(file, if deps.checked then 1 else 0, 1);
  writeUnsigned(file, listLength(deps.eqs));
  for eq in deps.eqs loop
    File.writeBinaryInteger(file, if isSome(eq.eq) then 1 else 0, 1);
    writeUnsigned(file, listLength(eq.uses));
    for s in eq.uses loop
      writeUnsigned(file, s);
    end for;
    writeUnsigned(file, listLength(eq.defines));
    for s in eq.defines loop
      writeUnsigned(file, s);
    end for;
  end for;
  writeUnsigned(file, listLength(deps.settable));
  for t in deps.settable loop
    writeUnsigned(file, Util.tuple21(t));
    File.writeBinaryInteger(file, Util.tuple22(t), 1);
  end for;
end writeParamDeps;

protected

function writeUnsigned
  "LEB128."
  input File.File file;
  input Integer n;
protected
  Integer v = n;
algorithm
  while v >= 128 loop
    File.writeBinaryInteger(file, 128 + intMod(v, 128), 1);
    v := intDiv(v, 128);
  end while;
  File.writeBinaryInteger(file, v, 1);
end writeUnsigned;

annotation(__OpenModelica_Interface="backend_tools");
end SerializeFmuInit;
