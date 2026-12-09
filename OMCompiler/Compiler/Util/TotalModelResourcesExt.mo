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

encapsulated package TotalModelResourcesExt
  "The file operations of TotalModelResources, in
   OpenModelica.rs/openmodelica_util/src/TotalModelResourcesExt.rs."

function copyUsedFiles
  "Copies what external functions use from a directory: the files that the
   Include annotations include, with the files those include, and the files of
   the named libraries for all platforms, also from the directories where the
   package manager built them."
  input String directory;
  input String destination;
  input list<String> includes "The unescaped Include annotations.";
  input list<String> libraries "The Library names.";
  input list<String> binaryDirectories "Where the package manager built the libraries.";
  external "C" TotalModelResourcesExt_copyUsedFiles(directory, destination, includes, libraries, binaryDirectories);
end copyUsedFiles;

annotation(__OpenModelica_Interface="util");
end TotalModelResourcesExt;
