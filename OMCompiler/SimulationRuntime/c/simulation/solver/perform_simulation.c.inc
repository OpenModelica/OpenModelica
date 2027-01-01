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

#include "solver_main.h"
#include "events.h"
#include "epsilon.h"
#include "dassl.h"
#include "spatialDistribution.h"

#include "../simulation_runtime.h"
#include "../results/simulation_result.h"
#include "../../openmodelica_func.h"
#include "linearSystem.h"
#include "nonlinearSystem.h"
#include "mixedSystem.h"
#include "dae_mode.h"

#include "../../util/omc_error.h"
#include "../../util/omc_file.h"
#include "external_input.h"
#include "../options.h"
#include "../arrayIndex.h"
#include <math.h>
#include <string.h>
#include <errno.h>
#include <float.h>

#include "synchronous.h"
#if !defined(OMC_MINIMAL_RUNTIME)
#include "embedded_server.h"
#include "real_time_sync.h"
#endif

/* The Rust simulation runtime (`--simCodeTarget=C+Rust`) drives the model from
 * its own loop, so nothing below is ever entered -- and every runtime function
 * it names would otherwise have to exist twice. Compile it away instead; the
 * two callbacks stay valid function pointers that report if anything calls them.
 */
#if defined(OMC_RUST_SIMULATION_RUNTIME)

void prefixedName_updateContinuousSystem(DATA *data, threadData_t *threadData)
{
  errorStreamPrint(OMC_LOG_STDOUT, 0, "updateContinuousSystem: the Rust simulation runtime drives the model itself");
}

int prefixedName_performSimulation(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo)
{
  errorStreamPrint(OMC_LOG_STDOUT, 0, "performSimulation: the Rust simulation runtime drives the model itself");
  return -1;
}

#else

/*! \fn updateContinuousSystem
 *
 *  Function to update the whole system with EventIteration.
 *  Evaluate the functionDAE()
 *
 *  \param [ref] [data]
 */
static void prefixedName_updateContinuousSystem(DATA *data, threadData_t *threadData)
{
  externalInputUpdate(data);
  data->callback->input_function(data, threadData);

  if (compiledInDAEMode) /* dae mode */
  {
    data->simulationInfo->daeModeData->evaluateDAEResiduals(data, threadData, EVAL_ALGEBRAIC);
  }
  else /* ode mode */
  {
    data->callback->functionODE(data, threadData);
    if (data->modelData->nSpatialDistributions > 0 && OMC_ERROR_RAISED()) return;
    data->callback->functionAlgebraics(data, threadData);
  }
  if (data->modelData->nSpatialDistributions > 0 && OMC_ERROR_RAISED()) return;
  data->callback->output_function(data, threadData);
  data->callback->setc_function(data, threadData);
  data->callback->setb_function(data, threadData);
  data->callback->function_storeDelayed(data, threadData);
  storePreValues(data);
}

static int simulationStep(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo)
{
  SIMULATION_INFO *simInfo = data->simulationInfo;

  if(0 != strcmp("ia", data->simulationInfo->outputFormat)) {
    communicateStatus("Running", (solverInfo->currentTime - simInfo->startTime)/(simInfo->stopTime - simInfo->startTime), solverInfo->currentTime, solverInfo->currentStepSize);
  }
  spatialDistributionNeedsHistory(data, 1);
  int ret = solver_main_step(data, threadData, solverInfo);
  if (!ret && !OMC_ERROR_RAISED()) spatialDistributionNeedsHistory(data, 1);
  return ret;
}

static void fmtInit(DATA* data, MEASURE_TIME* mt)
{
  mt->fmtReal = NULL;
  mt->fmtInt = NULL;
  if(measure_time_flag)
  {
    /* read the output path from the command line (if any) */
    const char *path = omc_flag[FLAG_OUTPUT_PATH] ? omc_flagValue[FLAG_OUTPUT_PATH] : "";
    const char *separator = omc_flag[FLAG_OUTPUT_PATH] ? "/" : "";
    char *filename = omc_asprintf("%s%s%s_prof.realdata", path, separator, data->modelData->modelFilePrefix);
    mt->fmtReal = omc_fopen(filename, "wb");
    if(!mt->fmtReal)
    {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "Time measurements output file %s could not be opened: %s", filename, strerror(errno));
    }
    free(filename);
    filename = omc_asprintf("%s%s%s_prof.intdata", path, separator, data->modelData->modelFilePrefix);
    mt->fmtInt = omc_fopen(filename, "wb");
    if(!mt->fmtInt)
    {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "Time measurements output file %s could not be opened: %s", filename, strerror(errno));
      fclose(mt->fmtReal);
      mt->fmtReal = NULL;
    }
    free(filename);
  }
}

static void fmtEmitStep(DATA* data, threadData_t *threadData, MEASURE_TIME* mt, SOLVER_INFO* solverInfo)
{
  if(mt->fmtReal)
  {
    int i, flag=1;
    double tmpdbl;
    unsigned int tmpint;
    int total = data->modelData->modelDataXml.nFunctions + data->modelData->modelDataXml.nProfileBlocks;
    rt_accumulate(SIM_TIMER_STEP);
    rt_tick(SIM_TIMER_OVERHEAD);

    /* Disable time measurements if we have trouble writing to the file... */
    flag = flag && 1 == fwrite(&mt->stepNo, sizeof(unsigned int), 1, mt->fmtInt);
    mt->stepNo++;
    flag = flag && 1 == fwrite(&(data->localData[0]->timeValue), sizeof(double), 1, mt->fmtReal);
    tmpdbl = rt_accumulated(SIM_TIMER_STEP);
    flag = flag && 1 == fwrite(&tmpdbl, sizeof(double), 1, mt->fmtReal);
    flag = flag && total == fwrite(rt_ncall_arr(SIM_TIMER_FIRST_FUNCTION), sizeof(uint32_t), total, mt->fmtInt);
    for(i=0; i<data->modelData->modelDataXml.nFunctions + data->modelData->modelDataXml.nProfileBlocks; i++) {
      tmpdbl = rt_accumulated(i + SIM_TIMER_FIRST_FUNCTION);
      flag = flag && 1 == fwrite(&tmpdbl, sizeof(double), 1, mt->fmtReal);
    }
    rt_accumulate(SIM_TIMER_OVERHEAD);

    if(!flag)
    {
      warningStreamPrint(OMC_LOG_SOLVER, 0, "Disabled time measurements because the output file could not be generated: %s", strerror(errno));
      fclose(mt->fmtInt);
      fclose(mt->fmtReal);
      mt->fmtInt = NULL;
      mt->fmtReal = NULL;
    }
  }

  /* prevent emit if noEventEmit flag is used, if it's an event */
  modelica_boolean do_emit = !(omc_flag[FLAG_NOEVENTEMIT] && solverInfo->didEventStep);
  /* ...unless equidistant time grid is active and we are at a communication time */
  if (!do_emit && !omc_flag[FLAG_NOEQUIDISTANT_GRID]) {
    SIMULATION_INFO *simInfo = data->simulationInfo;
    double currStepNo = round(simInfo->numSteps * (solverInfo->currentTime - simInfo->startTime)/(simInfo->stopTime - simInfo->startTime));
    double equidistantTime = currStepNo*(simInfo->stopTime-simInfo->startTime)/simInfo->numSteps + simInfo->startTime;
    do_emit = (equidistantTime == solverInfo->currentTime) || fabs(equidistantTime - solverInfo->currentTime)/(fabs(equidistantTime) + fabs(solverInfo->currentTime)) < 1e-15;
  }
  if (do_emit) {
    sim_result.emit(&sim_result, data, threadData);
  }
#if !defined(OMC_MINIMAL_RUNTIME)
  int terminate=0;

  if (embedded_server_update(data->embeddedServerState, data->localData[0]->timeValue, &terminate)) {
    solverInfo->didEventStep = 1;
    data->callback->input_function(data, threadData);
    updateDiscreteSystem(data, threadData);
    if (OMC_ERROR_RAISED()) return;
    saveZeroCrossingsAfterEvent(data, threadData);
    overwriteOldSimulationData(data);
    storePreValues(data);
    storeOldValues(data);
    sim_result.emit(&sim_result, data, threadData);
  }

  if (terminate) {
    omc_terminate(omc_dummyFileInfo, "The embedded server received command to terminate.");
  }

  if (data->real_time_sync.enabled) {
    double time = data->localData[0]->timeValue;
    int64_t res = rt_ext_tp_sync_nanosec(&data->real_time_sync.clock, (uint64_t) (data->real_time_sync.scaling*(time-data->real_time_sync.time)*1e9));
    int64_t maxLateNano = data->simulationInfo->stepSize*1e9*0.1*data->real_time_sync.scaling /* Maximum late time: 10% of step size */;
    if (res > maxLateNano) {
      int t=0,tMaxLate=0;
      const char *unit = prettyPrintNanoSec(res, &t);
      const char *unit2 = prettyPrintNanoSec(maxLateNano, &tMaxLate);
      errorStreamPrint(OMC_LOG_RT, 0, "Missed deadline at time %g; delta was %d %s (maxLate=%d %s)", time, t, unit, tMaxLate, unit2);
    }
    if (res > data->real_time_sync.maxLate) {
      data->real_time_sync.maxLate = res;
    }
  }
#endif
}

static void fmtClose(MEASURE_TIME* mt)
{
  if(mt->fmtInt)
  {
    fclose(mt->fmtInt);
    mt->fmtInt = NULL;
  }
  if(mt->fmtReal)
  {
    fclose(mt->fmtReal);
    mt->fmtReal = NULL;
  }
}

static void checkSimulationTerminated(DATA* data, SOLVER_INFO* solverInfo)
{
  if(terminationTerminate)
  {
    if (TermInfo.filename != NULL && TermInfo.filename[0] != '\0') {
      printInfo(stdout, TermInfo);
      fputc('\n', stdout);
    }

    infoStreamPrint(OMC_LOG_STDOUT, 0, "Simulation call terminate() at time %f\nMessage : %s", data->localData[0]->timeValue, TermMsg);
    data->simulationInfo->stopTime = solverInfo->currentTime;
  }
}

static void clear_rt_step(DATA* data)
{
  int i;
  if(measure_time_flag)
  {
    for(i=0; i<data->modelData->modelDataXml.nFunctions + data->modelData->modelDataXml.nProfileBlocks; i++)
    {
      rt_clear(i + SIM_TIMER_FIRST_FUNCTION);
    }
    rt_clear(SIM_TIMER_STEP);
    rt_tick(SIM_TIMER_STEP);
  }
}

/*! \def MAX_STEP_RETRIES
 *
 *  Default of -maxStepRetries for a model without states: the number of times a
 *  failed step is retried in a row, each over half the step size of the failed
 *  attempt. Nothing but the output interval controls the step size there. A
 *  model with states defaults to a single retry.
 */
#define MAX_STEP_RETRIES 20

/* An event is undone, too, if the state selection after it fails. */
static void storeEventCheckpoint(DATA *data, threadData_t *threadData, SIMULATION_LOOP *loop)
{
  size_t size = eventStateWords(data, NULL);

  if (size > loop->eventCheckpointCapacity) {
    double *words = (double*) realloc(loop->eventCheckpoint, size * sizeof(double));
    assertStreamReturn(threadData, words != NULL, , "Out of memory saving the state of the events");
    loop->eventCheckpoint = words;
    loop->eventCheckpointCapacity = size;
  }
  loop->eventCheckpointSize = eventStateWords(data, loop->eventCheckpoint);
}

/*! \fn retrySimulationStep
 *
 *  \param [ref] [data]
 *  \param [ref] [threadData]
 *  \param [ref] [solverInfo]
 *  \param [in]  [retry]       number of retries the failed step already had
 *
 *  This function undoes a step that failed with an error, e.g. an assert or a
 *  non-linear system that could not be solved: It restores the last accepted
 *  point and settles the discrete system over it, so performSimulation can take
 *  the step again with a smaller step size. The integrator restarts on it like
 *  after an event, so the zero crossings are saved as after an event, too:
 *  updateDiscreteSystem evaluates every relation, also one in an if-branch that
 *  was not taken since its last event. Only the first retry of a step is
 *  reported with a warning.
 */
static void retrySimulationStep(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo, int retry, int historyFailure)
{
  /* reduce step size by a half and try again */
  solverInfo->laststep = solverInfo->currentTime - solverInfo->laststep;

  /* restore old values and try another step with smaller step-size by dassl*/
  restoreOldValues(data);
  solverInfo->currentTime = data->localData[0]->timeValue;
  if (solverInfo->loop.eventCheckpointSize > 0) {
    setEventStateWords(data, solverInfo->loop.eventCheckpoint, solverInfo->loop.eventCheckpointSize, TRUE);
  }
  overwriteOldSimulationData(data);
  /* the rejected event may have set the inputs of a later time */
  if (0 == externalInputEvent(data)) {
    updateNextSampleEvent(data, threadData);
  }
  /* the marks may come from the rejected point */
  discardRelationsOutside(data);
  updateDiscreteSystem(data, threadData);
  saveZeroCrossingsAfterEvent(data, threadData);
  if (0 == retry && !historyFailure) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "Integrator attempt to handle a problem with a called assert.");
  }
  solverInfo->didEventStep = 1;
}

/* The last output point is stopTime, which the grid formula can round below. */
static double outputPointTime(SIMULATION_INFO* simInfo, unsigned int stepNo)
{
  if (simInfo->useStopTime && (modelica_integer) stepNo >= simInfo->numSteps) {
    return simInfo->stopTime;
  }
  return (double)(stepNo*(simInfo->stopTime-simInfo->startTime))/(simInfo->numSteps) + simInfo->startTime;
}

static void saveIntegratorStats(SOLVER_INFO* solverInfo)
{
  if (!(omc_flag[FLAG_NO_RESTART] && (solverInfo->solverMethod==S_DASSL || solverInfo->solverMethod==S_GBODE)) && solverInfo->didEventStep)
  {
    addSolverStats(&(solverInfo->solverStats), &(solverInfo->solverStatsTmp));
    /* euler accumulates into solverStatsTmp
     * instead of overwriting it, so keeping it would count it twice. */
    resetSolverStats(&(solverInfo->solverStatsTmp));
  }
}

/* The part of performSimulation before the first step. */
static int startSimulationLoop(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo)
{
  SIMULATION_LOOP *loop = &solverInfo->loop;
  SIMULATION_INFO *simInfo = data->simulationInfo;

  solverInfo->currentTime = simInfo->startTime;

  loop->retryStepSize = DBL_MAX;
  loop->maxStepRetries = data->modelData->nStates < 1 ? MAX_STEP_RETRIES : 1;
  loop->minRetryStepSize = MINIMAL_STEP_SIZE * (simInfo->stopTime - simInfo->startTime);

  if (omc_flag[FLAG_MAX_STEP_RETRIES]) {
    loop->maxStepRetries = atoi(omc_flagValue[FLAG_MAX_STEP_RETRIES]);
    if (loop->maxStepRetries < 0) {
      raiseStreamPrint(threadData, "maximum number of step retries %d is not allowed", loop->maxStepRetries);
      OMC_ERROR_RAISE_FATAL();
      return -1;
    }
  }
  if (omc_flag[FLAG_MIN_RETRY_STEP_SIZE]) {
    loop->minRetryStepSize = atof(omc_flagValue[FLAG_MIN_RETRY_STEP_SIZE]);
    if (!(loop->minRetryStepSize > 0)) {
      raiseStreamPrint(threadData, "minimum step size for retries %g is not allowed", loop->minRetryStepSize);
      OMC_ERROR_RAISE_FATAL();
      return -1;
    }
  }

  fmtInit(data, &loop->fmt);
  if (OMC_ERROR_RAISED()) {
    OMC_ERROR_RAISE_FATAL();
    return -1;
  }

  if (!compiledInDAEMode && OMC_ACTIVE_STREAM(OMC_LOG_SOLVER))
  {
    JACOBIAN* odeJacobian = getSymbolicOdeJacobian(data);
    printSparseStructure(getJacobianCscPattern(odeJacobian),
        odeJacobian->sizeRows,
        odeJacobian->sizeCols,
        OMC_LOG_SOLVER, "ODE sparse pattern");
  }
  else if (compiledInDAEMode)
  {
    printSparseStructure(data->simulationInfo->daeModeData->sparsePattern,
        data->simulationInfo->daeModeData->nResidualVars,
        data->simulationInfo->daeModeData->nResidualVars,
        OMC_LOG_SOLVER, "DAE sparse pattern");
  }

  if(terminationTerminate)
  {
    printInfo(stdout, TermInfo);
    fputc('\n', stdout);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Simulation call terminate() at initialization (time %f)\nMessage : %s", data->localData[0]->timeValue, TermMsg);
    data->simulationInfo->stopTime = solverInfo->currentTime;
  }

  return 0;
}

/* Time since performSimulation was called. A reading of the clock can cost as
 * much as a small step, so there is one only every interval steps. */
typedef struct BUDGET_TIMER {
  rtclock_t start;
  double elapsed;     /* at the last reading */
  int interval;
  int steps;          /* since the last reading, -1 before the first step */
} BUDGET_TIMER;

static modelica_boolean budgetSpent(BUDGET_TIMER *timer, double budget)
{
  double last = timer->elapsed;

  if (++timer->steps < timer->interval) {
    return FALSE;
  }
  timer->steps = 0;
  timer->elapsed = rt_ext_tp_tock_realtime(&timer->start);
  if (timer->elapsed - last > budget/16) {
    timer->interval = 1;
  } else if (timer->interval < 64) {
    timer->interval *= 2;
  }
  return timer->elapsed >= budget;
}

/*! \fn performSimulation(DATA* data, SOLVER_INFO* solverInfo)
 *
 *  \param [ref] [data]
 *  \param [ref] [solverInfo]
 *
 *  This function performs the simulation controlled by solverInfo. If
 *  solverInfo->loop.paused is set afterwards, the budget was spent before the
 *  end, and a further call goes on from there.
 *
 *  A step that fails with an error is taken again with half its step size, up
 *  to -maxStepRetries times in a row and not below -minRetryStepSize, before
 *  the simulation is terminated. The step size limit a failed step leaves
 *  behind is doubled by every accepted step until it is back at the output
 *  interval. The output point a failed step was heading for is left out, the
 *  shortened steps go on to the next one.
 */
int prefixedName_performSimulation(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo)
{
  int retValIntegrator=0;
  int retValue=0;
  double triedStepSize = 0;       /* step size of the current attempt */

  SIMULATION_LOOP *loop = &solverInfo->loop;
  SIMULATION_INFO *simInfo = data->simulationInfo;

  const modelica_boolean hasBudget = isfinite(loop->budget);
  BUDGET_TIMER timer = {.interval = 1, .steps = -1};

  if (loop->paused) {
    loop->paused = FALSE;
  } else if (startSimulationLoop(data, threadData, solverInfo)) {
    return -1;
  }
  if (hasBudget) {
    rt_ext_tp_tick_realtime(&timer.start);
  }

  if (!terminationTerminate) {
    /***** Start main simulation loop *****/
    while(solverInfo->currentTime < simInfo->stopTime || !simInfo->useStopTime)
    {
      int success = 0;

      if (hasBudget && budgetSpent(&timer, loop->budget)) {
        loop->paused = TRUE;
        return 0;
      }

      if (!loop->retry && data->modelData->nSpatialDistributions > 0) {
        loop->spatialCheckpointSize = spatialDistributionStateWords(data, NULL);
        if (loop->spatialCheckpointSize > loop->spatialCheckpointCapacity) {
          loop->spatialCheckpointCapacity = 2 * loop->spatialCheckpointSize;
          loop->spatialCheckpoint = (double*) realloc(loop->spatialCheckpoint, loop->spatialCheckpointCapacity * sizeof(double));
          if (loop->spatialCheckpoint == NULL) {
            raiseStreamPrint(threadData, "Out of memory saving spatialDistribution history");
            OMC_ERROR_RAISE_FATAL();
            retValue = -1;
            break;
          }
        }
        spatialDistributionStateWords(data, loop->spatialCheckpoint);
      }
      threadData->currentErrorStage = ERROR_SIMULATION;

      /* Check if loggin should be activated or deactivated */
      if ((simInfo->useLoggingTime == 1) &&
          (solverInfo->currentTime >= simInfo->loggingTimeRecord[0] || solverInfo->currentTime + solverInfo->currentStepSize >= simInfo->loggingTimeRecord[0]) &&
          (solverInfo->currentTime + solverInfo->currentStepSize < simInfo->loggingTimeRecord[1]))
      {
        reactivateLogging();
      }
      if ((simInfo->useLoggingTime == 1) &&
          (solverInfo->currentTime > simInfo->loggingTimeRecord[1]))
      {
        deactivateLogging();
      }

      /* check for steady state */
      if (omc_flag[FLAG_STEADY_STATE])
      {
        if (0 < data->modelData->nStates)
        {
          int i;
          double maxDer = 0.0;
          double currDer;
          for(i=data->modelData->nStates; i<2*data->modelData->nStates; ++i)
          {
            modelica_real nominal = getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, VAR_KIND_VARIABLE, i);
            currDer = fabs(data->localData[0]->realVars[i] / nominal);
            if(maxDer < currDer)
              maxDer = currDer;
          }
          if (maxDer < steadyStateTol) {
            loop->steadyStateReached = TRUE;
            infoStreamPrint(OMC_LOG_STDOUT, 0, "steady state reached at time = %g\n  * max(|d(x_i)/dt|/nominal(x_i)) = %g\n  * relative tolerance = %g", solverInfo->currentTime, maxDer, steadyStateTol);
            break;
          }
        }
        else {
          raiseStreamPrint(threadData, "No states in model. Flag -steadyState can only be used if states are present.");
          OMC_ERROR_RAISE_FATAL();
          retValue = -1;
          break;
        }
      }

      omc_alloc_interface.collect_a_little();

      {
        printAllVars(data, 0, OMC_LOG_SOLVER_V);

        clear_rt_step(data);
        if (!compiledInDAEMode || data->modelData->nStates == 0) { /* do not use ringbuffer for daeMode */
          rotateRingBuffer(data->simulationData, 1);
          lookupRingBuffer(data->simulationData, (void**) data->localData);
          continueSimulationData(data);
        }

        modelica_boolean syncEventStep = solverInfo->didEventStep || loop->timerFired;

        /***** Calculation next step size *****/
        if(syncEventStep) {
          infoStreamPrint(OMC_LOG_SOLVER, 0, "offset value for the next step: %.16g", (solverInfo->currentTime - solverInfo->laststep));
        } else if (loop->stepShortened && !loop->skipOutputPoint) {
          /* the last step was a shortened one, its output point is still ahead */
        } else {
          /* An output point that can't be evaluated is left out, the shortened
           * steps go on to the one after it. */
          loop->skipOutputPoint = FALSE;
          if (solverInfo->solverNoEquidistantGrid)
          {
            if (solverInfo->currentTime >= solverInfo->lastdesiredStep)
            {
              do {
                loop->currStepNo++;
                solverInfo->currentStepSize = outputPointTime(simInfo, loop->currStepNo) - solverInfo->currentTime;
              } while(solverInfo->currentStepSize <= 0);
            }
          } else {
            loop->currStepNo++;
          }
        }

        // Calculate integrator step size
        if(simInfo->numSteps == 0) {
          if(fabs(simInfo->stopTime-simInfo->startTime) < 1e-16) {
            solverInfo->currentStepSize = 0;
          } else {
            errorStreamPrint(OMC_LOG_STDOUT, 1, "Number of integrator steps to do is 0, but experiment start time is not equal stop time.");
            infoStreamPrint(OMC_LOG_STDOUT, 0, "start time: %f, stop time: %f, integrator step size: %f",simInfo->startTime, simInfo->stopTime, simInfo->stepSize);
            messageClose(OMC_LOG_STDOUT);
            errorStreamPrint(OMC_LOG_STDOUT, 0, "model terminate | Integrator failed. | Simulation terminated at time %g", solverInfo->currentTime);
            retValue = -1;
            break;
          }
        } else {
          solverInfo->currentStepSize = outputPointTime(simInfo, loop->currStepNo) - solverInfo->currentTime;
        }

        solverInfo->lastdesiredStep = solverInfo->currentTime + solverInfo->currentStepSize;

        /* after a failed step the step size is limited, see below */
        loop->stepShortened = solverInfo->currentStepSize > loop->retryStepSize;
        if (loop->stepShortened) {
          solverInfo->currentStepSize = loop->retryStepSize;
        }
        triedStepSize = solverInfo->currentStepSize;
        /***** End calculation next step size *****/

        checkForSynchronous(data, solverInfo);
        /* check for next time event */
        checkForSampleEvent(data, solverInfo);

        /* if regular output point and last time events are almost equals
        * skip that step and go further, unless the step ends on a time event:
        * a relation on time can switch a few ulp after the last event */
        if (solverInfo->currentStepSize < 1e-15 && syncEventStep && !data->simulationInfo->sampleActivated){
          loop->currStepNo++;
          rotateRingBuffer(data->simulationData, 1);
          lookupRingBuffer(data->simulationData, (void**) data->localData);
          continueSimulationData(data);
          if (simInfo->useStopTime && (modelica_integer) loop->currStepNo > simInfo->numSteps) {
            /* the event was at stopTime up to rounding */
            solverInfo->currentTime = simInfo->stopTime;
            data->localData[0]->timeValue = simInfo->stopTime;
          }
          continue;
        }

        /*
        * integration step determine all states by a integration method
        * update continuous system
        */
        infoStreamPrint(OMC_LOG_SOLVER, 1, "call solver from %g to %g (stepSize: %.15g)", solverInfo->currentTime, solverInfo->currentTime + solverInfo->currentStepSize, solverInfo->currentStepSize);
        loop->eventCheckpointSize = 0;
        retValIntegrator = simulationStep(data, threadData, solverInfo);
        if (retValIntegrator && spatialDistributionNeedsHistory(data, 0)) omc_error_raise(threadData);
        infoStreamPrint(OMC_LOG_SOLVER, 0, "finished solver step %g", solverInfo->currentTime);
        messageClose(OMC_LOG_SOLVER);

        if (S_OPTIMIZATION == solverInfo->solverMethod){
          if(retValIntegrator != 0){
            retValue = -1;
            infoStreamPrint(OMC_LOG_STDOUT, 0, "model terminate | optimization failed.");
          }
          break;
        }
        if (data->modelData->nSpatialDistributions == 0 || (!retValIntegrator && !OMC_ERROR_RAISED()))
        {
          if (data->modelData->nStateSets > 0 && !OMC_ERROR_RAISED()) storeEventCheckpoint(data, threadData, loop);
          loop->timerFired = simulationUpdate(data, threadData, solverInfo) != NO_TIMER_FIRED;
        }
        /* The step is only over if it came back clean. */
        if (!OMC_ERROR_RAISED()) {
        loop->retry = 0;
        loop->ordinaryRetries = 0;
        /* let the step size grow back to the output interval */
        if (loop->retryStepSize < DBL_MAX) {
          loop->retryStepSize = 2*loop->retryStepSize < simInfo->stepSize ? 2*loop->retryStepSize : DBL_MAX;
        }

        fmtEmitStep(data, threadData, &loop->fmt, solverInfo);
        saveIntegratorStats(solverInfo);
        checkSimulationTerminated(data, solverInfo);

        /* terminate for some cases:
        * - integrator fails
        * - non-linear system failed to solve
        * - assert was called
        */
        if (retValIntegrator) {
          retValue = -1 + retValIntegrator;
          infoStreamPrint(OMC_LOG_STDOUT, 0, "model terminate | Integrator failed. | Simulation terminated at time %g", solverInfo->currentTime);
          break;
        } else if(check_nonlinear_solutions(data, 0)) {
          retValue = -2;
          infoStreamPrint(OMC_LOG_STDOUT, 0, "model terminate | non-linear system solver failed. | Simulation terminated at time %g", solverInfo->currentTime);
          break;
        } else if(check_linear_solutions(data, 0)) {
          retValue = -3;
          infoStreamPrint(OMC_LOG_STDOUT, 0, "model terminate | linear system solver failed. | Simulation terminated at time %g", solverInfo->currentTime);
          break;
        } else if(check_mixed_solutions(data, 0)) {
          retValue = -4;
          infoStreamPrint(OMC_LOG_STDOUT, 0, "model terminate | mixed system solver failed. | Simulation terminated at time %g", solverInfo->currentTime);
          break;
        }
        }
      }
      if (!OMC_ERROR_RAISED()) { success = 1; } else if (!OMC_ERROR_FATAL()) { OMC_ERROR_CLEAR(); }
      if (OMC_ERROR_FATAL()) {
        retValue = -1;
        break;
      }
      if (!success) {
        modelica_boolean historyFailure = spatialDistributionNeedsHistory(data, FALSE);
        /* halve the step size until the step succeeds, there is no step size to
         * halve for the optimization though */
        modelica_boolean canRetry;
        if (solverInfo->solverMethod == S_OPTIMIZATION)
          canRetry = loop->retry == 0;
        else if (historyFailure)
          canRetry = triedStepSize/2 >= loop->minRetryStepSize && stepMovesTime(simInfo->timeValueOld, triedStepSize/2);
        else
          canRetry = loop->ordinaryRetries < loop->maxStepRetries && (loop->ordinaryRetries == 0 || triedStepSize/2 >= loop->minRetryStepSize);
        if (canRetry) {
          loop->retryStepSize = triedStepSize/2;
          loop->skipOutputPoint = loop->skipOutputPoint || (!loop->stepShortened && !historyFailure);
          if (loop->spatialCheckpoint) setSpatialDistributionStateWords(data, loop->spatialCheckpoint, loop->spatialCheckpointSize, TRUE);
          retrySimulationStep(data, threadData, solverInfo, loop->ordinaryRetries, historyFailure);
          if (OMC_ERROR_RAISED()) {
            OMC_ERROR_RAISE_FATAL();
            retValue = -1;
            break;
          }
          if (!historyFailure) loop->ordinaryRetries++;
          loop->retry++;
          infoStreamPrint(OMC_LOG_SOLVER, 0, "step failed, retry %d with step size %g", loop->retry, loop->retryStepSize);
        } else {
          retValue =  -1;
          if (historyFailure)
            errorStreamPrint(OMC_LOG_STDOUT, 0, "spatialDistribution transport history exhausted at time %.15g; cannot retry a smaller step", data->localData[0]->timeValue);
          else
            infoStreamPrint(OMC_LOG_STDOUT, 0, "model terminate | Simulation terminated by an assert at time: %g", data->localData[0]->timeValue);
          break;
        }
      }
    } /* end while solver */
  }

  free(loop->spatialCheckpoint);
  loop->spatialCheckpoint = NULL;
  free(loop->eventCheckpoint);
  loop->eventCheckpoint = NULL;
  loop->eventCheckpointCapacity = 0;
  fmtClose(&loop->fmt);

  if (omc_flag[FLAG_STEADY_STATE] && !loop->steadyStateReached) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "Steady state has not been reached.\nThis may be due to too restrictive relative tolerance (%g) or short stopTime (%g).", steadyStateTol, simInfo->stopTime);
  }

  return retValue;
}

#endif /* OMC_RUST_SIMULATION_RUNTIME */
