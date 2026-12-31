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

#include "eval_dep.h"

#include <stdlib.h>
#include <string.h>

/**
 * @brief Allocate a DAG for the constant arrays of the generated code.
 *
 * @param nEqns       Number of equations.
 * @param rowEq       Equation that calculates each row, or -1.
 * @param depIndex    Start of the dependencies of each equation in eqDep.
 * @param eqDep       Equations that each equation needs.
 * @param stateIndex  Start of the equations that read each state in stateEq, or NULL.
 * @param stateEq     Equations that read each state.
 * @param cost        About the time of each equation, in ns.
 * @return EVAL_DAG*
 */
EVAL_DAG* allocEvalDAG(size_t nEqns, const int* rowEq, const int* depIndex, const int* eqDep, const int* stateIndex, const int* stateEq, const int* cost)
{
  EVAL_DAG* dag = (EVAL_DAG*) malloc(sizeof(EVAL_DAG));
  dag->nEqns = nEqns;
  dag->rowEq = rowEq;
  dag->depIndex = depIndex;
  dag->eqDep = eqDep;
  dag->stateIndex = stateIndex;
  dag->stateEq = stateEq;
  dag->cost = cost;
  dag->select = (int*) calloc(nEqns, sizeof(int));

  return dag;
}

/**
 * @brief Free DAG
 *
 * @param dag
 */
void freeEvalDAG(EVAL_DAG* dag)
{
  if (dag) {
    free(dag->select);
    free(dag);
  }
}

/**
 * @brief Create empty selection
 *
 * @param dag               NULL if the dependencies are not known.
 * @return EVAL_SELECTION*  NULL if there is no DAG: all equations are evaluated.
 */
EVAL_SELECTION* allocEvalSelection(EVAL_DAG* dag)
{
  if (!dag) return NULL;

  EVAL_SELECTION* selection = (EVAL_SELECTION*) malloc(sizeof(EVAL_SELECTION));
  selection->n = 0;
  selection->idx = (size_t*) malloc(dag->nEqns * sizeof(size_t));
  selection->dag = dag;

  return selection;
}

/**
 * @brief Free selection
 *
 * except the DAG, it may be used by other selections.
 *
 * @param selection
 */
void freeEvalSelection(EVAL_SELECTION* selection)
{
  if (selection) {
    free(selection->idx);
    free(selection);
  }
}

/**
 * @brief Select the equations that calculate some rows and all that they need.
 *
 * @param selection   Selection to set.
 * @param rows        Indices of the rows.
 * @param nRows       Number of rows.
 */
void selectRows(EVAL_SELECTION* selection, const int* rows, size_t nRows)
{
  const EVAL_DAG* dag = selection->dag;

  memset(dag->select, 0, dag->nEqns*sizeof(int));
  for (size_t k = 0; k < nRows; ++k) {
    int eq = dag->rowEq[rows[k]];
    if (eq >= 0) dag->select[eq] = 1;
  }

  /* An equation only needs equations before it. */
  for (size_t i = dag->nEqns; i-- > 0;) {
    if (dag->select[i]) {
      for (int j = dag->depIndex[i]; j < dag->depIndex[i+1]; ++j) {
        dag->select[dag->eqDep[j]] = 1;
      }
    }
  }

  selection->n = 0;
  for (size_t i = 0; i < dag->nEqns; ++i) {
    if (dag->select[i]) selection->idx[selection->n++] = i;
  }
}

/**
 * @brief Select for each group of states the equations that depend on them.
 *
 * An equation alone needs more time than in the function with all equations.
 *
 * @param dag         DAG of functionODE, or NULL.
 * @param nGroups     Number of groups.
 * @param start       Group g has the states states[start[g]], ..., states[start[g+1]-1].
 * @param states      Indices of the states.
 * @param extraCost   Additional time for each group, in ns.
 * @return            Selection of each group, or NULL if it is better to evaluate all equations.
 */
EVAL_SELECTION* allocStateSelections(EVAL_DAG* dag, unsigned int nGroups, const unsigned int* start, const unsigned int* states, double extraCost)
{
  if (!dag || !dag->stateIndex) return NULL;

  const double callCost = 40;
  double all = 0, selected = 0;
  for (size_t i = 0; i < dag->nEqns; ++i) all += dag->cost[i];

  EVAL_SELECTION* selections = (EVAL_SELECTION*) calloc(nGroups, sizeof(EVAL_SELECTION));
  size_t* idx = (size_t*) malloc(dag->nEqns*sizeof(size_t));
  for (unsigned int g = 0; g < nGroups; ++g) {
    size_t n = 0;

    memset(dag->select, 0, dag->nEqns*sizeof(int));
    for (unsigned int k = start[g]; k < start[g+1]; ++k) {
      for (int j = dag->stateIndex[states[k]]; j < dag->stateIndex[states[k]+1]; ++j) {
        dag->select[dag->stateEq[j]] = 1;
      }
    }
    for (size_t i = 0; i < dag->nEqns; ++i) {
      for (int j = dag->depIndex[i]; !dag->select[i] && j < dag->depIndex[i+1]; ++j) {
        dag->select[i] = dag->select[dag->eqDep[j]];
      }
      if (dag->select[i]) {
        idx[n++] = i;
        selected += callCost + 1.5*dag->cost[i];
      }
    }
    selected += extraCost;
    if (selected > 0.8*nGroups*all) {
      freeStateSelections(selections, nGroups);
      free(idx);
      return NULL;
    }
    selections[g].dag = dag;
    selections[g].n = n;
    selections[g].idx = (size_t*) malloc(n*sizeof(size_t));
    memcpy(selections[g].idx, idx, n*sizeof(size_t));
  }
  free(idx);

  return selections;
}

void freeStateSelections(EVAL_SELECTION* selections, unsigned int nGroups)
{
  if (selections) {
    for (unsigned int g = 0; g < nGroups; ++g) free(selections[g].idx);
    free(selections);
  }
}
