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

/* The part of a generated model that is the same for every model: the
 * simulation loop of perform_simulation.c.inc and the body of the generated
 * main(). A model whose code is not C calls omc_model_main() from its main()
 * and names omc_performSimulation and omc_updateContinuousSystem in its
 * callbacks. */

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
#include "arrayIndex.h"

#define prefixedName_performSimulation omc_performSimulation
#define prefixedName_updateContinuousSystem omc_loop_updateContinuousSystem
#include "solver/perform_simulation.c.inc"

/* The include defines this function for its own file only. */
void omc_updateContinuousSystem(DATA *data, threadData_t *threadData)
{
  omc_loop_updateContinuousSystem(data, threadData);
}

static int rml_execution_failed(void)
{
  fflush(NULL);
  fprintf(stderr, "Execution failed!\n");
  fflush(NULL);
  return 1;
}

int omc_model_main(int argc, char **argv, void (*setupDataStruc)(DATA*, threadData_t*), int daeMode, int measureTime,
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
  omc_throw = omc_throw_simulation;

  int res;
  DATA data;
  MODEL_DATA modelData;
  SIMULATION_INFO simInfo;
  data.modelData = &modelData;
  data.simulationInfo = &simInfo;
  measure_time_flag = measureTime;
  compiledInDAEMode = daeMode;
  OMC_INIT(0);
  omc_alloc_interface.init();
  {
    OMC_TRY_TOP()

    OMC_TRY_STACK()

    setupDataStruc(&data, threadData);
    res = _main_initRuntimeAndSimulation(argc, argv, &data, threadData);
    if(res == 0) {
      if (omc_flag[FLAG_MOO_OPTIMIZATION]) {
        res = _main_OptimizationRuntime(argc, argv, &data, threadData);
      } else {
        if (parmodInit) {
          int numThreads = omc_flag[FLAG_PARMODNUMTHREADS] ? atoi(omc_flagValue[FLAG_PARMODNUMTHREADS]) : 0;
          parmodInit(&data, threadData, numThreads);
        }
        res = _main_SimulationRuntime(argc, argv, &data, threadData);
      }
    }

    OMC_ELSE()
    rml_execution_failed();
    fprintf(stderr, "Stack overflow detected and was not caught.\nSend us a bug report at https://trac.openmodelica.org/OpenModelica/newticket\n    Include the following trace:\n");
    printStacktraceMessages();
    fflush(NULL);
    return 1;
    OMC_CATCH_STACK()

    OMC_CATCH_TOP(return rml_execution_failed());
  }

  if (parmodDone) {
    parmodDone();
  }
  fflush(NULL);
  return res;
}
