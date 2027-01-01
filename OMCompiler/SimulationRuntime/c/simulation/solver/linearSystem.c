/*
 * This file belongs to the OpenModelica Run-Time System
 *
 * Copyright (c) 1998-2027, Open Source Modelica Consortium (OSMC), c/o Linköpings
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

/*! \file linearSystem.c
 */

#include <math.h>
#include <string.h>

#include "model_help.h"
#include "../../util/omc_error.h"
#include "../jacobian_util.h"
#include "../arrayIndex.h"
#include "../../util/rtclock.h"
#include "nonlinearSystem.h"
#include "linearSystem.h"
#include "linearSolverLapack.h"
#if !defined(OMC_FMI_RUNTIME)
#include "omc_config.h"
#endif
#include "linearSolverKlu.h"
#include "linearSolverLis.h"
#include "linearSolverTotalPivot.h"
#include "../options.h"
#include "../simulation_info_json.h"

static void setAElement(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData);
static void setAElementLis(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData);
static void setAElementKlu(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData);
static void setBElement(int row, double value, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData);
static void setBElementLis(int row, double value, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData);

int check_linear_solution(DATA *data, int printFailingSystems, int sysNumber);

/*! \fn int initializeLinearSystems(DATA *data)
 *
 *  This function allocates memory for all linear systems.
 *
 *  \param [ref] [data]
 */
int initializeLinearSystems(DATA *data, threadData_t *threadData)
{
  int i, nnz;
  int size;
  LINEAR_SYSTEM_DATA *linsys = data->simulationInfo->linearSystemData;

  infoStreamPrint(OMC_LOG_LS, 1, "initialize linear system solvers");
  infoStreamPrint(OMC_LOG_LS, 0, "%ld linear systems", data->modelData->nLinearSystems);

  if (LSS_DEFAULT == data->simulationInfo->lssMethod) {
#ifdef WITH_SUITESPARSE
    data->simulationInfo->lssMethod = LSS_KLU;
#else
    data->simulationInfo->lssMethod = LSS_LIS;
#endif
  }

  for(i=0; i<data->modelData->nLinearSystems; ++i)
  {
    if (linsys[i].updateSize) {
      linsys[i].size = linsys[i].updateSize(data, threadData);
    }
    size = linsys[i].size;
    nnz = linsys[i].nnz;
    linsys[i].totalTime = 0;
    linsys[i].failed = 0;

    /* allocate system data */
    linsys[i].b = (double*) malloc(size*sizeof(double));
    linsys[i].x = linsys[i].updateSize ? (double*) malloc(size*sizeof(double)) : NULL;

    /* check if analytical jacobian is created */
    if (1 == linsys[i].method)
    {
      JACOBIAN* jacobian = &(data->simulationInfo->analyticJacobians[linsys[i].jacobianIndex]);
      if(linsys[i].initialAnalyticalJacobian(data, threadData, jacobian))
      {
        linsys[i].jacobianIndex = -1;
        raiseStreamPrint(threadData, "Failed to initialize the jacobian for torn linear system %d.", (int)linsys[i].equationIndex);
        return -1;
      }
      /* evalJacobian() fills sizeRows*sizeCols entries, the solvers hand it a
       * size x (size+1) buffer. A wider Jacobian would run over it. */
      if(jacobian->sizeRows != size || jacobian->sizeCols != size)
      {
        linsys[i].jacobianIndex = -1;
        raiseStreamPrint(threadData, "Jacobian of torn linear system %d is %ux%u, but the system has size %d.", (int)linsys[i].equationIndex, jacobian->sizeRows, jacobian->sizeCols, size);
        return -1;
      }
      nnz = jacobian->sparsePattern->nnz;
      linsys[i].nnz = nnz;

      linsys[i].jacobian = jacobian;
    }

    /* -ls reaches klu too, so naming a solver can override the format. */
    if (omc_flag[FLAG_LSS]) {
      linsys[i].useSparseSolver = 1;
    } else if (omc_flag[FLAG_LS]) {
      linsys[i].useSparseSolver = 0;
    } else if (linsys[i].updateSize || omc_flag[FLAG_LSS_MAX_DENSITY] || omc_flag[FLAG_LSS_MIN_SIZE]) {
      /* a system sized at runtime has its pattern only now */
      double density = nnz / ((double) size * (double) size);
      linsys[i].useSparseSolver = density < linearSparseSolverMaxDensity || size > linearSparseSolverMinSize;
      if (linsys[i].useSparseSolver && (omc_flag[FLAG_LSS_MAX_DENSITY] || omc_flag[FLAG_LSS_MIN_SIZE])) {
        infoStreamPrint(OMC_LOG_STDOUT, 0,
                        "Using sparse solver for linear system %d (%d),\n"
                        "because density of %.3f is under threshold of %.3f or size of %d exceeds threshold of %d.",
                        i, (int)linsys[i].equationIndex, density, linearSparseSolverMaxDensity, size, linearSparseSolverMinSize);
      }
    } else if (linsys[i].matrixFormat == OMC_MATRIX_SPARSE) {
      linsys[i].useSparseSolver = 1;
    }

    /* Allocate nominal, min and max */
    linsys[i].positiveNominal = (double*) malloc(size*sizeof(double));
    linsys[i].min = (double*) malloc(size*sizeof(double));
    linsys[i].max = (double*) malloc(size*sizeof(double));

    initializeStaticLSData(data, threadData, &linsys[i]);

    /* allocate solver data */
    /* the implementation of matrix A is solver-specific */
    if(linsys[i].useSparseSolver == 1)
    {
      switch(data->simulationInfo->lssMethod)
      {
    #ifdef WITH_SUITESPARSE
      case LSS_KLU:
        linsys[i].setAElement = setAElementKlu;
        linsys[i].setBElement = setBElement;
        allocateKluData(size, size, nnz, linsys[i].solverData);
        break;
    #else
      case LSS_KLU:
        raiseStreamPrint(threadData, "OMC is compiled without KLU.");
        return -1;
    #endif
      case LSS_LIS:
        linsys[i].setAElement = setAElementLis;
        linsys[i].setBElement = setBElementLis;
        allocateLisData(size, size, nnz, linsys[i].solverData);
        break;
      default:
        raiseStreamPrint(threadData, "unrecognized sparse linear solver (%d)", data->simulationInfo->lssMethod);
        return -1;
      }
    }
    if(linsys[i].useSparseSolver == 0) /* Not an else-statement because there might not be a sparse linear solver available */
    {
      switch(data->simulationInfo->lsMethod)
      {
      case LS_LAPACK:
        linsys[i].setAElement = setAElement;
        linsys[i].setBElement = setBElement;
        linsys[i].A = (double*) malloc(size*size*sizeof(double));
        allocateLapackData(size, linsys[i].solverData);
        break;

      case LS_LIS:
        linsys[i].setAElement = setAElementLis;
        linsys[i].setBElement = setBElementLis;
        allocateLisData(size, size, nnz, linsys[i].solverData);
        break;
    #ifdef WITH_SUITESPARSE
      case LS_KLU:
        linsys[i].setAElement = setAElementKlu;
        linsys[i].setBElement = setBElement;
        allocateKluData(size, size, nnz, linsys[i].solverData);
        break;
    #endif

      case LS_TOTALPIVOT:
        linsys[i].setAElement = setAElement;
        linsys[i].setBElement = setBElement;
        linsys[i].A = (double*) malloc(size*size*sizeof(double));
        allocateTotalPivotData(size, linsys[i].solverData);
        break;

      case LS_DEFAULT:
        linsys[i].setAElement = setAElement;
        linsys[i].setBElement = setBElement;
        linsys[i].A = (double*) malloc(size*size*sizeof(double));
        allocateLapackData(size, linsys[i].solverData);
        allocateTotalPivotData(size, linsys[i].solverData);
        break;

      default:
        raiseStreamPrint(threadData, "unrecognized dense linear solver (%d)", data->simulationInfo->lsMethod);
        return -1;
      }
    }
  }

  messageClose(OMC_LOG_LS);

  return 0;
}

/**
 * @brief Set min, max, nominal for linear systems.
 *
 * This function allocates memory for sparsity pattern and
 * initialized nominal, min, max and spsarsity pattern.
 *
 * @param data          Pointer to data.
 * @param threadData    Thread data for error handling.
 * @return int          Return 0.
 */
int updateStaticDataOfLinearSystems(DATA *data, threadData_t *threadData)
{
  int i, nnz;
  int size;
  LINEAR_SYSTEM_DATA *linsys = data->simulationInfo->linearSystemData;

  infoStreamPrint(OMC_LOG_LS_V, 1, "update static data of linear system solvers");

  for(i=0; i<data->modelData->nLinearSystems; ++i)
  {
    // check if LS is initialized
    if (linsys[i].positiveNominal == NULL || linsys[i].min == NULL || linsys[i].max==NULL)
    {
      raiseStreamPrint(threadData, "Static data of Linear system not initialized for linear system %i",i);
      return -1;
    }
    initializeStaticLSData(data, threadData, &linsys[i]);
  }

  messageClose(OMC_LOG_LS_V);

  return 0;
}

/*! \fn int printLinearSystemStatistics(DATA *data)
 *
 *  This function print memory for all linear systems.
 *
 *  \param [ref] [data]
 *         [in]  [sysNumber] index of corresponding linear System
 */
void printLinearSystemSolvingStatistics(DATA *data, int sysNumber, int logLevel)
{
  LINEAR_SYSTEM_DATA* linsys = data->simulationInfo->linearSystemData;
  infoStreamPrint(logLevel, 1, "Linear system %d with (size = %d, nonZeroElements = %d, density = %.2f %%) solver statistics:",
                               (int)linsys[sysNumber].equationIndex, (int)linsys[sysNumber].size, (int)linsys[sysNumber].nnz,
                               (((double) linsys[sysNumber].nnz) / ((double)(linsys[sysNumber].size*linsys[sysNumber].size)))*100 );
  infoStreamPrint(logLevel, 0, " number of calls                : %ld", linsys[sysNumber].numberOfCall);
  infoStreamPrint(logLevel, 0, " average time per call          : %g", linsys[sysNumber].totalTime/linsys[sysNumber].numberOfCall);
  infoStreamPrint(logLevel, 0, " time of jacobian evaluations   : %g", linsys[sysNumber].jacobianTime);
  infoStreamPrint(logLevel, 0, " total time                     : %g", linsys[sysNumber].totalTime);
  messageClose(logLevel);
}

/*! \fn freeLinearSystems
 *
 *  This function frees memory of linear systems.
 *
 *  \param [ref] [data]
 */
int freeLinearSystems(DATA *data, threadData_t *threadData)
{
  int i;
  LINEAR_SYSTEM_DATA* linsys = data->simulationInfo->linearSystemData;

  infoStreamPrint(OMC_LOG_LS_V, 1, "free linear system solvers");
  for(i=0; i<data->modelData->nLinearSystems; ++i)
  {
    /* free system and solver data */
    free(linsys[i].positiveNominal); linsys[i].positiveNominal = NULL;
    free(linsys[i].min); linsys[i].min = NULL;
    free(linsys[i].max); linsys[i].max = NULL;

    free(linsys[i].b); linsys[i].b = NULL;
    free(linsys[i].x); linsys[i].x = NULL;

    /* ToDo Implement unique function to free a JACOBIAN */
    if (1 == linsys[i].method) {
      JACOBIAN* jacobian = &(data->simulationInfo->analyticJacobians[linsys[i].jacobianIndex]);
      freeJacobian(jacobian);
      /* Note: The Jacobian of data->simulationInfo itself will be free later. */
      /* jacobian only aliases the Jacobian freed above. */
      linsys[i].jacobian = NULL;
    }

    if(linsys[i].useSparseSolver == 1)
    {
      switch(data->simulationInfo->lssMethod)
      {
      case LSS_LIS:
        freeLisData(linsys[i].solverData);
        break;

    #ifdef WITH_SUITESPARSE
      case LSS_KLU:
        freeKluData(linsys[i].solverData);
        break;
    #endif

      default:
        raiseStreamPrint(threadData, "unrecognized sparse linear solver (%d)", data->simulationInfo->lssMethod);
        return -1;
      }
    }
    else { // useSparseSolver == 0
      switch(data->simulationInfo->lsMethod) {
      case LS_LAPACK:
        free(linsys[i].A);
        freeLapackData(linsys[i].solverData);
        break;

      case LS_LIS:
        freeLisData(linsys[i].solverData);
        break;

  #ifdef WITH_SUITESPARSE
      case LS_KLU:
        freeKluData(linsys[i].solverData);
        break;
  #endif

      case LS_TOTALPIVOT:
        free(linsys[i].A);
        freeTotalPivotData(linsys[i].solverData);
        break;

      case LS_DEFAULT:
        free(linsys[i].A);
        freeLapackData(linsys[i].solverData);
        freeTotalPivotData(linsys[i].solverData);
        break;

      default:
        raiseStreamPrint(threadData, "unrecognized dense linear solver (%d)", data->simulationInfo->lsMethod);
        return -1;
      }
    }
  }

  messageClose(OMC_LOG_LS_V);

  return 0;
}

/*! \fn solve linear system
 *
 *  \param  [ref]     data
 *          [ref]     threadData
 *          [in]      sysNumber   index of corresponding linear System
 *          [in/out]  aux_x       Auxiliary vector with values for x. Contains solution on output.
 */
int solve_linear_system(DATA *data, threadData_t *threadData, int sysNumber, double* aux_x)
{
  int retVal;
  int success;
  int logLevel;
  LINEAR_SYSTEM_DATA* linsys = &(data->simulationInfo->linearSystemData[sysNumber]);

  if (!linsys->logActive) {
    deactivateLogging();
  }

  system_tick(&(linsys->totalTimeClock));

  /* enable to avoid division by zero */
  *omc_noThrowDivZero(data, threadData) = 1;

  if(linsys->useSparseSolver == 1)
  {
    switch(data->simulationInfo->lssMethod)
    {
    case LSS_LIS:
      success = solveLis(data, threadData, sysNumber, aux_x);
      break;
  #ifdef WITH_SUITESPARSE
    case LSS_KLU:
      success = solveKlu(data, threadData, sysNumber, aux_x);
      break;
  #else
    case LSS_KLU:
      raiseStreamPrint(threadData, "OMC is compiled without KLU.");
      return 0;
  #endif
    default:
      raiseStreamPrint(threadData, "unrecognized sparse linear solver (%d)", data->simulationInfo->lssMethod);
      return 0;
    }
  }

  else{
    switch(data->simulationInfo->lsMethod)
    {
    case LS_LAPACK:
      success = solveLapack(data, threadData, sysNumber, aux_x);
      break;

    case LS_LIS:
      success = solveLis(data, threadData, sysNumber, aux_x);
      break;
  #ifdef WITH_SUITESPARSE
    case LS_KLU:
      success = solveKlu(data, threadData, sysNumber, aux_x);
      break;
  #endif

    case LS_TOTALPIVOT:
      success = solveTotalPivot(data, threadData, sysNumber, aux_x);
      break;

    case LS_DEFAULT:
      success = solveLapack(data, threadData, sysNumber, aux_x);

      /* check if solution process was successful, if not use alternative tearing set if available (dynamic tearing)*/
      if (!success && linsys->strictTearingFunctionCall != NULL){
        debugString(OMC_LOG_DT, "Solving the casual tearing set failed! Now the strict tearing set is used.");
        success = linsys->strictTearingFunctionCall(data, threadData);
        if (success){
          success=2;
          linsys->failed = 0;
        }
        else {
          linsys->failed = 1;
        }
      }
      else{
      /* if there is no alternative tearing set, use fallback solver */
      if (!success){
        if (linsys->failed){
          logLevel = OMC_LOG_LS;
        } else {
          logLevel = OMC_LOG_STDOUT;
        }
        warningStreamPrintWithLimit(logLevel, 0, linsys->numberOfFailures, data->simulationInfo->maxWarnDisplays,
                                    "The default linear solver fails for system %d, the fallback solver with total pivoting is started at time %f. That might raise performance issues, for more information use -lv LOG_LS.",
                                    (int)linsys->equationIndex, data->localData[0]->timeValue);
        success = solveTotalPivot(data, threadData, sysNumber, aux_x);
        linsys->failed = 1;
      } else {
        linsys->failed = 0;
      }
      }
      break;

    default:
      raiseStreamPrint(threadData, "unrecognized dense linear solver (%d)", data->simulationInfo->lsMethod);
      return 0;
    }
  }
  linsys->solved = success;

  linsys->totalTime += system_tock(&(linsys->totalTimeClock));
  linsys->numberOfCall++;

  retVal = check_linear_solution(data, 1, sysNumber);

  if (!linsys->logActive) {
    reactivateLogging();
  }

  return retVal;
}

/*! \fn check_linear_solutions
 *
 *   This function check whether some of linear systems
 *   are failed to solve. If one is failed it returns 1 otherwise 0.
 *
 *  \param [in]  [data]
 *  \param [in]  [printFailingSystems]
 *  \param [out] [returnValue] It returns >0 if fail otherwise 0.
 *
 *  \author wbraun
 */
int check_linear_solutions(DATA *data, int printFailingSystems)
{
  long i;

  for(i=0; i<data->modelData->nLinearSystems; ++i)
  {
    if(check_linear_solution(data, printFailingSystems, i))
    {
      return 1;
    }
  }

  return 0;
}

/**
 * @brief Let check_linear_solutions ignore the systems that failed until now.
 *
 * @param data    Pointer to data
 */
void clearLinearFailures(DATA *data)
{
  for (long i = 0; i < data->modelData->nLinearSystems; ++i) {
    data->simulationInfo->linearSystemData[i].solved = 1;
  }
}

/*! \fn check_linear_solution
 *   This function check whether some of linear systems
 *   are failed to solve. If one is failed it returns 1 otherwise 0.
 *
 *  \param [in]  [data]
 *  \param [in]  [printFailingSystems]
 *  \param [in]  [sysNumber] index of corresponding linear System
 *  \param [out] [returnValue] It returns 1 if fail otherwise 0.
 *
 *  \author wbraun
 */
int check_linear_solution(DATA *data, int printFailingSystems, int sysNumber)
{
  LINEAR_SYSTEM_DATA* linsys = data->simulationInfo->linearSystemData;
  long j, i = sysNumber;

  const size_t buff_size = 2048;
  char *start_buffer;
  char *nominal_buffer;

  if(linsys[i].solved == 0)
  {
    int index = linsys[i].equationIndex, indexes[2] = {1,index};
    if (!printFailingSystems)
    {
      return 1;
    }
    warningStreamPrintWithEquationIndexes(OMC_LOG_STDOUT, omc_dummyFileInfo, 1, indexes, "Solving linear system %d fails at time %g. For more information use -lv LOG_LS.", index, data->localData[0]->timeValue);

    start_buffer = (char*) malloc(buff_size * sizeof(char));
    assertStreamReturn(NULL, start_buffer != NULL, -1, "Out of memory.");
    nominal_buffer = (char*) malloc(buff_size * sizeof(char));
    assertStreamReturn(NULL, nominal_buffer != NULL, -1, "Out of memory.");

    for(j=0; j<modelInfoGetEquation(&data->modelData->modelDataXml, (linsys[i]).equationIndex).numVar; ++j)
    {
      int done=0;
      long k;
      const MODEL_DATA *mData = data->modelData;
      for(k=0; k<mData->nVariablesRealArray && !done; ++k)
      {
        if (!strcmp(mData->realVarsData[k].info.name, modelInfoGetEquationVar(&data->modelData->modelDataXml, (linsys[i]).equationIndex, j)))
        {
        done = 1;
        real_vector_to_string(&mData->realVarsData[k].attribute.start, mData->realVarsData[k].dimension.numberOfDimensions == 0, start_buffer, buff_size);
        real_vector_to_string(&mData->realVarsData[k].attribute.positiveNominal, mData->realVarsData[k].dimension.numberOfDimensions == 0, nominal_buffer, buff_size);
        warningStreamPrint(OMC_LOG_LS, 0, "[%ld] Real %s(start=%s, nominal=%s)",
                           j+1,
                           mData->realVarsData[k].info.name,
                           start_buffer,
                           nominal_buffer);
        }
      }
      if (!done)
      {
        warningStreamPrint(OMC_LOG_LS, 0, "[%ld] Real %s(start=?, nominal=?)", j+1, modelInfoGetEquationVar(&data->modelData->modelDataXml, (linsys[i]).equationIndex, j));
      }
    }
    messageCloseWarning(OMC_LOG_STDOUT);
    free(start_buffer);
    free(nominal_buffer);

    return 1;
  }

  if(linsys[i].solved == 2)
  {
    linsys[i].solved = 1;
    return 2;
  }

  return 0;
}

/*! \fn setAElement
 *  This function sets the (col, row)-value of linsys->A.
 *
 *  \param [in]  [row]
 *  \param [in]  [col]
 *  \param [in]  [value]
 *  \param [in]  [nth] number element in matrix,
 *                     is ignored here, used only for sparse
 *  \param [ref] [data]
 *
 */
static void setAElement(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData)
{
  linearSystemData->A[row + col * linearSystemData->size] = value;
}

/*! \fn setBElement
 *  This function sets the row-th value of linsys->b[row] = value.
 *
 *  \param [in]  [row]
 *  \param [in]  [value]
 *  \param [ref] [data]
 */
static void setBElement(int row, double value, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t *threadData)
{
  linearSystemData->b[row] = value;
}

static void setAElementLis(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t *threadData)
{
  DATA_LIS* sData = (DATA_LIS*) linearSystemData->solverData[0];
  lis_matrix_set_value(LIS_INS_VALUE, row, col, value, sData->A);
}

static void setBElementLis(int row, double value, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t *threadData)
{
  DATA_LIS* sData = (DATA_LIS*) linearSystemData->solverData[0];
  lis_vector_set_value(LIS_INS_VALUE, row, value, sData->b);
}

#ifdef WITH_SUITESPARSE
static void setAElementKlu(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t *threadData)
{
  DATA_KLU* sData = (DATA_KLU*) linearSystemData->solverData[0];

  if (row > 0) {
    if (sData->Ap[row] == 0) {
      sData->Ap[row] = nth;
    }
  }

  sData->Ai[nth] = col;
  sData->Ax[nth] = value;
}

#endif
