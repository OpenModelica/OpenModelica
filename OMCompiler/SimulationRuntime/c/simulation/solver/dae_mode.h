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

#ifndef DAE_MODE_H
#define DAE_MODE_H
#include "../../omc_dll.h"

#include "simulation_data.h"

/* EVAL_DYNAMIC = 1000 */
DLLDataDirection extern const int EVAL_DYNAMIC;
/* EVAL_ALGEBRAIC = 0100 */
DLLDataDirection extern const int EVAL_ALGEBRAIC;
/* EVAL_ZEROCROSS = 0010 */
DLLDataDirection extern const int EVAL_ZEROCROSS;
/* EVAL_DISCRETE = 0001 */
DLLDataDirection extern const int EVAL_DISCRETE;
/* The part of EVAL_DYNAMIC that color c, from 0, of the numerical Jacobian needs.
 * dae_mode_groups.rs generates these stages. */
#define EVAL_COLOR(c) (1 << (4 + (c) % 27))
/* EVAL_ALL = 1111 */
DLLDataDirection extern const int EVAL_ALL;

#ifdef __cplusplus
extern "C" {
#endif

int evaluateDAEResiduals_wrapperEventUpdate(DATA* data, threadData_t* threadData);
int evaluateDAEResiduals_wrapperZeroCrossingsEquations(DATA* data, threadData_t* threadData);
void evaluateDAEAlgebraicsHoldAsserts(DATA* data, threadData_t* threadData);

void getAlgebraicDAEVarNominals(DATA*, double*);
void getAlgebraicDAEVars(DATA*, double*);
void setAlgebraicDAEVars(DATA*, double*);

NONLINEAR_SYSTEM_DATA* initDAEModeExplicitNLS(DATA *data, threadData_t *threadData);
void freeDAEModeExplicitNLS(NONLINEAR_SYSTEM_DATA *nlsData);
int solveDAEModeExplicit(DATA *data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA *nlsData);


#ifdef __cplusplus
}
#endif

#endif
