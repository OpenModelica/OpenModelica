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

encapsulated package FMUExport
" file:        FMUExport.mo
  package:     FMUExport
  description: The files of an FMU that do not depend on the code target:
               modelDescription.xml and the files next to it. Implemented in
               OpenModelica.rs/openmodelica_codegen_fmu/src/FMUExport.handwritten.rs."

public import SimCode;

public function modelDescription
  "The text of modelDescription.xml."
  input SimCode.SimCode simCode;
  input String guid;
  input String FMUVersion;
  input String FMUType;
  input list<String> sourceFiles;
  output String text;
  external "C" text = FMUExport_modelDescription(simCode, guid, FMUVersion, FMUType, sourceFiles);
end modelDescription;

public function translateModelDescription
  "Writes modelDescription.xml, and the FMI-LS-DAE manifest, terminalsAndIcons.xml
   and the simulation flags if the FMU has them, into the .fmutmp directory."
  input SimCode.SimCode simCode;
  input String guid;
  input String FMUVersion;
  input String FMUType;
  input list<String> sourceFiles;
  external "C" FMUExport_translateModelDescription(simCode, guid, FMUVersion, FMUType, sourceFiles);
end translateModelDescription;

public function lsDaeManifest
  "The text of the FMI-LS-DAE manifest, fmi-ls-manifest.xml."
  input SimCode.SimCode simCode;
  output String text;
  external "C" text = FMUExport_lsDaeManifest(simCode);
end lsDaeManifest;

public function terminalsAndIcons
  "The text of terminalsAndIcons.xml."
  input list<SimCode.FmiTerminal> terminals;
  output String text;
  external "C" text = FMUExport_terminalsAndIcons(terminals);
end terminalsAndIcons;

public function simulationFlagsJson
  "The simulation flags of the FMU as JSON."
  input SimCode.FmiSimulationFlags flags;
  output String text;
  external "C" text = FMUExport_simulationFlagsJson(flags);
end simulationFlagsJson;

public function defFile
  "The .def file with the exported functions of the FMU."
  input SimCode.SimCode simCode;
  input String FMUVersion;
  output String text;
  external "C" text = FMUExport_defFile(simCode, FMUVersion);
end defFile;

public function typeDefinitions
  "The TypeDefinitions element of an FMI 2.0 modelDescription.xml."
  input SimCode.SimCode simCode;
  output String text;
  external "C" text = FMUExport_typeDefinitions(simCode);
end typeDefinitions;

public function modelDescriptionAttributes
  "The attributes of the fmiModelDescription element of FMI 2.0."
  input SimCode.SimCode simCode;
  input String guid;
  output String text;
  external "C" text = FMUExport_modelDescriptionAttributes(simCode, guid);
end modelDescriptionAttributes;

public function numberOfEventIndicators
  input SimCode.SimCode simCode;
  output Integer n;
  external "C" n = FMUExport_numberOfEventIndicators(simCode);
end numberOfEventIndicators;

annotation(__OpenModelica_Interface="codegen_fmu");
end FMUExport;
