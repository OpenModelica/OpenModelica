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

/*! \file events.h
 */

#ifndef _EVENTS_H_
#define _EVENTS_H_
#include "../../omc_dll.h"

#include "../../simulation_data.h"
#include "solver_main.h"
#include "../../util/list.h"
#include "discrete_changes.h"
#include "synchronous.h"

#ifdef __cplusplus
extern "C" {
#endif

DLLDataDirection extern int maxBisectionIterations;

int checkForStateEvent(DATA* data, LIST *eventList);
void checkForSampleEvent(DATA *data, SOLVER_INFO* solverInfo);
int checkEvents(DATA* data, threadData_t *threadData, LIST* eventLst, modelica_boolean useRootFinding, double *eventTime);
void handleEvents(DATA* data, threadData_t *threadData, LIST* eventLst, double *eventTime, SOLVER_INFO* solverInfo);
void saveZeroCrossingsAfterEvent(DATA *data, threadData_t *threadData);
modelica_boolean solverTooSlow(DATA *data, SOLVER_INFO *solverInfo, long numSteps);

double findRoot(DATA* data, threadData_t* threadData, LIST* eventList, double time_left, double* states_left, double time_right, double* states_right);
int checkZeroCrossings(DATA *data, LIST *tmpEventList, LIST *eventList);

fire_timer_t simulationUpdateStart(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo, int *eventType);
fire_timer_t simulationUpdateEvents(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo, fire_timer_t syncRet, int eventType);
fire_timer_t simulationUpdate(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo);

void* eventListAlloc(const void* data);
void eventListFree(void* data);
void eventListCopy(void* dest, const void* src);

#ifdef __cplusplus
}
#endif

#endif
