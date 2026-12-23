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

encapsulated package FMUImport
" file:        FMUImport.mo
  package:     FMUImport
  description: The Modelica code of an imported FMU. Implemented in
               OpenModelica.rs/openmodelica_codegen_fmu/src/FMUImport.handwritten.rs."

public import FMI;

public function importFMUModelica
  "The model that loads an FMU for Model Exchange, or \"\" if this is not an
   FMI 2.0 or 3.0 FMU for Model Exchange."
  input FMI.FmiImport fmi;
  input String name "The name of the model, or \"\" for the default name.";
  output String code;
  external "C" code = FMUImport_importFMUModelica(fmi, name);
end importFMUModelica;

public function importFMUModelDescription
  "A model with a connector for each scalar input and output of an FMU."
  input FMI.FmiImport fmi;
  output String code;
  external "C" code = FMUImport_importFMUModelDescription(fmi);
end importFMUModelDescription;

annotation(__OpenModelica_Interface="codegen_fmu");
end FMUImport;
