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

#include <float.h>
#include <string.h>
#include <setjmp.h>

#include "openmodelica.h"
#include "openmodelica_func.h"
#include "simulation_data.h"

#include "util/omc_error.h"
#include "util/omc_file.h"
#include "util/omc_str_utils.h"
#include "gc/omc_gc.h"
#include "util/read_csv.h"
#include "util/libcsv.h"
#include "util/read_matlab4.h"

#include "simulation/simulation_runtime.h"
#include "simulation/solver/solver_main.h"
#include "simulation/solver/model_help.h"
#include "simulation/options.h"

static inline void externalInputallocate2(DATA* data, const char *filename);

int externalInputallocate(DATA* data)
{
  int i, j;
  const char * csv_input_file_opt = NULL;
  char * csv_input_file = NULL;

  csv_input_file_opt = (char*)omc_flagValue[FLAG_INPUT_CSV];
  if(!csv_input_file_opt) {
    data->simulationInfo->external_input.active = 0;
    return 0;
  }

  // If '-inputPath' is specified, prefix the csv input file name with that path.
  if (omc_flag[FLAG_INPUT_PATH]) {
    csv_input_file = omc_asprintf("%s/%s", omc_flagValue[FLAG_INPUT_PATH], csv_input_file_opt);
  }

  externalInputallocate2(data, csv_input_file ? csv_input_file : csv_input_file_opt);
  free(csv_input_file);

  if(OMC_ACTIVE_STREAM(OMC_LOG_SIMULATION))
  {
    printf("\nExternal Input");
    printf("\n========================================================");
    for(i = 0; i < data->simulationInfo->external_input.n; ++i){
      printf("\nInput: t=%f   \t", data->simulationInfo->external_input.t[i]);
      for(j = 0; j < data->modelData->nInputVars; ++j){
        printf("u%d(t)= %f \t",j+1,data->simulationInfo->external_input.u[i][j]);
      }
    }
    printf("\n========================================================\n");
  }

  data->simulationInfo->external_input.i = 0;
  return 0;
}



/* Whether name is the variable var or an element of it. */
static int isElementOf(const char *name, const char *var)
{
  const size_t n = strlen(var);
  return 0 == strncmp(name, var, n) && (name[n] == '\0' || name[n] == '[');
}

static modelica_boolean isDiscreteInput(const MODEL_DATA *mData, const char *name)
{
  long i;
  for (i = 0; i < mData->nVariablesIntegerArray; ++i) {
    if (isElementOf(name, mData->integerVarsData[i].info.name)) return 1;
  }
  for (i = 0; i < mData->nVariablesBooleanArray; ++i) {
    if (isElementOf(name, mData->booleanVarsData[i].info.name)) return 1;
  }
  return 0;
}

static void findInputEvents(EXTERNAL_INPUT *input, int nu)
{
  modelica_integer i;
  int j;
  input->eventTimes = (modelica_real*)calloc(input->n+1, sizeof(modelica_real));
  input->nEvents = 0;
  for (i = 1; i < input->n; ++i) {
    for (j = 0; j < nu; ++j) {
      if (input->kind[j] == EXTERNAL_INPUT_DISCRETE && input->u[i][j] != input->u[i-1][j]) {
        input->eventTimes[input->nEvents++] = input->t[i];
        break;
      }
    }
  }
}

void externalInputallocate2(DATA* data, const char *filename){
  int i, j, k;
  struct csv_data *res = read_csv(filename);
  char ** names;
  int * indx;
  const int nu = data->modelData->nInputVars;

  if (NULL == res) {
    fprintf(stderr, "Failed to read CSV-file %s", filename);
    EXIT(1);
  }

  data->modelData->nInputVars = nu;
  data->simulationInfo->external_input.n = res->numsteps;
  data->simulationInfo->external_input.N = data->simulationInfo->external_input.n;

  data->simulationInfo->external_input.u = (modelica_real**)calloc(data->simulationInfo->external_input.n+1, sizeof(modelica_real*));

  names = (char**)malloc(nu * sizeof(char*));

  /* One value per scalar input. */
  for(i = 0; i<data->simulationInfo->external_input.n; ++i){
    data->simulationInfo->external_input.u[i] = (modelica_real*)calloc(nu, sizeof(modelica_real));
  }

  data->simulationInfo->external_input.t = (modelica_real*)calloc(data->simulationInfo->external_input.n+1, sizeof(modelica_real));

  data->callback->inputNames(data, names);

  indx = (int*)malloc(nu*sizeof(int));
  for(i = 0; i < nu; ++i){
    indx[i] = -1;
    for(j = 0; j < res->numvars; ++j){
      if(strcmp(names[i], res->variables[j]) == 0){
        indx[i] = j;
        break;
      }
    }
  }

  data->simulationInfo->external_input.kind = (int*)calloc(nu, sizeof(int));
  for(i = 0; i < nu; ++i){
    if(indx[i] != -1){
      data->simulationInfo->external_input.kind[i] = isDiscreteInput(data->modelData, names[i]) ? EXTERNAL_INPUT_DISCRETE : EXTERNAL_INPUT_REAL;
    }
  }

  for(i = 0, k= 0; i < data->simulationInfo->external_input.n; ++i)
    data->simulationInfo->external_input.t[i] = res->data[k++];

  for(j = 0; j < nu; ++j){
    if(indx[j] != -1){
      k = (indx[j])*data->simulationInfo->external_input.n;
      for(i = 0; i < data->simulationInfo->external_input.n; ++i){
        data->simulationInfo->external_input.u[i][j] = res->data[k++];
      }
    }
  }

  findInputEvents(&data->simulationInfo->external_input, nu);

  omc_free_csv_reader(res);
  free(names);
  free(indx);
  data->simulationInfo->external_input.active = data->simulationInfo->external_input.n > 0;
}

int externalInputFree(DATA* data)
{
  if(data->simulationInfo->external_input.active){
    int j;

    free(data->simulationInfo->external_input.t);
    for(j = 0; j < data->simulationInfo->external_input.N; ++j)
      free(data->simulationInfo->external_input.u[j]);
    free(data->simulationInfo->external_input.u);
    free(data->simulationInfo->external_input.kind);
    free(data->simulationInfo->external_input.eventTimes);
    data->simulationInfo->external_input.active = 0;
  }
  return 0;
}


/* Sets the inputs of one kind to the values of a row. */
static void setInputs(DATA* data, EXTERNAL_INPUT_KIND kind, modelica_integer row)
{
  const EXTERNAL_INPUT *input = &data->simulationInfo->external_input;
  int i;
  for(i = 0; i < data->modelData->nInputVars; ++i){
    if(input->kind[i] == kind) data->simulationInfo->inputVars[i] = input->u[row][i];
  }
}

/* Sets the Real inputs with linear interpolation between the rows of the file. */
int externalInputUpdate(DATA* data)
{
  EXTERNAL_INPUT *input = &data->simulationInfo->external_input;
  double u1, u2;
  double t, t1, t2;
  long double dt;
  int i;

  if(!input->active){
    return -1;
  }
  if(input->n < 2){
    setInputs(data, EXTERNAL_INPUT_REAL, 0);
    return 1;
  }

  t = data->localData[0]->timeValue;
  while(input->i > 0 && t < input->t[input->i]){
    --input->i;
  }
  while(t > input->t[input->i+1] && input->i+1 < input->n-1){
    ++input->i;
  }
  t1 = input->t[input->i];
  t2 = input->t[input->i+1];

  if(t == t2 || t1 == t2){
    setInputs(data, EXTERNAL_INPUT_REAL, input->i+1);
    return 1;
  }else if(t == t1){
    setInputs(data, EXTERNAL_INPUT_REAL, input->i);
    return 1;
  }

  dt = t2 - t1;
  for(i = 0; i < data->modelData->nInputVars; ++i){
    if(input->kind[i] != EXTERNAL_INPUT_REAL) continue;
    u1 = input->u[input->i][i];
    u2 = input->u[input->i+1][i];

    if(u1 != u2){
      data->simulationInfo->inputVars[i] =  (u1*(dt+t1-t)+(t-t1)*u2)/dt;
    }else{
      data->simulationInfo->inputVars[i] = u1;
    }
  }
 return 0;
}

/* Index of the first element of the ascending t that is greater than time, n if there is none. */
static modelica_integer upperBound(const modelica_real *t, modelica_integer n, double time)
{
  modelica_integer lo = 0;
  while(lo < n){
    const modelica_integer mid = lo + (n - lo)/2;
    if(t[mid] <= time) lo = mid + 1; else n = mid;
  }
  return lo;
}

/* Sets all inputs to their right limit, and the time of the next change of a discrete
 * input, which is constant between the rows. Only for the initialization and for events. */
int externalInputEvent(DATA* data)
{
  EXTERNAL_INPUT *input = &data->simulationInfo->external_input;
  modelica_integer row, event;
  double t;

  if(!input->active){
    return -1;
  }

  t = data->localData[0]->timeValue;
  row = upperBound(input->t, input->n, t);
  row = row > 0 ? row - 1 : 0;
  event = upperBound(input->eventTimes, input->nEvents, t);
  input->nextEventTime = event < input->nEvents ? input->eventTimes[event] : DBL_MAX;
  setInputs(data, EXTERNAL_INPUT_DISCRETE, row);
  input->i = row < input->n-1 || row == 0 ? row : row - 1;
  externalInputUpdate(data);
  return 0;
}
