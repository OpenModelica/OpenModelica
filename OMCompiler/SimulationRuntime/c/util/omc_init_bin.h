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

/*
 * The C simulation runtime's reader for <prefix>_init.bin, the variables and
 * default experiment of a model, written by omc
 * (Compiler/SimCode/SerializeInitBin.mo). Plain C with no dependencies on the
 * rest of the runtime, because C FMUs are built from C sources. The Rust
 * runtime reads the file with the crate openmodelica_init_file.
 *
 * Format, version 4. All numbers are little-endian.
 *
 *   Header: "OMCI", u16 version, u16 number of sections, then per section
 *   {u16 id, u16 width, u32 offset, u32 size}. Each section starts at a
 *   multiple of 8. width is the size of one element of a column or record of
 *   a table, 0 for bytes. A section that is not there is empty.
 *
 *   1 STRINGS         NUL-terminated UTF-8 strings; offset 0 is "". A string
 *                     field is a u32 offset into this section.
 *   2 MODEL           strings modelName, modelIdentifier, description, guid,
 *                     generationTool, generationDateAndTime, OPENMODELICAHOME;
 *                     u32 numberOfEventIndicators, numberOfTimeEvents,
 *                     numberOfInputVariables, numberOfOutputVariables,
 *                     numberOfExternalObjects, numberOfFunctions, the numbers
 *                     of Real, Integer, Boolean and String alias variables
 *                     (an FMU has none in the file), and the numbers of
 *                     discrete Reals, relations, math events, equations,
 *                     mixed, linear and nonlinear systems, state sets,
 *                     Jacobians, optimization constraints and final
 *                     constraints, delay expressions, base clocks, spatial
 *                     distributions, sensitivity variables and parameters,
 *                     setc, data reconciliation and setb variables, and
 *                     related boundary conditions. The numbers of the other
 *                     variables of each class type follow from KINDS.
 *   3 EXPERIMENT      f64 startTime, stopTime, stepSize, tolerance; strings
 *                     solver, outputFormat, variableFilter.
 *   4 ENUMERATIONS    {string name, u32 numLiterals, u32 firstLiteral}, values
 *                     1..numLiterals.
 *   5 LITERALS        strings: the literals of the enumerations.
 *
 *   The variables are ordered by class type, as the runtime arrays. The value
 *   reference of variable k is 1000 + k. The following sections have one
 *   element per variable, in that order:
 *
 *   6 KINDS           u32: bits 0-3 class type, 4-6 base type, 7-8
 *                     variability, 9-11 causality, 12-13 alias, 14-15
 *                     hideResult, 16-27 flags, 28-31 start, min, max and
 *                     nominal are given.
 *   7 NAMES           the names, NUL-terminated.
 *   9 POSITIONS       index into POSITION_TABLE (width 2 or 4).
 *  13 TEXTS           index into TEXT_TABLE (width 2 or 4).
 *
 *   8 FILES           strings: the source files.
 *  10 POSITION_TABLE  {file, startLine, startColumn, endLine, endColumn}: u16
 *                     each for width 10, u32 each for width 20.
 *  11 REALS           f64: the given attributes of the Real variables, in
 *                     variable order and in the order start, min, max,
 *                     nominal.
 *  12 INTEGERS        i32 (width 4): the given attributes of the other
 *                     variables in the same order (Booleans 0 or 1, Strings
 *                     as string offsets). Before them, for each array
 *                     variable: the number of dimensions, two per dimension
 *                     (the size or -1, the value reference of the Integer
 *                     parameter giving the size or -1), and the number of
 *                     values of each given attribute. A scalar variable has
 *                     one value per given attribute.
 *  14 TEXT_TABLE      {string description, unit, displayUnit, declaredType}.
 *  15 ALIASES         i32 per alias variable, in order: the variable it stands
 *                     for, -1 for time.
 *  16 INPUTS          {u32 variable, u32 input index}.
 *  17 JACOBIANS       {string name, u32 numColumns, u32 nnz, u32 numColors,
 *                     u32 start, u32 numberOfVars, u32 numberOfEqns, u32
 *                     numberOfNonlinear, u32 nonlinearStart}: the Jacobians
 *                     whose sparsity pattern and coloring omc computed. At
 *                     start in INDICES: numColumns + 1 starts of the columns
 *                     in the row indices, nnz row indices, the color (from 1)
 *                     of each column. At nonlinearStart, if numberOfVars > 0,
 *                     the nonlinear pattern by variable: numberOfVars + 1
 *                     starts indexVar and numberOfNonlinear equation indices
 *                     columns. The reader computes indexEqn and rows.
 *  18 INDICES         u32: what the other sections point into.
 *  19 NONLINEAR_SYSTEMS  {u32 equationIndex, u32 position, string jacobian,
 *                     u32 size, u32 flags, i32 jacobianIndex, u32
 *                     matrixFormat, u32 numEquations, u32 equationsStart, u32
 *                     valuesStart}: all nonlinear systems; position is the
 *                     index in nonlinearSystemData. flags: 1 homotopy support,
 *                     2 mixed system, 4 the iteration variables are in the
 *                     file. jacobian names the Jacobian of the sparsity and
 *                     nonlinear patterns, or is "". One that is only used by
 *                     the system, e.g. without column equations, is named
 *                     $NLS<equationIndex of the system, or of the strict set
 *                     of dynamic tearing>. At equationsStart in INDICES the
 *                     equations of the system. At valuesStart, with flag 4, a
 *                     kind, an array index and an element per iteration
 *                     variable: kind 0 for the defaults, 1 and 2 for a Real
 *                     variable and parameter, 3 and 4 for an Integer variable
 *                     and parameter. The variable is element `element`
 *                     (row-major) of the array variable `array index`.
 *  20 LINEAR_SYSTEMS  {u32 equationIndex, u32 position, u32 size, u32 nnz,
 *                     u32 matrixFormat, u32 method, i32 jacobianIndex, u32
 *                     numRuns, u32 start}: all linear systems; position is
 *                     the index in linearSystemData. At start in INDICES per
 *                     run {position, array index, element, length, kind}:
 *                     kind 0 for the defaults, 2 for parameters, else
 *                     variables. The run is length variables from element
 *                     `element` of the array variable `array index` on.
 *  21 ZERO_CROSSINGS  {string description, u32 numEquations, u32 start}, the
 *                     equations it occurs in at start in INDICES.
 *  22 RELATIONS       strings: the descriptions of the relations.
 *  23 EQUATIONS       {u32 index, u32 section + 256*tag, u32 start, u32 numDefines,
 *                     u32 numUses}: an equation as _info.json describes it.
 *                     The variables it defines, then those it uses, are at
 *                     start in EQUATION_REFS. See omc_init_bin_equation_section
 *                     and omc_init_bin_equation_tag. An FMU whose --fmiFilter
 *                     hides variables has no equations and functions.
 *  24 EQUATION_REFS   u32: twice the position of a variable in KINDS, or twice
 *                     the offset of a name in STRINGS plus one.
 *  25 FUNCTIONS       strings: the names of the functions.
 *
 * One start value of an array variable is the value of all elements. An FMU
 * has the file without the alias and sensitivity variables, TEXTS, ALIASES,
 * INPUTS and the enumerations.
 */

#ifndef OMC_INIT_BIN_H
#define OMC_INIT_BIN_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define OMC_INIT_BIN_VERSION 4

enum omc_init_bin_class_type {
  OMC_INIT_BIN_REAL_STATE, OMC_INIT_BIN_REAL_DERIVATIVE, OMC_INIT_BIN_REAL_ALGEBRAIC,
  OMC_INIT_BIN_REAL_PARAMETER, OMC_INIT_BIN_REAL_ALIAS, OMC_INIT_BIN_INTEGER_ALGEBRAIC,
  OMC_INIT_BIN_INTEGER_PARAMETER, OMC_INIT_BIN_INTEGER_ALIAS, OMC_INIT_BIN_BOOLEAN_ALGEBRAIC,
  OMC_INIT_BIN_BOOLEAN_PARAMETER, OMC_INIT_BIN_BOOLEAN_ALIAS, OMC_INIT_BIN_STRING_ALGEBRAIC,
  OMC_INIT_BIN_STRING_PARAMETER, OMC_INIT_BIN_STRING_ALIAS, OMC_INIT_BIN_REAL_SENSITIVITY,
  OMC_INIT_BIN_NUM_CLASS_TYPES
};

enum omc_init_bin_base_type {
  OMC_INIT_BIN_REAL, OMC_INIT_BIN_INTEGER, OMC_INIT_BIN_BOOLEAN, OMC_INIT_BIN_STRING,
  OMC_INIT_BIN_ENUMERATION, OMC_INIT_BIN_EXTERNAL_OBJECT
};

enum omc_init_bin_variability {
  OMC_INIT_BIN_CONTINUOUS, OMC_INIT_BIN_DISCRETE, OMC_INIT_BIN_PARAMETER, OMC_INIT_BIN_CONSTANT
};

enum omc_init_bin_causality {
  OMC_INIT_BIN_LOCAL, OMC_INIT_BIN_NONE, OMC_INIT_BIN_OUTPUT, OMC_INIT_BIN_INPUT,
  OMC_INIT_BIN_CAUSALITY_PARAMETER, OMC_INIT_BIN_CALCULATED_PARAMETER
};

enum omc_init_bin_alias {
  OMC_INIT_BIN_NO_ALIAS, OMC_INIT_BIN_ALIAS, OMC_INIT_BIN_NEGATED_ALIAS
};

enum omc_init_bin_hide_result {
  OMC_INIT_BIN_HIDE_RESULT_UNSET, OMC_INIT_BIN_HIDE_RESULT_FALSE, OMC_INIT_BIN_HIDE_RESULT_TRUE
};

enum omc_init_bin_flag {
  OMC_INIT_BIN_DISCRETE_FLAG = 1,
  OMC_INIT_BIN_VALUE_CHANGEABLE = 2,
  OMC_INIT_BIN_PROTECTED = 4,
  OMC_INIT_BIN_ENCRYPTED = 8,
  OMC_INIT_BIN_INIT_NONLINEAR = 16,
  OMC_INIT_BIN_FIXED = 32,
  OMC_INIT_BIN_RELATIVE_QUANTITY = 64,
  OMC_INIT_BIN_FILE_WRITABLE = 128,
  OMC_INIT_BIN_ARRAY = 256,
  OMC_INIT_BIN_USE_NOMINAL = 512,
  OMC_INIT_BIN_START_FROM_EQUATION = 1024
};

enum omc_init_bin_equation_section {
  OMC_INIT_BIN_SECTION_INITIAL = 1, OMC_INIT_BIN_SECTION_INITIAL_LAMBDA0, OMC_INIT_BIN_SECTION_REMOVED_INITIAL,
  OMC_INIT_BIN_SECTION_REGULAR, OMC_INIT_BIN_SECTION_SYNCHRONOUS, OMC_INIT_BIN_SECTION_START,
  OMC_INIT_BIN_SECTION_NOMINAL, OMC_INIT_BIN_SECTION_MIN, OMC_INIT_BIN_SECTION_MAX, OMC_INIT_BIN_SECTION_PARAMETER,
  OMC_INIT_BIN_SECTION_ASSERTIONS, OMC_INIT_BIN_SECTION_RESIDUALS, OMC_INIT_BIN_SECTION_JACOBIAN
};

enum omc_init_bin_equation_tag {
  OMC_INIT_BIN_TAG_RESIDUAL = 1, OMC_INIT_BIN_TAG_ASSIGN, OMC_INIT_BIN_TAG_TORN, OMC_INIT_BIN_TAG_JACOBIAN,
  OMC_INIT_BIN_TAG_SYSTEM, OMC_INIT_BIN_TAG_TORN_SYSTEM, OMC_INIT_BIN_TAG_ALGORITHM, OMC_INIT_BIN_TAG_IF,
  OMC_INIT_BIN_TAG_CONTAINER, OMC_INIT_BIN_TAG_WHEN, OMC_INIT_BIN_TAG_ALIAS
};

typedef struct omc_init_bin_values {
  uint32_t count;
  uint32_t index;
} omc_init_bin_values;

typedef struct omc_init_bin_variable {
  const char *name, *description, *fileName, *unit, *displayUnit, *declaredType, *aliasVariable;
  int32_t valueReference, inputIndex, classIndex;
  /* of an alias variable: the variable it stands for, -1 for time */
  int32_t aliasTarget;
  int32_t startLine, startColumn, endLine, endColumn;
  uint8_t classType, baseType, variability, causality, alias, hideResult;
  uint16_t flags;
  uint32_t numDimensions, firstDimension;
  omc_init_bin_values start, min, max, nominal;
} omc_init_bin_variable;

typedef struct omc_init_bin_model {
  const char *modelName, *modelIdentifier, *description, *guid, *generationTool, *generationDateAndTime, *omhome;
  int32_t numberOfContinuousStates, numberOfRealAlgebraicVariables, numberOfRealAlgebraicAliasVariables,
          numberOfRealParameters, numberOfIntegerAlgebraicVariables, numberOfIntegerAliasVariables,
          numberOfIntegerParameters, numberOfBooleanAlgebraicVariables, numberOfBooleanAliasVariables,
          numberOfBooleanParameters, numberOfStringAlgebraicVariables, numberOfStringAliasVariables,
          numberOfStringParameters, numberOfEventIndicators, numberOfTimeEvents, numberOfInputVariables,
          numberOfOutputVariables, numberOfExternalObjects, numberOfFunctions;
  int32_t numberOfRealAliases, numberOfIntegerAliases, numberOfBooleanAliases, numberOfStringAliases,
          numberOfDiscreteReals, numberOfRelations, numberOfMathEvents, numberOfEquations, numberOfMixedSystems,
          numberOfLinearSystems, numberOfNonLinearSystems, numberOfStateSets, numberOfJacobians,
          numberOfOptimizeConstraints, numberOfOptimizeFinalConstraints, numberOfDelayExpressions,
          numberOfBaseClocks, numberOfSpatialDistributions, numberOfSensitivityVariables,
          numberOfSensitivityParameters, numberOfSetcVariables, numberOfDataReconciliationVariables,
          numberOfSetbVariables, numberOfRelatedBoundaryConditions;
} omc_init_bin_model;

typedef struct omc_init_bin_experiment {
  double startTime, stopTime, stepSize, tolerance;
  const char *solver, *outputFormat, *variableFilter;
} omc_init_bin_experiment;

typedef struct omc_init_bin_enumeration {
  const char *name;
  uint32_t numLiterals;
  uint32_t firstLiteral;
} omc_init_bin_enumeration;

typedef struct omc_init_bin_jacobian {
  const char *name;
  uint32_t numColumns, nnz, numColors;
  uint32_t numberOfVars, numberOfEqns, numberOfNonlinear;
  /* in the file, see omc_init_bin_sparsity and omc_init_bin_nonlinear */
  const unsigned char *sparsity, *nonlinear;
} omc_init_bin_jacobian;

/* A nonlinear system (count iteration variables, jacobian) or a linear system
 * (count runs). The values are in the file, see omc_init_bin_value. */
typedef struct omc_init_bin_system {
  uint32_t equationIndex, position, size, nnz, matrixFormat, method, flags, numEquations;
  int32_t jacobianIndex;
  const char *jacobian;
  const unsigned char *equations;
  uint32_t count; /* iteration variables with values, or runs */
  const unsigned char *values;
} omc_init_bin_system;

/* A zero crossing or a relation. The equations are in the file, see
 * omc_init_bin_value. */
typedef struct omc_init_bin_event {
  const char *description;
  uint32_t numEquations;
  const unsigned char *equations;
} omc_init_bin_event;

/* section and tag are 0 for an equation that is not in the file. */
typedef struct omc_init_bin_equation {
  const char **defines;
  uint32_t numDefines;
  uint8_t section, tag;
} omc_init_bin_equation;

typedef struct omc_init_bin {
  unsigned char *data;
  size_t size;
  omc_init_bin_model model;
  omc_init_bin_experiment experiment;
  size_t numEnumerations;
  omc_init_bin_enumeration *enumerations;
  size_t numVariables;
  omc_init_bin_variable *variables;
  size_t numJacobians;
  omc_init_bin_jacobian *jacobians;
  size_t numNonlinearSystems, numLinearSystems;
  omc_init_bin_system *nonlinearSystems, *linearSystems;
  size_t numZeroCrossings, numRelations;
  omc_init_bin_event *zeroCrossings, *relations;
  /* by equation index, only from omc_init_bin_load_equations */
  size_t numEquations, numFunctions;
  omc_init_bin_equation *equations;
  const char **equationNames, **functions;
  /* the first variable of each class type, and their number */
  size_t classStart[OMC_INIT_BIN_NUM_CLASS_TYPES];
  size_t classCount[OMC_INIT_BIN_NUM_CLASS_TYPES];
  size_t numReals, numIntegers, numLiterals, stringsSize;
  const unsigned char *reals, *integers, *literals;
  const char *strings;
  char error[256];
} omc_init_bin;

/* Return 0 on success, else non-zero with the reason in bin->error. Strings
 * point into bin->data, which stays valid until omc_init_bin_free. */
int omc_init_bin_load_file(omc_init_bin *bin, const char *fileName);
/* Only the model, the equations and the functions. */
int omc_init_bin_load_equations(omc_init_bin *bin, const char *fileName);
void omc_init_bin_free(omc_init_bin *bin);

double omc_init_bin_real(const omc_init_bin *bin, size_t index);
int64_t omc_init_bin_integer(const omc_init_bin *bin, size_t index);
/* A string offset from INTEGERS, e.g. a start value of a String variable. */
const char *omc_init_bin_string(const omc_init_bin *bin, size_t integerIndex);
/* Literal k of the enumerations, see omc_init_bin_enumeration.firstLiteral. */
const char *omc_init_bin_literal(const omc_init_bin *bin, size_t index);
/* The column starts (numColumns + 1), row indices (nnz) and colors
 * (numColumns) of a Jacobian. */
void omc_init_bin_sparsity(const omc_init_bin_jacobian *jacobian, unsigned int *leadindex, unsigned int *index,
                           unsigned int *colorCols);
/* indexVar (numberOfVars + 1), indexEqn (numberOfEqns + 1), columns and rows
 * (numberOfNonlinear each) of the nonlinear pattern of a Jacobian. */
void omc_init_bin_nonlinear(const omc_init_bin_jacobian *jacobian, unsigned int *indexVar, unsigned int *indexEqn,
                            unsigned int *columns, unsigned int *rows);
/* Value k of the values or equations of a system or event. */
int32_t omc_init_bin_value(const unsigned char *values, size_t k);

#ifdef __cplusplus
}
#endif

#endif
