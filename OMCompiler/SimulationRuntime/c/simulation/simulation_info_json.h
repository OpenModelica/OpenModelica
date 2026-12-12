/*
 * This file belongs to the OpenModelica Run-Time System
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC), c/o Linköpings
 * universitet, Department of Computer and Information Science, SE-58183 Linköping, Sweden. All rights
 * reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF THE BSD NEW LICENSE OR THE
 * AGPL VERSION 3 LICENSE OR THE OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8. ANY
 * USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES RECIPIENT'S
 * ACCEPTANCE OF THE BSD NEW LICENSE OR THE OSMC PUBLIC LICENSE OR THE AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium) Public License
 * (OSMC-PL) are obtained from OSMC, either from the above address, from the URLs:
 * http://www.openmodelica.org or https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica, and in the OpenModelica distribution. GNU
 * AGPL version 3 is obtained from: https://www.gnu.org/licenses/licenses.html#GPL. The BSD NEW
 * License is obtained from: http://www.opensource.org/licenses/BSD-3-Clause.
 *
 * This program is distributed WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY
 * SET FORTH IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF
 * OSMC-PL.
 *
 */

#ifndef SIMULATION_INFO_JSON_H
#define SIMULATION_INFO_JSON_H

#include "../simulation_data.h"

#ifdef __cplusplus
extern "C" {
#endif

void modelInfoInit(MODEL_DATA_XML* xml);
void modelInfoDeinit(MODEL_DATA_XML* xml);
FUNCTION_INFO modelInfoGetFunction(MODEL_DATA_XML* xml, size_t ix);
FUNCTION_INFO modelInfoGetDummyFunction(MODEL_DATA_XML* xml);
EQUATION_INFO modelInfoGetEquation(MODEL_DATA_XML* xml, size_t ix);
const char* modelInfoGetEquationVar(MODEL_DATA_XML* xml, size_t ix, long i);
EQUATION_INFO modelInfoGetEquationIndexByProfileBlock(MODEL_DATA_XML* xml, size_t ix);
EQUATION_INFO modelInfoGetDummyEquation(MODEL_DATA_XML* xml);
void omc_model_info_file(MODEL_DATA* md, const char* name);

#ifdef __cplusplus
}
#endif

#endif
