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

/*! \file ida_solver.c
 */

#include <float.h>
#include <math.h>
#include <string.h>
#include <setjmp.h>

#include "omc_config.h"
#include "openmodelica.h"
#include "openmodelica_func.h"
#include "simulation_data.h"

#include "gc/omc_gc.h"
#include "util/context.h"
#include "util/omc_error.h"

#include "ida_solver.h"
#include "spatialDistribution.h"

#include "sundials_error.h"
#include "sundials_util.h"

#include "../arrayIndex.h"
#include "dae_mode.h"
#include "dassl.h"
#include "delay.h"
#include "discrete_changes.h"
#include "epsilon.h"
#include "events.h"
#include "external_input.h"
#include "simulation/jacobian_util.h"
#include "model_help.h"
#include "omc_math.h"
#include "simulation/options.h"
#include "simulation/results/simulation_result.h"
#include "simulation/simulation_runtime.h"
#include "solver_main.h"

/* Private function prototypes */
static int callDenseJacobian(sunrealtype tt, sunrealtype cj, N_Vector yy,
                             N_Vector yp, N_Vector rr, SUNMatrix Jac,
                             void *user_data, N_Vector tmp1, N_Vector tmp2,
                             N_Vector tmp3);

static int callSparseJacobian(sunrealtype currentTime, sunrealtype cj,
                              N_Vector yy, N_Vector yp, N_Vector rr, SUNMatrix Jac, void *user_data,
                              N_Vector tmp1, N_Vector tmp2, N_Vector tmp3);

static int residualFunctionIDA(double time, N_Vector yy, N_Vector yp, N_Vector res, void* user_data);
static int rootsFunctionIDA(double time, N_Vector yy, N_Vector yp, double *gout, void* userData);

static int getScalingFactors(DATA* data, IDA_SOLVER *idaData, SUNMatrix scaleMatrix);

static void idaScaleData(IDA_SOLVER *idaData);
static void idaReScaleData(IDA_SOLVER *idaData);
static void idaScaleVector(N_Vector vec, double* factors, unsigned int size);
static void idaReScaleVector(N_Vector vec, double* factors, unsigned int size);

int ida_event_update(DATA* data, threadData_t *threadData);


/**
 * @brief Return true if flag signals success.
 *
 * If flag is IDA_SUCCESS or IDA_TSTOP_RETURN return true.
 * Warnings (IDA_WARNING) or encountering roots (IDA_ROOT_RETURN) doesn't count as success.
 *
 * @param flag                Value of IDA/IDAS flag.
 * @return modelica_boolean   Return true if flag signals success, otherwise return false.
 */
modelica_boolean IDAflagIsSuccess(int flag) {
  switch (flag)
  {
  case IDA_SUCCESS:
  case IDA_TSTOP_RETURN:
  case IDA_ROOT_RETURN:
    return TRUE;
  default:
    return FALSE;
  }
}


/**
 * @brief Read the unknowns' nominal values into the tolerances and the scaling.
 *
 * Re-read by updateSolverNominals once initialization has computed the nominals
 * that are parameter expressions.
 *
 * @param data        Runtime data struct.
 * @param threadData  Thread data for error handling
 * @param idaData     IDA solver data with its arrays already allocated.
 * @return int        Returns 0 on success.
 */
int ida_solver_setNominals(DATA* data, threadData_t *threadData, IDA_SOLVER* idaData)
{
  int flag;
  long int i;
  double* abstol = N_VGetArrayPointer_Serial(idaData->absoluteTolerance);

  infoStreamPrint(OMC_LOG_SOLVER, 1, "The relative tolerance is %g. Following absolute tolerances are used for the states: ", data->simulationInfo->tolerance);
  for(i=0; i < data->modelData->nStates; ++i) {
    const modelica_real nominal = getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, VAR_KIND_STATE, i);
    idaData->nominal[i] = nominal;
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, "%ld. %s -> %g", i+1, data->modelData->realVarsData[data->simulationInfo->realVarsReverseIndex[i].array_idx].info.name, idaData->nominal[i]);
  }

  /* daeMode: set nominal values for algebraic variables */
  if (idaData->daeMode) {
    getAlgebraicDAEVarNominals(data, idaData->nominal + data->modelData->nStates);
  }
  /* multiply by tolerance to obtain a relative tolerace */
  for(i=0; i < idaData->N; ++i) {
    abstol[i] = idaData->nominal[i] * data->simulationInfo->tolerance;
  }
  messageClose(OMC_LOG_SOLVER);
  flag = IDASVtolerances(idaData->ida_mem, data->simulationInfo->tolerance, idaData->absoluteTolerance);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASVtolerances")) {
    return -1;
  }

  if (idaData->yScale != NULL) {
    for(i=0; i < idaData->N; ++i) {
      idaData->yScale[i] = idaData->nominal[i];
    }
    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "The scale factors for all ida states: ");
    for (i=0; i < idaData->N; ++i) {
      infoStreamPrint(OMC_LOG_SOLVER_V, 0, "%ld. scaleFactor: %g", i+1, idaData->yScale[i]);
    }
    messageClose(OMC_LOG_SOLVER_V);
  }

  return 0;
}

/**
 * @brief Initialize main IDA data.
 *
 * Allocate memory for IDA_SOLVER struct and initialize IDA solver.
 *
 * @param data        Runtime data struct.
 * @param threadData  Thread data for error handling
 * @param solverInfo  Information about main solver. Unused at the moment.
 * @param idaData     IDA solver data.
 * @return int        Returns 0 on success, aborts with throw on failure.
 */
int ida_solver_initial(DATA* data, threadData_t *threadData,
                       SOLVER_INFO* solverInfo, IDA_SOLVER* idaData)
{
  /* Variables */
  int flag;
  long int i;
  int maxOrder;

  /* Initialize constants */
  idaData->setInitialSolution = FALSE;

  /* Instantiate IDA solver object */
  /* Create the SUNDIALS context every other SUNDIALS object is created with */
  flag = SUNContext_Create(SUN_COMM_NULL, &idaData->sunctx);
  assertStreamReturn(threadData, flag == SUN_SUCCESS, -1, "SUNDIALS_ERROR: SUNContext_Create failed.");
  sundialsSilenceLogger(idaData->sunctx);

  /* Set error handler */
  flag = SUNContext_PushErrHandler(idaData->sunctx, sundialsErrorHandlerFunction, idaData);
  assertStreamReturn(threadData, flag == SUN_SUCCESS, -1, "SUNDIALS_ERROR: SUNContext_PushErrHandler failed.");

  idaData->ida_mem = IDACreate(idaData->sunctx);
  if (idaData->ida_mem == NULL) {
    raiseStreamPrint(threadData, "##IDA## Initialization of IDA solver failed!");
    return -1;
  }

  idaData->residualFunction = residualFunctionIDA;

  /* change parameter for DAE mode */
  if (compiledInDAEMode) {
    idaData->daeMode = TRUE;
    idaData->N = (long int) data->modelData->nStates + data->simulationInfo->daeModeData->nAlgebraicDAEVars;
  }
  else {
    idaData->daeMode = FALSE;
    idaData->N = (long int) data->modelData->nStates;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 1, "## IDA ## Initializing solver of size %ld %s.", idaData->N, idaData->daeMode?"in DAE mode":"");
  idaData->NNZ = -1;

  /* initialize states and der(states) */
  if (idaData->daeMode)
  {
    idaData->states = (double*) malloc(idaData->N*sizeof(double));
    idaData->statesDer = (double*) calloc(idaData->N,sizeof(double));
    idaData->eventStart.realVars = (modelica_real*) calloc(data->modelData->nVariablesReal, sizeof(modelica_real));
    idaData->eventStart.integerVars = (modelica_integer*) calloc(data->modelData->nVariablesInteger, sizeof(modelica_integer));
    idaData->eventStart.booleanVars = (modelica_boolean*) calloc(data->modelData->nVariablesBoolean, sizeof(modelica_boolean));
    idaData->eventStart.stringVars = (modelica_string*) omc_alloc_interface.malloc_uncollectable(data->modelData->nVariablesString * sizeof(modelica_string));

    memcpy(idaData->states, data->localData[0]->realVars, sizeof(double)*data->modelData->nStates);
    // and  also algebraic vars
    getAlgebraicDAEVars(data, idaData->states + data->modelData->nStates);
    memcpy(idaData->statesDer, data->localData[0]->realVars + data->modelData->nStates, sizeof(double)*data->modelData->nStates);

    idaData->y = N_VMake_Serial(idaData->N, idaData->states, idaData->sunctx);
    idaData->yp = N_VMake_Serial(idaData->N, idaData->statesDer, idaData->sunctx);
  }
  else {
    idaData->states = NULL;
    idaData->statesDer = NULL;
    idaData->y = N_VMake_Serial(idaData->N, data->localData[0]->realVars, idaData->sunctx);
    idaData->yp = N_VMake_Serial(idaData->N, data->localData[0]->realVars + data->modelData->nStates, idaData->sunctx);
  }

  flag = IDAInit(idaData->ida_mem, idaData->residualFunction,
                 data->simulationInfo->startTime, idaData->y, idaData->yp);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAInit")) {
    return -1;
  }

  /* Allocate memory for jacobians calculation */
  idaData->ysave = (double*) malloc(idaData->N*sizeof(double));
  idaData->ypsave = (double*) malloc(idaData->N*sizeof(double));
  idaData->delta_hh = (double*) malloc(idaData->N*sizeof(double));
  idaData->colorColumns = NULL;
  idaData->odeColors = NULL;
  idaData->daeEvalStage = EVAL_DYNAMIC;
  idaData->nominal = (double*) malloc(idaData->N*sizeof(double));
  idaData->newdelta = N_VNew_Serial(idaData->N, idaData->sunctx);

  /* Allocate memory for linear solver */
  idaData->y_linSol = N_VNew_Serial(idaData->N, idaData->sunctx);

  /* Set user data */
  idaData->userData = (IDA_USERDATA*) malloc(sizeof(IDA_USERDATA));
  idaData->userData->data = data;
  idaData->userData->threadData = threadData;
  flag = IDASetUserData(idaData->ida_mem, idaData);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetUserData")) {
    return -1;
  }

  idaData->jacNominalFactor = omc_flag[FLAG_JACOBIAN_NOMINAL_FACTOR]
      ? atof(omc_flagValue[FLAG_JACOBIAN_NOMINAL_FACTOR]) : 1.0;

  idaData->absoluteTolerance = N_VNew_Serial(idaData->N, idaData->sunctx);
  idaData->id = NULL;

  if (omc_flag[FLAG_IDA_SCALING]) { /* idaNoScaling */
    /* allocate memory for scaling */
    idaData->yScale   = (double*) malloc(idaData->N*sizeof(double));
    idaData->ypScale  = (double*) malloc(idaData->N*sizeof(double));
    idaData->resScale = (double*) malloc(idaData->N*sizeof(double));

    for(i=0; i < idaData->N; ++i) {
      idaData->ypScale[i] = 1.0; // TODO: 1 is not a good scaling value. Use something like nominal value / number of intervals
    }
  } else {
    idaData->yScale   = NULL;
    idaData->ypScale  = NULL;
    idaData->resScale = NULL;
  }

  ida_solver_setNominals(data, threadData, idaData);
  /* initialize */
  idaData->useScaling = TRUE;

  /* Set root functions unless flag FLAG_NO_ROOTFINDING is set */
  if (!omc_flag[FLAG_NO_ROOTFINDING]) {
    solverInfo->solverRootFinding = 1;
    flag = IDARootInit(idaData->ida_mem, data->modelData->nZeroCrossings, rootsFunctionIDA);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDARootInit")) {
      return -1;
    }
  }
  else {
    solverInfo->solverRootFinding = 0;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "IDA uses internal root finding method %s", solverInfo->solverRootFinding?"YES":"NO");

  /* Define maximum integration order of IDA */
  if (omc_flag[FLAG_MAX_ORDER]) {
    maxOrder = atoi(omc_flagValue[FLAG_MAX_ORDER]);

    flag = IDASetMaxOrd(idaData->ida_mem, maxOrder);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetMaxOrd")) {
      return -1;
    }
  } else {
    maxOrder = 5; /* Default max order for IDA */
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "Maximum integration order %d", maxOrder);

  /* if FLAG_NOEQUIDISTANT_GRID is set, choose ida step method */
  if (omc_flag[FLAG_NOEQUIDISTANT_GRID]) {
    idaData->internalSteps = 1; /* TRUE */
    solverInfo->solverNoEquidistantGrid = TRUE;
  } else {
    idaData->internalSteps = 0; /* FALSE */
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "use equidistant time grid %s", idaData->internalSteps?"NO":"YES");

  /* check if Flags FLAG_NOEQUIDISTANT_OUT_FREQ or FLAG_NOEQUIDISTANT_OUT_TIME are set */
  if (idaData->internalSteps) {
    if (omc_flag[FLAG_NOEQUIDISTANT_OUT_FREQ]) {
      idaData->stepsFreq = atoi(omc_flagValue[FLAG_NOEQUIDISTANT_OUT_FREQ]);
    } else if (omc_flag[FLAG_NOEQUIDISTANT_OUT_TIME]) {
      idaData->stepsTime = atof(omc_flagValue[FLAG_NOEQUIDISTANT_OUT_TIME]);
      flag = IDASetMaxStep(idaData->ida_mem, idaData->stepsTime);
      if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetMaxStep")) {
        return -1;
      }
      infoStreamPrint(OMC_LOG_SOLVER, 0, "maximum step size %g", idaData->stepsTime);
    } else {
      idaData->stepsFreq = 1;
      idaData->stepsTime = 0.0;
    }

    if (omc_flag[FLAG_NOEQUIDISTANT_OUT_FREQ] && omc_flag[FLAG_NOEQUIDISTANT_OUT_TIME]) {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "The flags are  \"noEquidistantOutputFrequency\" "
                                     "and \"noEquidistantOutputTime\" are in opposition "
                                     "to each other. The flag \"noEquidistantOutputFrequency\" superiors.");
     }
     infoStreamPrint(OMC_LOG_SOLVER, 0, "as the output frequency control is used: %d", idaData->stepsFreq);
     infoStreamPrint(OMC_LOG_SOLVER, 0, "as the output frequency time step control is used: %f", idaData->stepsTime);
  }

  /* if FLAG_IDA_LS is set, choose ida linear solver method */
  if (omc_flag[FLAG_IDA_LS]) {
    for (i=1; i< IDA_LS_MAX; i++) {
      if (!strcmp((const char*)omc_flagValue[FLAG_IDA_LS], IDA_LS_METHOD_NAME[i])) {
        idaData->linearSolverMethod = (enum IDA_LS)i;
        break;
      }
    }
    if (idaData->linearSolverMethod == IDA_LS_UNKNOWN) {
      if (OMC_ACTIVE_WARNING_STREAM(OMC_LOG_SOLVER)) {
        warningStreamPrint(OMC_LOG_SOLVER, 1, "unrecognized ida linear solver method %s, current options are:", (const char*)omc_flagValue[FLAG_IDA_LS]);
        for(i=1; i < IDA_LS_MAX; ++i) {
          warningStreamPrint(OMC_LOG_SOLVER, 0, "%-15s [%s]", IDA_LS_METHOD_NAME[i], IDA_LS_METHOD_DESC[i]);
        }
        messageCloseWarning(OMC_LOG_SOLVER);
      }
      raiseStreamPrint(threadData,"unrecognized ida linear solver method %s", (const char*)omc_flagValue[FLAG_IDA_LS]);
      return -1;
    }
  } else {
    idaData->linearSolverMethod = IDA_LS_KLU;
  }

  /* Choose and initialize the ODE Jacobian. The mapping from the `-jacobian` flag to
   * the forward / adjoint / bidirectional Jacobian is shared with DASSL and GBODE. */
  idaData->jacobianMethod = getRequestedJacobianMethod(threadData);
  OMC_ERROR_CHECK_RETURN(-1);
  JACOBIAN* jacobian = initSymbolicOdeJacobian(data, threadData, &idaData->jacobianMethod, FALSE);
  /* IDA always needs a column oriented pattern. */
  const SPARSE_PATTERN* cscPattern = getJacobianCscPattern(jacobian);

  // change IDA specific jacobian method
  if(idaData->jacobianMethod == SYMJAC) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "Symbolic Jacobians without coloring are currently not supported by IDA."
                                      " Colored symbolical Jacobian will be used.");
    idaData->jacobianMethod = COLOREDSYMJAC;
  }else if(idaData->jacobianMethod == NUMJAC) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "Numerical Jacobians without coloring are currently not supported by IDA."
                                      " Colored numerical Jacobian will be used.");
    idaData->jacobianMethod = COLOREDNUMJAC;
  }else if(idaData->jacobianMethod == INTERNALNUMJAC && idaData->linearSolverMethod == IDA_LS_KLU) {
    if ((!idaData->daeMode && jacobian->sparsePattern == NULL) || (idaData->daeMode && data->simulationInfo->daeModeData->sparsePattern == NULL)) {
      raiseStreamPrint(threadData, "##IDA## Internal Numerical Jacobians require a sparse pattern for the jacobian but no sparse pattern is generated.");
      return -1;
    } else {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "Internal Numerical Jacobians without coloring are currently not supported by IDA with KLU."
                                        " Colored numerical Jacobian will be used.");
      idaData->jacobianMethod = COLOREDNUMJAC;
    }
  }

  /* Set NNZ */
  if (idaData->daeMode) {
    idaData->NNZ = data->simulationInfo->daeModeData->sparsePattern->nnz;
  } else {
    idaData->NNZ = cscPattern->nnz;
  }

  switch (idaData->linearSolverMethod){
  case IDA_LS_SPGMR:
    idaData->J = NULL;
    idaData->linSol = SUNLinSol_SPGMR(idaData->y_linSol, SUN_PREC_NONE, idaData->N, idaData->sunctx);
    if (idaData->linSol == NULL) {
      raiseStreamPrint(threadData, "##IDA## In function SUNLinSol_SPGMR: Input incompatible.");
      return -1;
    }
    idaData->jacobianMethod = INTERNALNUMJAC;
    break;
  case IDA_LS_SPBCG:
    idaData->J = NULL;
    idaData->linSol = SUNLinSol_SPBCGS(idaData->y_linSol, SUN_PREC_NONE, idaData->N, idaData->sunctx);
    if (idaData->linSol == NULL) {
      raiseStreamPrint(threadData, "##IDA## In function SUNLinSol_SPBCGS: Input incompatible.");
      return -1;
    }
    idaData->jacobianMethod = INTERNALNUMJAC;
    break;
  case IDA_LS_SPTFQMR:
    idaData->J = NULL;
    idaData->linSol = SUNLinSol_SPTFQMR(idaData->y_linSol, SUN_PREC_NONE, idaData->N, idaData->sunctx);
    if (idaData->linSol == NULL) {
      raiseStreamPrint(threadData, "##IDA## In function SUNLinSol_SPTFQMR: Input incompatible.");
      return -1;
    }
    idaData->jacobianMethod = INTERNALNUMJAC;
    break;
  case IDA_LS_DENSE:
    idaData->J = SUNDenseMatrix(idaData->N, idaData->N, idaData->sunctx);
    idaData->linSol = SUNLinSol_Dense(idaData->y_linSol, idaData->J, idaData->sunctx);
    if (idaData->linSol == NULL) {
      raiseStreamPrint(threadData, "##IDA## In function SUNLinSol_Dense: Input incompatible.");
      return -1;
    }
    break;
  case IDA_LS_KLU:
    /* Set KLU after initialized sparse pattern of the jacobian for nnz */
    if (idaData->NNZ < 0) {
      raiseStreamPrint(threadData, "##IDA## idaData->NNZ not set.");
      return -1;
    }
    idaData->J = SUNSparseMatrix(idaData->N, idaData->N, idaData->NNZ + idaData->N, SUN_CSC_MAT, idaData->sunctx);
    idaData->linSol = _omc_SUNLinSol_KLU(idaData->y_linSol, idaData->J, idaData->sunctx);
    if (idaData->linSol == NULL) {
      raiseStreamPrint(threadData, "##IDA## In function SUNLinSol_KLU: Input incompatible.");
      return -1;
    }
    break;
  default:
    raiseStreamPrint(threadData,"unrecognized linear solver method %s", (const char*)omc_flagValue[FLAG_IDA_LS]);
    return -1;
  }

  flag = IDASetLinearSolver(idaData->ida_mem, idaData->linSol, idaData->J);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDALS_FLAG, "IDASetLinearSolver")) {
    return -1;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "IDA linear solver method selected %s", IDA_LS_METHOD_DESC[idaData->linearSolverMethod]);

  /* Set Jacobian function */
  idaData->scaleMatrix = NULL;    /* allocated on demand, see getScalingFactors */

  /* Use sparse jacobian evaluation */
  if (idaData->linearSolverMethod == IDA_LS_KLU) {
    /* Set Jacobian function for matrix based linear solvers */
    switch (idaData->jacobianMethod){
    case SYMJAC:
    case NUMJAC:
    case COLOREDSYMJAC:
    case COLOREDSYMJACADJ:
    case BICOLOREDSYMJAC:
    case COLOREDNUMJAC:
      flag = IDASetJacFn(idaData->ida_mem, callSparseJacobian);

      if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDALS_FLAG, "IDASetJacFn")) {
        return -1;
      }
      if (omc_flag[FLAG_IDA_SCALING]) {
        idaData->scaleMatrix = SUNSparseMatrix(idaData->N, idaData->N, idaData->NNZ + idaData->N, SUN_CSC_MAT, idaData->sunctx);
      }
      break;
    default:
      raiseStreamPrint(threadData,"For the klu solver jacobian calculation method has to be one of %s, %s, %s or %s",
                       JACOBIAN_METHOD_NAME[COLOREDSYMJAC], JACOBIAN_METHOD_NAME[COLOREDSYMJACADJ],
                       JACOBIAN_METHOD_NAME[BICOLOREDSYMJAC], JACOBIAN_METHOD_NAME[COLOREDNUMJAC]);
      return -1;
    }
  /* Use dense jacobian evaluation */
  } else {
    switch (idaData->jacobianMethod){
    case SYMJAC:
    case NUMJAC:
    case COLOREDSYMJAC:
    case COLOREDSYMJACADJ:
    case BICOLOREDSYMJAC:
    case COLOREDNUMJAC:
      flag = IDASetJacFn(idaData->ida_mem, callDenseJacobian);
      if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDALS_FLAG, "IDASetJacFn")) {
        return -1;
      }
      break;
    case INTERNALNUMJAC:
      /* TODO: Set a preconditioner if possible */
      if (omc_flag[FLAG_IDA_SCALING]) {
        raiseStreamPrint(threadData, "##IDA## -idaScaling needs a Jacobian of OpenModelica, not -jacobian=%s.", JACOBIAN_METHOD_NAME[INTERNALNUMJAC]);
        return -1;
      }
      break;
    default:
      raiseStreamPrint(threadData,"unrecognized jacobian calculation method %s", (const char*)omc_flagValue[FLAG_JACOBIAN]);
      return -1;
    }
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "Jacobian is calculated by \"%s\"", JACOBIAN_METHOD_DESC[idaData->jacobianMethod]);

  /* Set max error test fails */
  if (omc_flag[FLAG_IDA_MAXERRORTESTFAIL])
  {
    int maxErrorTestFails = atoi(omc_flagValue[FLAG_IDA_MAXERRORTESTFAIL]);
    flag = IDASetMaxErrTestFails(idaData->ida_mem, maxErrorTestFails);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetMaxErrTestFails")) {
      return -1;
    }
  }

  /* set maximum number of nonlinear solver iterations at one step */
  if (omc_flag[FLAG_IDA_MAXNONLINITERS])
  {
    int maxNonlinIters = atoi(omc_flagValue[FLAG_IDA_MAXNONLINITERS]);
    flag = IDASetMaxNonlinIters(idaData->ida_mem, maxNonlinIters);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetMaxNonlinIters")) {
      return -1;
    }
  }

  /* maximum number of nonlinear solver convergence failures at one step */
  if (omc_flag[FLAG_IDA_MAXCONVFAILS])
  {
    int maxConvFails = atoi(omc_flagValue[FLAG_IDA_MAXCONVFAILS]);
    flag = IDASetMaxConvFails(idaData->ida_mem, maxConvFails);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetMaxConvFails")) {
      return -1;
    }
  }

  /* safety factor in the nonlinear convergence test */
  if (omc_flag[FLAG_IDA_NONLINCONVCOEF])
  {
    double nonlinConvCoef = atof(omc_flagValue[FLAG_IDA_NONLINCONVCOEF]);
    flag = IDASetNonlinConvCoef(idaData->ida_mem, nonlinConvCoef);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetNonlinConvCoef")) {
      return -1;
    }
  }

  /* configure algebraic variables as such */
  if (idaData->daeMode) {
    if (omc_flag[FLAG_NO_SUPPRESS_ALG]) {
      flag = IDASetSuppressAlg(idaData->ida_mem, 1 /* TRUE */);
      if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetSuppressAlg")) {
        return -1;
      }
    }
    idaData->id = N_VNew_Serial(idaData->N, idaData->sunctx);
    for (i=0; i<idaData->N; ++i) {
      NV_Ith_S(idaData->id, i) = (i<data->modelData->nStates)? 1.0: 0.0;
    }

    flag = IDASetId(idaData->ida_mem, idaData->id);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetId")) {
      return -1;
    }
  }

  /* define maximum step size */
  if (omc_flag[FLAG_MAX_STEP_SIZE]) {
    double maxStepSize = atof(omc_flagValue[FLAG_MAX_STEP_SIZE]);

    assertStreamReturn(threadData, maxStepSize >= DASSL_STEP_EPS, -1, "Selected maximum step size %e is too small.", maxStepSize);

    if (idaData->internalSteps && omc_flag[FLAG_NOEQUIDISTANT_OUT_TIME]) {
      maxStepSize = fmin(maxStepSize, atof(omc_flagValue[FLAG_NOEQUIDISTANT_OUT_TIME]));
    }
    flag = IDASetMaxStep(idaData->ida_mem, maxStepSize);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetMaxStep")) {
      return -1;
    }
    infoStreamPrint(OMC_LOG_SOLVER, 0, "maximum step size %g", maxStepSize);
  }

  /* define initial step size */
  if (omc_flag[FLAG_INITIAL_STEP_SIZE]) {
    double initialStepSize = atof(omc_flagValue[FLAG_INITIAL_STEP_SIZE]);

    assertStreamReturn(threadData, initialStepSize >= DASSL_STEP_EPS, -1, "Selected initial step size %e is too small.", initialStepSize);

    flag = IDASetInitStep(idaData->ida_mem, initialStepSize);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetInitStep")) {
      return -1;
    }
    infoStreamPrint(OMC_LOG_SOLVER, 0, "initial step size: %g", initialStepSize);
  } else {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "initial step size is set automatically.");
  }

  /* Initialize sensitivities analysis */
  idaData->idaSmode = omc_flag[FLAG_IDAS] ? 1 : 0;
  if (idaData->idaSmode && data->modelData->nSensitivityParamVars == 0) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "No sensitivities are calculated. They need the compiler flag --calculateSensitivities and changeable Real parameters at the top level of the model.");
    idaData->idaSmode = 0;
  }

  if (idaData->idaSmode) {
    idaData->Ns = data->modelData->nSensitivityParamVars;
    idaData->yS = N_VCloneVectorArray(idaData->Ns, idaData->y);
    idaData->ySp = N_VCloneVectorArray(idaData->Ns, idaData->yp);

    for (i=0; i<idaData->Ns; ++i) {
      N_VConst_Serial(0.0, idaData->yS[i]);
      N_VConst_Serial(0.0, idaData->ySp[i]);
    }

    flag = IDASensInit(idaData->ida_mem, idaData->Ns, IDA_SIMULTANEOUS, NULL, idaData->yS, idaData->ySp);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASensInit")) {
      return -1;
    }

    flag = IDASetSensParams(idaData->ida_mem, data->simulationInfo->realParameter, NULL, data->simulationInfo->sensitivityParList);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetSensParams")) {
      return -1;
    }
    flag = IDASetSensDQMethod(idaData->ida_mem, IDA_FORWARD, 0);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetSensDQMethod")) {
      return -1;
    }

    flag = IDASensEEtolerances(idaData->ida_mem);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASensEEtolerances")) {
      return -1;
    }
/*
    flag = IDASetSensErrCon(idaData->ida_mem, TRUE);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetSensErrCon")) {
      return -1;
    }
*/
    /* allocate result workspace */
    idaData->ySResult = N_VNewVectorArray(idaData->Ns, idaData->sunctx);
    for(i = 0; i < idaData->Ns; ++i)
    {
      idaData->ySResult[i] = N_VMake_Serial(idaData->N,
                                            data->simulationInfo->sensitivityMatrix + i*idaData->N,
                                            idaData->sunctx);
    }
  }
  if (compiledInDAEMode){
    data->simulationInfo->daeModeData->solverData = idaData;
    data->callback->functionDAE = ida_event_update;
  }
  messageClose(OMC_LOG_SOLVER);

  return 0;
}

/**
 * @brief Deinitialize IDA data.
 *
 * @param idaData   Pointer to IDA solver data struct.
 */
void ida_solver_deinitial(IDA_SOLVER *idaData)
{
  if (omc_flag[FLAG_IDA_SCALING]) {
    /* free scaling data */
    free(idaData->yScale);
    free(idaData->ypScale);
    free(idaData->resScale);
    SUNMatDestroy(idaData->scaleMatrix);
  }

  /* Free dae-mode data */
  if (idaData->daeMode) {
    free(idaData->states);
    free(idaData->statesDer);
    free(idaData->eventStart.realVars);
    free(idaData->eventStart.integerVars);
    free(idaData->eventStart.booleanVars);
    omc_string_slots_release(idaData->eventStart.stringVars, idaData->userData->data->modelData->nVariablesString);
    omc_alloc_interface.free_uncollectable(idaData->eventStart.stringVars);
  }

  /* free work arrays */
  free(idaData->userData);
  free(idaData->ysave);
  free(idaData->ypsave);
  free(idaData->delta_hh);
  freeColorColumns(idaData->colorColumns);
  freeOdeColors(idaData->odeColors);

  /* Free linear solver data */
  N_VDestroy_Serial(idaData->y_linSol);
  SUNMatDestroy(idaData->J);
  SUNLinSolFree(idaData->linSol);

  /* Free sensitivity-mode data */
  if (idaData->idaSmode) {
    N_VDestroyVectorArray(idaData->yS, idaData->Ns);
    N_VDestroyVectorArray(idaData->ySp, idaData->Ns);
    N_VDestroyVectorArray(idaData->ySResult, idaData->Ns);
  }

  free(idaData->nominal);
  N_VDestroy_Serial(idaData->absoluteTolerance);
  if (idaData->id != NULL) {
    N_VDestroy_Serial(idaData->id);
  }
  N_VDestroy_Serial(idaData->newdelta);

  IDAFree(&idaData->ida_mem);

  SUNContext_Free(&idaData->sunctx);
}


/**
 * @brief Copy states, algebraic variables and state derivatives from IDA to realVars.
 *
 * @param data     Runtime data struct.
 * @param idaData  IDA solver data.
 */
static void setDAEVarsFromIDA(DATA* data, IDA_SOLVER* idaData)
{
  memcpy(data->localData[0]->realVars, idaData->states, sizeof(double)*data->modelData->nStates);
  setAlgebraicDAEVars(data, idaData->states + data->modelData->nStates);
  memcpy(data->localData[0]->realVars + data->modelData->nStates, idaData->statesDer, sizeof(double)*data->modelData->nStates);
}

/**
 * @brief EventHandle for DAE mode.
 *
 * Handles events by reinitialize main IDA solver, initializing next step and
 * evaluate DAE residual equations.
 *
 * The first evaluation of the discrete equations has the algebraic variables
 * from before the event. It only gives IDACalcIC the discrete variables to use.
 * The second evaluation starts from the same states and discrete variables, so
 * a when-clause has its effect once.
 *
 * @param data        Runtime data struct.
 * @param threadData  Thread data for error handling.
 * @return int        Return 0.
 */
int ida_event_update(DATA* data, threadData_t *threadData)
{
  IDA_SOLVER *idaData = (IDA_SOLVER*) data->simulationInfo->daeModeData->solverData;
  int flag;
  long nonLinIters;
  double init_h;
  modelica_boolean predictedChange;

  memcpy(idaData->states, data->localData[0]->realVars, sizeof(double)*data->modelData->nStates);
  getAlgebraicDAEVars(data, idaData->states + data->modelData->nStates);
  memcpy(idaData->statesDer, data->localData[0]->realVars + data->modelData->nStates, sizeof(double)*data->modelData->nStates);

  copyDiscreteVars(data, &idaData->eventStart, data->localData[0]);

  /* update inner algebraic get new values from data */
  evaluateDAEResiduals_wrapperEventUpdate(data, threadData);
  predictedChange = anyDiscreteChange(data);
  getAlgebraicDAEVars(data, idaData->states + data->modelData->nStates);

  infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## do event update at %.15g", data->localData[0]->timeValue);
  memcpy(idaData->statesDer, data->localData[0]->realVars + data->modelData->nStates, sizeof(double)*data->modelData->nStates);
  memcpy(NV_DATA_S(idaData->y), idaData->states, idaData->N);
  memcpy(NV_DATA_S(idaData->yp), idaData->statesDer, idaData->N);
  flag = IDAReInit(idaData->ida_mem,
                    data->localData[0]->timeValue,
                    idaData->y,
                    idaData->yp);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAReInit")) {
    return -1;
  }

  /* get initial step to provide a direction of the solution */
  flag = IDAGetActualInitStep(idaData->ida_mem, &init_h);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetActualInitStep");
  /* provide a feasible step-size if it's too small */
  if (init_h < DBL_EPSILON){
    init_h = DBL_EPSILON;
    flag = IDASetInitStep(idaData->ida_mem, init_h);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetInitStep")) {
      return -1;
    }
    infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## corrected step-size at %.15g", init_h);
  }

  /* increase limits of the non-linear solver */
  IDASetMaxNumStepsIC(idaData->ida_mem, 2*idaData->N*10);
  IDASetMaxNumJacsIC(idaData->ida_mem, 2*idaData->N*10);
  IDASetMaxNumItersIC(idaData->ida_mem, 2*idaData->N*10);
  /* Calc Consistent y_algebraic and y_prime with current y */
  flag = IDACalcIC(idaData->ida_mem, IDA_YA_YDP_INIT, data->localData[0]->timeValue+init_h);

  /* debug */
  IDAGetNumNonlinSolvIters(idaData->ida_mem, &nonLinIters);
  infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## IDACalcIC run status %d.\nIterations : %ld\n", flag, nonLinIters);

  /* try again without line search if first try fails */
  if (!IDAflagIsSuccess(flag)){
    infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## first event iteration failed. Start next try without line search!");
    IDASetLineSearchOffIC(idaData->ida_mem, 1 /* TRUE */);
    flag = IDACalcIC(idaData->ida_mem, IDA_YA_YDP_INIT, data->localData[0]->timeValue+data->simulationInfo->tolerance);
    IDAGetNumNonlinSolvIters(idaData->ida_mem, &nonLinIters);
    infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## IDACalcIC run status %d.\nIterations : %ld\n", flag, nonLinIters);
    checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetNumNonlinSolvIters");
  }
  /* obtain consistent values of y_algebraic and y_prime */
  IDAGetConsistentIC(idaData->ida_mem, idaData->y, idaData->yp);

  /* IDACalcIC leaves its last residual evaluation in realVars, which can be a Jacobian perturbation */
  setDAEVarsFromIDA(data, idaData);
  copyDiscreteVars(data, data->localData[0], &idaData->eventStart);
  data->simulationInfo->needToIterate = 0 /* FALSE */;

  /* update inner algebraic variables */
  evaluateDAEResiduals_wrapperEventUpdate(data, threadData);

  /* the algebraic variables belong to a change that did not occur */
  if (predictedChange && !anyDiscreteChange(data)) {
    data->simulationInfo->needToIterate = 1 /* TRUE */;
  }

  /* reset initial step size again to default */
  IDASetInitStep(idaData->ida_mem, 0.0);

  return 0;
}

/**
 * @brief Main IDA solver step.
 *
 * Call IDASolve to make solver steps.
 *
 * @param data        Runtime data struct.
 * @param threadData  Thread data for error handling.
 * @param solverInfo  Main ODE/DAE solver info.
 * @return int        Return 0 on success or IDA flag on failure.
 */
int ida_solver_step(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo)
{
  double tout = 0;
  int i = 0, flag;
  int retVal = 0, finished = 0 /* FALSE */, rootFailed = 0 /* FALSE */;
  int saveJumpState;
  long int tmp;
  static unsigned int stepsOutputCounter = 1;
  int stepsMode;    /* Has to be IDA_NORMAL (1) or IDA_ONE_STEP (2) */
  int restartAfterLSFail = 0;
  int workRetries = 0;
  double quotaTime = solverInfo->currentTime;
  double tstop, delayEvent = DBL_MAX;
  modelica_boolean skipSolver = FALSE;
  const modelica_boolean storeSolverSteps = spatialDistributionStoresSolverSteps(data, solverInfo->solverRootFinding);

  startSolverTimer();

  IDA_SOLVER *idaData = (IDA_SOLVER*) solverInfo->solverData;

  SIMULATION_DATA *sData = data->localData[0];
  SIMULATION_DATA *sDataOld = data->localData[1];
  MODEL_DATA *mData = (MODEL_DATA*) data->modelData;


  /* alloc all work arrays */
  if (!idaData->daeMode)
  {
    N_VSetArrayPointer_Serial(data->localData[0]->realVars, idaData->y);
    N_VSetArrayPointer_Serial(data->localData[1]->realVars + data->modelData->nStates, idaData->yp);
  }

  if (solverInfo->didEventStep)
  {
    idaData->setInitialSolution = 0;
  }

  /* reinit solver */
  if (!idaData->setInitialSolution)
  {
    /* initialize states and der(states) */
    if (idaData->daeMode)
    {
      memcpy(idaData->states, data->localData[0]->realVars, sizeof(double)*data->modelData->nStates);
      /* and  also algebraic vars */
      getAlgebraicDAEVars(data, idaData->states + data->modelData->nStates);
      memcpy(idaData->statesDer, data->localData[0]->realVars + data->modelData->nStates, sizeof(double)*data->modelData->nStates);
    }

    /* calculate matrix for residual scaling */
    if (omc_flag[FLAG_IDA_SCALING])
    {
      getScalingFactors(data, idaData, NULL);

      /* scale idaData->y and idaData->yp */
      infoStreamPrint(OMC_LOG_SOLVER_V, 1, "Scale y and yp");
      idaScaleData(idaData);
      messageClose(OMC_LOG_SOLVER_V);
    }

    flag = IDAReInit(idaData->ida_mem,
        solverInfo->currentTime,
        idaData->y,
        idaData->yp);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAReInit")) {
      stopSolverTimer();
      return -1;
    }

    /* calculate matrix for residual scaling */
    if (omc_flag[FLAG_IDA_SCALING])
    {
      /* scale idaData->y and idaData->yp */
      idaReScaleData(idaData);
    }

    if (idaData->idaSmode)
    {
      for(i=0; i<idaData->Ns; ++i)
      {
        int j;
        for(j=0; j<idaData->N; ++j)
        {
          NV_Ith_S(idaData->yS[i],j) = 0;
          NV_Ith_S(idaData->ySp[i],j) = 0;
        }
      }
      flag = IDASensReInit(idaData->ida_mem, IDA_SIMULTANEOUS, idaData->yS, idaData->ySp);
      if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASensReInit")) {
        stopSolverTimer();
        return -1;
      }
    }
    idaData->setInitialSolution = 1;
  }

  saveJumpState = threadData->currentErrorStage;
  threadData->currentErrorStage = ERROR_INTEGRATOR;

  /* Check that tout is not less than timeValue otherwise the solver
   * will come in trouble.
   * If that is the case we skip the current step. */
  if ((solverInfo->currentStepSize < DASSL_STEP_EPS) ||
      (solverInfo->currentStepSize < DASSL_STEP_EPS*(data->simulationInfo->stopTime - data->simulationInfo->startTime)))
  {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "Desired step too small try next one");
    infoStreamPrint(OMC_LOG_SOLVER, 0, "Interpolate linear");

    /* linear extrapolation */
    for(i = 0; i < idaData->N; i++)
    {
      NV_Ith_S(idaData->y, i) = NV_Ith_S(idaData->y, i) + NV_Ith_S(idaData->yp, i) * solverInfo->currentStepSize;
    }
    sData->timeValue = solverInfo->currentTime + solverInfo->currentStepSize;
    stopSolverTimer();
    data->callback->functionODE(data, threadData);
    solverInfo->currentTime = sData->timeValue;

    return 0;
  }


  /* Calculate steps until TOUT is reached */
  if (idaData->internalSteps)
  {
    /* If internalSteps are selected, let IDA run to stopTime or next sample event */
    if (data->simulationInfo->nextSampleEvent < data->simulationInfo->stopTime)
    {
      tout = data->simulationInfo->nextSampleEvent;
    }
    else
    {
      tout = data->simulationInfo->stopTime;
    }
    stepsMode = IDA_ONE_STEP;
    tstop = tout;
  }
  else
  {
    tout = solverInfo->currentTime + solverInfo->currentStepSize;
    stepsMode = data->modelData->nSpatialDistributions > 0 ? IDA_ONE_STEP : IDA_NORMAL;
#ifdef OMC_FMI_RUNTIME
    /* The inputs of an FMU can change at the communication point */
    tstop = tout;
#else
    /* Never step past the next time event */
    tstop = data->modelData->nSpatialDistributions > 0 ? tout : fmax(data->simulationInfo->nextSampleEvent, tout);
#endif
  }

#if !defined(OMC_NDELAY_EXPRESSIONS) || OMC_NDELAY_EXPRESSIONS>0
  /* IDA can't step over the jump of an algebraic variable at a delayed event:
   * stop right before it and go on from the event. */
  if (idaData->daeMode)
  {
    delayEvent = nextDelayEvent(data, solverInfo->currentTime);
    data->simulationInfo->delayPhase = DELAY_CONTINUOUS;
  }
  if (delayEvent < DBL_MAX)
  {
    const double rounding = delayRounding(data, delayEvent);
    const double before = delayEvent - 4*rounding;
    tstop = fmin(tstop, before);
    if (before < tout)
    {
      if (tout - delayEvent <= rounding)
      {
        delayEvent = tout;
      }
      tout = before;
      skipSolver = tout - solverInfo->currentTime <= 12*rounding;
    }
    else
    {
      delayEvent = DBL_MAX;
    }
  }
#endif

  if (tstop < DBL_MAX && !skipSolver)
  {
    flag = IDASetStopTime(idaData->ida_mem, tstop);
    checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDASetStopTime");
  }
  else
  {
    IDAClearStopTime(idaData->ida_mem);
  }


  do
  {
    infoStreamPrint(OMC_LOG_SOLVER, 1, "##IDA## new step from %.15g to %.15g", solverInfo->currentTime, tout);

    stopSolverTimer();
#ifndef OMC_FMI_RUNTIME
    /* read input vars */
    externalInputUpdate(data);
    data->callback->input_function(data, threadData);
#endif
    startSolverTimer();

    if (omc_flag[FLAG_IDA_SCALING])
    {
      /* scale idaData->y and idaData->yp */
      idaScaleData(idaData);
    }

    if (skipSolver)
    {
      solverInfo->currentTime = tout;
      flag = IDA_SUCCESS;
    }
    else
    {
      flag = IDASolve(idaData->ida_mem, tout, &solverInfo->currentTime, idaData->y, idaData->yp, stepsMode);
    }

    if (omc_flag[FLAG_IDA_SCALING])
    {
      /* rescale idaData->y and idaData->yp */
      idaReScaleData(idaData);
    }

    /* set time to current time */
    sData->timeValue = solverInfo->currentTime;
    if (data->modelData->nSpatialDistributions > 0 && idaData->daeMode) {
      memcpy(sData->realVars, idaData->states, sizeof(double)*data->modelData->nStates);
      setAlgebraicDAEVars(data, idaData->states + data->modelData->nStates);
      memcpy(sData->realVars + data->modelData->nStates, idaData->statesDer, sizeof(double)*data->modelData->nStates);
    }

    const modelica_boolean intermediateStep = flag == IDA_SUCCESS && solverInfo->currentTime < tout;
#ifdef OMC_FMI_RUNTIME
    if (storeSolverSteps && intermediateStep && idaData->daeMode)
      data->simulationInfo->daeModeData->evaluateDAEResiduals(data, threadData, EVAL_ALGEBRAIC);
#endif
    if (spatialDistributionAfterSolverCall(data, threadData, storeSolverSteps, intermediateStep) != SPATIAL_DISTRIBUTION_STEP_OK) {
      retVal = IDA_RES_FAIL;
      messageClose(OMC_LOG_SOLVER);
      break;
    }

    /* error handling */
    if (IDAflagIsSuccess(flag) && solverInfo->currentTime >= tout)
    {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## step done to time = %.15g", solverInfo->currentTime);
      finished = 1 /* TRUE */;
    }
    else if (flag == IDA_ROOT_RETURN)
    {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## root found at time = %.15g", solverInfo->currentTime);
      finished = 1 /* TRUE */;
    }
    else if (flag == IDA_SUCCESS || flag == IDA_TSTOP_RETURN)
    {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## continue integration time = %.15g", solverInfo->currentTime);
    }
    else if (flag == IDA_RTFUNC_FAIL)
    {
      /* the root function raised an error, which fails the step */
      rootFailed = 1 /* TRUE */;
      finished = 1 /* TRUE */;
    }
    else if (flag == IDA_TOO_MUCH_WORK && continueAfterWorkQuota(solverInfo->currentTime, &quotaTime, &workRetries))
    {
      warningStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## has done too much work with small steps at time = %.15g. Continuing to solve anyway.", solverInfo->currentTime);
    }
    else if (flag == IDA_LSETUP_FAIL && !restartAfterLSFail)
    {
      flag = IDAReInit(idaData->ida_mem,
          solverInfo->currentTime,
          idaData->y,
          idaData->yp);
      restartAfterLSFail = 1;
      warningStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## linear solver failed try once again = %.15g", solverInfo->currentTime);
    }
    else
    {
      infoStreamPrint(OMC_LOG_STDOUT, 0, "##IDA## %d error occurred at time = %.15g", flag, solverInfo->currentTime);
      finished = 1 /* TRUE */;
      retVal = flag;
    }

    IDAGetNumSteps(idaData->ida_mem, &tmp);
    if (!retVal && solverTooSlow(data, solverInfo, tmp))
    {
      finished = 1 /* TRUE */;
      retVal = IDA_TOO_MUCH_WORK;
    }

    /* closing new step message */
    messageClose(OMC_LOG_SOLVER);

    /* emit step, if step mode is selected */
    if (idaData->internalSteps)
    {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## noEquadistant stepsOutputCounter %d by freq %d at time = %.15g", stepsOutputCounter, idaData->stepsFreq, solverInfo->currentTime);
      if (omc_flag[FLAG_NOEQUIDISTANT_OUT_FREQ]){
        /* output every n-th time step */
        if (stepsOutputCounter >= idaData->stepsFreq){
          stepsOutputCounter = 1; /* next line set it to one */
          infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## noEquadistant output %d by freq at time = %.15g", stepsOutputCounter, solverInfo->currentTime);
          break;
        }
        stepsOutputCounter++;
      } else if (omc_flag[FLAG_NOEQUIDISTANT_OUT_TIME]){
        /* output when time>=k*timeValue */
        if (solverInfo->currentTime > stepsOutputCounter * idaData->stepsTime){
          stepsOutputCounter++;
          infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## noEquadistant output %d by time freq at time = %.15g", stepsOutputCounter, solverInfo->currentTime);
          break;
        }
      } else {
        break;
      }
    }

  } while(!finished && !OMC_ERROR_RAISED());

  if (delayEvent < DBL_MAX && IDAflagIsSuccess(flag) && solverInfo->currentTime >= tout)
  {
    /* other delays need the values before the event, too */
    setDAEVarsFromIDA(data, idaData);
    data->simulationInfo->daeModeData->evaluateDAEResiduals(data, threadData, EVAL_ALGEBRAIC);
    solverInfo->currentTime = sData->timeValue = delayEvent;
    if (!OMC_ERROR_RAISED())
    {
      data->callback->function_storeDelayed(data, threadData);
    }
    data->simulationInfo->delayPhase = DELAY_BEFORE_EVENT;
  }
  if (OMC_ERROR_RAISED() && !rootFailed && data->modelData->nSpatialDistributions == 0) { OMC_ERROR_CLEAR(); }

  threadData->currentErrorStage = saveJumpState;

  /* if a state event occurs than no sample event does need to be activated  */
  if (data->simulationInfo->sampleActivated && solverInfo->currentTime < data->simulationInfo->nextSampleEvent)
  {
    data->simulationInfo->sampleActivated = 0;
  }

  /* initialize states and der(states) */
  if (idaData->daeMode)
  {
    memcpy(data->localData[0]->realVars, idaData->states, sizeof(double)*data->modelData->nStates);
    // and  also algebraic vars
    setAlgebraicDAEVars(data, idaData->states + data->modelData->nStates);
    memcpy(data->localData[0]->realVars + data->modelData->nStates, idaData->statesDer, sizeof(double)*data->modelData->nStates);
    sData->timeValue = solverInfo->currentTime;
  }

  /* sensitivity mode */
  if (idaData->idaSmode)
  {
    flag = IDAGetSens(idaData->ida_mem, &solverInfo->currentTime, idaData->ySResult);
    checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetSens");
  }

  /* save stats */
  /* steps */
  tmp = 0;
  flag = IDAGetNumSteps(idaData->ida_mem, &tmp);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetNumSteps");
  solverInfo->solverStatsTmp.nStepsTaken = tmp;

  /* functionODE evaluations */
  tmp = 0;
  flag = IDAGetNumResEvals(idaData->ida_mem, &tmp);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetNumResEvals");
  solverInfo->solverStatsTmp.nCallsODE = tmp;

  /* Jacobians evaluations */
  tmp = 0;
  flag = IDAGetNumJacEvals(idaData->ida_mem, &tmp);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetNumJacEvals");
  solverInfo->solverStatsTmp.nCallsJacobian = tmp;

  /* local error test failures */
  tmp = 0;
  flag = IDAGetNumErrTestFails(idaData->ida_mem, &tmp);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetNumErrTestFails");
  solverInfo->solverStatsTmp.nErrorTestFailures = tmp;

  /* local error test failures */
  tmp = 0;
  flag = IDAGetNumNonlinSolvConvFails(idaData->ida_mem, &tmp);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_IDA_FLAG, "IDAGetNumNonlinSolvConvFails");
  solverInfo->solverStatsTmp.nConvergenceTestFailures = tmp;

  /* get more statistics */
  if (omc_useStream[OMC_LOG_SOLVER_V])
  {
    long int tmp1,tmp2;
    double dtmp;

    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### IDAStats ###");
    /* nonlinear stats */
    tmp1 = tmp2 = 0;
    flag = IDAGetNonlinSolvStats(idaData->ida_mem, &tmp1, &tmp2);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Cumulative number of nonlinear iterations performed: %ld", tmp1);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Cumulative number of nonlinear convergence failures that have occurred: %ld", tmp2);

    /* others */
    flag = IDAGetTolScaleFactor(idaData->ida_mem, &dtmp);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Suggested scaling factor for user tolerances: %g", dtmp);

    flag = IDAGetNumLinSolvSetups(idaData->ida_mem, &tmp1);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Number of calls made to the linear solver setup function: %ld", tmp1);

    messageClose(OMC_LOG_SOLVER_V);
  }

  infoStreamPrint(OMC_LOG_SOLVER, 0, "##IDA## Finished Integrator step.");
  stopSolverTimer();

  return retVal;
}

/**
 * @brief Compute residual F(t, y, y').
 *
 * This function has to be of type IDAResFn.
 * See section 4.6.1 Residual function of SUNDIALS v5.4.0 IDA documentation.
 *
 * @param time        Value of the independent variable (time).
 * @param yy          Vector of state variables y(t).
 * @param yp          Vector of derivatives y'(t).
 * @param rr          Output residual vector F(t, y, y').
 * @param user_data   Pointer to user data of type IDA_SOLVER*, set with IDASetUserDat.
 * @return int        Return 0 on success, positive value on recoverable error and negative value otherwise.
 */
static int residualFunctionIDA(double time, N_Vector yy, N_Vector yp, N_Vector rr, void* user_data)
{
  const modelica_boolean solverTimer = stopSolverTimer();
  IDA_SOLVER* idaData = (IDA_SOLVER*) user_data;
  DATA* data = idaData->userData->data;
  threadData_t* threadData = idaData->userData->threadData;

  double timeBackup;
  long int i;
  int saveJumpState;
  int success = 0, retVal = 0;
  double *states = N_VGetArrayPointer_Serial(yy);
  double *statesDer = N_VGetArrayPointer_Serial(yp);
  double *delta  = N_VGetArrayPointer_Serial(rr);

  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### eval residualFunctionIDA ###");
  /* rescale idaData->y and idaData->yp */
  if ((omc_flag[FLAG_IDA_SCALING] && idaData->useScaling))
  {
    idaReScaleData(idaData);
  }

  if (data->simulationInfo->currentContext == CONTEXT_ALGEBRAIC)
  {
    setContext(data, time, CONTEXT_ODE);
  }
  data->localData[0]->timeValue = time;

  saveJumpState = threadData->currentErrorStage;
  threadData->currentErrorStage = ERROR_INTEGRATOR;

  /* if sensitivity mode update also bound parameters*/
  if (idaData->idaSmode)
  {
    data->callback->updateBoundParameters(data, threadData);
  }
  /* if daeMode update also all dynamic algebraic equations */
  if (idaData->daeMode)
  {
    /* set state, state derivative and dynamic algebraic
    * variables for evaluateDAEResiduals evaluation
    */
    memcpy(data->localData[0]->realVars, states, sizeof(double)*data->modelData->nStates);
    memcpy(data->localData[0]->realVars + data->modelData->nStates, statesDer, sizeof(double)*data->modelData->nStates);
    setAlgebraicDAEVars(data, states + data->modelData->nStates);
  }

  /* debug */
  if (OMC_ACTIVE_STREAM(OMC_LOG_SOLVER_V)){
    printCurrentStatesVector(OMC_LOG_SOLVER_V, data->localData[0]->realVars, data, time);
    printVector(OMC_LOG_SOLVER_V, "yprime", data->localData[0]->realVars + data->modelData->nStates, data->modelData->nStates, time);
    if (idaData->daeMode)
    {
      printVector(OMC_LOG_SOLVER_V, "yalg", states + data->modelData->nStates, data->simulationInfo->daeModeData->nAlgebraicDAEVars, time);
    }
  }

#ifndef OMC_FMI_RUNTIME
  /* read input vars */
  externalInputUpdate(data);
  data->callback->input_function(data, threadData);
#endif

  if (idaData->daeMode)
  {
    /* eval residual vars */
    data->simulationInfo->daeModeData->evaluateDAEResiduals(data, threadData, idaData->daeEvalStage);
    memcpy(delta, data->simulationInfo->daeModeData->residualVars, sizeof(double)*idaData->N);
  }
  else
  {
    /* In sensitivity mode IDAS evaluates the residual on perturbed copies of the
     * state vector (yy != idaData->y, which otherwise shares storage with realVars).
     * Copy the perturbed states into realVars so functionODE sees them; otherwise the
     * dF/dy term is lost from the sensitivity difference quotient. The base states are
     * backed up and restored afterwards so idaData->y is not corrupted for the
     * remaining sensitivity equations of the same difference-quotient sweep. */
    const int perturbedStates = (idaData->idaSmode && data->localData[0]->realVars != states);
    if (perturbedStates)
    {
      memcpy(idaData->ysave, data->localData[0]->realVars, sizeof(double)*data->modelData->nStates);
      memcpy(data->localData[0]->realVars, states, sizeof(double)*data->modelData->nStates);
    }
    /* eval function ODE */
    data->callback->functionODE(data, threadData);
    for(i=0; i < idaData->N; i++)
    {
      NV_Ith_S(rr, i) = data->localData[0]->realVars[data->modelData->nStates + i] - NV_Ith_S(yp, i);
    }
    if (perturbedStates)
      memcpy(data->localData[0]->realVars, idaData->ysave, sizeof(double)*data->modelData->nStates);
  }

  if (OMC_ACTIVE_STREAM(OMC_LOG_SOLVER_V))
  {
    for(i=0; i < idaData->N; i++)
    {
      infoStreamPrint(OMC_LOG_SOLVER_V, 0, "%ld. residual = %e", i, delta[i]);
    }
  }

  /* scale ressidual rr */
  if ((omc_flag[FLAG_IDA_SCALING] && idaData->useScaling))
  {
    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "scale residuals");
    idaScaleVector(rr, idaData->resScale, idaData->N);
    messageClose(OMC_LOG_SOLVER_V);
    idaScaleData(idaData);
  }

  printVector(OMC_LOG_DASSL_STATES, "delta", delta, idaData->N, time);
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); } else { success = 1; }

  if (!success) {
    retVal = 1;  /* Recoverable error, reduce step size and retry */
  }

  threadData->currentErrorStage = saveJumpState;

  if (data->simulationInfo->currentContext == CONTEXT_ODE){
    unsetContext(data);
  }
  messageClose(OMC_LOG_SOLVER_V);
  if (solverTimer) startSolverTimer();

  return retVal;
}

/**
 * @brief Evaluate zero crossings for IDA root finding.
 *
 * Set by IDARootInit, has be of type IDARootFn.
 * See section 4.5.6 Rootfinding initialization function of SUNDIALS v5.4.0 IDA documentation.
 *
 * @param time        Independent variable (time).
 * @param yy          Vector of state variables y.
 * @param yp          Vector of state derivatives y'.
 * @param gout        Output array: ZeroCrossings g(t, y, y').
 * @param user_data   Pointer to user data of type `IDA_SOLVER*`.
 * @return int        Return 0 on success and otherwise error.
 */
static int rootsFunctionIDA(double time, N_Vector yy, N_Vector yp, double *gout, void* user_data)
{
  const modelica_boolean solverTimer = stopSolverTimer();
  IDA_SOLVER* idaData = (IDA_SOLVER*) user_data;
  DATA* data = idaData->userData->data;
  threadData_t* threadData = idaData->userData->threadData;
  double *states = N_VGetArrayPointer_Serial(yy);
  double *statesDer = N_VGetArrayPointer_Serial(yp);

  int saveJumpState;

  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### eval rootsFunctionIDA ###");

  if (data->simulationInfo->currentContext == CONTEXT_ALGEBRAIC)
  {
    setContext(data, time, CONTEXT_EVENTS);
  }

  /* re-scale idaData->y and idaData->yp to evaluate the equations */
  if (omc_flag[FLAG_IDA_SCALING])
  {
    idaReScaleData(idaData);
  }

  saveJumpState = threadData->currentErrorStage;
  threadData->currentErrorStage = ERROR_EVENTSEARCH;

  if (idaData->daeMode)
  {
    memcpy(data->localData[0]->realVars, states, sizeof(double)*data->modelData->nStates);
    setAlgebraicDAEVars(data, states + data->modelData->nStates);
    memcpy(data->localData[0]->realVars + data->modelData->nStates, statesDer, sizeof(double)*data->modelData->nStates);
  }

  data->localData[0]->timeValue = time;

  /* Exlude zero-crossings eval from sim timer */

  /* Update inputs and evaluate zero crossings */
#ifndef OMC_FMI_RUNTIME
  externalInputUpdate(data);
  data->callback->input_function(data, threadData);
#endif
  if (idaData->daeMode){
    data->simulationInfo->daeModeData->evaluateDAEResiduals(data, threadData, EVAL_ZEROCROSS);
  }
  else
  {
    data->callback->function_ZeroCrossingsEquations(data, threadData);
  }
  data->callback->function_ZeroCrossings(data, threadData, gout);

  threadData->currentErrorStage = saveJumpState;

  /* scale data again */
  if (omc_flag[FLAG_IDA_SCALING])
  {
    idaScaleData(idaData);
  }

  if (data->simulationInfo->currentContext == CONTEXT_EVENTS){
    unsetContext(data);
  }
  messageClose(OMC_LOG_SOLVER_V);
  if (solverTimer) startSolverTimer();

  return OMC_ERROR_RAISED() ? -1 : 0;
}

/* The columns of `sp`, the pattern of the numerical Jacobian, by color. */
static const COLOR_COLUMNS* getColorColumns(IDA_SOLVER *idaData, const SPARSE_PATTERN *sp)
{
  if (!idaData->colorColumns)
  {
    idaData->colorColumns = allocColorColumns(sp);
    if (!idaData->daeMode && !idaData->idaSmode)
    {
      idaData->odeColors = allocOdeColors(idaData->userData->data, idaData->userData->threadData, sp->maxColors, idaData->colorColumns);
    }
  }
  return idaData->colorColumns;
}

/**
 * @brief Compute colored numeric Jacobian.
 *
 * Calculate Jacobian matrix using finite differences method
 * with coloring from sparsity pattern.
 *
 * @param currentTime   Independent variable (time).
 * @param cj            Scalar in the system Jacobian, proportional to the inverse of the step size.
 * @param yy            Vector of state variables y.
 * @param yp            Vector of derivatives y'.
 * @param rr            Vector of residual vector F(y,y').
 * @param Jac           Output Jacobian: J = (∂F)/(∂y).
 * @param idaData       Pointer to IDA user data.
 * @return int          Return 0 on success, positive value on recoverable error and negative value otherwise.
*/
static int jacColoredNumericalDense(double currentTime, double cj, N_Vector yy, N_Vector yp,
                                    N_Vector rr, SUNMatrix Jac, IDA_SOLVER *idaData)
{
  DATA* data = idaData->userData->data;
  void* ida_mem = idaData->ida_mem;
  const int index = data->callback->INDEX_JAC_A;

  /* prepare variables */
  double *states = N_VGetArrayPointer_Serial(yy);
  double *yprime = N_VGetArrayPointer_Serial(yp);
  double *delta  = N_VGetArrayPointer_Serial(rr);
  double *newdelta = N_VGetArrayPointer_Serial(idaData->newdelta);

  double *delta_hh = idaData->delta_hh;
  double *ysave = idaData->ysave;
  double *ypsave = idaData->ypsave;

  double delta_hhh;
  double *abstol = N_VGetArrayPointer_Serial(idaData->absoluteTolerance);
  double rtol = data->simulationInfo->tolerance;
  long int i,j,l,ii;
  unsigned int k;

  double currentStep;

  /* set values */
  IDAGetCurrentStep(ida_mem, &currentStep);

  SPARSE_PATTERN* sparsePattern;

  /* set sparse pattern */
  if (idaData->daeMode)
  {
    sparsePattern = data->simulationInfo->daeModeData->sparsePattern;
  }
  else
  {
    sparsePattern = data->simulationInfo->analyticJacobians[index].sparsePattern;
  }
  const COLOR_COLUMNS *colorColumns = getColorColumns(idaData, sparsePattern);

  setContext(data, currentTime, CONTEXT_JACOBIAN);

  const ODE_COLORS *odeColors = startOdeColors(data, idaData->odeColors, currentTime, states);
  for(i = 0; i < sparsePattern->maxColors; i++)
  {
    selectOdeColor(data, odeColors, i);
    for(k = colorColumns->start[i]; k < colorColumns->start[i+1]; k++)
    {
      ii = colorColumns->columns[k];
      delta_hhh = currentStep * yprime[ii];
      delta_hh[ii] = numericalJacobianStep(states[ii], delta_hhh, rtol*fabs(states[ii]) + abstol[ii],
                                           idaData->jacNominalFactor * idaData->nominal[ii]);
      delta_hh[ii] = (delta_hhh >= 0 ? delta_hh[ii] : -delta_hh[ii]);
      delta_hh[ii] = (states[ii] + delta_hh[ii]) - states[ii];      // Due to floating-point arithmetic rounding errors can result in: delta_hh[ii] != (states[ii] + delta_hh[ii]) - states[ii]
      ysave[ii] = states[ii];
      states[ii] += delta_hh[ii];

      if (idaData->daeMode){
        ypsave[ii] = yprime[ii];
        yprime[ii] += cj * delta_hh[ii];
      }

      delta_hh[ii] = 1. / delta_hh[ii];
    }

    idaData->daeEvalStage = EVAL_COLOR(i);
    idaData->residualFunction(currentTime, yy, yp, idaData->newdelta, (void*) idaData);   /* Points to residualFunctionIDA */
    idaData->daeEvalStage = EVAL_DYNAMIC;

    increaseJacContext(data);

    for(k = colorColumns->start[i]; k < colorColumns->start[i+1]; k++)
    {
      ii = colorColumns->columns[k];
      j = sparsePattern->leadindex[ii];
      while(j < sparsePattern->leadindex[ii+1])
      {
        l  =  sparsePattern->index[j];
        SM_ELEMENT_D(Jac, l, ii) = (newdelta[l] - delta[l]) * delta_hh[ii];
        j++;
      };
      states[ii] = ysave[ii];
      if (idaData->daeMode)
      {
        yprime[ii] = ypsave[ii];
      }
    }
  }
  endOdeColors(data, odeColors);
  unsetContext(data);

  return 0;
}

/**
 * @brief Compute colored symbolic Jacobian.
 *
 * Calculate the Jacobian matrix with the shared symbolic Jacobian evaluation, which
 * transparently handles forward (coloredSymbolical), adjoint (coloredSymbolicalAdjoint)
 * and bidirectional (bicoloredSymbolical) evaluation.
 *
 * @param currentTime   Independent variable (time).
 * @param cj            Scalar in the system Jacobian, proportional to the inverse of the step size.
 * @param yy            Vector of state variables y.
 * @param yp            Vector of derivatives y'.
 * @param rr            Vector of residual vector F(y,y').
 * @param Jac           Output Jacobian: J = (∂F)/(∂y) + cj * (∂F)/(∂y').
 * @param idaData       Pointer to IDA user data.
 * @return int          Return 0 on success, positive value on recoverable error and negative value otherwise.
 */
static int jacColoredSymbolicalDense(double currentTime, double cj, N_Vector yy,
                                     N_Vector yp, N_Vector rr, SUNMatrix Jac,
                                     IDA_SOLVER *idaData)
{
  DATA* data = idaData->userData->data;
  threadData_t* threadData = idaData->userData->threadData;
  JACOBIAN* jac = getSymbolicOdeJacobian(data);
  jac->dae_cj = cj;

  setContext(data, currentTime, CONTEXT_SYM_JACOBIAN);      /* Reuse jacobian matrix in KLU solver */
  evalJacobian(data, threadData, jac, NULL, SM_DATA_D(Jac), TRUE);

  unsetContext(data);

  return 0;
}

/**
 * @brief Compute colored Jacobian matrix of ODE/DAE system.
 *
 * Available methods:
 *   - Colored Numeric Jacobian  --> jacColoredNumericalDense
 *   - Colored Symbolic Jacobian --> jacColoredSymbolicalDense
 *
 * See Section 4.6.5 in IDA documentation of SUNDIALS v5.4.0 for more details.
 *
 * @param tt          Independent variable (time).
 * @param cj          Scalar in the system Jacobian, proportional to the inverse of the step size.
 * @param yy          Vector of state variables y.
 * @param yp          Vector of state derivatives y'.
 * @param rr          Vector of residual vector F(y,y').
 * @param Jac         Output Jacobian: J = (∂F)/(∂y) + cj * (∂F)/(∂y').
 * @param user_data   Pointer to user data of type `IDA_SOLVER*`.
 * @param tmp1        Work array that can be used by, currently unused.
 * @param tmp2        Work array that can be used by, currently unused.
 * @param tmp3        Work array that can be used by, currently unused.
 * @return int        Return 0 on success, positive value on recoverable error and negative value otherwise.
 */
static int callDenseJacobian(sunrealtype tt, sunrealtype cj, N_Vector yy,
                             N_Vector yp, N_Vector rr, SUNMatrix Jac,
                             void *user_data, N_Vector tmp1, N_Vector tmp2,
                             N_Vector tmp3) {
  IDA_SOLVER* idaData = (IDA_SOLVER*) user_data;
  threadData_t* threadData = idaData->userData->threadData;
  int retVal;

  /* profiling */
  const modelica_boolean solverTimer = stopSolverTimer();
  rt_tick(SIM_TIMER_JACOBIAN);

  if (idaData->jacobianMethod == COLOREDNUMJAC || idaData->jacobianMethod == NUMJAC)
  {
    retVal = jacColoredNumericalDense(tt, cj, yy, yp, rr, Jac, idaData);
  }
  else
  {
    retVal = jacColoredSymbolicalDense(tt, cj, yy, yp, rr, Jac, idaData);
  }

  /* debug */
  if (OMC_ACTIVE_STREAM(OMC_LOG_JAC)){
    _omc_matrix* dumpJac = _omc_createMatrix(idaData->N, idaData->N, SM_DATA_D(Jac));
    _omc_printMatrix(dumpJac, "IDA-Solver: Matrix A", OMC_LOG_JAC);
    _omc_destroyMatrix(dumpJac);
  }

  /* add cj to diagonal elements and store in Jac */
  if (!idaData->daeMode)
  {
    for(int i = 0; i < SM_COLUMNS_D(Jac); i++)
    {
      SM_ELEMENT_D(Jac, i, i) -= (double) cj;
    }
  }

  /* profiling */
  rt_accumulate(SIM_TIMER_JACOBIAN);
  if (solverTimer) startSolverTimer();

  return retVal;
}

/*
 *  function calculates a jacobian matrix by
 *  numerical method finite differences with coloring
 *  into a sparse SlsMat matrix
 */
static int jacoColoredNumericalSparse(double currentTime, N_Vector yy,
                                      N_Vector yp, N_Vector rr, SUNMatrix Jac,
                                      double cj, void *userData) {
  IDA_SOLVER* idaData = (IDA_SOLVER*)userData;
  DATA* data = (DATA*)(((IDA_USERDATA*)idaData->userData)->data);
  void* ida_mem = idaData->ida_mem;
  const int index = data->callback->INDEX_JAC_A;

  /* prepare variables */
  double *states = N_VGetArrayPointer_Serial(yy);
  double *yprime = N_VGetArrayPointer_Serial(yp);
  double *delta  = N_VGetArrayPointer_Serial(rr);
  double *newdelta = N_VGetArrayPointer_Serial(idaData->newdelta);

  SPARSE_PATTERN* sparsePattern;

  double *ysave = idaData->ysave;
  double *ypsave = idaData->ypsave;

  double *delta_hh = idaData->delta_hh;
  double delta_hhh;
  double *abstol = N_VGetArrayPointer_Serial(idaData->absoluteTolerance);
  double rtol = data->simulationInfo->tolerance;

  long int i,j,ii;
  unsigned int k;
  int nth = 0;
  int disBackup = idaData->useScaling;

  double currentStep;

  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### eval jacobianSparseNumIDA ###");
  /* set values */
  IDAGetCurrentStep(ida_mem, &currentStep);

  /* set sparse pattern */
  if (idaData->daeMode)
  {
    sparsePattern = data->simulationInfo->daeModeData->sparsePattern;
  }
  else
  {
    sparsePattern = data->simulationInfo->analyticJacobians[index].sparsePattern;
  }
  const COLOR_COLUMNS *colorColumns = getColorColumns(idaData, sparsePattern);
  const modelica_boolean scaled = omc_flag[FLAG_IDA_SCALING] && idaData->useScaling;

  /* Reset Jacobian matrix */
  SUNMatZero(Jac);

  setContext(data, currentTime, CONTEXT_JACOBIAN);

  /* rescale idaData->y and idaData->yp
   * the evaluation of the  residual function
   * needs to be performed on unscaled values
   */
  if (omc_flag[FLAG_IDA_SCALING] && idaData->useScaling)
  {
    idaReScaleVector(rr, idaData->resScale, idaData->N);
    idaReScaleData(idaData);
  }

  const ODE_COLORS *odeColors = startOdeColors(data, idaData->odeColors, currentTime, states);
  for(i = 0; i < sparsePattern->maxColors; i++)
  {
    selectOdeColor(data, odeColors, i);
    for(k = colorColumns->start[i]; k < colorColumns->start[i+1]; k++)
    {
      ii = colorColumns->columns[k];
      delta_hhh = currentStep * yprime[ii];
      delta_hh[ii] = numericalJacobianStep(states[ii], delta_hhh, rtol*fabs(states[ii]) + abstol[ii],
                                           idaData->jacNominalFactor * idaData->nominal[ii]);
      delta_hh[ii] = (delta_hhh >= 0 ? delta_hh[ii] : -delta_hh[ii]);
      delta_hh[ii] = (states[ii] + delta_hh[ii]) - states[ii];     // Due to floating-point arithmetic rounding errors can result in: delta_hh[ii] != (states[ii] + delta_hh[ii]) - states[ii]
      ysave[ii] = states[ii];
      states[ii] += delta_hh[ii];

      if (idaData->daeMode){
        ypsave[ii] = yprime[ii];
        yprime[ii] += cj * delta_hh[ii];
      }

      delta_hh[ii] = 1. / delta_hh[ii];
    }
    idaData->useScaling = FALSE;
    idaData->daeEvalStage = EVAL_COLOR(i);
    idaData->residualFunction(currentTime, yy, yp, idaData->newdelta, userData);  /* Points to residualFunctionIDA */
    idaData->daeEvalStage = EVAL_DYNAMIC;
    idaData->useScaling = disBackup;

    increaseJacContext(data);

    for(k = colorColumns->start[i]; k < colorColumns->start[i+1]; k++)
    {
      ii = colorColumns->columns[k];
      nth = sparsePattern->leadindex[ii];
      while(nth < sparsePattern->leadindex[ii+1])
      {
        j  =  sparsePattern->index[nth];
        /* use row scaling for jacobian elements */
        if (!scaled){
          setJacElementSundialsSparse(j, ii, nth, (newdelta[j] - delta[j]) * delta_hh[ii], Jac, SM_CONTENT_S(Jac)->M);
        } else {
          setJacElementSundialsSparse(j, ii, nth, ((newdelta[j] - delta[j]) * delta_hh[ii]) / idaData->resScale[j] * idaData->yScale[ii], Jac, SM_CONTENT_S(Jac)->M);
        }
        nth++;
      };
      states[ii] = ysave[ii];
      if (idaData->daeMode)
      {
        yprime[ii] = ypsave[ii];
      }
    }
  }
  endOdeColors(data, odeColors);
  setSundialsSparseColPtrs(sparsePattern, Jac);

  /* scale idaData->y and idaData->yp again */
  if ((omc_flag[FLAG_IDA_SCALING] && idaData->useScaling))
  {
    idaScaleVector(rr, idaData->resScale, idaData->N);
    idaScaleData(idaData);
  }

  unsetContext(data);
  messageClose(OMC_LOG_SOLVER_V);

  return 0;
}

/*
 * This function calculates the jacobian matrix symbolically while exploiting coloring.
 * ToDo: backend: generate seeds for der(x)
         here: always set der(x) seeds to cj when setting seed for x
 */
int jacColoredSymbolicalSparse(double currentTime, N_Vector yy, N_Vector yp,
                               N_Vector rr, SUNMatrix Jac, double cj,
                               void *userData)
{
  IDA_SOLVER* idaData = (IDA_SOLVER*)userData;
  DATA* data = (DATA*)(((IDA_USERDATA*)idaData->userData)->data);
  threadData_t* threadData = (threadData_t*)(((IDA_USERDATA*)idaData->userData)->threadData);
  JACOBIAN* jac = getSymbolicOdeJacobian(data);
  jac->dae_cj = cj;

  /* Reset Jacobian matrix */
  SUNMatZero(Jac);

  setContext(data, currentTime, CONTEXT_SYM_JACOBIAN);      /* Reuse jacobian matrix in KLU solver */

  setSundialsSparsePattern(jac, Jac);
  evalJacobian(data, threadData, jac, NULL, SM_DATA_S(Jac), FALSE);

  unsetContext(data);

  return 0;
}

/*
 * Wrapper function to call numerical or symbolical jacobian matrix
 */
static int callSparseJacobian(double currentTime, double cj,
                              N_Vector yy, N_Vector yp, N_Vector rr,
                              SUNMatrix Jac, void *user_data,
                              N_Vector tmp1, N_Vector tmp2, N_Vector tmp3)
{
  IDA_SOLVER* idaData = (IDA_SOLVER*)user_data;
  DATA* data = (DATA*)(((IDA_USERDATA*)idaData->userData)->data);
  threadData_t* threadData = (threadData_t*)(((IDA_USERDATA*)((IDA_SOLVER*)user_data)->userData)->threadData);
  int i;
  SUNErrCode flag;

  /* profiling */
  const modelica_boolean solverTimer = stopSolverTimer();
  rt_tick(SIM_TIMER_JACOBIAN);

  if (idaData->jacobianMethod == COLOREDSYMJAC || idaData->jacobianMethod == SYMJAC
      || idaData->jacobianMethod == COLOREDSYMJACADJ || idaData->jacobianMethod == BICOLOREDSYMJAC)
  {
    jacColoredSymbolicalSparse(currentTime, yy, yp, rr, Jac, cj, user_data);
  }
  else if (idaData->jacobianMethod == COLOREDNUMJAC || idaData->jacobianMethod == NUMJAC)
  {
    jacoColoredNumericalSparse(currentTime, yy, yp, rr, Jac, cj, user_data);
  }

  /* debug */
  if (OMC_ACTIVE_STREAM(OMC_LOG_JAC)) {
    infoStreamPrint(OMC_LOG_JAC, 0, "##IDA## Sparse Matrix A.");
    SUNSparseMatrix_Print(Jac, stdout);
  }
  if (OMC_ACTIVE_STREAM(OMC_LOG_DEBUG)) {
    sundialsPrintSparseMatrix(Jac, "A", OMC_LOG_JAC);
  }

  /* add cj to diagonal elements and store in Jac */
  if (!idaData->daeMode) {
    flag = _omc_SUNMatScaleIAdd_Sparse(-cj, Jac);
    checkReturnFlag_SUNDIALS(flag, SUNDIALS_MATRIX_FLAG, "_omc_SUNMatScaleIAdd_Sparse");
  }

  /* profiling */
  rt_accumulate(SIM_TIMER_JACOBIAN);
  if (solverTimer) startSolverTimer();

  return 0;
}


/* TODO: Unify with nlsKinsolFScaling from kinsolSolver.c? */
static int getScalingFactors(DATA* data, IDA_SOLVER* idaData, SUNMatrix inScaleMatrix)
{
  int i;

  N_Vector tmp1 = N_VNew_Serial(idaData->N, idaData->sunctx);
  N_Vector tmp2 = N_VNew_Serial(idaData->N, idaData->sunctx);
  N_Vector tmp3 = N_VNew_Serial(idaData->N, idaData->sunctx);

  N_Vector rres = N_VNew_Serial(idaData->N, idaData->sunctx);

  SUNMatrix denseMatrix;

  if (inScaleMatrix == NULL)
  {
    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "##IDA## get new scaling matrix.");

    /* use y scale to scale jacobian, but y and yp are not scaled */
    idaData->useScaling = FALSE;

    /* eval residual function first */
    idaData->residualFunction(data->localData[0]->timeValue, idaData->y, idaData->yp, rres, (void*) idaData);   /* Points to residualFunctionIDA */

    /*  choose the jacobian sparse vs. dense */
    if (idaData->linearSolverMethod == IDA_LS_KLU)
    {
      if (idaData->scaleMatrix == NULL) {
        idaData->scaleMatrix = SUNSparseMatrix(idaData->N, idaData->N, idaData->NNZ + idaData->N, SUN_CSC_MAT, idaData->sunctx);
      }
      callSparseJacobian(data->localData[0]->timeValue, 1.0, idaData->y, idaData->yp, rres,
                         idaData->scaleMatrix, idaData, tmp1, tmp2, tmp3);
    }
    else
    {
      denseMatrix = SUNDenseMatrix(idaData->N, idaData->N, idaData->sunctx);
      callDenseJacobian(data->localData[0]->timeValue, 1.0, idaData->y,
                        idaData->yp, rres, denseMatrix, idaData, tmp1, tmp2,
                        tmp3);
      SUNMatDestroy(idaData->scaleMatrix);
      idaData->scaleMatrix = SUNSparseFromDenseMatrix(denseMatrix, DBL_MIN, SUN_CSC_MAT);
      if (idaData->scaleMatrix == NULL) {
        errorStreamPrint(
            OMC_LOG_STDOUT, 0,
            "##IDA## In function SUNSparseFromDenseMatrix: Requirements are "
            "violated, or matrix storage request cannot be satisfied.");
      }
      SUNMatDestroy(denseMatrix);
    }
    /* enable scaled jacobian again */
    idaData->useScaling = TRUE;
  }
  else
  {
    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "##IDA## use given scaling matrix.");
    idaData->scaleMatrix = inScaleMatrix;
  }

  /* set resScale factors */
  _omc_fillVector(_omc_createVector(idaData->N,idaData->resScale), MINIMAL_SCALE_FACTOR);
  for (i=0; i<SM_INDEXPTRS_S(idaData->scaleMatrix)[idaData->N]; ++i) {
    if (idaData->resScale[SM_INDEXVALS_S(idaData->scaleMatrix)[i]] < fabs(SM_DATA_S(idaData->scaleMatrix)[i])) {
        idaData->resScale[SM_INDEXVALS_S(idaData->scaleMatrix)[i]] = fabs(SM_DATA_S(idaData->scaleMatrix)[i]);
    }
  }

  printVector(OMC_LOG_SOLVER_V, "Prime scale factors", idaData->ypScale, idaData->N, 0.0);
  printVector(OMC_LOG_SOLVER_V, "Residual scale factors", idaData->resScale, idaData->N, 0.0);

  /* Free memory */
  messageClose(OMC_LOG_SOLVER_V);
  N_VDestroy_Serial(tmp1);
  N_VDestroy_Serial(tmp2);
  N_VDestroy_Serial(tmp3);
  N_VDestroy_Serial(rres);

  return 0;
}

/**
 * @brief Scale NVector by factors.
 *
 * @param vec       Vector to scale.
 * @param factors   Array with scaling factors.
 * @param size      Length of array factors and vector vec.
 */
static void idaScaleVector(N_Vector vec, double* factors, unsigned int size)
{
  int i;
  double *data = N_VGetArrayPointer_Serial(vec);
  printVector(OMC_LOG_SOLVER_V, "un-scaled", data, size, 0.0);
  for(i=0; i < size; ++i)
  {
    data[i] = data[i] / factors[i];
  }
  printVector(OMC_LOG_SOLVER_V, "scaled", data, size, 0.0);
}

/**
 * @brief Scale state and state derivate vector.
 *
 * @param idaData   Containing state vector y(t) and state derivate vector y'(t)
 *                  as well as scaling arrays yScale and ypScale.
 */
static void idaScaleData(IDA_SOLVER *idaData)
{
  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "Scale y");
  idaScaleVector(idaData->y, idaData->yScale, idaData->N);
  messageClose(OMC_LOG_SOLVER_V);
  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "Scale yp");
  idaScaleVector(idaData->yp, idaData->ypScale, idaData->N);
  messageClose(OMC_LOG_SOLVER_V);
}

/**
 * @brief Rescale NVector by factors.
 *
 * @param vec       Vector to rescale.
 * @param factors   Array with scaling factors.
 * @param size      Length of array factors and vector vec.
 */
static void idaReScaleVector(N_Vector vec, double* factors, unsigned int size)
{
  int i;
  double *data = N_VGetArrayPointer_Serial(vec);

  printVector(OMC_LOG_SOLVER_V, "scaled", data, size, 0.0);
  for(i=0; i < size; ++i)
  {
    data[i] = data[i] * factors[i];
  }
  printVector(OMC_LOG_SOLVER_V, "un-scaled", data, size, 0.0);
}

/**
 * @brief Rescale state and state derivate vector.
 * Undo scaling of function idaScaleData.
 *
 * @param idaData   Containing state vector y(t) and state derivate vector y'(t)
 *                  as well as scaling arrays yScale and ypScale.
 */
static void idaReScaleData(IDA_SOLVER *idaData)
{
  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "Re-Scale y");
  idaReScaleVector(idaData->y, idaData->yScale, idaData->N);
  messageClose(OMC_LOG_SOLVER_V);
  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "Re-Scale yp");
  idaReScaleVector(idaData->yp, idaData->ypScale, idaData->N);
  messageClose(OMC_LOG_SOLVER_V);
}
