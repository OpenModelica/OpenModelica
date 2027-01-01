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

#include "simulation_result_rust.h"

#include "omc_result.h"
#include "gc/omc_gc.h"
#include "util/omc_error.h"
#include "util/rtclock.h"
#include "simulation/arrayIndex.h"
#include "simulation/options.h"

#include <stdlib.h>
#include <string.h>

/* A kept array variable: where its scalars start in the runtime's value array
 * and how many there are. Rows are filled from these in signal order. */
struct block { size_t start; size_t len; };

/* The kept variables of one type. */
struct blocks
{
  struct block *block;
  size_t n;
  long *column;                             /* first row column of each array variable, -1 if not kept; for its aliases */
};

/* A variable that the filter drops still needs a column (without a name) if an
 * alias of it is in the result file. */
#define NEED_ALIAS_TARGETS(blocks, aliases, nAliases) \
  do { \
    for (long i = 0; i < (nAliases); i++) { \
      if (!(aliases)[i].filterOutput && (aliases)[i].aliasType == ALIAS_TYPE_VARIABLE) { \
        (blocks).column[(aliases)[i].nameID] = 0; \
      } \
    } \
  } while (0)

struct rust_result_data
{
  omc_result_writer *writer;
  omc_result_signal *signals;               /* own their names; the other strings are those of the MODEL_DATA */
  size_t nSignals;
  size_t maxSignals;
  int *columnTypes;
  double *row;
  size_t nColumns;
  struct blocks reals, ints, bools, strs;
  size_t nSensitivities;
};

static void *allocate(size_t n, size_t size)
{
  return mmc_check_out_of_memory(calloc(n > 0 ? n : 1, size));
}

static const char *mmcString(const modelica_string *s)
{
  return *s ? omc_string_data(*s) : "";
}

/* A String value travels in the row (or params) as its interned id. */
static double internString(modelica_string s)
{
  return omc_result_intern(mmcString(&s));
}

/* Adds `s` once for each scalar of the variable. The scalars of a column signal
 * have consecutive columns, the first one is s.column. */
static void addSignals(struct rust_result_data *d, const DIMENSION_INFO *dimension, modelica_boolean isStateDerivative, omc_result_signal s)
{
  const char *name = s.name;
  const size_t n = dimension ? dimension->scalar_length : 1;
  /* 21: a subscript and its separator */
  const size_t size = strlen(name) + (dimension ? 21 * dimension->numberOfDimensions : 0) + 3;
  size_t i;

  if (d->nSignals + n > d->maxSignals) {
    d->maxSignals = 2 * (d->nSignals + n);
    d->signals = (omc_result_signal*) mmc_check_out_of_memory(realloc(d->signals, d->maxSignals * sizeof(omc_result_signal)));
  }
  if (s.type != OMC_RESULT_TYPE_REAL) {
    s.discrete = 1;
  }
  for (i = 0; i < n; i++) {
    char *elementName = (char*) allocate(size, 1);
    printArrayElementName(elementName, size, name, dimension, i, isStateDerivative);
    s.name = elementName;
    d->signals[d->nSignals++] = s;
    if (s.kind == OMC_RESULT_KIND_COLUMN) {
      s.column++;
    }
  }
}

static omc_result_signal withEnumeration(const ENUMERATION_TYPE *enumeration, omc_result_signal s)
{
  if (enumeration) {
    s.declared_type = enumeration->name;
    s.literals = (const char *const *) enumeration->literals;
    s.n_literals = enumeration->nLiterals;
  }
  return s;
}

static long addColumn(struct rust_result_data *d, int type)
{
  d->columnTypes[d->nColumns] = type;
  return d->nColumns++;
}

static void initBlocks(struct blocks *blocks, size_t nArrayVariables)
{
  size_t i;

  blocks->block = (struct block*) allocate(nArrayVariables, sizeof(struct block));
  blocks->column = (long*) allocate(nArrayVariables, sizeof(long));
  for (i = 0; i < nArrayVariables; i++) {
    blocks->column[i] = -1;
  }
}

/* Adds the row columns of a kept array variable and returns the first one. */
static long addBlock(struct rust_result_data *d, struct blocks *blocks, int type, long variable, size_t start, size_t len)
{
  const long column = d->nColumns;
  size_t k;

  blocks->block[blocks->n].start = start;
  blocks->block[blocks->n++].len = len;
  blocks->column[variable] = column;
  for (k = 0; k < len; k++) {
    addColumn(d, type);
  }
  return column;
}

static void freeBlocks(struct blocks *blocks)
{
  free(blocks->block);
  free(blocks->column);
}

void rust_result_init(simulation_result *self, DATA *data, threadData_t *threadData)
{
  const MODEL_DATA *mData = data->modelData;
  const SIMULATION_INFO *sInfo = data->simulationInfo;
  struct rust_result_data *d = (struct rust_result_data*) allocate(1, sizeof(struct rust_result_data));
  /* The discrete Reals are the tail of realVarsData. */
  const long firstDiscreteReal = mData->nVariablesRealArray - mData->nDiscreteRealArray;
  long i, column;

  self->storage = d;
  /* 3: time, $cpuTime and $solverSteps */
  d->columnTypes = (int*) allocate(3 + mData->nVariablesReal + mData->nSensitivityVars + mData->nVariablesInteger
                                   + mData->nVariablesBoolean + mData->nVariablesString, sizeof(int));
  initBlocks(&d->reals, mData->nVariablesRealArray);
  initBlocks(&d->ints, mData->nVariablesIntegerArray);
  initBlocks(&d->bools, mData->nVariablesBooleanArray);
  initBlocks(&d->strs, mData->nVariablesStringArray);
  NEED_ALIAS_TARGETS(d->reals, mData->realAlias, mData->nAliasRealArray);
  NEED_ALIAS_TARGETS(d->ints, mData->integerAlias, mData->nAliasIntegerArray);
  NEED_ALIAS_TARGETS(d->bools, mData->booleanAlias, mData->nAliasBooleanArray);
  NEED_ALIAS_TARGETS(d->strs, mData->stringAlias, mData->nAliasStringArray);

  /* Row layout: time, $cpuTime, $solverSteps, kept reals, sensitivities, kept
   * integers, kept booleans, kept strings (as interned ids). */
  addColumn(d, OMC_RESULT_TYPE_REAL);
  addSignals(d, NULL, FALSE, (omc_result_signal) {
    .name = "time", .description = "Simulation time", .unit = "s",
    .type = OMC_RESULT_TYPE_REAL, .kind = OMC_RESULT_KIND_TIME});
  if (self->cpuTime) {
    column = addColumn(d, OMC_RESULT_TYPE_REAL);
    addSignals(d, NULL, FALSE, (omc_result_signal) {
      .name = "$cpuTime", .description = "cpu time", .unit = "s",
      .type = OMC_RESULT_TYPE_REAL, .kind = OMC_RESULT_KIND_COLUMN, .column = column});
  }
  if (omc_flag[FLAG_SOLVER_STEPS]) {
    column = addColumn(d, OMC_RESULT_TYPE_REAL);
    addSignals(d, NULL, FALSE, (omc_result_signal) {
      .name = "$solverSteps", .description = "number of steps taken by the integrator",
      .type = OMC_RESULT_TYPE_REAL, .kind = OMC_RESULT_KIND_COLUMN, .column = column});
  }
  for (i = 0; i < mData->nVariablesRealArray; i++) {
    const STATIC_REAL_DATA *v = &mData->realVarsData[i];
    const modelica_boolean isStateDerivative = mData->nStatesArray <= i && i < 2 * mData->nStatesArray;
    if (v->filterOutput && d->reals.column[i] < 0) continue;
    column = addBlock(d, &d->reals, OMC_RESULT_TYPE_REAL, i, sInfo->realVarsIndex[i], v->dimension.scalar_length);
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, isStateDerivative, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .unit = mmcString(&v->attribute.unit), .display_unit = mmcString(&v->attribute.displayUnit),
      .type = OMC_RESULT_TYPE_REAL, .discrete = i >= firstDiscreteReal, .kind = OMC_RESULT_KIND_COLUMN, .column = column,
      .unvarying = v->time_unvarying, .relative_quantity = v->attribute.relativeQuantity});
  }
  if (omc_flag[FLAG_IDAS]) {
    for (i = mData->nSensitivityParamVars; i < mData->nSensitivityVars; i++) {
      const VAR_INFO *info = &mData->realSensitivityData[i].info;
      column = addColumn(d, OMC_RESULT_TYPE_REAL);
      addSignals(d, NULL, FALSE, (omc_result_signal) {
        .name = info->name, .description = info->comment,
        .type = OMC_RESULT_TYPE_REAL, .kind = OMC_RESULT_KIND_COLUMN, .column = column});
      d->nSensitivities++;
    }
  }
  for (i = 0; i < mData->nVariablesIntegerArray; i++) {
    const STATIC_INTEGER_DATA *v = &mData->integerVarsData[i];
    if (v->filterOutput && d->ints.column[i] < 0) continue;
    column = addBlock(d, &d->ints, OMC_RESULT_TYPE_INTEGER, i, sInfo->integerVarsIndex[i], v->dimension.scalar_length);
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, FALSE, withEnumeration(v->enumeration, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .type = OMC_RESULT_TYPE_INTEGER, .kind = OMC_RESULT_KIND_COLUMN, .column = column, .unvarying = v->time_unvarying}));
  }
  for (i = 0; i < mData->nVariablesBooleanArray; i++) {
    const STATIC_BOOLEAN_DATA *v = &mData->booleanVarsData[i];
    if (v->filterOutput && d->bools.column[i] < 0) continue;
    column = addBlock(d, &d->bools, OMC_RESULT_TYPE_BOOLEAN, i, sInfo->booleanVarsIndex[i], v->dimension.scalar_length);
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, FALSE, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .type = OMC_RESULT_TYPE_BOOLEAN, .kind = OMC_RESULT_KIND_COLUMN, .column = column, .unvarying = v->time_unvarying});
  }
  for (i = 0; i < mData->nVariablesStringArray; i++) {
    const STATIC_STRING_DATA *v = &mData->stringVarsData[i];
    if (v->filterOutput && d->strs.column[i] < 0) continue;
    column = addBlock(d, &d->strs, OMC_RESULT_TYPE_STRING, i, sInfo->stringVarsIndex[i], v->dimension.scalar_length);
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, FALSE, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .type = OMC_RESULT_TYPE_STRING, .kind = OMC_RESULT_KIND_COLUMN, .column = column, .unvarying = v->time_unvarying});
  }
  d->row = (double*) allocate(d->nColumns, sizeof(double));

  /* Parameter values are read when the file is opened, after initialization. */
  for (i = 0; i < mData->nParametersRealArray; i++) {
    const STATIC_REAL_DATA *v = &mData->realParameterData[i];
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, FALSE, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .unit = mmcString(&v->attribute.unit), .display_unit = mmcString(&v->attribute.displayUnit),
      .type = OMC_RESULT_TYPE_REAL, .kind = OMC_RESULT_KIND_PARAMETER, .relative_quantity = v->attribute.relativeQuantity});
  }
  for (i = 0; i < mData->nParametersIntegerArray; i++) {
    const STATIC_INTEGER_DATA *v = &mData->integerParameterData[i];
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, FALSE, withEnumeration(v->enumeration, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .type = OMC_RESULT_TYPE_INTEGER, .kind = OMC_RESULT_KIND_PARAMETER}));
  }
  for (i = 0; i < mData->nParametersBooleanArray; i++) {
    const STATIC_BOOLEAN_DATA *v = &mData->booleanParameterData[i];
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, FALSE, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .type = OMC_RESULT_TYPE_BOOLEAN, .kind = OMC_RESULT_KIND_PARAMETER});
  }
  for (i = 0; i < mData->nParametersStringArray; i++) {
    const STATIC_STRING_DATA *v = &mData->stringParameterData[i];
    if (v->filterOutput) continue;
    addSignals(d, &v->dimension, FALSE, (omc_result_signal) {
      .name = v->info.name, .description = v->info.comment,
      .type = OMC_RESULT_TYPE_STRING, .kind = OMC_RESULT_KIND_PARAMETER});
  }

  /* Aliases share their target's column (or repeat its parameter value). */
  for (i = 0; i < mData->nAliasRealArray; i++) {
    const DATA_REAL_ALIAS *a = &mData->realAlias[i];
    omc_result_signal s = {
      .name = a->info.name, .description = a->info.comment, .unit = mmcString(&a->unit), .display_unit = mmcString(&a->displayUnit),
      .type = OMC_RESULT_TYPE_REAL, .negate = a->negate ? OMC_RESULT_NEGATE_ARITHMETIC : OMC_RESULT_NEGATE_NONE,
      .alias = 1, .relative_quantity = a->relativeQuantity};
    if (a->filterOutput) continue;
    switch (a->aliasType) {
    case ALIAS_TYPE_VARIABLE: {
      const STATIC_REAL_DATA *v = &mData->realVarsData[a->nameID];
      s.kind = OMC_RESULT_KIND_COLUMN;
      s.column = d->reals.column[a->nameID];
      s.discrete = a->nameID >= firstDiscreteReal;
      s.unvarying = v->time_unvarying;
      addSignals(d, &v->dimension, mData->nStatesArray <= a->nameID && a->nameID < 2 * mData->nStatesArray, s);
      break;
    }
    case ALIAS_TYPE_PARAMETER:
      s.kind = OMC_RESULT_KIND_PARAMETER;
      addSignals(d, &mData->realParameterData[a->nameID].dimension, FALSE, s);
      break;
    case ALIAS_TYPE_TIME:
      s.kind = OMC_RESULT_KIND_TIME;
      if (!s.unit[0]) s.unit = "s";
      addSignals(d, NULL, FALSE, s);
      break;
    default:
      raiseStreamPrint(threadData, "rust_result_init: Unknown alias type for real alias.");
      return;
    }
  }
  for (i = 0; i < mData->nAliasIntegerArray; i++) {
    const DATA_INTEGER_ALIAS *a = &mData->integerAlias[i];
    const STATIC_INTEGER_DATA *v;
    omc_result_signal s = {
      .name = a->info.name, .description = a->info.comment,
      .type = OMC_RESULT_TYPE_INTEGER, .negate = a->negate ? OMC_RESULT_NEGATE_ARITHMETIC : OMC_RESULT_NEGATE_NONE, .alias = 1};
    if (a->filterOutput) continue;
    switch (a->aliasType) {
    case ALIAS_TYPE_VARIABLE:
      v = &mData->integerVarsData[a->nameID];
      s.kind = OMC_RESULT_KIND_COLUMN;
      s.column = d->ints.column[a->nameID];
      s.unvarying = v->time_unvarying;
      break;
    case ALIAS_TYPE_PARAMETER:
      v = &mData->integerParameterData[a->nameID];
      s.kind = OMC_RESULT_KIND_PARAMETER;
      break;
    default:
      raiseStreamPrint(threadData, "rust_result_init: Unknown alias type for integer alias.");
      return;
    }
    addSignals(d, &v->dimension, FALSE, withEnumeration(v->enumeration, s));
  }
  for (i = 0; i < mData->nAliasBooleanArray; i++) {
    const DATA_BOOLEAN_ALIAS *a = &mData->booleanAlias[i];
    const STATIC_BOOLEAN_DATA *v;
    omc_result_signal s = {
      .name = a->info.name, .description = a->info.comment,
      .type = OMC_RESULT_TYPE_BOOLEAN, .negate = a->negate ? OMC_RESULT_NEGATE_LOGICAL : OMC_RESULT_NEGATE_NONE, .alias = 1};
    if (a->filterOutput) continue;
    switch (a->aliasType) {
    case ALIAS_TYPE_VARIABLE:
      v = &mData->booleanVarsData[a->nameID];
      s.kind = OMC_RESULT_KIND_COLUMN;
      s.column = d->bools.column[a->nameID];
      s.unvarying = v->time_unvarying;
      break;
    case ALIAS_TYPE_PARAMETER:
      v = &mData->booleanParameterData[a->nameID];
      s.kind = OMC_RESULT_KIND_PARAMETER;
      break;
    default:
      raiseStreamPrint(threadData, "rust_result_init: Unknown alias type for boolean alias.");
      return;
    }
    addSignals(d, &v->dimension, FALSE, s);
  }
  for (i = 0; i < mData->nAliasStringArray; i++) {
    const DATA_STRING_ALIAS *a = &mData->stringAlias[i];
    const STATIC_STRING_DATA *v;
    omc_result_signal s = {
      .name = a->info.name, .description = a->info.comment, .type = OMC_RESULT_TYPE_STRING, .alias = 1};
    if (a->filterOutput) continue;
    switch (a->aliasType) {
    case ALIAS_TYPE_VARIABLE:
      v = &mData->stringVarsData[a->nameID];
      s.kind = OMC_RESULT_KIND_COLUMN;
      s.column = d->strs.column[a->nameID];
      s.unvarying = v->time_unvarying;
      break;
    case ALIAS_TYPE_PARAMETER:
      v = &mData->stringParameterData[a->nameID];
      s.kind = OMC_RESULT_KIND_PARAMETER;
      break;
    default:
      raiseStreamPrint(threadData, "rust_result_init: Unknown alias type for string alias.");
      return;
    }
    addSignals(d, &v->dimension, FALSE, s);
  }
}

static void fillRow(struct rust_result_data *d, simulation_result *self, DATA *data)
{
  const SIMULATION_INFO *sInfo = data->simulationInfo;
  const SIMULATION_DATA *local = data->localData[0];
  size_t cur = 0, i, k;
  d->row[cur++] = local->timeValue;
  if (self->cpuTime) {
    rt_accumulate(SIM_TIMER_TOTAL);
    d->row[cur++] = rt_accumulated(SIM_TIMER_TOTAL);
    rt_tick(SIM_TIMER_TOTAL);
  }
  if (omc_flag[FLAG_SOLVER_STEPS]) {
    d->row[cur++] = sInfo->solverSteps;
  }
  for (i = 0; i < d->reals.n; i++) {
    const struct block b = d->reals.block[i];
    for (k = 0; k < b.len; k++) d->row[cur++] = local->realVars[b.start + k];
  }
  for (i = 0; i < d->nSensitivities; i++) {
    d->row[cur++] = sInfo->sensitivityMatrix[i];
  }
  for (i = 0; i < d->ints.n; i++) {
    const struct block b = d->ints.block[i];
    for (k = 0; k < b.len; k++) d->row[cur++] = local->integerVars[b.start + k];
  }
  for (i = 0; i < d->bools.n; i++) {
    const struct block b = d->bools.block[i];
    for (k = 0; k < b.len; k++) d->row[cur++] = local->booleanVars[b.start + k];
  }
  for (i = 0; i < d->strs.n; i++) {
    const struct block b = d->strs.block[i];
    for (k = 0; k < b.len; k++) d->row[cur++] = internString(local->stringVars[b.start + k]);
  }
}

/* The parameter values in signal order (an alias of a parameter repeats it). */
static double *getParams(const struct rust_result_data *d, DATA *data, size_t *nParams)
{
  const MODEL_DATA *mData = data->modelData;
  const SIMULATION_INFO *sInfo = data->simulationInfo;
  double *params;
  size_t n = 0, k;
  long i;

  for (k = 0; k < d->nSignals; k++) {
    n += d->signals[k].kind == OMC_RESULT_KIND_PARAMETER;
  }
  params = (double*) allocate(n, sizeof(double));
  *nParams = n;
  n = 0;
  for (i = 0; i < mData->nParametersRealArray; i++) {
    if (mData->realParameterData[i].filterOutput) continue;
    for (k = 0; k < mData->realParameterData[i].dimension.scalar_length; k++)
      params[n++] = sInfo->realParameter[sInfo->realParamsIndex[i] + k];
  }
  for (i = 0; i < mData->nParametersIntegerArray; i++) {
    if (mData->integerParameterData[i].filterOutput) continue;
    for (k = 0; k < mData->integerParameterData[i].dimension.scalar_length; k++)
      params[n++] = sInfo->integerParameter[sInfo->integerParamsIndex[i] + k];
  }
  for (i = 0; i < mData->nParametersBooleanArray; i++) {
    if (mData->booleanParameterData[i].filterOutput) continue;
    for (k = 0; k < mData->booleanParameterData[i].dimension.scalar_length; k++)
      params[n++] = sInfo->booleanParameter[sInfo->booleanParamsIndex[i] + k];
  }
  for (i = 0; i < mData->nParametersStringArray; i++) {
    if (mData->stringParameterData[i].filterOutput) continue;
    for (k = 0; k < mData->stringParameterData[i].dimension.scalar_length; k++)
      params[n++] = internString(sInfo->stringParameter[sInfo->stringParamsIndex[i] + k]);
  }
  for (i = 0; i < mData->nAliasRealArray; i++) {
    const DATA_REAL_ALIAS *a = &mData->realAlias[i];
    if (a->filterOutput || a->aliasType != ALIAS_TYPE_PARAMETER) continue;
    for (k = 0; k < mData->realParameterData[a->nameID].dimension.scalar_length; k++)
      params[n++] = sInfo->realParameter[sInfo->realParamsIndex[a->nameID] + k];
  }
  for (i = 0; i < mData->nAliasIntegerArray; i++) {
    const DATA_INTEGER_ALIAS *a = &mData->integerAlias[i];
    if (a->filterOutput || a->aliasType != ALIAS_TYPE_PARAMETER) continue;
    for (k = 0; k < mData->integerParameterData[a->nameID].dimension.scalar_length; k++)
      params[n++] = sInfo->integerParameter[sInfo->integerParamsIndex[a->nameID] + k];
  }
  for (i = 0; i < mData->nAliasBooleanArray; i++) {
    const DATA_BOOLEAN_ALIAS *a = &mData->booleanAlias[i];
    if (a->filterOutput || a->aliasType != ALIAS_TYPE_PARAMETER) continue;
    for (k = 0; k < mData->booleanParameterData[a->nameID].dimension.scalar_length; k++)
      params[n++] = sInfo->booleanParameter[sInfo->booleanParamsIndex[a->nameID] + k];
  }
  for (i = 0; i < mData->nAliasStringArray; i++) {
    const DATA_STRING_ALIAS *a = &mData->stringAlias[i];
    if (a->filterOutput || a->aliasType != ALIAS_TYPE_PARAMETER) continue;
    for (k = 0; k < mData->stringParameterData[a->nameID].dimension.scalar_length; k++)
      params[n++] = internString(sInfo->stringParameter[sInfo->stringParamsIndex[a->nameID] + k]);
  }
  return params;
}

static void openWriter(struct rust_result_data *d, simulation_result *self, DATA *data, threadData_t *threadData)
{
  size_t nParams;
  double *params = getParams(d, data, &nParams);
  char *error = NULL;

  fillRow(d, self, data);
  d->writer = omc_result_writer_open(self->filename, data->simulationInfo->outputFormat,
                                     d->signals, d->nSignals,
                                     d->columnTypes, d->nColumns,
                                     params, nParams,
                                     d->row, data->simulationInfo->startTime, data->simulationInfo->stopTime,
                                     omc_flag[FLAG_SINGLE_PRECISION] ? 1 : 0,
                                     omc_flag[FLAG_MAT_SYNC] ? atoi(omc_flagValue[FLAG_MAT_SYNC]) : 0, &error);
  free(params);
  if (!d->writer) {
    raiseStreamPrint(threadData, "Error opening result file %s: %s", self->filename, error ? error : "unknown error");
    omc_result_free_string(error);
  }
}

/* Called once initialization is done: parameters and the time-invariant
 * variables have their final values, so the file is opened here. */
void rust_result_writeParameterData(simulation_result *self, DATA *data, threadData_t *threadData)
{
  struct rust_result_data *d = (struct rust_result_data *)self->storage;
  rt_tick(SIM_TIMER_OUTPUT);
  if (!d->writer) {
    openWriter(d, self, data, threadData);
  }
  rt_accumulate(SIM_TIMER_OUTPUT);
}

void rust_result_emit(simulation_result *self, DATA *data, threadData_t *threadData)
{
  struct rust_result_data *d = (struct rust_result_data *)self->storage;
  rt_tick(SIM_TIMER_OUTPUT);
  if (!d->writer) {
    openWriter(d, self, data, threadData);
  }
  fillRow(d, self, data);
  omc_result_writer_emit(d->writer, d->row);
  rt_accumulate(SIM_TIMER_OUTPUT);
}

void rust_result_free(simulation_result *self, DATA *data, threadData_t *threadData)
{
  struct rust_result_data *d = (struct rust_result_data *)self->storage;
  size_t i;

  if (!d) {
    return;
  }
  rt_tick(SIM_TIMER_OUTPUT);
  if (d->writer && !omc_result_writer_close(d->writer)) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "Writing the result file %s failed.", self->filename);
  }
  for (i = 0; i < d->nSignals; i++) {
    free((void*) d->signals[i].name);
  }
  free(d->signals);
  free(d->columnTypes);
  free(d->row);
  freeBlocks(&d->reals);
  freeBlocks(&d->ints);
  freeBlocks(&d->bools);
  freeBlocks(&d->strs);
  free(d);
  self->storage = NULL;
  rt_accumulate(SIM_TIMER_OUTPUT);
}
