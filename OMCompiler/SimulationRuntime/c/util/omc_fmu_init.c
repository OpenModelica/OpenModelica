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

#include "omc_fmu_init.h"

#include <float.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../gc/omc_gc.h"
#include "boolean_array.h"
#include "integer_array.h"
#include "omc_init_bin.h"
#include "omc_strdup.h"
#include "omc_string.h"
#include "real_array.h"
#include "string_array.h"
#include "varinfo.h"

#define NUM_ARRAYS 8

enum { ATTR_START, ATTR_MIN, ATTR_MAX, ATTR_NOMINAL };
enum { KIND_REAL, KIND_INTEGER, KIND_BOOLEAN, KIND_STRING };

static const int KIND_OF[NUM_ARRAYS] = {KIND_REAL, KIND_REAL, KIND_INTEGER, KIND_INTEGER, KIND_BOOLEAN, KIND_BOOLEAN, KIND_STRING, KIND_STRING};
/* The class types of each MODEL_DATA array: the Real variables are the states, derivatives and algebraics. */
static const int FIRST_CLASS[NUM_ARRAYS] = {OMC_INIT_BIN_REAL_STATE, OMC_INIT_BIN_REAL_PARAMETER,
                                            OMC_INIT_BIN_INTEGER_ALGEBRAIC, OMC_INIT_BIN_INTEGER_PARAMETER,
                                            OMC_INIT_BIN_BOOLEAN_ALGEBRAIC, OMC_INIT_BIN_BOOLEAN_PARAMETER,
                                            OMC_INIT_BIN_STRING_ALGEBRAIC, OMC_INIT_BIN_STRING_PARAMETER};
static const int LAST_CLASS[NUM_ARRAYS] = {OMC_INIT_BIN_REAL_ALGEBRAIC, OMC_INIT_BIN_REAL_PARAMETER,
                                           OMC_INIT_BIN_INTEGER_ALGEBRAIC, OMC_INIT_BIN_INTEGER_PARAMETER,
                                           OMC_INIT_BIN_BOOLEAN_ALGEBRAIC, OMC_INIT_BIN_BOOLEAN_PARAMETER,
                                           OMC_INIT_BIN_STRING_ALGEBRAIC, OMC_INIT_BIN_STRING_PARAMETER};

struct OMC_FMU_INIT {
  char *path;
  /* Kept from omc_fmu_init_load for the first omc_fmu_init_variables. */
  omc_init_bin bin;
  int loaded;
  double experiment[4];
  char *solver;
  char error[512];
};

/* What one variable is read into; NULL members are skipped. */
typedef struct TARGET {
  VAR_INFO *info;
  DIMENSION_INFO *dimension;
  base_array_t *attribute[4];
  modelica_boolean *fixed, *useNominal;
} TARGET;

static void resize(base_array_t *a, int kind, size_t n)
{
  static const size_t SIZE[] = {sizeof(modelica_real), sizeof(modelica_integer), sizeof(modelica_boolean), sizeof(modelica_string)};
  if (a->data && base_array_nr_of_elements(*a) == (_index_t) n) {
    return;
  }
  if (kind == KIND_STRING) {
    omc_string_array_release(a);
  } else {
    omc_array_release(a);
  }
  switch (kind) {
    case KIND_REAL: simple_alloc_1d_real_array(a, (int) n); break;
    case KIND_INTEGER: simple_alloc_1d_integer_array(a, (int) n); break;
    case KIND_BOOLEAN: simple_alloc_1d_boolean_array(a, (int) n); break;
    default: simple_alloc_1d_string_array(a, (int) n); break;
  }
  memset(a->data, 0, n * SIZE[kind]);
}

static void put_string(base_array_t *a, size_t k, const char *s)
{
  omc_string_move(&((modelica_string*) a->data)[k], omc_string_new(s));
}

static void put_values(const omc_init_bin *bin, int kind, base_array_t *a, omc_init_bin_values v)
{
  uint32_t k;
  resize(a, kind, v.count);
  for (k = 0; k < v.count; k++) {
    switch (kind) {
      case KIND_REAL: put_real_element(omc_init_bin_real(bin, v.index + k), (int) k, a); break;
      case KIND_INTEGER: put_integer_element((modelica_integer) omc_init_bin_integer(bin, v.index + k), (int) k, a); break;
      case KIND_BOOLEAN: put_boolean_element(omc_init_bin_integer(bin, v.index + k) != 0, (int) k, a); break;
      default: put_string(a, k, omc_init_bin_string(bin, v.index + k)); break;
    }
  }
}

static void put_default(int kind, int attribute, base_array_t *a)
{
  static const modelica_real REALS[] = {0.0, -DBL_MAX, DBL_MAX, 1.0};
  static const modelica_integer INTEGERS[] = {0, -MODELICA_INT_MAX, MODELICA_INT_MAX, 0};
  resize(a, kind, 1);
  switch (kind) {
    case KIND_REAL: put_real_element(REALS[attribute], 0, a); break;
    case KIND_INTEGER: put_integer_element(INTEGERS[attribute], 0, a); break;
    case KIND_BOOLEAN: put_boolean_element(0, 0, a); break;
    default: put_string(a, 0, ""); break;
  }
}

static void read_variable(const omc_init_bin *bin, int kind, const omc_init_bin_variable *v, TARGET *t)
{
  const omc_init_bin_values *values[] = {&v->start, &v->min, &v->max, &v->nominal};
  VAR_INFO *info = t->info;
  uint32_t k;
  int a;

  if (info) {
    info->id = v->valueReference;
    if (!info->name) {
      info->name = omc_strdup(v->name);
      info->info.filename = omc_strdup(v->fileName);
    }
    info->info.lineStart = v->startLine;
    info->info.colStart = v->startColumn;
    info->info.lineEnd = v->endLine;
    info->info.colEnd = v->endColumn;
    info->info.readonly = !(v->flags & OMC_INIT_BIN_FILE_WRITABLE);
  }
  if (v->numDimensions && t->dimension && !t->dimension->numberOfDimensions) {
    DIMENSION_INFO *d = t->dimension;
    d->numberOfDimensions = v->numDimensions;
    d->dimensions = (DIMENSION_ATTRIBUTE*) calloc(v->numDimensions, sizeof(DIMENSION_ATTRIBUTE));
    for (k = 0; k < v->numDimensions; k++) {
      d->dimensions[k].start = (modelica_integer) omc_init_bin_integer(bin, v->firstDimension + 2 * k);
      d->dimensions[k].valueReference = (modelica_integer) omc_init_bin_integer(bin, v->firstDimension + 2 * k + 1);
      d->dimensions[k].type = d->dimensions[k].valueReference >= 0 ? DIMENSION_BY_VALUE_REFERENCE : DIMENSION_BY_START;
    }
  }
  for (a = ATTR_START; a <= ATTR_NOMINAL; a++) {
    if (!t->attribute[a]) {
      continue;
    }
    if (values[a]->count) {
      put_values(bin, kind, t->attribute[a], *values[a]);
    } else {
      put_default(kind, a, t->attribute[a]);
    }
  }
  if (t->fixed) {
    *t->fixed = (v->flags & OMC_INIT_BIN_FIXED) != 0;
  }
  if (t->useNominal) {
    *t->useNominal = (v->flags & OMC_INIT_BIN_USE_NOMINAL) != 0;
  }
}

/* The first variable and the number of variables of each MODEL_DATA array; the
 * variables are ordered by class type. */
static void arrays(const omc_init_bin *bin, size_t first[NUM_ARRAYS], size_t count[NUM_ARRAYS])
{
  int a, c;
  for (a = 0; a < NUM_ARRAYS; a++) {
    first[a] = 0;
    count[a] = 0;
    for (c = 0; c < FIRST_CLASS[a]; c++) {
      first[a] += bin->classCount[c];
    }
    for (c = FIRST_CLASS[a]; c <= LAST_CLASS[a]; c++) {
      count[a] += bin->classCount[c];
    }
  }
}

OMC_FMU_INIT* omc_fmu_init_load(const MODEL_DATA *md)
{
  const long expected[NUM_ARRAYS] = {md->nVariablesRealArray, md->nParametersRealArray, md->nVariablesIntegerArray,
                                     md->nParametersIntegerArray, md->nVariablesBooleanArray, md->nParametersBooleanArray,
                                     md->nVariablesStringArray, md->nParametersStringArray};
  OMC_FMU_INIT *init = (OMC_FMU_INIT*) calloc(1, sizeof(OMC_FMU_INIT));
  const char *prefix = md->modelFilePrefix;
  size_t first[NUM_ARRAYS], count[NUM_ARRAYS];
  omc_init_bin bin;
  int a;

  if (!md->resourcesDir) {
    snprintf(init->error, sizeof(init->error), "The FMU has no resources directory with %s_init.bin.", prefix);
    return init;
  }
  init->path = (char*) malloc(strlen(md->resourcesDir) + strlen(prefix) + 11);
  sprintf(init->path, "%s/%s_init.bin", md->resourcesDir, prefix);
  if (omc_init_bin_load_file(&bin, init->path)) {
    snprintf(init->error, sizeof(init->error), "%s", bin.error);
    omc_init_bin_free(&bin);
    return init;
  }
  arrays(&bin, first, count);
  for (a = 0; a < NUM_ARRAYS; a++) {
    if ((long) count[a] != expected[a]) {
      snprintf(init->error, sizeof(init->error), "%s has %lu variables of kind %d, the model %ld.", init->path,
               (unsigned long) count[a], a, expected[a]);
      break;
    }
  }
  init->experiment[0] = bin.experiment.startTime;
  init->experiment[1] = bin.experiment.stopTime;
  init->experiment[2] = bin.experiment.stepSize;
  init->experiment[3] = bin.experiment.tolerance;
  init->solver = omc_strdup(bin.experiment.solver);
  init->bin = bin;
  init->loaded = 1;
  return init;
}

const char* omc_fmu_init_error(const OMC_FMU_INIT *init)
{
  return init->error[0] ? init->error : NULL;
}

void omc_fmu_init_free(OMC_FMU_INIT *init)
{
  if (init->loaded) {
    omc_init_bin_free(&init->bin);
  }
  free(init->path);
  free(init->solver);
  free(init);
}

void omc_fmu_init_experiment(const OMC_FMU_INIT *init, SIMULATION_INFO *simulationInfo)
{
  simulationInfo->startTime = init->experiment[0];
  simulationInfo->stopTime = init->experiment[1];
  simulationInfo->stepSize = init->experiment[2];
  simulationInfo->tolerance = init->experiment[3];
  simulationInfo->solverMethod = GC_strdup(init->solver ? init->solver : "");
}

const omc_init_bin* omc_fmu_init_bin(const OMC_FMU_INIT *init)
{
  return init->loaded ? &init->bin : NULL;
}

void omc_fmu_init_variables(OMC_FMU_INIT *init, MODEL_DATA *md, int startOnly)
{
  size_t first[NUM_ARRAYS], count[NUM_ARRAYS], i;
  omc_init_bin bin;
  int a;

  if (init->loaded) {
    bin = init->bin;
    init->loaded = 0;
  } else if (omc_init_bin_load_file(&bin, init->path)) {
    snprintf(init->error, sizeof(init->error), "%s", bin.error);
    omc_init_bin_free(&bin);
    return;
  }
  arrays(&bin, first, count);
  for (a = 0; a < NUM_ARRAYS; a++) {
    for (i = 0; i < count[a]; i++) {
      TARGET t;
      STATIC_REAL_DATA *realVar = NULL;
      memset(&t, 0, sizeof(t));
      switch (a) {
        case 0:
        case 1: {
          STATIC_REAL_DATA *d = a == 0 ? &md->realVarsData[i] : &md->realParameterData[i];
          t.attribute[ATTR_START] = &d->attribute.start;
          if (!startOnly) {
            t.info = &d->info;
            t.dimension = &d->dimension;
            t.attribute[ATTR_MIN] = &d->attribute.min;
            t.attribute[ATTR_MAX] = &d->attribute.max;
            t.attribute[ATTR_NOMINAL] = &d->attribute.positiveNominal;
            t.fixed = &d->attribute.fixed;
            t.useNominal = &d->attribute.useNominal;
            realVar = d;
          }
          break;
        }
        case 2:
        case 3: {
          STATIC_INTEGER_DATA *d = a == 2 ? &md->integerVarsData[i] : &md->integerParameterData[i];
          t.attribute[ATTR_START] = &d->attribute.start;
          if (!startOnly) {
            t.info = &d->info;
            t.dimension = &d->dimension;
            t.attribute[ATTR_MIN] = &d->attribute.min;
            t.attribute[ATTR_MAX] = &d->attribute.max;
            t.fixed = &d->attribute.fixed;
          }
          break;
        }
        case 4:
        case 5: {
          STATIC_BOOLEAN_DATA *d = a == 4 ? &md->booleanVarsData[i] : &md->booleanParameterData[i];
          t.attribute[ATTR_START] = &d->attribute.start;
          if (!startOnly) {
            t.info = &d->info;
            t.dimension = &d->dimension;
            t.fixed = &d->attribute.fixed;
          }
          break;
        }
        default: {
          STATIC_STRING_DATA *d = a == 6 ? &md->stringVarsData[i] : &md->stringParameterData[i];
          t.attribute[ATTR_START] = &d->attribute.start;
          if (!startOnly) {
            t.info = &d->info;
            t.dimension = &d->dimension;
          }
          break;
        }
      }
      read_variable(&bin, KIND_OF[a], &bin.variables[first[a] + i], &t);
      if (realVar) {
        normalizeNominal(&realVar->attribute, realVar->info.name);
      }
    }
  }
  omc_init_bin_free(&bin);
}
