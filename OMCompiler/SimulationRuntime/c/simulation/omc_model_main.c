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

/* The part of a generated model that is the same for every model: the
 * simulation loop of perform_simulation.c.inc and the body of the generated
 * main(). A model whose code is not C calls omc_model_main() from its main(),
 * or omc_model_session_start() if its host continues the run in steps, and
 * names omc_performSimulation and omc_updateContinuousSystem in its callbacks. */

#include "../openmodelica.h"
#include "../openmodelica_func.h"
#include "../simulation_data.h"
#include "simulation_info_json.h"
#include "simulation_runtime.h"
#include "../util/omc_error.h"
#include "jacobian_util.h"
#include "simulation_omc_assert.h"
#include "options.h"
#include "solver/model_help.h"
#include "solver/events.h"
#include "solver/solver_main.h"
#include "arrayIndex.h"

#define prefixedName_performSimulation omc_performSimulation
#define prefixedName_updateContinuousSystem omc_loop_updateContinuousSystem
#include "solver/perform_simulation.c.inc"

/* The include defines this function for its own file only. */
void omc_updateContinuousSystem(DATA *data, threadData_t *threadData)
{
  omc_loop_updateContinuousSystem(data, threadData);
}

/* A run of a model, from its setup to its exit code. */
typedef struct MODEL_RUN {
  int argc;
  char **argv;
  void (*setupDataStruc)(DATA*, threadData_t*);
  void (*parmodInit)(DATA*, threadData_t*, size_t);
  void (*parmodDone)(void);

  DATA data;
  MODEL_DATA modelData;
  SIMULATION_INFO simInfo;
  threadData_t threadData;
  SIMULATION_RUN simulation;
  modelica_boolean started;
  int exitCode;
} MODEL_RUN;

static void initModelRun(MODEL_RUN *run, int argc, char **argv, void (*setupDataStruc)(DATA*, threadData_t*), int daeMode, int measureTime,
                         void (*parmodInit)(DATA*, threadData_t*, size_t), void (*parmodDone)(void))
{
  /*
    Set the error functions to be used for simulation.
    The default value for them is 'functions' version. Change it here to 'simulation' versions
  */
  omc_assert = omc_assert_simulation;
  omc_assert_withEquationIndexes = omc_assert_simulation_withEquationIndexes;

  omc_assert_warning_withEquationIndexes = omc_assert_warning_simulation_withEquationIndexes;
  omc_assert_warning = omc_assert_warning_simulation;
  omc_terminate = omc_terminate_simulation;

  memset(run, 0, sizeof(*run));
  run->argc = argc;
  run->argv = argv;
  run->setupDataStruc = setupDataStruc;
  run->parmodInit = parmodInit;
  run->parmodDone = parmodDone;
  run->data.modelData = &run->modelData;
  run->data.simulationInfo = &run->simInfo;
  measure_time_flag = measureTime;
  compiledInDAEMode = daeMode;
  OMC_INIT(0);
  omc_alloc_interface.init();
}

/* Both return TRUE while the simulation runs; then run->exitCode is set. */
static modelica_boolean startModel(MODEL_RUN *run)
{
  DATA *data = &run->data;
  threadData_t *threadData = &run->threadData;

  run->started = TRUE;
  run->setupDataStruc(data, threadData);
  run->exitCode = _main_initRuntimeAndSimulation(run->argc, run->argv, data, threadData);
  if (run->exitCode) {
    return FALSE;
  }
  if (omc_flag[FLAG_MOO_OPTIMIZATION]) {
    run->exitCode = _main_OptimizationRuntime(run->argc, run->argv, data, threadData);
    return FALSE;
  }
  if (run->parmodInit) {
    int numThreads = omc_flag[FLAG_PARMODNUMTHREADS] ? atoi(omc_flagValue[FLAG_PARMODNUMTHREADS]) : 0;
    run->parmodInit(data, threadData, numThreads);
  }
  run->exitCode = startSimulationRun(&run->simulation, run->argc, run->argv, data, threadData);
  return !run->exitCode;
}

static modelica_boolean advanceModel(MODEL_RUN *run, double budget)
{
  if (advanceSimulationRun(&run->simulation, &run->data, &run->threadData, budget)) {
    return TRUE;
  }
  run->exitCode = run->simulation.retVal;
  return FALSE;
}

static int rml_execution_failed(void)
{
  fflush(NULL);
  fprintf(stderr, "Execution failed!\n");
  fflush(NULL);
  return 1;
}

/* Start the run, or continue it for budget seconds. */
static modelica_boolean stepModel(MODEL_RUN *run, double budget)
{
  threadData_t *threadData = &run->threadData;
  modelica_boolean running;

  run->exitCode = 1;
  {
    OMC_TRY_TOP_INTERNAL()

    OMC_TRY_STACK()

    running = run->started ? advanceModel(run, budget) : startModel(run);

    OMC_ELSE()
    rml_execution_failed();
    fprintf(stderr, "Stack overflow detected and was not caught.\nSend us a bug report at https://trac.openmodelica.org/OpenModelica/newticket\n    Include the following trace:\n");
    printStacktraceMessages();
    fflush(NULL);
    return FALSE;
    OMC_CATCH_STACK()

    OMC_CATCH_TOP(rml_execution_failed(); return FALSE);
  }

  if (running) {
    return TRUE;
  }
  if (run->parmodDone) {
    run->parmodDone();
  }
  fflush(NULL);
  return FALSE;
}

int omc_model_main(int argc, char **argv, void (*setupDataStruc)(DATA*, threadData_t*), int daeMode, int measureTime,
                   void (*parmodInit)(DATA*, threadData_t*, size_t), void (*parmodDone)(void))
{
  MODEL_RUN run;

  initModelRun(&run, argc, argv, setupDataStruc, daeMode, measureTime, parmodInit, parmodDone);
  while (stepModel(&run, INFINITY)) {}
  return run.exitCode;
}

static MODEL_RUN session;
static int sessionStatus = -1;

static int stepSession(double budget)
{
  if (stepModel(&session, budget)) {
    sessionStatus = 0;
  } else {
    sessionStatus = session.exitCode ? -1 : terminationTerminate ? 2 : 1;
  }
  return sessionStatus;
}

int omc_model_session_start(int argc, char **argv, void (*setupDataStruc)(DATA*, threadData_t*), int daeMode, int measureTime,
                            void (*parmodInit)(DATA*, threadData_t*, size_t), void (*parmodDone)(void))
{
  initModelRun(&session, argc, argv, setupDataStruc, daeMode, measureTime, parmodInit, parmodDone);
  return stepSession(INFINITY);
}

int omc_model_session_advance(double budgetMs)
{
  return sessionStatus ? sessionStatus : stepSession(1e-3 * budgetMs);
}
