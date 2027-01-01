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

/* Standard C headers */
#include <float.h>
#include <math.h>
#include <string.h>
#include <stdio.h>
#include <stdlib.h>

#include "cvode_solver.h"
#include "spatialDistribution.h"

/* OMC headers */
#include "../../util/context.h"
#include "../options.h"
#include "../solver/external_input.h"
#include "../arrayIndex.h"
#include "model_help.h"
#include "omc_math.h"

#include "../../util/omc_error.h"
#include "../../util/omc_numbers.h"
#include "../../gc/omc_gc.h"

#include "dassl.h"
#include "epsilon.h"
#include "events.h"
#include "../jacobian_util.h"
#include "sundials_util.h"


#define CVODE_LMM_MAX 2
const char *CVODE_LMM_NAME[CVODE_LMM_MAX + 1] = {
    "undefined",
    "CV_ADAMS", /* 1 */
    "CV_BDF"    /* 2 */
};

const char *CVODE_LMM_DESC[CVODE_LMM_MAX + 1] = {
    "undefined",
    "Adams-Moulton linear multistep method. Use together with CV_ITER_FIXED_POINT for nonstiff problems.",
    "BDF linear multistep method. Use together with CV_ITER_NEWTON for stiff problems. Default option."};

#define CVODE_ITER_MAX 2
const char *CVODE_ITER_NAME[CVODE_ITER_MAX + 1] = {
    "undefined",
    "CV_ITER_FIXED_POINT", /* 1 */
    "CV_ITER_NEWTON"       /* 2 */
};

const char *CVODE_ITER_DESC[CVODE_ITER_MAX + 1] = {
    "undefined",
    "Nonlinear system solution through fixed-point iterations",
    "Nonlinear system solution through Newton iterations"
};

/* Internal function prototypes */
int cvodeRightHandSideODEFunction(sunrealtype time, N_Vector y, N_Vector ydot, void *userData);
void cvodeGetConfig(CVODE_CONFIG *config, threadData_t *threadData);

/**
 * @brief Computes the ODE right-hand side for a given value of the independent variable t and state vector y
 *
 * @param time        is the current value of the independent variable
 * @param y           is the current value of the dependent variable vector, y(t).
 * @param ydot        is the output vector f(t, y).
 * @param userData    user data containing CVODE_SOLVER
 * @return int
 */
int cvodeRightHandSideODEFunction(sunrealtype time, N_Vector y, N_Vector ydot, void *userData)
{
  const modelica_boolean solverTimer = stopSolverTimer();
  /* Variables */
  CVODE_SOLVER *cvodeData;
  DATA *data;
  threadData_t *threadData;
  long int i;
  int success = 0, retVal = 0;
  int saveJumpState;

  /* Access userData */
  cvodeData = (CVODE_SOLVER *)userData;
  data = cvodeData->simData->data;
  threadData = cvodeData->simData->threadData;

  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### eval cvodeRightHandSideODEFunction ###");

  if (data->simulationInfo->currentContext == CONTEXT_ALGEBRAIC)
  {
    setContext(data, time, CONTEXT_ODE);
  }
  /* Set time */
  data->localData[0]->timeValue = time;

  saveJumpState = threadData->currentErrorStage;
  threadData->currentErrorStage = ERROR_INTEGRATOR;

  /*
   fix issue https://github.com/OpenModelica/OpenModelica/issues/13582
   Update y*/
  for (i = 0; i < cvodeData->N; i++)
  {
    data->localData[0]->realVars[i] = NV_Ith_S(y, i);
  }

  /* Debug print for states (input) */
  if (OMC_ACTIVE_STREAM(OMC_LOG_SOLVER_V))
  {
    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "y at time=%f", time);
    for (i = 0; i < cvodeData->N; i++)
    {
      infoStreamPrint(OMC_LOG_SOLVER_V, 0, "y[%ld] = %e", i, NV_Ith_S(y, i));
    }
    messageClose(OMC_LOG_SOLVER_V);
  }

  /* Read input vars */
#ifndef OMC_FMI_RUNTIME
  externalInputUpdate(data);
  data->callback->input_function(data, threadData);
#endif

  /* eval function ODE */
  data->callback->functionODE(data, threadData);

  /* Update ydot */
  for (i = 0; i < cvodeData->N; i++)
  {
    NV_Ith_S(ydot, i) = data->localData[0]->realVars[cvodeData->N + i];
  }

  /* Debug print for derived states (output) */
  if (OMC_ACTIVE_STREAM(OMC_LOG_SOLVER_V))
  {
    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "ydot at time=%f", time);
    for (i = 0; i < cvodeData->N; i++)
    {
      infoStreamPrint(OMC_LOG_SOLVER_V, 0, "ydot[%ld] = %e", i, NV_Ith_S(ydot, i));
    }
    messageClose(OMC_LOG_SOLVER_V);
  }

  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); } else { success = 1; }

  for (i = 0; success && i < cvodeData->N; i++)
  {
    success = isfinite(NV_Ith_S(ydot, i));
  }

  if (!success)
  {
    retVal = 1; /* Recoverable error, reduce step size and retry */
    /* At the start point fall back to the derivatives DASSL and IDA start from:
     * the model can be singular at exactly that point. */
    if (cvodeData->fStart != NULL && time == cvodeData->startTime
        && memcmp(N_VGetArrayPointer(y), cvodeData->yStart, cvodeData->N * sizeof(double)) == 0)
    {
      memcpy(N_VGetArrayPointer(ydot), cvodeData->fStart, cvodeData->N * sizeof(double));
      retVal = 0;
    }
    else
    {
      long int steps = 0, stepFails = 0;
      CVodeGetNumSteps(cvodeData->cvode_mem, &steps);
      CVodeGetNumStepSolveFails(cvodeData->cvode_mem, &stepFails);
      /* Failing again at the same time after CVODE reduced the step, without a
       * step in between: a shorter step no longer moves the point, as with
       * DASKR's minimum step size. Within one step attempt the Newton solver
       * retries at the same time with a new Jacobian, and a stop time can
       * make a later step end at the same time again; neither counts. */
      if (steps == cvodeData->rhsFailSteps && stepFails > cvodeData->rhsFailStepFails
          && fabs(time - cvodeData->rhsFailTime) <= 4.0 * DBL_EPSILON * fabs(time))
      {
        warningStreamPrint(OMC_LOG_STDOUT, 0, "A Modelica assert prevents the integrator to continue. For more information use -lv LOG_SOLVER");
        retVal = -1;
      }
      else
      {
        cvodeData->rhsFailTime = time;
        cvodeData->rhsFailSteps = steps;
        cvodeData->rhsFailStepFails = stepFails;
      }
    }
  }

  threadData->currentErrorStage = saveJumpState;

  if (data->simulationInfo->currentContext == CONTEXT_ODE)
  {
    unsetContext(data);
  }
  messageClose(OMC_LOG_SOLVER_V);
  if (solverTimer)
    startSolverTimer();

  return retVal;
}


/**
 * @brief Colored numerical Jacobian J = df/dy in the sparse matrix Jac.
 *
 * @param t           Independent variable (time).
 * @param y           Dependent variable vector, restored on return.
 * @param fy          Current value of f(t,y).
 * @param Jac         Output Jacobian.
 * @param cvodeData   CVODE solver data.
 * @return int        0 on success, 1 if a perturbed f could not be evaluated.
 */
static int jacColoredNumericalSparse(double t, N_Vector y, N_Vector fy, SUNMatrix Jac, CVODE_SOLVER *cvodeData)
{
  DATA *data = cvodeData->simData->data;
  const SPARSE_PATTERN *sp = getJacobianCscPattern(getSymbolicOdeJacobian(data));
  double *states = N_VGetArrayPointer(y);
  double *f = N_VGetArrayPointer(fy);
  double *fProbe = N_VGetArrayPointer(cvodeData->fProbe);
  double *abstol = N_VGetArrayPointer(cvodeData->absoluteTolerance);
  double *ysave = cvodeData->ysave;
  double *delta_hh = cvodeData->delta_hh;
  double rtol = data->simulationInfo->tolerance;
  double h, hf;
  long int i, ii;
  unsigned int k, nth;
  int retVal = 0;

  if (!cvodeData->colorColumns)
  {
    cvodeData->colorColumns = allocColorColumns(sp);
    cvodeData->odeColors = allocOdeColors(data, cvodeData->simData->threadData, sp->maxColors, cvodeData->colorColumns);
  }
  const COLOR_COLUMNS *columns = cvodeData->colorColumns;

  CVodeGetCurrentStep(cvodeData->cvode_mem, &h);
  setContext(data, t, CONTEXT_JACOBIAN);

  const ODE_COLORS *odeColors = startOdeColors(data, cvodeData->odeColors, t, states);

  for (i = 0; i < sp->maxColors && retVal == 0; i++)
  {
    selectOdeColor(data, odeColors, i);
    for (k = columns->start[i]; k < columns->start[i+1]; k++)
    {
      ii = columns->columns[k];
      hf = h * f[ii];
      /* abstol is nominal*rtol */
      delta_hh[ii] = numericalJacobianStep(states[ii], hf, rtol * fabs(states[ii]) + abstol[ii],
                                           cvodeData->jacNominalFactor * abstol[ii] / rtol);
      delta_hh[ii] = (hf >= 0 ? delta_hh[ii] : -delta_hh[ii]);
      delta_hh[ii] = (states[ii] + delta_hh[ii]) - states[ii];
      ysave[ii] = states[ii];
      states[ii] += delta_hh[ii];
      delta_hh[ii] = 1. / delta_hh[ii];
    }

    retVal = cvodeRightHandSideODEFunction(t, y, cvodeData->fProbe, cvodeData);
    increaseJacContext(data);

    for (k = columns->start[i]; k < columns->start[i+1]; k++)
    {
      ii = columns->columns[k];
      for (nth = sp->leadindex[ii]; retVal == 0 && nth < sp->leadindex[ii + 1]; nth++)
      {
        setJacElementSundialsSparse(sp->index[nth], ii, nth, (fProbe[sp->index[nth]] - f[sp->index[nth]]) * delta_hh[ii], Jac, cvodeData->N);
      }
      states[ii] = ysave[ii];
    }
  }
  endOdeColors(data, odeColors);
  setSundialsSparseColPtrs(sp, Jac);

  unsetContext(data);
  return retVal == 0 ? 0 : 1;
}

/**
 * @brief Colored symbolical Jacobian J = df/dy in the sparse matrix Jac.
 *
 * The model already holds the point: CVODE evaluated f(t,y) last.
 *
 * @param t           Independent variable (time).
 * @param Jac         Output Jacobian.
 * @param cvodeData   CVODE solver data.
 * @return int        0 on success, 1 if the model raised an error.
 */
static int jacColoredSymbolicalSparse(double t, SUNMatrix Jac, CVODE_SOLVER *cvodeData)
{
  DATA *data = cvodeData->simData->data;
  threadData_t *threadData = cvodeData->simData->threadData;
  JACOBIAN *jac = getSymbolicOdeJacobian(data);
  int saveJumpState, success = 0;

  SUNMatZero(Jac);
  setContext(data, t, CONTEXT_SYM_JACOBIAN);
  saveJumpState = threadData->currentErrorStage;
  threadData->currentErrorStage = ERROR_INTEGRATOR;

  setSundialsSparsePattern(jac, Jac);
  evalJacobian(data, threadData, jac, NULL, SM_DATA_S(Jac), FALSE);
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); } else { success = 1; }

  threadData->currentErrorStage = saveJumpState;
  unsetContext(data);
  return success ? 0 : 1;
}

/**
 * @brief CVLsJacFn: J = df/dy for the sparse linear solver.
 *
 * @param t           Independent variable (time).
 * @param y           Dependent variable vector.
 * @param fy          Current value of f(t,y).
 * @param Jac         Output Jacobian.
 * @param user_data   CVODE solver data.
 * @param tmp1        Unused work space.
 * @param tmp2        "
 * @param tmp3        "
 * @return int        0 on success, positive value for a recoverable error.
 */
static int callSparseJacobian(double t, N_Vector y, N_Vector fy,
                              SUNMatrix Jac, void *user_data,
                              N_Vector tmp1, N_Vector tmp2, N_Vector tmp3)
{
  CVODE_SOLVER *cvodeData = (CVODE_SOLVER *)user_data;
  JACOBIAN_METHOD method = cvodeData->config.jacobianMethod;
  int retVal;

  const modelica_boolean solverTimer = stopSolverTimer();
  rt_tick(SIM_TIMER_JACOBIAN);

  if (method == COLOREDSYMJAC || method == COLOREDSYMJACADJ || method == BICOLOREDSYMJAC)
  {
    retVal = jacColoredSymbolicalSparse(t, Jac, cvodeData);
  }
  else
  {
    retVal = jacColoredNumericalSparse(t, y, fy, Jac, cvodeData);
  }

  if (OMC_ACTIVE_STREAM(OMC_LOG_JAC))
  {
    sundialsPrintSparseMatrix(Jac, "CVODE-Solver: Matrix A", OMC_LOG_JAC);
  }

  rt_accumulate(SIM_TIMER_JACOBIAN);
  if (solverTimer)
    startSolverTimer();

  return retVal;
}

/**
 * @brief Root function for CVODE
 *
 * @param time        Current time.
 * @param y           State vector.
 * @param gout        Zero crossing array.
 * @param userData    User data.
 * @return int        Will return 0 on success.
 */
int rootsFunctionCVODE(double time, N_Vector y, double *gout, void *userData)
{
  const modelica_boolean solverTimer = stopSolverTimer();
  CVODE_SOLVER *cvodeData = (CVODE_SOLVER *)userData;
  DATA *data = (DATA *)(((CVODE_USERDATA *)cvodeData->simData)->data);
  threadData_t *threadData = (threadData_t *)(((CVODE_USERDATA *)((CVODE_SOLVER *)userData)->simData)->threadData);

  int saveJumpState;

  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### eval rootsFunctionCVODE ###");

  if (data->simulationInfo->currentContext == CONTEXT_ALGEBRAIC)
  {
    setContext(data, time, CONTEXT_EVENTS);
  }

  saveJumpState = threadData->currentErrorStage;
  threadData->currentErrorStage = ERROR_EVENTSEARCH;

  data->localData[0]->timeValue = time;
  memcpy(data->localData[0]->realVars, N_VGetArrayPointer(y), cvodeData->N * sizeof(double));

  /* Read input vars */
#ifndef OMC_FMI_RUNTIME
  externalInputUpdate(data);
  data->callback->input_function(data, threadData);
#endif
  /* eval needed equations */
  data->callback->function_ZeroCrossingsEquations(data, threadData);
  data->callback->function_ZeroCrossings(data, threadData, gout);

  threadData->currentErrorStage = saveJumpState;

  if (data->simulationInfo->currentContext == CONTEXT_EVENTS)
  {
    unsetContext(data);
  }
  messageClose(OMC_LOG_SOLVER_V);
  if (solverTimer)
    startSolverTimer();

  return OMC_ERROR_RAISED() ? -1 : 0;
}

/**
 * @brief Get settings for CVODE from user flags.
 *
 * If the user didn't provide any flags following settings will be chosen:
 *   config->lmm = CV_BDF
 *   config->iter = CV_ITER_NEWTON
 *
 * @param cvodeData       CVODE solver data struckt
 * @param threadData      Thread data for error handling
 */
void cvodeGetConfig(CVODE_CONFIG *config, threadData_t *threadData)
{
  /* Variables */
  int i;

  /* ### Options for CVodeCreate ### */

  /* Set linear multistep method */
  if (omc_flag[FLAG_CVODE_LMM])
  {
    if (strcmp((const char *)omc_flagValue[FLAG_CVODE_LMM], CVODE_LMM_NAME[CV_ADAMS]) == 0)
    {
      config->lmm = CV_ADAMS;
    }
    else if (strcmp((const char *)omc_flagValue[FLAG_CVODE_LMM], CVODE_LMM_NAME[CV_BDF]) == 0)
    {
      config->lmm = CV_BDF;
    }
    else
    {
      if (OMC_ACTIVE_WARNING_STREAM(OMC_LOG_SOLVER))
      {
        warningStreamPrint(OMC_LOG_SOLVER, 1, "Unrecognized linear multistep method %s for CVODE, current options are:", (const char *)omc_flagValue[FLAG_CVODE_LMM]);
        for (i = 1; i <= CVODE_LMM_MAX; ++i)
        {
          warningStreamPrint(OMC_LOG_SOLVER, 0, "%s [%s]", CVODE_LMM_NAME[i], CVODE_LMM_DESC[i]);
        }
        messageClose(OMC_LOG_SOLVER);
      }
      raiseStreamPrint(threadData, "Unrecognized linear multistep method %s for CVODE.", (const char *)omc_flagValue[FLAG_CVODE_LMM]);
      return;
    }
  }
  else /* No user provided flag */
  {
    config->lmm = CV_BDF;
  }

  /* Set nonlinear solver iteration type */
  if (omc_flag[FLAG_CVODE_ITER])
  {
    if (strcmp((const char *)omc_flagValue[FLAG_CVODE_ITER], CVODE_ITER_NAME[CV_ITER_FIXED_POINT]) == 0)
    {
      config->iter = CV_ITER_FIXED_POINT;
    }
    else if (strcmp((const char *)omc_flagValue[FLAG_CVODE_ITER], CVODE_ITER_NAME[CV_ITER_NEWTON]) == 0)
    {
      config->iter = CV_ITER_NEWTON;
    }
    else
    {
      if (OMC_ACTIVE_WARNING_STREAM(OMC_LOG_SOLVER))
      {
        warningStreamPrint(OMC_LOG_SOLVER, 1, "Unrecognized type of nonlinear solver iteration %s for CVODE, current options are:", (const char *)omc_flagValue[FLAG_CVODE_ITER]);
        for (i = 1; i <= CVODE_ITER_MAX; ++i)
        {
          warningStreamPrint(OMC_LOG_SOLVER, 0, "%s [%s]", CVODE_ITER_NAME[i], CVODE_ITER_DESC[i]);
        }
        messageClose(OMC_LOG_SOLVER);
      }
      raiseStreamPrint(threadData, "Unrecognized type of nonlinear solver iteration %s for CVODE.", (const char *)omc_flagValue[FLAG_CVODE_ITER]);
      return;
    }
  }
  else /* No user provided flag */
  {
    if (config->lmm == CV_ADAMS)
    {
      config->iter = CV_ITER_FIXED_POINT;
    }
    else
    {
      config->iter = CV_ITER_NEWTON;
    }
  }

  /* Check for compability of lmn and iter */
  if ((config->lmm == CV_ADAMS && config->iter != CV_ITER_FIXED_POINT) ||
      (config->lmm == CV_BDF && config->iter != CV_ITER_NEWTON))
  {
    if (OMC_ACTIVE_WARNING_STREAM(OMC_LOG_SOLVER))
    {
      warningStreamPrint(OMC_LOG_SOLVER, 1, "Combination of %s and %s not recommended.", CVODE_LMM_NAME[config->lmm], CVODE_ITER_NAME[config->iter]);
      warningStreamPrint(OMC_LOG_SOLVER, 0, "Use simflags %s and %s to set.", FLAG_NAME[FLAG_CVODE_LMM], FLAG_NAME[FLAG_CVODE_ITER]);
      warningStreamPrint(OMC_LOG_SOLVER, 0, "Use (CV_BDF, CV_ITER_NEWTON) for stiff problems (Default) or");
      warningStreamPrint(OMC_LOG_SOLVER, 0, "Use (CV_ADAMS, CV_ITER_FIXED_POINT) for nonstiff problems.");
      messageClose(OMC_LOG_SOLVER);
    }
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE linear multistep method %s", CVODE_LMM_NAME[config->lmm]);
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE maximum integration order %s", CVODE_ITER_NAME[config->iter]);

#ifdef OMC_FMI_RUNTIME
  config->internalSteps = FALSE;
#else
  config->internalSteps = omc_flag[FLAG_NOEQUIDISTANT_GRID];
#endif
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE use equidistant time grid %s", config->internalSteps ? "NO" : "YES");

  /* Set jacobian method, see cvode_solver_initial */
  config->jacobianMethod = INTERNALNUMJAC;

  /* Maximum absolute step size */
  config->maxStepSize = 0.0; /* default value a.k.a. no maximum step size */
  if (config->internalSteps && omc_flag[FLAG_NOEQUIDISTANT_OUT_TIME])
  {
    config->maxStepSize = atof(omc_flagValue[FLAG_NOEQUIDISTANT_OUT_TIME]);
  }
  if (omc_flag[FLAG_MAX_STEP_SIZE])
  {
    const double maxStepSize = atof(omc_flagValue[FLAG_MAX_STEP_SIZE]);
    assertStreamReturn(threadData, maxStepSize >= DASSL_STEP_EPS, , "Selected maximum step size %e is too small.", maxStepSize);
    config->maxStepSize = config->maxStepSize > 0.0 ? fmin(config->maxStepSize, maxStepSize) : maxStepSize;
  }

  /* Initial step size */
  if (omc_flag[FLAG_INITIAL_STEP_SIZE])
  {
    config->initStepSize = om_strtod(omc_flagValue[FLAG_INITIAL_STEP_SIZE], NULL);
    assertStreamReturn(threadData, config->initStepSize >= DASSL_STEP_EPS, , "Selected initial step size %e is too small.", config->initStepSize);
  }
  else
  {
    config->initStepSize = 0.0; /* use default */
  }

  /* Maximum integration order */
  if (omc_flag[FLAG_MAX_ORDER])
  {
    config->maxOrderLinearMultistep = atoi(omc_flagValue[FLAG_MAX_ORDER]);
  }
  else if (config->lmm == CV_ADAMS)
  {
    config->maxOrderLinearMultistep = 12 /* From ADAMS_Q_MAX */;
  }
  else if (config->lmm == CV_BDF)
  {
    config->maxOrderLinearMultistep = 5 /* From BDF_Q_MAX */;
  }
  else
  {
    raiseStreamPrint(threadData, "Unrecognized linear multistep method. Can't set maximum order.");
    return;
  }
  /* Maximum number of nonlinear convergence failures */
  /* TODO: Add a user flag */
  config->maxConvFailPerStep = 10;

  /* Use BDF stability limit detection */
  /* TODO: Add a user flag */
  if (config->lmm == CV_BDF)
  {
    config->BDFStabDetect = TRUE;
  }
  else
  {
    config->BDFStabDetect = FALSE;
  }

  if(omc_flag[FLAG_NO_ROOTFINDING])
  {
    config->solverRootFinding = FALSE;
  }
  else
  {
    config->solverRootFinding = TRUE;
  }
}

/**
 * @brief Read the states' nominal values into the absolute tolerances.
 *
 * Re-read by updateSolverNominals once initialization has computed the nominals
 * that are parameter expressions.
 *
 * @param data              Runtime data struct
 * @param threadData        Thread data for error handling
 * @param cvodeData         CVODE solver data struct with absoluteTolerance allocated.
 * @return int              Return 0 on success.
 */
int cvode_solver_setNominals(DATA *data, threadData_t *threadData, CVODE_SOLVER *cvodeData)
{
  int flag;
  long int i;
  double *abstol = N_VGetArrayPointer_Serial(cvodeData->absoluteTolerance);

  for (i = 0; i < cvodeData->N; ++i)
  {
    const modelica_real nominal = getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, VAR_KIND_STATE, i);
    abstol[i] = nominal * data->simulationInfo->tolerance;
  }
  flag = CVodeSVtolerances(cvodeData->cvode_mem, data->simulationInfo->tolerance, cvodeData->absoluteTolerance);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSVtolerances")) {
    return -1;
  }

  return 0;
}

/* CVODE increases the step size only if the error estimate is below (2/3)^(q+1)/6,
 * 0.0146 at order q = 5. With its default 0.1 the error of the Newton iteration
 * can keep the estimate above this limit, and a very small step size stays. */
#define CVODE_NEWTON_COEF 0.01
/* For equations that are not accurate enough for CVODE_NEWTON_COEF. */
#define CVODE_NEWTON_COEF_RELAXED 0.1
#define CVODE_NEWTON_RELAXED_STEPS 100

static int cvodeRelaxNewton(CVODE_SOLVER *cvodeData, modelica_boolean relax)
{
  int flag = CVodeSetNonlinConvCoef(cvodeData->cvode_mem, relax ? CVODE_NEWTON_COEF_RELAXED : CVODE_NEWTON_COEF);

  cvodeData->relaxedNewton = relax;
  CVodeGetNumSteps(cvodeData->cvode_mem, &cvodeData->relaxedNewtonStep);
  return checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetNonlinConvCoef");
}

/**
 * @brief Allocate memory, initialize and set configurations for CVODE solver
 *
 * @param data              Runtime data struct
 * @param threadData        Thread data for error handling
 * @param solverInfo        Information about main solver. Unused at the moment.
 * @param cvodeData         CVODE solver data struct.
 * @return int              Return 0 on success.
 */
int cvode_solver_initial(DATA *data, threadData_t *threadData, SOLVER_INFO *solverInfo, CVODE_SOLVER *cvodeData)
{
  /* Variables */
  int flag;
  int i;
  double *abstol_tmp;
  const SPARSE_PATTERN *cscPattern;

  /* Log cvode_initial */
  infoStreamPrint(OMC_LOG_SOLVER_V, 0, "### Start initialize of CVODE solver ###");

  /* Set simData */
  cvodeData->simData = (CVODE_USERDATA *)malloc(sizeof(CVODE_USERDATA));
  cvodeData->simData->data = data;
  cvodeData->simData->threadData = threadData;

  cvodeData->isInitialized = FALSE;
  cvodeData->rhsFailTime = NAN;
  cvodeData->rhsFailSteps = 0;
  cvodeData->rhsFailStepFails = 0;

  /* Get CVODE settings from user flags */
  cvodeGetConfig(&(cvodeData->config), threadData);
  OMC_ERROR_CHECK_RETURN(-1);

  /* Create the SUNDIALS context every other SUNDIALS object is created with */
  flag = SUNContext_Create(SUN_COMM_NULL, &cvodeData->sunctx);
  assertStreamReturn(threadData, flag == SUN_SUCCESS, -1, "SUNDIALS_ERROR: SUNContext_Create failed.");
  sundialsSilenceLogger(cvodeData->sunctx);

  /* Set error handler */
  flag = SUNContext_PushErrHandler(cvodeData->sunctx, sundialsErrorHandlerFunction, cvodeData);
  assertStreamReturn(threadData, flag == SUN_SUCCESS, -1, "SUNDIALS_ERROR: SUNContext_PushErrHandler failed.");

  /* Initialize states */
  cvodeData->N = (long int)data->modelData->nStates;
  /* CVODE uses yout as work space, so it must not be realVars. */
  cvodeData->y = N_VNew_Serial(cvodeData->N, cvodeData->sunctx);
  assertStreamReturn(threadData, NULL != cvodeData->y, -1, "SUNDIALS_ERROR: N_VNew_Serial failed - returned NULL pointer.");
  memcpy(N_VGetArrayPointer(cvodeData->y), data->localData[0]->realVars, cvodeData->N * sizeof(double));

  /* Allocate CVODE memory block */
  cvodeData->cvode_mem = CVodeCreate(cvodeData->config.lmm, cvodeData->sunctx);
  assertStreamReturn(threadData, NULL != cvodeData->cvode_mem, -1, "CVODE_ERROR: CVodeCreate failed - returned NULL pointer.");

  /* Provide problem and solution specifications, allocate internal memory and initializes CVODE */
  flag = CVodeInit(cvodeData->cvode_mem,
                   cvodeRightHandSideODEFunction,
                   data->simulationInfo->startTime,
                   cvodeData->y);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeInit")) {
    return -1;
  }

  /* Set CVODE relative and absolute error tolerances */
  abstol_tmp = (double *)calloc(cvodeData->N, sizeof(double)); /* Is freed with `free(NV_DATA_S(cvodeData->absoluteTolerance));` */
  assertStreamReturn(threadData, abstol_tmp != NULL, -1, "Out of memory.");
  cvodeData->absoluteTolerance = N_VMake_Serial(cvodeData->N, abstol_tmp, cvodeData->sunctx);
  assertStreamReturn(threadData, NULL != cvodeData->absoluteTolerance, -1, "SUNDIALS_ERROR: N_VMake_Serial failed - returned NULL pointer.");
  cvode_solver_setNominals(data, threadData, cvodeData);
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE Using relative error tolerance %e", data->simulationInfo->tolerance);

  /* Provide cvodeData as user data */
  flag = CVodeSetUserData(cvodeData->cvode_mem, cvodeData);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetUserData")) {
    return -1;
  }

  /* Set linear solver used by CVODE: KLU over the ODE Jacobian's sparsity pattern,
   * dense with CVODE's internal difference quotient without one. */
  cvodeData->y_linSol = N_VNew_Serial(cvodeData->N, cvodeData->sunctx);
  cvodeData->config.jacobianMethod = getRequestedJacobianMethod(threadData);
  OMC_ERROR_CHECK_RETURN(-1);
  cscPattern = getJacobianCscPattern(initSymbolicOdeJacobian(data, threadData, &cvodeData->config.jacobianMethod, FALSE));
  if (cvodeData->config.jacobianMethod == SYMJAC)
  {
    cvodeData->config.jacobianMethod = COLOREDSYMJAC;
  }
  else if (cvodeData->config.jacobianMethod == NUMJAC)
  {
    cvodeData->config.jacobianMethod = COLOREDNUMJAC;
  }
  if (cscPattern == NULL)
  {
    cvodeData->config.jacobianMethod = INTERNALNUMJAC;
  }

  if (cvodeData->config.jacobianMethod == INTERNALNUMJAC)
  {
    cvodeData->J = SUNDenseMatrix(cvodeData->N, cvodeData->N, cvodeData->sunctx);
    cvodeData->linSol = SUNLinSol_Dense(cvodeData->y_linSol, cvodeData->J, cvodeData->sunctx);
    assertStreamReturn(threadData, NULL != cvodeData->linSol, -1, "##CVODE## SUNLinSol_Dense failed.");
    flag = CVodeSetLinearSolver(cvodeData->cvode_mem, cvodeData->linSol, cvodeData->J);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CVLS_FLAG, "CVodeSetLinearSolver")) {
      return -1;
    }
    flag = CVodeSetJacFn(cvodeData->cvode_mem, NULL);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CVLS_FLAG, "CVodeSetJacFn")) {
      return -1;
    }
    infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE Using dense internal linear solver SUNLinSol_Dense.");
    infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE Use internal dense numeric jacobian method.");
  }
  else
  {
    /* Room for the diagonal CVODE's I - gamma*J adds */
    cvodeData->J = SUNSparseMatrix(cvodeData->N, cvodeData->N, cscPattern->nnz + cvodeData->N, SUN_CSC_MAT, cvodeData->sunctx);
    cvodeData->linSol = _omc_SUNLinSol_KLU(cvodeData->y_linSol, cvodeData->J, cvodeData->sunctx);
    assertStreamReturn(threadData, NULL != cvodeData->linSol, -1, "##CVODE## SUNLinSol_KLU failed.");
    flag = CVodeSetLinearSolver(cvodeData->cvode_mem, cvodeData->linSol, cvodeData->J);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CVLS_FLAG, "CVodeSetLinearSolver")) {
      return -1;
    }
    flag = CVodeSetJacFn(cvodeData->cvode_mem, callSparseJacobian);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CVLS_FLAG, "CVodeSetJacFn")) {
      return -1;
    }
    cvodeData->fProbe = N_VNew_Serial(cvodeData->N, cvodeData->sunctx);
    cvodeData->ysave = (double *)malloc(cvodeData->N * sizeof(double));
    cvodeData->delta_hh = (double *)malloc(cvodeData->N * sizeof(double));
    assertStreamReturn(threadData, cvodeData->ysave != NULL && cvodeData->delta_hh != NULL, -1, "Out of memory.");
    cvodeData->jacNominalFactor = omc_flag[FLAG_JACOBIAN_NOMINAL_FACTOR]
        ? om_strtod(omc_flagValue[FLAG_JACOBIAN_NOMINAL_FACTOR], NULL) : 1.0;
    infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE Using sparse linear solver SUNLinSol_KLU.");
    infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE Use sparse Jacobian method %s", JACOBIAN_METHOD_NAME[cvodeData->config.jacobianMethod]);
  }

  /* Set optional non-linear solver module */
  switch (cvodeData->config.iter)
  {
    case CV_ITER_FIXED_POINT:
      cvodeData->y_nonLinSol = N_VNew_Serial(cvodeData->N, cvodeData->sunctx);
      cvodeData->nonLinSol = SUNNonlinSol_FixedPoint(cvodeData->y_nonLinSol, cvodeData->N /* Num acceleration vectors for Anderson's method, m <= dimension*/, cvodeData->sunctx);
      assertStreamReturn(threadData, NULL != cvodeData->nonLinSol, -1, "##CVODE## SUNNonlinSol_FixedPoint failed.");
      flag = CVodeSetNonlinearSolver(cvodeData->cvode_mem, cvodeData->nonLinSol);
      if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetNonlinearSolver")) {
        return -1;
      }
      break;
    case CV_ITER_NEWTON:
      /* Default option, no allocation needed */
      cvodeData->y_nonLinSol = NULL;
      cvodeData->nonLinSol = NULL;
      break;
    case CV_ITER_MAX:
      raiseStreamPrint(threadData, "##CVODE## Non-linear solver method not set.");
      return -1;
    default:
      raiseStreamPrint(threadData, "##CVODE## Unknown non-linear solver method %s.", CVODE_ITER_NAME[cvodeData->config.iter]);
      return -1;
  }

  /* Set root finding function */
  if (cvodeData->config.solverRootFinding)
  {
    solverInfo->solverRootFinding = 1;
    flag = CVodeRootInit(cvodeData->cvode_mem, data->modelData->nZeroCrossings, rootsFunctionCVODE);
    if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeRootInit")) {
      return -1;
    }
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE uses internal root finding method %s", solverInfo->solverRootFinding ? "YES" : "NO");

  /* ### Set optional settings ### */
  /* Maximum absolute step size */
  flag = CVodeSetMaxStep(cvodeData->cvode_mem, cvodeData->config.maxStepSize);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetMaxStep")) {
    return -1;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE maximum absolut step size %g", cvodeData->config.maxStepSize);

  /* Initial step size */
  flag = CVodeSetInitStep(cvodeData->cvode_mem, cvodeData->config.initStepSize);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetInitStep")) {
    return -1;
  }
  if (cvodeData->config.initStepSize == 0)
  {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE initial step size is set automatically");
  }
  else
  {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE initial step size %g", cvodeData->config.initStepSize);
  }

  /* Maximum integration order */
  flag = CVodeSetMaxOrd(cvodeData->cvode_mem, cvodeData->config.maxOrderLinearMultistep);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetMaxOrd")) {
    return -1;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE maximum integration order %d", cvodeData->config.maxOrderLinearMultistep);

  /* Maximum number of nonlinear convergence failures */
  flag = CVodeSetMaxConvFails(cvodeData->cvode_mem, cvodeData->config.maxConvFailPerStep);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetMaxConvFails")) {
    return -1;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE maximum number of nonlinear convergence failures permitted during one step %d", cvodeData->config.maxConvFailPerStep);

  /* BDF stability limit detection */
  flag = CVodeSetStabLimDet(cvodeData->cvode_mem, cvodeData->config.BDFStabDetect);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetStabLimDet")) {
    return -1;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "CVODE BDF stability limit detection algorithm %s", cvodeData->config.BDFStabDetect ? "ON" : "OFF");

  /* TODO: Add stuff in cvodeGetConfig for this */
  flag = CVodeSetMaxNonlinIters(cvodeData->cvode_mem, 5); /* Maximum number of iterations */
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetMaxNonlinIters")) {
    return -1;
  }
  if (cvodeRelaxNewton(cvodeData, FALSE)) {
    return -1;
  }
  flag = CVodeSetMaxErrTestFails(cvodeData->cvode_mem, 100); /* Maximum number of error test failures */
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetMaxErrTestFails")) {
    return -1;
  }
  flag = CVodeSetMaxNumSteps(cvodeData->cvode_mem, 1000); /* Maximum number of steps */
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetMaxNumSteps")) {
    return -1;
  }

  /* Log cvode_initial */
  infoStreamPrint(OMC_LOG_SOLVER_V, 0, "### Finished initialize of CVODE solver successfully ###");

  return 0;
}

/**
 * @brief Reinitialize CVODE solver
 * Provide required problem specifications and reinitialize CVODE.
 *
 * @param data              Runtime data struct.
 * @param threadData        Thread data for error handling.
 * @param solverInfo        Information about main solver. Unused at the moment.
 * @param cvodeData         CVODE solver data struckt.
 * @return int              Return 0 on success.
 */
int cvode_solver_reinit(DATA *data, threadData_t *threadData, SOLVER_INFO *solverInfo, CVODE_SOLVER *cvodeData)
{
  /* Variables */
  int flag, i;

  infoStreamPrint(OMC_LOG_SOLVER, 0, "Re-initialized CVODE Solver");

  memcpy(N_VGetArrayPointer(cvodeData->y), data->localData[0]->realVars, cvodeData->N * sizeof(double));
  flag = CVodeReInit(cvodeData->cvode_mem,
                     solverInfo->currentTime,
                     cvodeData->y);
  if (checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeReInit")) {
    return -1;
  }
  if (cvodeData->relaxedNewton && cvodeRelaxNewton(cvodeData, FALSE)) {
    return -1;
  }

  return 0;
}

/**
 * @brief Deinitialize CVODE data
 *
 * @param cvodeData
 * @return int          Return 0 on success.
 */
int cvode_solver_deinitial(CVODE_SOLVER *cvodeData)
{
  /* Free work arrays */
  N_VDestroy_Serial(cvodeData->y);
  if (cvodeData->absoluteTolerance) {
    free(NV_DATA_S(cvodeData->absoluteTolerance));
    N_VDestroy_Serial(cvodeData->absoluteTolerance);
  }

  /* Free linear solver data */
  N_VDestroy_Serial(cvodeData->y_linSol);
  SUNMatDestroy(cvodeData->J);
  SUNLinSolFree(cvodeData->linSol);
  if (cvodeData->fProbe)
  {
    N_VDestroy_Serial(cvodeData->fProbe);
  }
  free(cvodeData->ysave);
  free(cvodeData->delta_hh);
  freeColorColumns(cvodeData->colorColumns);
  freeOdeColors(cvodeData->odeColors);
  free(cvodeData->yStart);
  free(cvodeData->fStart);
  freeSymbolicOdeJacobian(cvodeData->simData->data);

  /* Free non-linear solver data */
  N_VDestroy_Serial(cvodeData->y_nonLinSol);
  SUNNonlinSolFree(cvodeData->nonLinSol);

  /* Free CVODE internal data */
  CVodeFree(&cvodeData->cvode_mem);

  SUNContext_Free(&cvodeData->sunctx);
  free(cvodeData->simData);

#ifdef OMC_FMI_RUNTIME
  cvodeData->freeSolverMemory(cvodeData);
#else
  free(cvodeData);
#endif

  /* Log cvode_solver_deinitial */
  infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### Finished deinitialization of CVODE solver successfully ###");
  return 0;
}

/**
 * @brief Save solver statistics.
 *
 * If flag OMC_LOG_SOLVER_V is provided even more statistics will be collected.
 *
 * @param cvode_mem         Pointer to CVODE memory block.
 * @param solverStats       Pointer to solverStats of solverInfo.
 * @param threadData        Thread data for error handling.
 */
void cvode_save_statistics(void *cvode_mem, SOLVERSTATS *solverStats, threadData_t *threadData)
{
  /* Variables */
  long int tmp1, tmp2;
  double dtmp;
  int flag;

  /* Get number of internal steps taken by CVODE */
  tmp1 = 0;
  flag = CVodeGetNumSteps(cvode_mem, &tmp1);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeGetNumSteps");
  solverStats->nStepsTaken = tmp1;

  /* Get number of right hand side evaluations */
  /* TODO: Is it okay to count number of rhs evaluations instead of residual evaluations? */
  tmp1 = 0;
  flag = CVodeGetNumRhsEvals(cvode_mem, &tmp1);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeGetNumRhsEvals");
  solverStats->nCallsODE = tmp1;

  /* Get number of Jacobian evaluations */
  tmp1 = 0;
  flag = CVodeGetNumJacEvals(cvode_mem, &tmp1);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_CVLS_FLAG, "CVodeGetNumJacEvals");
  solverStats->nCallsJacobian = tmp1;

  /* Get number of local error test failures */
  tmp1 = 0;
  flag = CVodeGetNumErrTestFails(cvode_mem, &tmp1);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeGetNumErrTestFails");
  solverStats->nErrorTestFailures = tmp1;

  /* Get number of nonlinear convergence failures */
  tmp1 = 0;
  flag = CVodeGetNumNonlinSolvConvFails(cvode_mem, &tmp1);
  checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeGetNumNonlinSolvConvFails");
  solverStats->nConvergenceTestFailures = tmp1;

  /* Get even more statistics */
  if (OMC_ACTIVE_STREAM(OMC_LOG_SOLVER_V))
  {
    infoStreamPrint(OMC_LOG_SOLVER_V, 1, "### CVODEStats ###");
    /* Nonlinear stats */
    tmp1 = tmp2 = 0;
    flag = CVodeGetNonlinSolvStats(cvode_mem, &tmp1, &tmp2);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Cumulative number of nonlinear iterations performed: %ld", tmp1);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Cumulative number of nonlinear convergence failures that have occurred: %ld", tmp2);

    /* Others stats */
    flag = CVodeGetTolScaleFactor(cvode_mem, &dtmp);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Suggested scaling factor for user tolerances: %g", dtmp);

    flag = CVodeGetNumLinSolvSetups(cvode_mem, &tmp1);
    infoStreamPrint(OMC_LOG_SOLVER_V, 0, " ## Number of calls made to the linear solver setup function: %ld", tmp1);

    messageClose(OMC_LOG_SOLVER_V);
  }
}

/**
 * @brief DASSL's and IDA's first step, min(0.001*tdist, 0.5/||der||) in the
 * weighted RMS norm.
 *
 * CVODE's own estimate differences f over the step, which after an event
 * straddles the discontinuity and comes out tiny: an ideal diode on the edge of
 * conducting then switches back within it, restart after restart.
 *
 * @param data        Runtime data struct, holding the post-event states and derivatives.
 * @param cvodeData   CVODE solver data struct.
 * @param tdist       Distance to the next output point.
 * @return double     Initial step size.
 */
static double cvodeRestartStep(DATA *data, CVODE_SOLVER *cvodeData, double tdist)
{
  const double *states = data->localData[0]->realVars;
  const double *ders = states + cvodeData->N;
  const double *abstol = N_VGetArrayPointer(cvodeData->absoluteTolerance);
  const double rtol = data->simulationInfo->tolerance;
  double sum = 0.0, w, norm, h;
  long int i;

  for (i = 0; i < cvodeData->N; i++)
  {
    w = ders[i] / (rtol * fabs(states[i]) + abstol[i]);
    sum += w * w;
  }
  norm = sqrt(sum / fmax(cvodeData->N, 1));
  h = 0.001 * fabs(tdist);
  return norm * h > 0.5 ? 0.5 / norm : h;
}

/**
 * @brief Check if an internal step is an output point.
 *
 * @param time              End of the step.
 * @return modelica_boolean Without -noEquidistantOutputFrequency and
 *                          -noEquidistantOutputTime always TRUE.
 */
static modelica_boolean isOutputStep(double time)
{
  static unsigned int stepsOutputCounter = 1;

  if (omc_flag[FLAG_NOEQUIDISTANT_OUT_FREQ])
  {
    if (stepsOutputCounter < atoi(omc_flagValue[FLAG_NOEQUIDISTANT_OUT_FREQ]))
    {
      stepsOutputCounter++;
      return FALSE;
    }
    stepsOutputCounter = 1;
  }
  else if (omc_flag[FLAG_NOEQUIDISTANT_OUT_TIME])
  {
    if (time <= stepsOutputCounter * atof(omc_flagValue[FLAG_NOEQUIDISTANT_OUT_TIME]))
    {
      return FALSE;
    }
    stepsOutputCounter++;
  }
  return TRUE;
}

/**
 * @brief Main CVODE function to make a step.
 *
 * Integrates on current time interval.
 *
 * @param data              Runtime data struct
 * @param threadData        Thread data for error handling
 * @param cvodeData         CVODE solver data struct.
 * @return int              Returns 0 on success and return flag from CVode else.
 */
int cvode_solver_step(DATA *data, threadData_t *threadData, SOLVER_INFO *solverInfo)
{
  /* Variabes */
  int saveJumpState;
  int flag;
  int retVal = 0;
  int finished = FALSE;
  int rootFailed = FALSE;
  int workRetries = 0;
  double quotaTime = solverInfo->currentTime;
  const modelica_boolean storeSolverSteps = spatialDistributionStoresSolverSteps(data, solverInfo->solverRootFinding);
  int stepsMode;
  double tout = 0;
  long int i, numSteps = 0;

  CVODE_SOLVER *cvodeData;
  SIMULATION_DATA *simulationData;
  SIMULATION_INFO *simulationInfo;

  /* Measure time */
  startSolverTimer();

  /* Access data */
  cvodeData = (CVODE_SOLVER *)solverInfo->solverData;
  simulationData = data->localData[0];
  simulationInfo = data->simulationInfo;

  /* Reinitialize after event or at first call to cvode_solver_step() */
  if (solverInfo->didEventStep || !cvodeData->isInitialized)
  {
    if (!cvodeData->isInitialized)
    {
      cvodeData->startTime = solverInfo->currentTime;
      cvodeData->yStart = (double *)malloc(cvodeData->N * sizeof(double));
      cvodeData->fStart = (double *)malloc(cvodeData->N * sizeof(double));
      assertStreamReturn(threadData, cvodeData->yStart != NULL && cvodeData->fStart != NULL, -1, "Out of memory.");
      memcpy(cvodeData->yStart, simulationData->realVars, cvodeData->N * sizeof(double));
      memcpy(cvodeData->fStart, simulationData->realVars + cvodeData->N, cvodeData->N * sizeof(double));
    }
    cvode_solver_reinit(data, threadData, solverInfo, cvodeData);
    cvodeData->isInitialized = TRUE;
  }

  if ((solverInfo->currentStepSize < DASSL_STEP_EPS) ||
      (solverInfo->currentStepSize < DASSL_STEP_EPS*(simulationInfo->stopTime - simulationInfo->startTime)))
  {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "Desired step too small try next one");
    infoStreamPrint(OMC_LOG_SOLVER, 0, "Interpolate linear");

    for (i = 0; i < cvodeData->N; i++)
    {
      simulationData->realVars[i] += simulationData->realVars[cvodeData->N + i] * solverInfo->currentStepSize;
    }
    simulationData->timeValue = solverInfo->currentTime + solverInfo->currentStepSize;
    stopSolverTimer();
    data->callback->functionODE(data, threadData);
    solverInfo->currentTime = simulationData->timeValue;

    return 0;
  }

  saveJumpState = threadData->currentErrorStage;
  threadData->currentErrorStage = ERROR_INTEGRATOR;

  stepsMode = cvodeData->config.internalSteps || data->modelData->nSpatialDistributions > 0 ? CV_ONE_STEP : CV_NORMAL;

  /* CVODE may step past tout and interpolates back to it, but never past the
   * next time event */
  tout = cvodeData->config.internalSteps ? fmin(simulationInfo->nextSampleEvent, simulationInfo->stopTime)
                                         : solverInfo->currentTime + solverInfo->currentStepSize;
#ifdef OMC_FMI_RUNTIME
  /* The inputs of an FMU can change at the communication point */
  CVodeSetStopTime(cvodeData->cvode_mem, tout);
#else
  if (stepsMode == CV_ONE_STEP)
  {
    CVodeSetStopTime(cvodeData->cvode_mem, tout);
  }
  else if (simulationInfo->nextSampleEvent < DBL_MAX)
  {
    CVodeSetStopTime(cvodeData->cvode_mem, fmax(simulationInfo->nextSampleEvent, tout));
  }
  else
  {
    CVodeClearStopTime(cvodeData->cvode_mem);
  }
#endif

  if (solverInfo->didEventStep && !omc_flag[FLAG_INITIAL_STEP_SIZE])
  {
    flag = CVodeSetInitStep(cvodeData->cvode_mem, cvodeRestartStep(data, cvodeData, tout - solverInfo->currentTime));
    checkReturnFlag_SUNDIALS(flag, SUNDIALS_CV_FLAG, "CVodeSetInitStep");
  }
  /* Integrator loop */
  do
  {
    infoStreamPrint(OMC_LOG_SOLVER, 1, "##CVODE## new step from %.15g to %.15g", solverInfo->currentTime, tout);

    /* Read input vars (exclude from timer) */
    stopSolverTimer();
#ifndef OMC_FMI_RUNTIME
    externalInputUpdate(data);
    data->callback->input_function(data, threadData);
#endif
    startSolverTimer();

    /* Call CVODE integrator */
    flag = CVode(cvodeData->cvode_mem,
                 tout,
                 cvodeData->y,
                 &(solverInfo->currentTime),
                 stepsMode);
    memcpy(simulationData->realVars, N_VGetArrayPointer(cvodeData->y), cvodeData->N * sizeof(double));

    /* Error handling */
    if (flag == CV_SUCCESS || flag == CV_TSTOP_RETURN)
    {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "##CVODE## step done to time = %.15g", solverInfo->currentTime);
      finished = solverInfo->currentTime >= tout;
    }
    else if (flag == CV_ROOT_RETURN)
    {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "##CVODE## root found at time = %.15g", solverInfo->currentTime);
      finished = TRUE;
    }
    else if (flag == CV_RTFUNC_FAIL)
    {
      /* the root function raised an error, which fails the step */
      rootFailed = TRUE;
      finished = TRUE;
    }
    else if (flag == CV_TOO_MUCH_WORK && continueAfterWorkQuota(solverInfo->currentTime, &quotaTime, &workRetries))
    {
      warningStreamPrint(OMC_LOG_SOLVER, 0, "##CVODE## has done too much work with small steps at time = %.15g. Continuing to solve anyway.", solverInfo->currentTime);
    }
    else if (flag == CV_CONV_FAILURE && !cvodeData->relaxedNewton && !cvodeRelaxNewton(cvodeData, TRUE))
    {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "##CVODE## the Newton iteration failed at time = %.15g. Continuing with a less strict convergence test.", solverInfo->currentTime);
    }
    else
    {
      long int steps = 0;
      CVodeGetNumSteps(cvodeData->cvode_mem, &steps);
      /* The callback has printed the warning if the flag is CV_RHSFUNC_FAIL. */
      if (flag != CV_RHSFUNC_FAIL && isfinite(cvodeData->rhsFailTime) && steps == cvodeData->rhsFailSteps)
      {
        warningStreamPrint(OMC_LOG_STDOUT, 0, "A Modelica assert prevents the integrator to continue. For more information use -lv LOG_SOLVER");
      }
      infoStreamPrint(OMC_LOG_STDOUT, 0, "##CVODE## %d error occurred at time = %.15g", flag, solverInfo->currentTime);
      finished = TRUE;
      retVal = flag;
    }

    CVodeGetNumSteps(cvodeData->cvode_mem, &numSteps);
    if (cvodeData->relaxedNewton && numSteps - cvodeData->relaxedNewtonStep >= CVODE_NEWTON_RELAXED_STEPS)
    {
      cvodeRelaxNewton(cvodeData, FALSE);
    }
    if (!retVal && solverTooSlow(data, solverInfo, numSteps))
    {
      finished = TRUE;
      retVal = CV_TOO_MUCH_WORK;
    }

    /* Closing new step message */
    messageClose(OMC_LOG_SOLVER); // TODO make sure this is called even if something in between fails

    /* Set time to current time */
    simulationData->timeValue = solverInfo->currentTime;

    const modelica_boolean intermediateStep = flag == CV_SUCCESS && solverInfo->currentTime < tout;
    if (spatialDistributionAfterSolverCall(data, threadData, storeSolverSteps, intermediateStep) != SPATIAL_DISTRIBUTION_STEP_OK) {
      retVal = CV_RHSFUNC_FAIL;
      break;
    }

    if (cvodeData->config.internalSteps && isOutputStep(solverInfo->currentTime)) {
      break;
    }
  } while (!finished && !OMC_ERROR_RAISED());

  if (OMC_ERROR_RAISED() && !rootFailed && data->modelData->nSpatialDistributions == 0) { OMC_ERROR_CLEAR(); }
  threadData->currentErrorStage = saveJumpState;

  /* If a state event occured no sample event needs to be activated */
  if (simulationInfo->sampleActivated && solverInfo->currentTime < simulationInfo->nextSampleEvent)
  {
    simulationInfo->sampleActivated = 0 /* false */;
  }

  /* Save statistics */
  cvode_save_statistics(cvodeData->cvode_mem, &solverInfo->solverStatsTmp, threadData);

  infoStreamPrint(OMC_LOG_SOLVER, 0, "##CVODE## Finished Integrator step.");
  /* Measure time */
  stopSolverTimer();

  return retVal;
}
