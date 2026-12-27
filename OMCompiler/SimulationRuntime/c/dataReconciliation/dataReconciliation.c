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


/* Data reconciliation is in the Rust crate openmodelica_datarecon. This file
 * gives it the model. */

#include "dataReconciliation.h"

#include "omc_datarecon.h"
#include "gc/omc_gc.h"
#include "openmodelica_func.h"
#include "util/omc_error.h"
#include "util/utility.h"
#include "simulation/jacobian_util.h"
#include "simulation/options.h"
#include "simulation/simulation_input.h"

#include <stdlib.h>
#include <string.h>

struct reconciliationModel
{
  DATA *data;
  threadData_t *threadData;
  double *jacobian;
};

static int solve(void *model, const double *measured, size_t n)
{
  DATA *data = ((struct reconciliationModel*) model)->data;
  threadData_t *threadData = ((struct reconciliationModel*) model)->threadData;

  assertStreamReturn(threadData, n == (size_t) data->modelData->ndataReconVars, 0, "%zu measured values for %ld variables", n, data->modelData->ndataReconVars);
  memcpy(data->simulationInfo->datainputVars, measured, n * sizeof(double));
  /* sets the inputs, also for models without top level inputs */
  data->callback->data_function(data, threadData);
  data->callback->functionDAE(data, threadData);
  data->callback->setc_function(data, threadData);
  data->callback->setb_function(data, threadData);
  return !OMC_ERROR_RAISED();
}

static const double *getJacobian(void *model, int h, size_t *rows, size_t *cols)
{
  struct reconciliationModel *m = (struct reconciliationModel*) model;
  DATA *data = m->data;
  threadData_t *threadData = m->threadData;
  const int index = h ? data->callback->INDEX_JAC_H : data->callback->INDEX_JAC_F;
  JACOBIAN *jacobian = &data->simulationInfo->analyticJacobians[index];
  jacobianColumn_func_ptr column = h ? data->callback->functionJacH_column : data->callback->functionJacF_column;
  size_t i;

  if (index < 0) {
    return NULL;
  }
  if (h) {
    data->callback->initialAnalyticJacobianH(data, threadData, jacobian);
  } else {
    data->callback->initialAnalyticJacobianF(data, threadData, jacobian);
  }
  if (jacobian->sizeCols == 0) {
    return NULL;
  }
  *rows = jacobian->sizeRows;
  *cols = jacobian->sizeCols;
  free(m->jacobian);
  m->jacobian = (double*) mmc_check_out_of_memory(malloc((*rows * *cols + 1) * sizeof(double)));
  for (i = 0; i < *cols; i++) {
    jacobian->seedVars[i] = 1.0;
    column(data, threadData, jacobian, NULL);
    memcpy(m->jacobian + i * *rows, jacobian->resultVars, *rows * sizeof(double));
    jacobian->seedVars[i] = 0.0;
  }
  freeJacobian(jacobian);
  return m->jacobian;
}

static void logMessage(void *model, int level, const char *message)
{
  switch (level) {
    case OMC_DATARECON_ERROR:   errorStreamPrint(OMC_LOG_STDOUT, 0, "%s", message); break;
    case OMC_DATARECON_WARNING: warningStreamPrint(OMC_LOG_STDOUT, 0, "%s", message); break;
    default:                    infoStreamPrint(OMC_LOG_STDOUT, 0, "%s", message); break;
  }
}

static omc_datarecon_variable *getVariables(DATA *data, int (*getNames)(DATA*, char**), long n)
{
  const MODEL_DATA *mData = data->modelData;
  omc_datarecon_variable *variables = (omc_datarecon_variable*) mmc_check_out_of_memory(calloc(n + 1, sizeof(omc_datarecon_variable)));
  char **names = (char**) mmc_check_out_of_memory(calloc(n + 1, sizeof(char*)));
  long i, j;

  getNames(data, names);
  for (i = 0; i < n; i++) {
    variables[i].name = names[i];
    for (j = 0; j < mData->nVariablesRealArray; j++) {
      const STATIC_REAL_DATA *v = &mData->realVarsData[j];
      if (0 == strcmp(names[i], v->info.name)) {
        variables[i].display_unit = omc_string_data(v->attribute.displayUnit);
        variables[i].comment = v->info.comment;
        break;
      }
    }
  }
  free(names);
  return variables;
}

/* The path of the input file of a flag, which can be a modelica:// URI. */
static const char *getInputFile(threadData_t *threadData, const char *name)
{
  return name ? omc_string_data(OpenModelica_uriToFilename(omc_string_new(name))) : NULL;
}

/**
 * @brief Run the data reconciliation that the simulation flags select.
 *
 * @param data          Runtime data struct.
 * @param threadData    Thread data for error handling.
 * @param status        Result of the simulation. If it is not 0 only an error report is written.
 * @return int          0 on success, 1 on failure.
 */
int dataReconciliation(DATA *data, threadData_t *threadData, int status)
{
  const MODEL_DATA *mData = data->modelData;
  struct reconciliationModel m = {data, threadData, NULL};
  omc_datarecon_variable *measured = getVariables(data, data->callback->dataReconciliationInputNames, mData->ndataReconVars);
  omc_datarecon_variable *unmeasured = getVariables(data, data->callback->dataReconciliationUnmeasuredVariables, mData->nSetbVars);
  char *version = readOmcVersion(data->modelData, threadData);
  const omc_datarecon_info info = {
    .prefix = mData->modelFilePrefix,
    .model_name = mData->modelName,
    .model_file = mData->modelFileName,
    .model_dir = mData->modelDir,
    .version = version ? version : "unknown",
    .measured = measured,
    .n_measured = mData->ndataReconVars,
    .unmeasured = unmeasured,
    .n_unmeasured = mData->nSetbVars,
    .n_setc = mData->nSetcVars,
    .n_related_boundary = mData->nRelatedBoundaryConditions
  };
  const omc_datarecon_options options = {
    .reconcile = omc_flag[FLAG_DATA_RECONCILE],
    .boundary = omc_flag[FLAG_DATA_RECONCILE_BOUNDARY],
    .state = omc_flag[FLAG_DATA_RECONCILE_STATE],
    .log_jac = OMC_ACTIVE_STREAM(OMC_LOG_JAC),
    .sx = omc_flagValue[FLAG_DATA_RECONCILE_Sx],
    .sx_path = getInputFile(threadData, omc_flagValue[FLAG_DATA_RECONCILE_Sx]),
    .cx = omc_flagValue[FLAG_DATA_RECONCILE_Cx],
    .cx_path = getInputFile(threadData, omc_flagValue[FLAG_DATA_RECONCILE_Cx]),
    .eps = omc_flagValue[FLAG_DATA_RECONCILE_Eps],
    .input_path = omc_flagValue[FLAG_INPUT_PATH],
    .output_path = omc_flagValue[FLAG_OUTPUT_PATH]
  };
  const omc_datarecon_model model = {
    .model = &m,
    .solve = solve,
    .setc = data->simulationInfo->setcVars,
    .setb = data->simulationInfo->setbVars,
    .jacobian = getJacobian,
    .log = logMessage
  };
  int success = 0;

  if (status == 0) {
    success = omc_datarecon_run(&info, &options, &model);
  } else {
    omc_datarecon_report_run_failure(&info, &options, &model);
  }
  free(m.jacobian);
  free(measured);
  free(unmeasured);
  free(version);
  return success ? 0 : 1;
}
