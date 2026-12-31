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

/*! File jacobian_util.h
 */

#ifndef OMC_JACOBIAN_UTIL_H
#define OMC_JACOBIAN_UTIL_H

#include "../simulation_data.h"

#ifdef __cplusplus
extern "C" {
#endif

void initJacobian(JACOBIAN* jacobian, unsigned int sizeCols, unsigned int sizeRows, unsigned int sizeTmpVars, EVAL_DAG* dag, jacobianColumn_func_ptr evalColumn, jacobianColumn_func_ptr constantEqns, SPARSE_PATTERN* sparsePattern, modelica_boolean isAdjoint);
JACOBIAN* copyJacobian(JACOBIAN* source);
void freeJacobian(JACOBIAN* jac);
void freeJacobianCopy(JACOBIAN* jac);
void evalJacobian(DATA* data, threadData_t *threadData, JACOBIAN* jacobian, JACOBIAN* parentJacobian, modelica_real* jac, modelica_boolean isDense);
//void initBidirectionalRecovery(JACOBIAN* fwd);
void evalJacobianBidirectional(DATA* data, threadData_t *threadData, JACOBIAN* fwd, JACOBIAN* parentJacobian, modelica_real* jac, modelica_boolean isDense);

SPARSE_PATTERN* allocSparsePattern(unsigned int n_leadIndex, unsigned int nnz, unsigned int maxColors);
SPARSE_PATTERN* cscToCsr(const SPARSE_PATTERN* csc, unsigned int nRows);
SPARSE_PATTERN* transposeSparsePattern(const SPARSE_PATTERN* in, unsigned int nLeadOut);
void addSparsePair(SPARSE_PAIRS* pairs, unsigned int col, unsigned int row);
void markLoopPairs(SPARSE_PAIRS* pairs, unsigned int vbase, unsigned int nVirt, int* vloop, int loop);
void resolveLoopPairs(SPARSE_PAIRS* pairs, unsigned int nCols, unsigned int nRows, unsigned int vbase, unsigned int nVirt, const int* vloop);
SPARSE_PATTERN* sparsePatternFromPairs(SPARSE_PAIRS* pairs, unsigned int nCols);
SPARSE_PATTERN* getJacobianCscPattern(JACOBIAN* jac);
void freeSparsePattern(SPARSE_PATTERN *spp);

/* Columns in the order of their colors: color c, from 0, has columns[start[c]]
 * to columns[start[c+1]-1], in ascending order. */
typedef struct COLOR_COLUMNS
{
  unsigned int *start;
  unsigned int *columns;
} COLOR_COLUMNS;

COLOR_COLUMNS* allocColorColumns(const SPARSE_PATTERN *sp);
void freeColorColumns(COLOR_COLUMNS *cc);

/* Evaluates only the equations of functionODE that depend on the states of a
 * color, in the colored numerical Jacobian. */
typedef struct ODE_COLORS
{
  unsigned int nColors;
  EVAL_SELECTION *selections;       /* of each color */
  modelica_real *realVars;          /* variables at the point of the Jacobian */
  modelica_integer *integerVars;
  modelica_boolean *booleanVars;
} ODE_COLORS;

ODE_COLORS* allocOdeColors(DATA *data, threadData_t *threadData, unsigned int nColors, const COLOR_COLUMNS *cc);
void freeOdeColors(ODE_COLORS *oc);
ODE_COLORS* startOdeColors(DATA *data, ODE_COLORS *oc, double time, const double *states);
void selectOdeColor(DATA *data, const ODE_COLORS *oc, unsigned int color);
void endOdeColors(DATA *data, const ODE_COLORS *oc);
void debugPrintSparsePattern(const SPARSE_PATTERN* sp);
void computeColumnColoring(SPARSE_PATTERN* sp, unsigned int nRows, unsigned int nCols);
void sortSparseColumns(SPARSE_PATTERN* sp, unsigned int nCols);
SPARSE_PATTERN* omc_jacobian_sparsity(DATA* data, threadData_t *threadData, const char* name);
NONLINEAR_PATTERN* allocNonlinearPattern(unsigned int numberOfVars, unsigned int numberOfEqns,
                                         unsigned int numberOfNonlinear);
NONLINEAR_PATTERN* copyNonlinearPattern(const NONLINEAR_PATTERN *p);
JACOBIAN_METHOD getRequestedJacobianMethod(threadData_t* threadData);
JACOBIAN_METHOD checkJacobianMethod(threadData_t* threadData, JACOBIAN* jacobian, JACOBIAN_METHOD jacobianMethod);
JACOBIAN_METHOD setJacobianMethod(threadData_t* threadData, JACOBIAN* jacobian);
JACOBIAN* initSymbolicOdeJacobian(DATA* data, threadData_t* threadData, JACOBIAN_METHOD* jacobianMethod, modelica_boolean requireForwardJacobian);
JACOBIAN* getSymbolicOdeJacobian(DATA* data);
void freeSymbolicOdeJacobian(DATA* data);

void freeNonlinearPattern(NONLINEAR_PATTERN *nlp);

unsigned int* getNonlinearPatternCol(NONLINEAR_PATTERN *nlp, int var_idx);
unsigned int* getNonlinearPatternRow(NONLINEAR_PATTERN *nlp, int eqn_idx);

#ifdef __cplusplus
}
#endif

#endif
