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

#ifndef _EVAL_DEP_H_
#define _EVAL_DEP_H_

#ifdef __cplusplus
extern "C" {
#endif

#include <stddef.h>


/**
 * @brief DAG of evaluation dependency
 *
 * The arrays are constants of the generated code.
 */
typedef struct EVAL_DAG
{
  size_t nEqns;                         /* number of equations */
  const int* rowEq;                     /* equation that calculates each row, or -1 */
  const int* depIndex;                  /* start of the dependencies of each equation in eqDep */
  const int* eqDep;                     /* equations that each equation needs */
  const int* stateIndex;                /* start of the equations that read each state in stateEq, or NULL */
  const int* stateEq;                   /* equations that read each state */
  const int* cost;                      /* about the time of each equation, in ns */
  int* select;                          /* work array to mark selection */
} EVAL_DAG;

/**
 * @brief List of indices selected for evaluation
 */
typedef struct EVAL_SELECTION
{
  size_t n;                             /* number of selected equations */
  size_t* idx;                          /* selected equations */
  EVAL_DAG* dag;                        /* DAG to select from */
} EVAL_SELECTION;


EVAL_DAG* allocEvalDAG(size_t nEqns, const int* rowEq, const int* depIndex, const int* eqDep, const int* stateIndex, const int* stateEq, const int* cost);
EVAL_SELECTION* allocEvalSelection(EVAL_DAG* dag);
void freeEvalDAG(EVAL_DAG* dag);
void freeEvalSelection(EVAL_SELECTION* selection);
void selectRows(EVAL_SELECTION* selection, const int* rows, size_t nRows);
EVAL_SELECTION* allocStateSelections(EVAL_DAG* dag, unsigned int nGroups, const unsigned int* start, const unsigned int* states, double extraCost);
void freeStateSelections(EVAL_SELECTION* selections, unsigned int nGroups);

#ifdef __cplusplus
}
#endif

#endif /* _EVAL_DEP_H_ */
