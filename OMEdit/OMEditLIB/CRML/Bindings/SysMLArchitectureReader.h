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

#ifndef CRMLSYSMLARCHITECTUREREADER_H
#define CRMLSYSMLARCHITECTUREREADER_H

#include "BindingModel.h"

namespace CRMLBindings {

/*!
 * Reads an architecture model from the SysML v2 textual notation. Only what the bindings need is read:
 *  - part def                       -> architecture type, with the definitions it specializes;
 *  - attribute in a part def        -> attribute of the type; the multiplicity gives the dimensions,
 *                                      the metadata annotation @External marks it as external;
 *  - constraint size(a) % n == 0    -> a is a table with n columns, written row by row (dimensions [:, n]);
 *  - part in a part def or package  -> architecture element, with the values its attributes are bound to;
 *  - @ArchitectureSource {kind = }  -> the source kind.
 * When the package has one top level part, that part is the system: the architecture takes its name and its
 * parts are the elements. Everything else (imports, views, documentation, other definitions) is skipped.
 */
bool readSysMLArchitecture(const QString &text, ArchitectureModel &architecture, QString *pError = nullptr);

/*! Reads the architecture file: SysML v2 text for *.sysml, the neutral architecture.json format otherwise. */
bool readArchitectureFile(const QString &fileName, ArchitectureModel &architecture, QString *pError = nullptr);

} // namespace CRMLBindings

#endif // CRMLSYSMLARCHITECTUREREADER_H
