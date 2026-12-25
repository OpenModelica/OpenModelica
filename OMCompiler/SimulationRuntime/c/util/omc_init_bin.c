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

#include "omc_init_bin.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum {
  SECTION_STRINGS = 1, SECTION_MODEL, SECTION_EXPERIMENT, SECTION_ENUMERATIONS, SECTION_LITERALS, SECTION_KINDS,
  SECTION_NAMES, SECTION_FILES, SECTION_POSITIONS, SECTION_POSITION_TABLE, SECTION_REALS, SECTION_INTEGERS,
  SECTION_TEXTS, SECTION_TEXT_TABLE, SECTION_ALIASES, SECTION_INPUTS, SECTION_JACOBIANS, SECTION_INDICES,
  SECTION_NONLINEAR_SYSTEMS, SECTION_LINEAR_SYSTEMS, SECTION_ZERO_CROSSINGS, SECTION_RELATIONS,
  SECTION_EQUATIONS, SECTION_EQUATION_REFS, SECTION_FUNCTIONS,
  NUM_SECTIONS = SECTION_FUNCTIONS
};

typedef struct section {
  const unsigned char *data;
  size_t size, width;
} section;

static uint16_t le16(const unsigned char *p) { return (uint16_t) (p[0] | (p[1] << 8)); }

static uint32_t le32(const unsigned char *p)
{
  return (uint32_t) p[0] | ((uint32_t) p[1] << 8) | ((uint32_t) p[2] << 16) | ((uint32_t) p[3] << 24);
}

static uint64_t le64(const unsigned char *p) { return (uint64_t) le32(p) | ((uint64_t) le32(p + 4) << 32); }

static int fail(omc_init_bin *bin, const char *format, ...)
{
  va_list ap;
  va_start(ap, format);
  vsnprintf(bin->error, sizeof(bin->error), format, ap);
  va_end(ap);
  return 1;
}

static int string(omc_init_bin *bin, const unsigned char *p, const char **str)
{
  uint32_t offset = le32(p);
  if (offset >= bin->stringsSize) {
    return fail(bin, "string offset %lu out of range", (unsigned long) offset);
  }
  *str = bin->strings + offset;
  return 0;
}

static double f64(const unsigned char *p)
{
  uint64_t u = le64(p);
  double d;
  memcpy(&d, &u, sizeof(d));
  return d;
}

/* Element k of a column of 2- or 4-byte unsigned integers. */
static int column(omc_init_bin *bin, const section *s, size_t k, size_t *value)
{
  if (s->width == 2 && 2 * k + 2 <= s->size) {
    *value = le16(s->data + 2 * k);
  } else if (s->width == 4 && 4 * k + 4 <= s->size) {
    *value = le32(s->data + 4 * k);
  } else {
    return fail(bin, "index %lu out of range", (unsigned long) k);
  }
  return 0;
}

static int read_model(omc_init_bin *bin, const unsigned char *p)
{
  omc_init_bin_model *m = &bin->model;
  const char **strs[] = {&m->modelName, &m->modelIdentifier, &m->description, &m->guid,
                         &m->generationTool, &m->generationDateAndTime, &m->omhome};
  int32_t *counts[] = {&m->numberOfEventIndicators, &m->numberOfTimeEvents, &m->numberOfInputVariables,
                       &m->numberOfOutputVariables, &m->numberOfExternalObjects, &m->numberOfFunctions,
                       &m->numberOfRealAliases, &m->numberOfIntegerAliases, &m->numberOfBooleanAliases,
                       &m->numberOfStringAliases, &m->numberOfDiscreteReals, &m->numberOfRelations,
                       &m->numberOfMathEvents, &m->numberOfEquations, &m->numberOfMixedSystems,
                       &m->numberOfLinearSystems, &m->numberOfNonLinearSystems, &m->numberOfStateSets,
                       &m->numberOfJacobians, &m->numberOfOptimizeConstraints, &m->numberOfOptimizeFinalConstraints,
                       &m->numberOfDelayExpressions, &m->numberOfBaseClocks, &m->numberOfSpatialDistributions,
                       &m->numberOfSensitivityVariables, &m->numberOfSensitivityParameters,
                       &m->numberOfSetcVariables, &m->numberOfDataReconciliationVariables,
                       &m->numberOfSetbVariables, &m->numberOfRelatedBoundaryConditions};
  size_t i;
  for (i = 0; i < sizeof(strs)/sizeof(strs[0]); i++, p += 4) {
    if (string(bin, p, strs[i])) return 1;
  }
  for (i = 0; i < sizeof(counts)/sizeof(counts[0]); i++, p += 4) {
    *counts[i] = (int32_t) le32(p);
  }
  return 0;
}

static int read_experiment(omc_init_bin *bin, const unsigned char *p)
{
  omc_init_bin_experiment *e = &bin->experiment;
  e->startTime = f64(p);
  e->stopTime = f64(p + 8);
  e->stepSize = f64(p + 16);
  e->tolerance = f64(p + 24);
  return string(bin, p + 32, &e->solver) || string(bin, p + 36, &e->outputFormat) || string(bin, p + 40, &e->variableFilter);
}

/* The next count values of a variable in REALS or INTEGERS. */
static int take(omc_init_bin *bin, size_t count, size_t poolSize, size_t *next, omc_init_bin_values *v)
{
  if (count > poolSize - *next) {
    return fail(bin, "values %lu..%lu out of range", (unsigned long) *next, (unsigned long) (*next + count));
  }
  v->count = (uint32_t) count;
  v->index = (uint32_t) *next;
  *next += count;
  return 0;
}

/* The base type of the variables of each class type. */
static const unsigned char classBaseType[OMC_INIT_BIN_NUM_CLASS_TYPES] = {
  OMC_INIT_BIN_REAL, OMC_INIT_BIN_REAL, OMC_INIT_BIN_REAL, OMC_INIT_BIN_REAL, OMC_INIT_BIN_REAL,
  OMC_INIT_BIN_INTEGER, OMC_INIT_BIN_INTEGER, OMC_INIT_BIN_INTEGER,
  OMC_INIT_BIN_BOOLEAN, OMC_INIT_BIN_BOOLEAN, OMC_INIT_BIN_BOOLEAN,
  OMC_INIT_BIN_STRING, OMC_INIT_BIN_STRING, OMC_INIT_BIN_STRING, OMC_INIT_BIN_REAL
};

static int fits_class(const omc_init_bin_variable *v)
{
  unsigned char base = classBaseType[v->classType];
  return v->baseType == base || v->baseType == OMC_INIT_BIN_EXTERNAL_OBJECT ||
         (base == OMC_INIT_BIN_INTEGER && v->baseType == OMC_INIT_BIN_ENUMERATION);
}

static int read_variables(omc_init_bin *bin, section *sections)
{
  const section *names = &sections[SECTION_NAMES], *texts = &sections[SECTION_TEXTS];
  const section *table = &sections[SECTION_POSITION_TABLE], *aliases = &sections[SECTION_ALIASES];
  const char *name = (const char *) names->data, *end = name + names->size;
  size_t j, numFiles = sections[SECTION_FILES].size / 4, nextReal = 0, nextInteger = 0, numAliases = 0;
  const unsigned char *in;
  int wide = table->width == 20;

  bin->numVariables = sections[SECTION_KINDS].size / 4;
  bin->variables = (omc_init_bin_variable *) calloc(bin->numVariables + 1, sizeof(omc_init_bin_variable));
  for (j = 0; j < bin->numVariables; j++) {
    omc_init_bin_variable *v = &bin->variables[j];
    uint32_t kind = le32(sections[SECTION_KINDS].data + 4 * j), given = kind >> 28, a;
    omc_init_bin_values *attrs[] = {&v->start, &v->min, &v->max, &v->nominal};
    size_t counts[4] = {1, 1, 1, 1}, p, file, poolSize, *next;
    const unsigned char *pos;

    v->classType = kind & 15;
    v->baseType = kind >> 4 & 7;
    v->variability = kind >> 7 & 3;
    v->causality = kind >> 9 & 7;
    v->alias = kind >> 12 & 3;
    v->hideResult = kind >> 14 & 3;
    v->flags = (uint16_t) (kind >> 16 & 0xfff);
    if (v->classType >= OMC_INIT_BIN_NUM_CLASS_TYPES || v->baseType > OMC_INIT_BIN_EXTERNAL_OBJECT || !fits_class(v) ||
        v->causality > OMC_INIT_BIN_CALCULATED_PARAMETER || v->alias > OMC_INIT_BIN_NEGATED_ALIAS ||
        v->hideResult > OMC_INIT_BIN_HIDE_RESULT_TRUE) {
      return fail(bin, "variable %lu: invalid kind", (unsigned long) j);
    }
    if (j > 0 && v->classType < bin->variables[j-1].classType) {
      return fail(bin, "variable %lu is not ordered by class type", (unsigned long) j);
    }
    if (bin->classCount[v->classType]++ == 0) {
      bin->classStart[v->classType] = j;
    }
    if (name >= end || !memchr(name, 0, end - name)) {
      return fail(bin, "fewer names than variables");
    }
    v->name = name;
    name += strlen(name) + 1;
    v->valueReference = (int32_t) (1000 + j);
    v->classIndex = (int32_t) (j - bin->classStart[v->classType]);
    v->inputIndex = -1;
    v->aliasTarget = -1;

    if (column(bin, &sections[SECTION_POSITIONS], j, &p)) return 1;
    if ((p + 1) * table->width > table->size || table->width == 0) {
      return fail(bin, "variable %s: position out of range", v->name);
    }
    pos = table->data + p * table->width;
    file = wide ? le32(pos) : le16(pos);
    v->startLine = (int32_t) (wide ? le32(pos + 4) : le16(pos + 2));
    v->startColumn = (int32_t) (wide ? le32(pos + 8) : le16(pos + 4));
    v->endLine = (int32_t) (wide ? le32(pos + 12) : le16(pos + 6));
    v->endColumn = (int32_t) (wide ? le32(pos + 16) : le16(pos + 8));
    if (file >= numFiles || string(bin, sections[SECTION_FILES].data + 4 * file, &v->fileName)) {
      return fail(bin, "variable %s: file out of range", v->name);
    }

    if (v->flags & OMC_INIT_BIN_ARRAY) {
      if (nextInteger >= bin->numIntegers) {
        return fail(bin, "variable %s: dimensions out of range", v->name);
      }
      v->numDimensions = (uint32_t) omc_init_bin_integer(bin, nextInteger++);
      v->firstDimension = (uint32_t) nextInteger;
      if ((uint64_t) nextInteger + 2 * (uint64_t) v->numDimensions > bin->numIntegers) {
        return fail(bin, "variable %s: dimensions out of range", v->name);
      }
      nextInteger += 2 * v->numDimensions;
      for (a = 0; a < 4; a++) {
        if (given & 1u << a) {
          if (nextInteger >= bin->numIntegers) {
            return fail(bin, "variable %s: values out of range", v->name);
          }
          counts[a] = (size_t) omc_init_bin_integer(bin, nextInteger++);
        }
      }
    }
    poolSize = v->baseType == OMC_INIT_BIN_REAL ? bin->numReals : bin->numIntegers;
    next = v->baseType == OMC_INIT_BIN_REAL ? &nextReal : &nextInteger;
    for (a = 0; a < 4; a++) {
      if ((given & 1u << a) && take(bin, counts[a], poolSize, next, attrs[a])) {
        return 1;
      }
    }
    if (v->baseType == OMC_INIT_BIN_STRING) {
      for (a = 0; a < v->start.count; a++) {
        if (!omc_init_bin_string(bin, v->start.index + a)) {
          return fail(bin, "variable %s: start value out of range", v->name);
        }
      }
    }

    if (texts->size) {
      size_t t;
      const unsigned char *r;
      if (column(bin, texts, j, &t)) return 1;
      if (16 * (t + 1) > sections[SECTION_TEXT_TABLE].size) {
        return fail(bin, "variable %s: text out of range", v->name);
      }
      r = sections[SECTION_TEXT_TABLE].data + 16 * t;
      if (string(bin, r, &v->description) || string(bin, r + 4, &v->unit) || string(bin, r + 8, &v->displayUnit) ||
          string(bin, r + 12, &v->declaredType)) {
        return 1;
      }
    } else {
      v->description = v->unit = v->displayUnit = v->declaredType = bin->strings;
    }
    v->aliasVariable = bin->strings;
    if (v->alias != OMC_INIT_BIN_NO_ALIAS) {
      if (4 * (numAliases + 1) > aliases->size) {
        return fail(bin, "the alias variable %s has no target", v->name);
      }
      v->aliasTarget = (int32_t) le32(aliases->data + 4 * numAliases++);
      if (v->aliasTarget < -1 || v->aliasTarget >= (int32_t) j) {
        return fail(bin, "the alias variable %s has no target", v->name);
      }
      v->aliasVariable = v->aliasTarget < 0 ? "time" : bin->variables[v->aliasTarget].name;
    }
  }
  for (in = sections[SECTION_INPUTS].data; in + 8 <= sections[SECTION_INPUTS].data + sections[SECTION_INPUTS].size; in += 8) {
    if (le32(in) < bin->numVariables) {
      bin->variables[le32(in)].inputIndex = (int32_t) le32(in + 4);
    }
  }
  return 0;
}

/* The values [start, start + count) of INDICES, or NULL if they are out of range. */
static const unsigned char *indices(const section *s, uint64_t start, uint64_t count)
{
  return start + count <= s->size / 4 ? s->data + 4 * start : NULL;
}

static int valid_nonlinear(const omc_init_bin_jacobian *jac)
{
  const unsigned char *p = jac->nonlinear;
  uint32_t k, last = 0;
  if (le32(p) != 0) {
    return 0;
  }
  for (k = 1; k <= jac->numberOfVars; k++) {
    uint32_t start = le32(p + 4 * k);
    if (start < last) {
      return 0;
    }
    last = start;
  }
  if (last != jac->numberOfNonlinear) {
    return 0;
  }
  for (p += 4 * (jac->numberOfVars + 1), k = 0; k < jac->numberOfNonlinear; k++, p += 4) {
    if (le32(p) >= jac->numberOfEqns) {
      return 0;
    }
  }
  return 1;
}

static int read_jacobians(omc_init_bin *bin, const section *jacobians, const section *pool)
{
  size_t j;
  if (jacobians->size && jacobians->width != 36) {
    return fail(bin, "Jacobians of %lu bytes", (unsigned long) jacobians->width);
  }
  bin->numJacobians = jacobians->size / 36;
  bin->jacobians = (omc_init_bin_jacobian *) calloc(bin->numJacobians + 1, sizeof(omc_init_bin_jacobian));
  for (j = 0; j < bin->numJacobians; j++) {
    const unsigned char *p = jacobians->data + 36 * j;
    omc_init_bin_jacobian *jac = &bin->jacobians[j];
    if (string(bin, p, &jac->name)) return 1;
    jac->numColumns = le32(p + 4);
    jac->nnz = le32(p + 8);
    jac->numColors = le32(p + 12);
    jac->numberOfVars = le32(p + 20);
    jac->numberOfEqns = le32(p + 24);
    jac->numberOfNonlinear = le32(p + 28);
    jac->sparsity = indices(pool, le32(p + 16), 2 * (uint64_t) jac->numColumns + 1 + jac->nnz);
    jac->nonlinear = indices(pool, le32(p + 32), (uint64_t) jac->numberOfVars + 1 + jac->numberOfNonlinear);
    if ((jac->numColumns && !jac->sparsity) || (jac->numberOfVars && !jac->nonlinear)) {
      return fail(bin, "Jacobian %s: pattern out of range", jac->name);
    }
    if (jac->numberOfVars && !valid_nonlinear(jac)) {
      return fail(bin, "Jacobian %s: invalid nonlinear pattern", jac->name);
    }
  }
  return 0;
}

/* The nonlinear (three values per iteration variable) or linear systems
 * (five values per run). */
static int read_systems(omc_init_bin *bin, const section *s, const section *pool, int nonlinear,
                        size_t *num, omc_init_bin_system **systems)
{
  size_t j, width = nonlinear ? 40 : 36;
  if (s->size && s->width != width) {
    return fail(bin, "systems of %lu bytes", (unsigned long) s->width);
  }
  *num = s->size / width;
  *systems = (omc_init_bin_system *) calloc(*num + 1, sizeof(omc_init_bin_system));
  for (j = 0; j < *num; j++) {
    const unsigned char *p = s->data + width * j;
    omc_init_bin_system *sys = &(*systems)[j];
    sys->equationIndex = le32(p);
    sys->position = le32(p + 4);
    if (nonlinear) {
      if (string(bin, p + 8, &sys->jacobian)) return 1;
      sys->size = le32(p + 12);
      sys->flags = le32(p + 16);
      sys->jacobianIndex = (int32_t) le32(p + 20);
      sys->matrixFormat = le32(p + 24);
      sys->numEquations = le32(p + 28);
      sys->equations = indices(pool, le32(p + 32), sys->numEquations);
      sys->count = (sys->flags & 4) ? sys->size : 0;
      sys->values = indices(pool, le32(p + 36), 3 * (uint64_t) sys->count);
    } else {
      sys->size = le32(p + 8);
      sys->nnz = le32(p + 12);
      sys->matrixFormat = le32(p + 16);
      sys->method = le32(p + 20);
      sys->jacobianIndex = (int32_t) le32(p + 24);
      sys->count = le32(p + 28);
      sys->values = indices(pool, le32(p + 32), 5 * (uint64_t) sys->count);
    }
    if ((sys->count && !sys->values) || (sys->numEquations && !sys->equations)) {
      return fail(bin, "system %lu: values out of range", (unsigned long) sys->equationIndex);
    }
  }
  return 0;
}

/* The zero crossings (with equations) or relations. */
static int read_events(omc_init_bin *bin, const section *s, const section *pool, int equations,
                       size_t *num, omc_init_bin_event **events)
{
  size_t j, width = equations ? 12 : 4;
  if (s->size && s->width != width) {
    return fail(bin, "events of %lu bytes", (unsigned long) s->width);
  }
  *num = s->size / width;
  *events = (omc_init_bin_event *) calloc(*num + 1, sizeof(omc_init_bin_event));
  for (j = 0; j < *num; j++) {
    const unsigned char *p = s->data + width * j;
    omc_init_bin_event *e = &(*events)[j];
    if (string(bin, p, &e->description)) return 1;
    if (equations) {
      e->numEquations = le32(p + 4);
      e->equations = indices(pool, le32(p + 8), e->numEquations);
      if (e->numEquations && !e->equations) {
        return fail(bin, "zero crossing %lu: equations out of range", (unsigned long) j);
      }
    }
  }
  return 0;
}

/* The section table, the strings and the model. */
static int read_sections(omc_init_bin *bin, section *sections)
{
  const unsigned char *d = bin->data;
  uint32_t numSections, i;

  if (bin->size < 8 || memcmp(d, "OMCI", 4)) {
    return fail(bin, "not an init.bin file");
  }
  if (le16(d + 4) != OMC_INIT_BIN_VERSION) {
    return fail(bin, "unsupported version %u, expected %d", (unsigned) le16(d + 4), OMC_INIT_BIN_VERSION);
  }
  numSections = le16(d + 6);
  if (8 + 12 * (uint64_t) numSections > bin->size) {
    return fail(bin, "truncated section table");
  }
  for (i = 0; i < numSections; i++) {
    const unsigned char *e = d + 8 + 12 * i;
    uint32_t id = le16(e), offset = le32(e + 4), size = le32(e + 8);
    if (offset > bin->size || size > bin->size - offset) {
      return fail(bin, "section %lu out of range", (unsigned long) id);
    }
    if (id >= 1 && id <= NUM_SECTIONS) {
      sections[id].data = d + offset;
      sections[id].size = size;
      sections[id].width = le16(e + 2);
    }
  }
  if (sections[SECTION_MODEL].size < 148 || sections[SECTION_EXPERIMENT].size < 44) {
    return fail(bin, "expected one model and one experiment record");
  }

  bin->strings = (const char *) sections[SECTION_STRINGS].data;
  bin->stringsSize = sections[SECTION_STRINGS].size;
  if (bin->stringsSize == 0 || bin->strings[bin->stringsSize - 1] != '\0') {
    return fail(bin, "the strings are not NUL-terminated");
  }
  return read_model(bin, sections[SECTION_MODEL].data);
}

static int read_all(omc_init_bin *bin, section *sections)
{
  uint32_t i;
  size_t j;
  omc_init_bin_model *m = &bin->model;

  if (sections[SECTION_INTEGERS].size && sections[SECTION_INTEGERS].width != 4) {
    return fail(bin, "integers of %lu bytes", (unsigned long) sections[SECTION_INTEGERS].width);
  }
  bin->reals = sections[SECTION_REALS].data;
  bin->numReals = sections[SECTION_REALS].size / 8;
  bin->integers = sections[SECTION_INTEGERS].data;
  bin->numIntegers = sections[SECTION_INTEGERS].size / 4;
  bin->literals = sections[SECTION_LITERALS].data;
  bin->numLiterals = sections[SECTION_LITERALS].size / 4;

  if (read_experiment(bin, sections[SECTION_EXPERIMENT].data)) {
    return 1;
  }

  bin->numEnumerations = sections[SECTION_ENUMERATIONS].size / 12;
  bin->enumerations = (omc_init_bin_enumeration *) calloc(bin->numEnumerations + 1, sizeof(omc_init_bin_enumeration));
  for (j = 0; j < bin->numEnumerations; j++) {
    const unsigned char *p = sections[SECTION_ENUMERATIONS].data + 12 * j;
    omc_init_bin_enumeration *e = &bin->enumerations[j];
    if (string(bin, p, &e->name)) return 1;
    e->numLiterals = le32(p + 4);
    e->firstLiteral = le32(p + 8);
    for (i = 0; i < e->numLiterals; i++) {
      if (!omc_init_bin_literal(bin, e->firstLiteral + i)) {
        return fail(bin, "enumeration %s: literal out of range", e->name);
      }
    }
  }

  if (sections[SECTION_INDICES].size && sections[SECTION_INDICES].width != 4) {
    return fail(bin, "indices of %lu bytes", (unsigned long) sections[SECTION_INDICES].width);
  }
  if (read_variables(bin, sections)
      || read_jacobians(bin, &sections[SECTION_JACOBIANS], &sections[SECTION_INDICES])
      || read_systems(bin, &sections[SECTION_NONLINEAR_SYSTEMS], &sections[SECTION_INDICES], 1,
                      &bin->numNonlinearSystems, &bin->nonlinearSystems)
      || read_systems(bin, &sections[SECTION_LINEAR_SYSTEMS], &sections[SECTION_INDICES], 0,
                      &bin->numLinearSystems, &bin->linearSystems)
      || read_events(bin, &sections[SECTION_ZERO_CROSSINGS], &sections[SECTION_INDICES], 1,
                     &bin->numZeroCrossings, &bin->zeroCrossings)
      || read_events(bin, &sections[SECTION_RELATIONS], &sections[SECTION_INDICES], 0,
                     &bin->numRelations, &bin->relations)) {
    return 1;
  }
  m->numberOfContinuousStates = (int32_t) bin->classCount[OMC_INIT_BIN_REAL_STATE];
  m->numberOfRealAlgebraicVariables = (int32_t) bin->classCount[OMC_INIT_BIN_REAL_ALGEBRAIC];
  m->numberOfRealAlgebraicAliasVariables = (int32_t) bin->classCount[OMC_INIT_BIN_REAL_ALIAS];
  m->numberOfRealParameters = (int32_t) bin->classCount[OMC_INIT_BIN_REAL_PARAMETER];
  m->numberOfIntegerAlgebraicVariables = (int32_t) bin->classCount[OMC_INIT_BIN_INTEGER_ALGEBRAIC];
  m->numberOfIntegerAliasVariables = (int32_t) bin->classCount[OMC_INIT_BIN_INTEGER_ALIAS];
  m->numberOfIntegerParameters = (int32_t) bin->classCount[OMC_INIT_BIN_INTEGER_PARAMETER];
  m->numberOfBooleanAlgebraicVariables = (int32_t) bin->classCount[OMC_INIT_BIN_BOOLEAN_ALGEBRAIC];
  m->numberOfBooleanAliasVariables = (int32_t) bin->classCount[OMC_INIT_BIN_BOOLEAN_ALIAS];
  m->numberOfBooleanParameters = (int32_t) bin->classCount[OMC_INIT_BIN_BOOLEAN_PARAMETER];
  m->numberOfStringAlgebraicVariables = (int32_t) bin->classCount[OMC_INIT_BIN_STRING_ALGEBRAIC];
  m->numberOfStringAliasVariables = (int32_t) bin->classCount[OMC_INIT_BIN_STRING_ALIAS];
  m->numberOfStringParameters = (int32_t) bin->classCount[OMC_INIT_BIN_STRING_PARAMETER];
  return 0;
}

/* The name EQUATION_REFS refers to by ref. */
static int equation_name(omc_init_bin *bin, const char **names, size_t numNames, uint32_t ref, const char **name)
{
  if ((ref >> 1) >= (ref & 1 ? bin->stringsSize : numNames)) {
    return fail(bin, "equation reference %lu out of range", (unsigned long) ref);
  }
  *name = ref & 1 ? bin->strings + (ref >> 1) : names[ref >> 1];
  return 0;
}

static int read_equation_records(omc_init_bin *bin, const section *records, const section *refs, const char **names,
                                 size_t numNames)
{
  size_t j, next = 0, numRefs = refs->size / 4;
  for (j = 0; j < records->size / 20; j++) {
    const unsigned char *p = records->data + 20 * j, *r;
    uint32_t index = le32(p), kind = le32(p + 4), start = le32(p + 8), k;
    omc_init_bin_equation *eq;
    if (index >= bin->numEquations) {
      return fail(bin, "equation %lu, expected %lu equations", (unsigned long) index, (unsigned long) bin->numEquations);
    }
    eq = &bin->equations[index];
    eq->section = (uint8_t) (kind & 0xff);
    eq->tag = (uint8_t) (kind >> 8 & 0xff);
    eq->numDefines = le32(p + 12);
    eq->defines = bin->equationNames + next;
    r = indices(refs, start, eq->numDefines);
    if (!r || eq->numDefines > numRefs - next) {
      return fail(bin, "equation %lu: references out of range", (unsigned long) index);
    }
    for (k = 0; k < eq->numDefines; k++) {
      if (equation_name(bin, names, numNames, le32(r + 4 * k), &bin->equationNames[next++])) return 1;
    }
  }
  return 0;
}

static int read_equations(omc_init_bin *bin, section *sections)
{
  const section *records = &sections[SECTION_EQUATIONS], *refs = &sections[SECTION_EQUATION_REFS];
  const section *functions = &sections[SECTION_FUNCTIONS];
  const char *name = (const char *) sections[SECTION_NAMES].data, *end = name + sections[SECTION_NAMES].size;
  size_t j, numNames = sections[SECTION_KINDS].size / 4;
  const char **names;
  int res = 0;

  if (records->size == 0) {
    return 0;
  }
  if (records->width != 20) {
    return fail(bin, "equations of %lu bytes", (unsigned long) records->width);
  }
  bin->numEquations = bin->model.numberOfEquations > 0 ? (size_t) bin->model.numberOfEquations : 0;
  bin->equations = (omc_init_bin_equation *) calloc(bin->numEquations + 1, sizeof(omc_init_bin_equation));
  bin->equationNames = (const char **) calloc(refs->size / 4 + 1, sizeof(char *));
  bin->numFunctions = functions->size / 4;
  if (bin->numFunctions != (size_t) bin->model.numberOfFunctions) {
    return fail(bin, "%lu functions, expected %ld", (unsigned long) bin->numFunctions, (long) bin->model.numberOfFunctions);
  }
  bin->functions = (const char **) calloc(bin->numFunctions + 1, sizeof(char *));
  for (j = 0; j < bin->numFunctions; j++) {
    if (string(bin, functions->data + 4 * j, &bin->functions[j])) return 1;
  }

  names = (const char **) calloc(numNames + 1, sizeof(char *));
  for (j = 0; j < numNames && !res; j++) {
    if (name >= end || !memchr(name, 0, end - name)) {
      res = fail(bin, "fewer names than variables");
    } else {
      names[j] = name;
      name += strlen(name) + 1;
    }
  }
  res = res || read_equation_records(bin, records, refs, names, numNames);
  free(names);
  return res;
}

static int load(omc_init_bin *bin, const char *fileName, int (*read)(omc_init_bin*, section*))
{
  section sections[NUM_SECTIONS + 1];
  FILE *f;
  long size;
  memset(sections, 0, sizeof(sections));
  memset(bin, 0, sizeof(*bin));
  f = fopen(fileName, "rb");
  if (!f) {
    return fail(bin, "could not open %s", fileName);
  }
  if (fseek(f, 0, SEEK_END) || (size = ftell(f)) < 0 || fseek(f, 0, SEEK_SET)) {
    fclose(f);
    return fail(bin, "could not read %s", fileName);
  }
  bin->data = (unsigned char *) malloc(size ? size : 1);
  if (!bin->data || fread(bin->data, 1, size, f) != (size_t) size) {
    fclose(f);
    return fail(bin, "could not read %s", fileName);
  }
  fclose(f);
  bin->size = (size_t) size;
  if (read_sections(bin, sections) || read(bin, sections)) {
    char reason[sizeof(bin->error)];
    memcpy(reason, bin->error, sizeof(reason));
    return fail(bin, "%s: %s", fileName, reason);
  }
  return 0;
}

int omc_init_bin_load_file(omc_init_bin *bin, const char *fileName)
{
  return load(bin, fileName, read_all);
}

int omc_init_bin_load_equations(omc_init_bin *bin, const char *fileName)
{
  return load(bin, fileName, read_equations);
}

void omc_init_bin_free(omc_init_bin *bin)
{
  free(bin->data);
  free(bin->enumerations);
  free(bin->variables);
  free(bin->jacobians);
  free(bin->nonlinearSystems);
  free(bin->linearSystems);
  free(bin->zeroCrossings);
  free(bin->relations);
  free(bin->equations);
  free(bin->equationNames);
  free(bin->functions);
  memset(bin, 0, sizeof(*bin));
}

double omc_init_bin_real(const omc_init_bin *bin, size_t index)
{
  return f64(bin->reals + 8 * index);
}

int64_t omc_init_bin_integer(const omc_init_bin *bin, size_t index)
{
  return (int32_t) le32(bin->integers + 4 * index);
}

const char *omc_init_bin_string(const omc_init_bin *bin, size_t integerIndex)
{
  int64_t offset;
  if (integerIndex >= bin->numIntegers) {
    return NULL;
  }
  offset = omc_init_bin_integer(bin, integerIndex);
  return offset >= 0 && (uint64_t) offset < bin->stringsSize ? bin->strings + offset : NULL;
}

const char *omc_init_bin_literal(const omc_init_bin *bin, size_t index)
{
  uint32_t offset;
  if (index >= bin->numLiterals) {
    return NULL;
  }
  offset = le32(bin->literals + 4 * index);
  return offset < bin->stringsSize ? bin->strings + offset : NULL;
}

void omc_init_bin_sparsity(const omc_init_bin_jacobian *jacobian, unsigned int *leadindex, unsigned int *index,
                           unsigned int *colorCols)
{
  const unsigned char *p = jacobian->sparsity;
  uint32_t k;
  for (k = 0; k <= jacobian->numColumns; k++, p += 4) {
    leadindex[k] = le32(p);
  }
  for (k = 0; k < jacobian->nnz; k++, p += 4) {
    index[k] = le32(p);
  }
  for (k = 0; k < jacobian->numColumns; k++, p += 4) {
    colorCols[k] = le32(p);
  }
}

void omc_init_bin_nonlinear(const omc_init_bin_jacobian *jacobian, unsigned int *indexVar, unsigned int *indexEqn,
                            unsigned int *columns, unsigned int *rows)
{
  const unsigned char *p = jacobian->nonlinear;
  uint32_t k, v, e;
  for (k = 0; k <= jacobian->numberOfVars; k++, p += 4) {
    indexVar[k] = le32(p);
  }
  for (k = 0; k < jacobian->numberOfNonlinear; k++, p += 4) {
    columns[k] = le32(p);
  }
  /* The transpose. While rows are filled, indexEqn[e + 1] is the next place of equation e. */
  memset(indexEqn, 0, (jacobian->numberOfEqns + 1) * sizeof(unsigned int));
  for (k = 0; k < jacobian->numberOfNonlinear; k++) {
    indexEqn[columns[k] + 1]++;
  }
  for (e = 0; e < jacobian->numberOfEqns; e++) {
    indexEqn[e + 1] += indexEqn[e];
  }
  for (e = jacobian->numberOfEqns; e > 0; e--) {
    indexEqn[e] = indexEqn[e - 1];
  }
  for (v = 0; v < jacobian->numberOfVars; v++) {
    for (k = indexVar[v]; k < indexVar[v + 1]; k++) {
      rows[indexEqn[columns[k] + 1]++] = v;
    }
  }
}

int32_t omc_init_bin_value(const unsigned char *values, size_t k)
{
  return (int32_t) le32(values + 4 * k);
}
