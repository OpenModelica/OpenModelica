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

/*! \file arrayIndex.c
 *
 * Handling of Index mapping between array variables and scalar representation
 * in simulation data.
 */

#include "arrayIndex.h"
#include "../util/omc_error.h"
#include "../util/omc_strdup.h"
#include "../util/integer_array.h"
#include "jacobian_util.h"
#include "simulation_input.h"

#include <float.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

/**
 * @brief Allocate memory for index maps.
 *
 * Free with `freeArrayIndexMaps`.
 *
 * @param modelData         Model data containing number of variables.
 * @param simulationInfo    Simulation information with index arrays to allocate
 *                          memory for.
 * @param threadData        Thread data for error handling.
 */
void allocateArrayIndexMaps(MODEL_DATA *modelData,
                            SIMULATION_INFO *simulationInfo,
                            threadData_t *threadData)
{
  // Variables
  simulationInfo->realVarsIndex = (size_t *)calloc(modelData->nVariablesRealArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->realVarsIndex != NULL, , "Out of memory");
  simulationInfo->integerVarsIndex = (size_t *)calloc(modelData->nVariablesIntegerArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->integerVarsIndex != NULL, , "Out of memory");
  simulationInfo->booleanVarsIndex = (size_t *)calloc(modelData->nVariablesBooleanArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->booleanVarsIndex != NULL, , "Out of memory");
  simulationInfo->stringVarsIndex = (size_t *)calloc(modelData->nVariablesStringArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->stringVarsIndex != NULL, , "Out of memory");

  // Parameters
  simulationInfo->realParamsIndex = (size_t *)calloc(modelData->nParametersRealArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->realParamsIndex != NULL, , "Out of memory");
  simulationInfo->integerParamsIndex = (size_t *)calloc(modelData->nParametersIntegerArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->integerParamsIndex != NULL, , "Out of memory");
  simulationInfo->booleanParamsIndex = (size_t *)calloc(modelData->nParametersBooleanArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->booleanParamsIndex != NULL, , "Out of memory");
  simulationInfo->stringParamsIndex = (size_t *)calloc(modelData->nParametersStringArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->stringParamsIndex != NULL, , "Out of memory");

  // Alias variables
  simulationInfo->realAliasIndex = (size_t *)calloc(modelData->nAliasRealArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->realAliasIndex != NULL, , "Out of memory");
  simulationInfo->integerAliasIndex = (size_t *)calloc(modelData->nAliasIntegerArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->integerAliasIndex != NULL, , "Out of memory");
  simulationInfo->booleanAliasIndex = (size_t *)calloc(modelData->nAliasBooleanArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->booleanAliasIndex != NULL, , "Out of memory");
  simulationInfo->stringAliasIndex = (size_t *)calloc(modelData->nAliasStringArray + 1, sizeof(size_t));
  assertStreamReturn(threadData, simulationInfo->stringAliasIndex != NULL, , "Out of memory");
}

/**
 * @brief Free memory of variable index maps.
 *
 * Free memory allocated by `allocateArrayIndexMaps`.
 *
 * @param simulationInfo    Simulation info with index arrays to free.
 */
void freeArrayIndexMaps(SIMULATION_INFO *simulationInfo)
{
  // Variables
  free(simulationInfo->realVarsIndex);
  free(simulationInfo->integerVarsIndex);
  free(simulationInfo->booleanVarsIndex);
  free(simulationInfo->stringVarsIndex);

  // Parameters
  free(simulationInfo->realParamsIndex);
  free(simulationInfo->integerParamsIndex);
  free(simulationInfo->booleanParamsIndex);
  free(simulationInfo->stringParamsIndex);

  // Alias variables
  free(simulationInfo->realAliasIndex);
  free(simulationInfo->integerAliasIndex);
  free(simulationInfo->booleanAliasIndex);
  free(simulationInfo->stringAliasIndex);
}

/**
 * @brief Allocate memory for reverse index maps.
 *
 * Free with `freeArrayReverseIndexMaps`.
 *
 * TODO: Allocate memory for missing maps or remove.
 *
 * @param modelData         Model data containing number of scalarized variables.
 * @param simulationInfo    Simulation information with reverse index arrays to
 *                          allocate memory for.
 * @param threadData        Thread data for error handling.
 */
void allocateArrayReverseIndexMaps(MODEL_DATA *modelData,
                                   SIMULATION_INFO *simulationInfo,
                                   threadData_t *threadData)
{
  // Variables
  simulationInfo->realVarsReverseIndex = (array_index_t *)calloc(modelData->nVariablesReal, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->realVarsReverseIndex != NULL, , "Out of memory");
  simulationInfo->integerVarsReverseIndex = (array_index_t *)calloc(modelData->nVariablesInteger, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->integerVarsReverseIndex != NULL, , "Out of memory");
  simulationInfo->booleanVarsReverseIndex = (array_index_t *)calloc(modelData->nVariablesBoolean, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->booleanVarsReverseIndex != NULL, , "Out of memory");
  simulationInfo->stringVarsReverseIndex = (array_index_t *)calloc(modelData->nVariablesString, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->stringVarsReverseIndex != NULL, , "Out of memory");

  // Parameters
  simulationInfo->realParamsReverseIndex = (array_index_t *)calloc(modelData->nParametersReal, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->realParamsReverseIndex != NULL, , "Out of memory");
  simulationInfo->integerParamsReverseIndex = (array_index_t *)calloc(modelData->nParametersInteger, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->integerParamsReverseIndex != NULL, , "Out of memory");
  simulationInfo->booleanParamsReverseIndex = (array_index_t *)calloc(modelData->nParametersBoolean, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->booleanParamsReverseIndex != NULL, , "Out of memory");
  simulationInfo->stringParamsReverseIndex = (array_index_t *)calloc(modelData->nParametersString, sizeof(array_index_t));
  assertStreamReturn(threadData, simulationInfo->stringParamsReverseIndex != NULL, , "Out of memory");

  // Alias variables
  simulationInfo->realAliasReverseIndex = NULL;
  // simulationInfo->realAliasReverseIndex = (array_index_t *)calloc(modelData->nAliasReal, sizeof(array_index_t));
  // assertStreamPrint(threadData, simulationInfo->realAliasReverseIndex != NULL, "Out of memory");
  simulationInfo->integerAliasReverseIndex = NULL;
  // simulationInfo->integerAliasReverseIndex = (array_index_t *)calloc(modelData->nAliasInteger, sizeof(array_index_t));
  // assertStreamPrint(threadData, simulationInfo->integerAliasReverseIndex != NULL, "Out of memory");
  simulationInfo->booleanAliasReverseIndex = NULL;
  // simulationInfo->booleanAliasReverseIndex = (array_index_t *)calloc(modelData->nAliasBoolean, sizeof(array_index_t));
  // assertStreamPrint(threadData, simulationInfo->booleanAliasReverseIndex != NULL, "Out of memory");
  simulationInfo->stringAliasReverseIndex = NULL;
  // simulationInfo->stringAliasReverseIndex = (array_index_t *)calloc(modelData->nAliasString, sizeof(array_index_t));
  // assertStreamPrint(threadData, simulationInfo->stringAliasReverseIndex != NULL, "Out of memory");
}

/**
 * @brief Free memory of reverse variable index maps.
 *
 * Free memory allocated by `allocateArrayReverseIndexMaps`.
 *
 * @param simulationInfo    Simulation info with reverse index arrays to free.
 */
void freeArrayReverseIndexMaps(SIMULATION_INFO *simulationInfo)
{
  // Variables
  free(simulationInfo->realVarsReverseIndex);
  free(simulationInfo->integerVarsReverseIndex);
  free(simulationInfo->booleanVarsReverseIndex);
  free(simulationInfo->stringVarsReverseIndex);

  // Parameters
  free(simulationInfo->realParamsReverseIndex);
  free(simulationInfo->integerParamsReverseIndex);
  free(simulationInfo->booleanParamsReverseIndex);
  free(simulationInfo->stringParamsReverseIndex);

  // Alias variables
  free(simulationInfo->realAliasReverseIndex);
  free(simulationInfo->integerAliasReverseIndex);
  free(simulationInfo->booleanAliasReverseIndex);
  free(simulationInfo->stringAliasReverseIndex);
}

/**
 * @brief Get parameter by ID.
 *
 * @param id                    Identifier (value reference) to search for.
 * @param integerParameters     Array of parameters to search in.
 * @param nParameters           Length of array `integerParameters`.
 * @return STATIC_INTEGER_DATA* Return reference to parameter with identifier
 *                              `ID`. Will return NULL if no matching parameter
 *                              can be found.
 */
STATIC_INTEGER_DATA *getParamById(int id,
                                  STATIC_INTEGER_DATA *integerParameters,
                                  long nParameters)
{
  long i;
  for (i = 0; i < nParameters; i++)
  {
    if (integerParameters[i].info.id == id)
    {
      return &integerParameters[i];
    }
  }

  return NULL;
}

/**
 * @brief Calculate length of multi-dimensional array.
 *
 * #### Example
 *
 * Tensor T[2][3][4]:
 *   <dimension start="2">
 *   <dimension start="3">
 *   <dimension start="4">
 * will result in length 2*3*4 = 24
 *
 * Array a[p]:
 *   <dimension valueReference="1001">
 *   <dimension start="2">
 * will result in length p.start*2
 *
 * A scalar variable with no dimension info will always be size 1.
 *
 * @param dimensionInfo           Information about model dimension
 * @param integerParameterData    Used to look up start value of structural
 *                                parameters for start value by value reference.
 * @param nParametersIntegerArray Number of parameters in `integerParameterData`.
 * @return size_t                 Scalar length (product of dimensions).
 */
size_t calculateLength(DIMENSION_INFO *dimensionInfo,
                       STATIC_INTEGER_DATA *integerParameterData,
                       long nParametersIntegerArray)
{
  size_t length = 1;
  size_t dim_idx;
  DIMENSION_ATTRIBUTE *dimensionAttribute;
  STATIC_INTEGER_DATA *structuralParameter;

  if (dimensionInfo == NULL || dimensionInfo->numberOfDimensions == 0 || dimensionInfo->dimensions == NULL)
  {
    return length;
  }

  for (dim_idx = 0; dim_idx < dimensionInfo->numberOfDimensions; dim_idx++)
  {
    dimensionAttribute = &dimensionInfo->dimensions[dim_idx];
    assertStreamReturn(NULL, dimensionAttribute != NULL, 0, "DIMENSION_ATTRIBUTE is NULL");

    switch (dimensionAttribute->type)
    {
    case DIMENSION_BY_START:
      length = length * dimensionAttribute->start;
      break;

    case DIMENSION_BY_VALUE_REFERENCE:
      structuralParameter = getParamById(dimensionAttribute->valueReference, integerParameterData, nParametersIntegerArray);
      assertStreamReturn(NULL, structuralParameter != NULL, 0,
                        "Could not find parameter with id '" OMC_INT_FORMAT "'.\n"
                        "Failed to calculate length of variable.",
                        dimensionAttribute->valueReference);

      assertStreamReturn(NULL, structuralParameter->dimension.numberOfDimensions == 0, 0,
                        "Structural parameter '%s' specifying a dimension has to be a scalar.",
                        structuralParameter->info.name);
      dimensionAttribute->start = integer_get(structuralParameter->attribute.start, 0);
      length = length * dimensionAttribute->start;
      break;

    default:
      raiseStreamPrint(NULL, "calculateLength: Illegal dimension attribute type case!");
      return 0;
    }
  }

  return length;
}

/**
 * @brief Print flattened names of array variable `name` to `stream`.
 *
 * @param stream          Stream to write to.
 * @param separator       Seperator to use, e.g. `", "`.
 * @param name            Name of array variable.
 * @param dimension_info  Dimension info for array variable.
 */
void printFlattenedNames(FILE *stream,
                         const char* separator,
                         const char *name,
                         DIMENSION_INFO *dimension_info)
{
  assertStreamReturn(NULL, dimension_info != NULL && dimension_info->numberOfDimensions > 0 && dimension_info->dimensions != NULL, , "Invalid dimension info.");
  assertStreamReturn(NULL, stream != NULL, , "Invalid stream.");
  assertStreamReturn(NULL, separator != NULL, , "Invalid separator.");

  /* Temporary index array */
  size_t *idx = (size_t *)calloc(dimension_info->numberOfDimensions, sizeof(size_t)); // FIXME allocate once, outside this function
  assertStreamReturn(NULL, idx != NULL, , "Out of memory");

  /* initialize with all ones (Modelica subscripts are one-based) */
  for (size_t k = 0; k < dimension_info->numberOfDimensions; k++) {
    idx[k] = 1;
  }

  for (size_t linear = 0; linear < dimension_info->scalar_length; linear++) {
    /* write indices */
    fprintf(stream, "%s\"%s[%zu", separator, name, idx[0]);
    for (size_t k = 1; k < dimension_info->numberOfDimensions; ++k) {
      fprintf(stream, ",%zu", idx[k]);
    }
    fprintf(stream, "]\"");

    /* increment multi-dimensional indices (row-major) */
    for (size_t k = dimension_info->numberOfDimensions - 1; k < dimension_info->numberOfDimensions; --k) {
      if (idx[k] < (size_t)dimension_info->dimensions[k].start) {
        idx[k]++;   /* increment minor index if possible */
        break;      /* done */
      } else {
        idx[k] = 1; /* go back to start, carry to major index */
        if (k == 0) {
          break;    /* we are back at all ones, outer for-loop should be done */
        }
      }
    }
  }

  free(idx);
}

/**
 * @brief Convert index from linear to lexicographical access order.
 *
 * The linear storage assumes row-major-order representation.
 * Linear version of an array is also called flattened or scalarized version.
 *
 * #### Example:
 *
 * For a 2x3 Matrix A =
 * ```txt
 *     a_{1,1} a_{1,2} a_{1,3}
 *     a_{2,1} a_{2,2} a_{2,3}
 * ```
 *
 * convert `Address` to `Access` according to
 *
 * ```txt
 * Address | Access  | Value
 * --------|---------|--------
 *    0    | A[0][0] | a_{1,1}
 *    1    | A[0][1] | a_{1,2}
 *    2    | A[0][2] | a_{1,3}
 *    3    | A[1][0] | a_{2,1}
 *    4    | A[1][1] | a_{2,2}
 *    5    | A[1][2] | a_{2,3}
 * ```
 *
 * @param dimension_info    Dimensions of multi-dimensional array.
 * @param linear_address    Linear array address.
 * @return size_t*          Array of indices (zero-based),
 *                          caller is responsible to free with `free`.
 */
size_t *linearToMultiDimArrayIndex(DIMENSION_INFO *dimension_info,
                                   size_t linear_address)
{
  assertStreamReturn(NULL, dimension_info != NULL && dimension_info->numberOfDimensions > 0 && dimension_info->dimensions != NULL, NULL, "Invalid dimension info.");
  assertStreamReturn(NULL, linear_address < dimension_info->scalar_length, NULL, "Array out of range: %zu not in [0, %zu]", linear_address, dimension_info->scalar_length);

  /* Allocate array for indices; caller is responsible for freeing */
  size_t *array_index = (size_t *)calloc(dimension_info->numberOfDimensions, sizeof(size_t));
  assertStreamReturn(NULL, array_index != NULL, NULL, "Out of memory");

  for (size_t k = dimension_info->numberOfDimensions -1; k < dimension_info->numberOfDimensions; --k) {
    array_index[k] = linear_address % dimension_info->dimensions[k].start;
    linear_address = linear_address / dimension_info->dimensions[k].start;
  }

  return array_index;
}

/**
 * @brief Format a flattened (row-major) index into multi-dimensional indices.
 *
 * Converts `linear_address` into a sequence of multi-dimensional indices
 * according to `dimension_info` and writes the result into `buffer` as
 * for example "[i][j][k]". If `dimension_info` is NULL or has zero
 * dimensions an empty string is written.
 *
 * The caller must ensure `buffer` has sufficient space for the output. When
 * `dimension_info` is non-NULL the `linear_address` must be within bounds
 * (i.e. less than `dimension_info->scalar_length`).
 *
 * @param dimension_info Pointer to the dimension metadata (may be NULL).
 * @param linear_address Flattened (row-major) index to convert.
 * @param buffer         Destination buffer where formatted indices are written.
 * @param buffer_size    Size of `buffer` in bytes.
 */
void printMultiDimArrayIndex(DIMENSION_INFO *dimension_info,
                             size_t linear_address,
                             char* buffer,
                             size_t buffer_size)
{
  if (dimension_info == NULL || dimension_info->numberOfDimensions == 0)
  {
    if (buffer_size > 0)
    {
      buffer[0] = '\0';
    }
    return;
  }

  size_t written = 0;
  size_t *array_index = linearToMultiDimArrayIndex(dimension_info, linear_address);

  for (size_t dim = 0; dim < dimension_info->numberOfDimensions; dim++)
  {
    written += snprintf(buffer + written, buffer_size - written - 1, "[%zu]", array_index[dim]);
  }

  free(array_index);
  return;
}

/**
 * @brief Write name of an element of an array variable.
 *
 * Uses the Modelica structured naming `"<name>[i,j,...]"` with 1-based
 * indices. For scalar variables `name` is written.
 *
 * A state derivative named `"der(<name>)"` gets `"der(<name>[i,j,...])"`, like
 * in the result files, if `derivativeSubscriptInside` is set, and
 * `"der(<name>)[i,j,...]"` otherwise.
 *
 * @param buffer                     Buffer to write into.
 * @param buffer_size                Size of `buffer`.
 * @param name                       Name of array variable.
 * @param dimension_info             Dimensions of array variable, may be NULL for scalars.
 * @param linear_address             Flattened (row-major) index of element.
 * @param derivativeSubscriptInside  Put the subscripts of a state derivative inside `der()`.
 * @return int                       Number of characters written, like snprintf.
 */
int printArrayElementName(char *buffer,
                          size_t buffer_size,
                          const char *name,
                          const DIMENSION_INFO *dimension_info,
                          size_t linear_address,
                          modelica_boolean derivativeSubscriptInside)
{
  int written;
  size_t k, rem, stride, j;
  size_t name_length = strlen(name);
  const int isDerivative = derivativeSubscriptInside && name_length > 5 && strncmp(name, "der(", 4) == 0 && name[name_length - 1] == ')';

  if (dimension_info == NULL || dimension_info->numberOfDimensions == 0)
  {
    return snprintf(buffer, buffer_size, "%s", name);
  }

  written = snprintf(buffer, buffer_size, "%.*s", (int)(isDerivative ? name_length - 1 : name_length), name);

  rem = linear_address;
  for (k = 0; k < dimension_info->numberOfDimensions; k++)
  {
    stride = 1;
    for (j = k + 1; j < dimension_info->numberOfDimensions; j++)
    {
      stride *= (size_t)dimension_info->dimensions[j].start;
    }
    written += snprintf(buffer + written, written < (int)buffer_size ? buffer_size - written : 0,
                        (k == 0) ? "[%zu" : ",%zu", rem / stride + 1);
    rem = rem % stride;
  }
  written += snprintf(buffer + written, written < (int)buffer_size ? buffer_size - written : 0, isDerivative ? "])" : "]");

  return written;
}

/**
 * @brief Convert index from lexicographical access order to linear.
 *
 * The linear storage assumes row-major-order representation, see
 * https://en.wikipedia.org/wiki/Row-_and_column-major_order.
 * Linear version of an array is also called flattened or scalarized version.
 *
 * #### Example:
 *
 * For a 2x3 Matrix A =
 * ```txt
 *     a_{1,1} a_{1,2} a_{1,3}
 *     a_{2,1} a_{2,2} a_{2,3}
 * ```
 *
 * convert `Access` to `Address` according to
 *
 * ```txt
 * Address | Access  | Value
 * --------|---------|--------
 *    0    | A[0][0] | a_{1,1}
 *    1    | A[0][1] | a_{1,2}
 *    2    | A[0][2] | a_{1,3}
 *    3    | A[1][0] | a_{2,1}
 *    4    | A[1][1] | a_{2,2}
 *    5    | A[1][2] | a_{2,3}
 * ```
 *
 * @param dimension_info    Dimensions of multi-dimensional array.
 * @param array_index       Array of indices (zero-based)
 * @return size_t           Linear array address.
 */
size_t multiDimArrayToLinearIndex(DIMENSION_INFO* dimension_info,
                                  size_t* array_index)
{
  size_t linear_address = 0;

  assertStreamReturn(NULL, dimension_info != NULL && dimension_info->numberOfDimensions > 0 && dimension_info->dimensions != NULL, 0, "Invalid dimension info.");
  assertStreamReturn(NULL, array_index != NULL, 0, "Array index pointer is NULL.");

  for (size_t k = 0; k < dimension_info->numberOfDimensions; ++k) {
    assertStreamReturn(NULL, array_index[k] <  dimension_info->dimensions[k].start, 0,
                      "Index out of bounds: array_index[%zu] = %zu >= %zu",
                      k, array_index[k], (size_t)dimension_info->dimensions[k].start);

    linear_address = linear_address * dimension_info->dimensions[k].start + array_index[k];
  }

  return linear_address;
}

/**
 * @brief Calculate scalar length of all array variables.
 *
 * Needs all start values of structural parameters to be set.
 *
 * @param modelData Model data containing variable data with array variables to
 *                  update.
 */
void calculateAllScalarLength(MODEL_DATA *modelData)
{
  long i;

  // Update variables
  for (i = 0; i < modelData->nVariablesRealArray; i++)
  {
    modelData->realVarsData[i].dimension.scalar_length = calculateLength(&modelData->realVarsData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }
  for (i = 0; i < modelData->nVariablesIntegerArray; i++)
  {
    modelData->integerVarsData[i].dimension.scalar_length = calculateLength(&modelData->integerVarsData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }
  for (i = 0; i < modelData->nVariablesBooleanArray; i++)
  {
    modelData->booleanVarsData[i].dimension.scalar_length = calculateLength(&modelData->booleanVarsData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }
  for (i = 0; i < modelData->nVariablesStringArray; i++)
  {
    modelData->stringVarsData[i].dimension.scalar_length = calculateLength(&modelData->stringVarsData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }

  // Update parameters
  for (i = 0; i < modelData->nParametersRealArray; i++)
  {
    modelData->realParameterData[i].dimension.scalar_length = calculateLength(&modelData->realParameterData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }
  for (i = 0; i < modelData->nParametersIntegerArray; i++)
  {
    modelData->integerParameterData[i].dimension.scalar_length = calculateLength(&modelData->integerParameterData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }
  for (i = 0; i < modelData->nParametersBooleanArray; i++)
  {
    modelData->booleanParameterData[i].dimension.scalar_length = calculateLength(&modelData->booleanParameterData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }
  for (i = 0; i < modelData->nParametersStringArray; i++)
  {
    modelData->stringParameterData[i].dimension.scalar_length = calculateLength(&modelData->stringParameterData[i].dimension, modelData->integerParameterData, modelData->nParametersIntegerArray);
  }
}

/**
 * @brief Compute variable index of one type.
 *
 * Compute where in `SIMULATION_DATA-><TYPE>Vars` a variable starts.
 *
 * Assumes order of array `variableData` is identical to order in `varsIndex`
 * and SIMULATION_DATA arrays.
 *
 * #### Example
 *
 * We have variables `x[3]`, `y`, `z[2]` where `x` is an array of length 3, `y`
 * a scalar and `z` an array of length 3. Then: `varsIndex = [0, 3, 4, 6]`.
 *
 * @param variableData    Model variable data. Is of type `STATIC_REAL_DATA*`,
 *                        `STATIC_INTEGER_DATA*`, `STATIC_BOOLEAN_DATA*` or
 *                        `STATIC_STRING_DATA*`.
 * @param type            Specifies type of model variable `variableData`.
 * @param num_variables   Number of variables in array `variableData`.
 * @param varsIndex       Variable index to compute. Will be set on return.
 */
void computeVarsIndex(void *variableData,
                      enum var_type type,
                      size_t num_variables,
                      size_t *varsIndex)
{
  size_t i;
  int id;
  int previous_id = -1;
  DIMENSION_INFO *dimensionInfo;
  size_t scalar_length;

  varsIndex[0] = 0;
  for (i = 0; i < num_variables; i++)
  {
    switch (type)
    {
    case VAR_TYPE_REAL:
      dimensionInfo = &((STATIC_REAL_DATA *)variableData)[i].dimension;
      id = ((STATIC_REAL_DATA *)variableData)[i].info.id;
      break;
    case VAR_TYPE_INTEGER:
      dimensionInfo = &((STATIC_INTEGER_DATA *)variableData)[i].dimension;
      id = ((STATIC_INTEGER_DATA *)variableData)[i].info.id;
      break;
    case VAR_TYPE_BOOLEAN:
      dimensionInfo = &((STATIC_BOOLEAN_DATA *)variableData)[i].dimension;
      id = ((STATIC_BOOLEAN_DATA *)variableData)[i].info.id;
      break;
    case VAR_TYPE_STRING:
      dimensionInfo = &((STATIC_STRING_DATA *)variableData)[i].dimension;
      id = ((STATIC_STRING_DATA *)variableData)[i].info.id;
      break;
    default:
      raiseStreamPrint(NULL, "computeVarsIndex: Illegal variable type %d.", (int) type);
      return;
    }

    assertStreamReturn(NULL, id == 0 || id > previous_id, ,      // TODO: FMUs don't set id
                      "Value reference not increasing. "
                      "`realVarsData` isn't sorted correctly!");
    previous_id = id;

    scalar_length = dimensionInfo != NULL ? dimensionInfo->scalar_length : 1;
    varsIndex[i + 1] = varsIndex[i] + scalar_length;
  }
}

/**
 * @brief Compute alias index for array variables.
 *
 * Returns identity array mapping.
 *
 * This assumes we only create alias variables for scalar variables.
 *
 * @param varsIndex     Alias index to set.
 * @param num_variables Number of variables.
 */
void computeAliasIndex(size_t *varsIndex,
                       size_t num_variables)
{
  unsigned int i;
  for (i = 0; i < num_variables + 1; i++)
  {
    varsIndex[i] = i;
  }
}

/**
 * @brief Compute all array mappings for scalarized variables.
 *
 * TODO: Handle sensitivity parameters.
 *
 * @param simulationInfo  Simulation info with index maps to set.
 * @param modelData       Model data with number of variables.
 */
/**
 * @brief Name of element `k` (0-based, row-major) of an array variable.
 *
 * The name `inputNames` gives an element of an input of runtime size.
 *
 * @param name  Name of the array variable.
 * @param ndims Number of dimensions.
 * @param dims  Size of each dimension.
 * @param k     Element in row-major order.
 * @return      `name[i,j,...]`, allocated with `malloc`.
 */
char *omc_array_element_name(const char *name, int ndims, const modelica_integer *dims, size_t k)
{
  char buf[1024];
  long idx[16];
  int j, pos;
  size_t rest = k;
  if (ndims > 16) {
    ndims = 16;
  }
  for (j = ndims - 1; j >= 0; j--) {
    idx[j] = (long) (rest % (size_t) dims[j]) + 1;
    rest /= (size_t) dims[j];
  }
  pos = snprintf(buf, sizeof(buf), "%s[", name);
  for (j = 0; j < ndims && pos < (int) sizeof(buf); j++) {
    pos += snprintf(buf + pos, sizeof(buf) - pos, j ? ",%ld" : "%ld", idx[j]);
  }
  if (pos < (int) sizeof(buf)) {
    snprintf(buf + pos, sizeof(buf) - pos, "]");
  }
  return omc_strdup(buf);
}

void computeVarIndices(SIMULATION_INFO *simulationInfo,
                       MODEL_DATA *modelData)
{
  // Variables
  computeVarsIndex(modelData->realVarsData, VAR_TYPE_REAL, modelData->nVariablesRealArray, simulationInfo->realVarsIndex);
  // TODO: Are states, state derivatives, algebraic variables and discrete algebraic variables handled with this?
  computeVarsIndex(modelData->integerVarsData, VAR_TYPE_INTEGER, modelData->nVariablesIntegerArray, simulationInfo->integerVarsIndex);
  computeVarsIndex(modelData->booleanVarsData, VAR_TYPE_BOOLEAN, modelData->nVariablesBooleanArray, simulationInfo->booleanVarsIndex);
  computeVarsIndex(modelData->stringVarsData, VAR_TYPE_STRING, modelData->nVariablesStringArray, simulationInfo->stringVarsIndex);

  // Parameters
  computeVarsIndex(modelData->realParameterData, VAR_TYPE_REAL, modelData->nParametersRealArray, simulationInfo->realParamsIndex);
  computeVarsIndex(modelData->integerParameterData, VAR_TYPE_INTEGER, modelData->nParametersIntegerArray, simulationInfo->integerParamsIndex);
  computeVarsIndex(modelData->booleanParameterData, VAR_TYPE_BOOLEAN, modelData->nParametersBooleanArray, simulationInfo->booleanParamsIndex);
  computeVarsIndex(modelData->stringParameterData, VAR_TYPE_STRING, modelData->nParametersStringArray, simulationInfo->stringParamsIndex);

  // TODO: Sensitivity parameter array + index

  // Alias
  computeAliasIndex(simulationInfo->realAliasIndex, modelData->nAliasRealArray);
  computeAliasIndex(simulationInfo->integerAliasIndex, modelData->nAliasIntegerArray);
  computeAliasIndex(simulationInfo->booleanAliasIndex, modelData->nAliasBooleanArray);
  computeAliasIndex(simulationInfo->stringAliasIndex, modelData->nAliasStringArray);
}

/**
 * @brief Compute variable reverse index map of one type.
 *
 * Compute where a variable `SIMULATION_DATA-><TYPE>Vars` originates from in
 * `MODEL_DATA-><TYPE>VarsData`. So for every scalarized index this functions
 * computes a look up to get the index of the corresponding scalar/ array
 * varible and the index inside the array variable.
 *
 * @param variableData    Model variable data. Is of type `STATIC_REAL_DATA*`,
 *                        `STATIC_INTEGER_DATA*`, `STATIC_BOOLEAN_DATA*` or
 *                        `STATIC_STRING_DATA*`.
 * @param type            Specifies type of model variable `variableData`.
 * @param num_variables   Number of scalar + array variables (before flattening).
 * @param reverseIndex    Variable reverse index to compute.
 */
void computeVarsReverseIndex(void *variableData,
                             enum var_type type,
                             size_t num_variables,
                             array_index_t* reverseIndex)
{
  size_t scalar_length;
  size_t i = 0;

  for (size_t var_count = 0; var_count < num_variables; var_count++)
  {
    switch (type)
    {
    case VAR_TYPE_REAL:
      scalar_length = ((STATIC_REAL_DATA *)variableData)[var_count].dimension.scalar_length;
      break;
    case VAR_TYPE_INTEGER:
      scalar_length = ((STATIC_INTEGER_DATA *)variableData)[var_count].dimension.scalar_length;
      break;
    case VAR_TYPE_BOOLEAN:
      scalar_length = ((STATIC_BOOLEAN_DATA *)variableData)[var_count].dimension.scalar_length;
      break;
    case VAR_TYPE_STRING:
      scalar_length = ((STATIC_STRING_DATA *)variableData)[var_count].dimension.scalar_length;
      break;
    default:
      raiseStreamPrint(NULL, "computeVarsReverseIndex: Illegal variable type case.");
      return;
    }

    for (size_t dim = 0; dim < scalar_length; dim++, i++) {
      reverseIndex[i].array_idx = var_count;
      reverseIndex[i].dim_idx = dim;
    }
  }
}
/**
 * @brief Compute all mappings for scalarized variables to array variables.
 *
 * TODO: Add rest
 *
 * @param simulationInfo  Simulation info with index maps to set.
 * @param modelData       Model data with number of variables.
 */
void computeVarReverseIndices(SIMULATION_INFO *simulationInfo,
                              MODEL_DATA *modelData)
{
  // Variables
  computeVarsReverseIndex(modelData->realVarsData, VAR_TYPE_REAL, modelData->nVariablesRealArray, simulationInfo->realVarsReverseIndex);
  computeVarsReverseIndex(modelData->integerVarsData, VAR_TYPE_INTEGER, modelData->nVariablesIntegerArray, simulationInfo->integerVarsReverseIndex);
  computeVarsReverseIndex(modelData->booleanVarsData, VAR_TYPE_BOOLEAN, modelData->nVariablesBooleanArray, simulationInfo->booleanVarsReverseIndex);
  computeVarsReverseIndex(modelData->stringVarsData, VAR_TYPE_STRING, modelData->nVariablesStringArray, simulationInfo->stringVarsReverseIndex);

  // Parameters
  computeVarsReverseIndex(modelData->realParameterData, VAR_TYPE_REAL, modelData->nParametersRealArray, simulationInfo->realParamsReverseIndex);
  computeVarsReverseIndex(modelData->integerParameterData, VAR_TYPE_INTEGER, modelData->nParametersIntegerArray, simulationInfo->integerParamsReverseIndex);
  computeVarsReverseIndex(modelData->booleanParameterData, VAR_TYPE_BOOLEAN, modelData->nParametersBooleanArray, simulationInfo->booleanParamsReverseIndex);
  computeVarsReverseIndex(modelData->stringParameterData, VAR_TYPE_STRING, modelData->nParametersStringArray, simulationInfo->stringParamsReverseIndex);
}

/**
 * @brief Index of the attribute element that holds element `dim_idx` of an
 * array variable.
 *
 * An attribute with a single element (`each` or no attribute given in the
 * init file) holds the value for all elements of the array variable.
 *
 * @param attribute  Attribute array of any element type.
 * @param dim_idx    Index inside array variable as 1D representation.
 * @return size_t    Index into the data of `attribute`.
 */
size_t attributeElementIndex(const base_array_t *attribute, size_t dim_idx)
{
  const size_t n = (size_t) base_array_nr_of_elements(*attribute);

  if (n == 1) {
    return 0;
  }
  assertStreamReturn(NULL, dim_idx < n, 0,
                    "attributeElementIndex: dim_idx %zu out of bounds [0, %zu)", dim_idx, n);
  return dim_idx;
}

/**
 * @brief Get element `dim_idx` of a real attribute, see attributeElementIndex.
 *
 * @param attribute       Attribute array.
 * @param dim_idx         Index inside array variable as 1D representation.
 * @return modelica_real  Attribute value of element `dim_idx`.
 */
static modelica_real real_attribute_get(const real_array *attribute, size_t dim_idx)
{
  return real_get(*attribute, attributeElementIndex(attribute, dim_idx));
}

/**
 * @brief Get start attribute by scalar (flattened) index.
 *
 * Look up array index and dimension from reverse index map based on variable
 * kind.
 * Performs simple out of bounds check.
 *
 * TODO: Implement for integers, booleans and strings.
 *
 * @param simulationInfo  Simulation info with reverse map.
 * @param modelData       Model data containing start.
 * @param type            Variable data type.
 * @param kind            Kind of variable to get start for.
 *                        If it's not known if it is a state or algebraic variable use `VAR_KIND_VARIABLE`.
 * @param scalar_idx      Scalar index.
 * @return modelica_real  start attribute value
 */
modelica_real getStartFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                    const MODEL_DATA *modelData,
                                    enum var_type type,
                                    enum var_kind kind,
                                    size_t scalar_idx)
{
  array_index_t* revIndex;

  switch (type) {
    case VAR_TYPE_REAL:
      switch(kind)
      {
        case VAR_KIND_STATE:
          assertStreamReturn(NULL, scalar_idx < modelData->nStates, NAN,
                            "getStartFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nStates);
          revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realVarsData[revIndex->array_idx].attribute.start, revIndex->dim_idx);

        case VAR_KIND_VARIABLE:
          assertStreamReturn(NULL, scalar_idx < modelData->nVariablesReal, NAN,
                            "getStartFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nVariablesReal);
          revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realVarsData[revIndex->array_idx].attribute.start, revIndex->dim_idx);

        case VAR_KIND_PARAMETER:
          assertStreamReturn(NULL, scalar_idx < modelData->nParametersReal, NAN,
                            "getStartFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nParametersReal);
          revIndex = &simulationInfo->realParamsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realParameterData[revIndex->array_idx].attribute.start, revIndex->dim_idx);

        default:
          raiseStreamPrint(NULL,
            "getStartFromScalarIdx not implemented for variables of kind %s.",
            var_kind_names[kind]);
          return NAN;
      }
      break;

    default:
      raiseStreamPrint(NULL, "getStartFromScalarIdx only implemented for VAR_TYPE_REAL.");
      return NAN;
  }
}

/**
 * @brief Real variable or parameter by scalar (flattened) index, with the
 * index inside the array variable in `dim_idx`.
 */
static STATIC_REAL_DATA *realVarFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                              const MODEL_DATA *modelData,
                                              enum var_kind kind,
                                              size_t scalar_idx,
                                              const char *caller,
                                              size_t *dim_idx)
{
  array_index_t* revIndex;

  switch(kind)
  {
    case VAR_KIND_STATE:
      assertStreamReturn(NULL, scalar_idx < modelData->nStates, NULL,
                        "%s: scalar_idx %zu out of bounds [0, %zu)",
                        caller, scalar_idx, (size_t)modelData->nStates);
      revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
      *dim_idx = revIndex->dim_idx;
      return &modelData->realVarsData[revIndex->array_idx];

    case VAR_KIND_VARIABLE:
      assertStreamReturn(NULL, scalar_idx < modelData->nVariablesReal, NULL,
                        "%s: scalar_idx %zu out of bounds [0, %zu)",
                        caller, scalar_idx, (size_t)modelData->nVariablesReal);
      revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
      *dim_idx = revIndex->dim_idx;
      return &modelData->realVarsData[revIndex->array_idx];

    case VAR_KIND_PARAMETER:
      assertStreamReturn(NULL, scalar_idx < modelData->nParametersReal, NULL,
                        "%s: scalar_idx %zu out of bounds [0, %zu)",
                        caller, scalar_idx, (size_t)modelData->nParametersReal);
      revIndex = &simulationInfo->realParamsReverseIndex[scalar_idx];
      *dim_idx = revIndex->dim_idx;
      return &modelData->realParameterData[revIndex->array_idx];

    default:
      raiseStreamPrint(NULL,
        "%s not implemented for variables of kind %s.",
        caller, var_kind_names[kind]);
      return NULL;
  }
}

/**
 * @brief Get the magnitude of the nominal attribute by scalar (flattened) index.
 *
 * @param simulationInfo  Simulation info with reverse map.
 * @param modelData       Model data containing nominal.
 * @param kind            Kind of variable to get nominal for.
 *                        If it's not known if it is a state or algebraic variable use `VAR_KIND_VARIABLE`.
 * @param scalar_idx      Scalar index of real variable.
 * @return modelica_real  Positive and finite nominal value, see normalizeNominal.
 */
modelica_real getPositiveNominalFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                              const MODEL_DATA *modelData,
                                              enum var_kind kind,
                                              size_t scalar_idx)
{
  size_t dim_idx;
  const STATIC_REAL_DATA *var = realVarFromScalarIdx(simulationInfo, modelData, kind, scalar_idx,
                                                     "getPositiveNominalFromScalarIdx", &dim_idx);
  return real_attribute_get(&var->attribute.positiveNominal, dim_idx);
}

/**
 * @brief Get the sign of the nominal attribute by scalar (flattened) index.
 *
 * @param simulationInfo  Simulation info with reverse map.
 * @param modelData       Model data containing nominal.
 * @param kind            Kind of variable to get the sign for.
 *                        If it's not known if it is a state or algebraic variable use `VAR_KIND_VARIABLE`.
 * @param scalar_idx      Scalar index of real variable.
 * @return modelica_real  -1.0 for a negative nominal, otherwise 1.0.
 */
modelica_real getNominalSignFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                          const MODEL_DATA *modelData,
                                          enum var_kind kind,
                                          size_t scalar_idx)
{
  size_t dim_idx;
  const STATIC_REAL_DATA *var = realVarFromScalarIdx(simulationInfo, modelData, kind, scalar_idx,
                                                     "getNominalSignFromScalarIdx", &dim_idx);
  return real_attribute_get(&var->attribute.nominalSign, dim_idx);
}

/**
 * @brief Set the magnitude of the nominal attribute by scalar (flattened) index.
 *
 * The sign does not change. An attribute with one value for all elements of an
 * array variable first gets one value per element.
 *
 * @param simulationInfo   Simulation info with reverse map.
 * @param modelData        Model data containing nominal.
 * @param kind             Kind of variable to set the nominal for.
 * @param scalar_idx       Scalar index of real variable.
 * @param positiveNominal  New nominal value, positive and finite.
 */
void setPositiveNominalFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                     MODEL_DATA *modelData,
                                     enum var_kind kind,
                                     size_t scalar_idx,
                                     modelica_real positiveNominal)
{
  size_t dim_idx;
  STATIC_REAL_DATA *var = realVarFromScalarIdx(simulationInfo, modelData, kind, scalar_idx,
                                               "setPositiveNominalFromScalarIdx", &dim_idx);
  int n = (int) var->dimension.scalar_length;

  assertStreamReturn(NULL, positiveNominal > 0 && isfinite(positiveNominal), ,
                    "setPositiveNominalFromScalarIdx: nominal %g is not positive and finite", positiveNominal);
  if (base_array_nr_of_elements(var->attribute.positiveNominal) != n) {
    real_array_ensure_size(&var->attribute.positiveNominal, n);
    real_array_ensure_size(&var->attribute.nominalSign, n);
  }
  put_real_element(positiveNominal, dim_idx, &var->attribute.positiveNominal);
}

/**
 * @brief Get min attribute by scalar (flattened) index.
 *
 * Look up array index and dimension from reverse index map based on variable
 * kind.
 * Performs simple out of bounds check.
 *
 * TODO: Implement for integers, booleans and strings.
 *
 * @param simulationInfo  Simulation info with reverse map.
 * @param modelData       Model data containing min.
 * @param type            Variable data type.
 * @param kind            Kind of variable to get min for.
 *                        If it's not known if it is a state or algebraic variable use `VAR_KIND_VARIABLE`.
 * @param scalar_idx      Scalar index.
 * @return modelica_real  min attribute value
 */
modelica_real getMinFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                  const MODEL_DATA *modelData,
                                  enum var_type type,
                                  enum var_kind kind,
                                  size_t scalar_idx)
{
  array_index_t* revIndex;

  switch (type) {
    case VAR_TYPE_REAL:
      switch(kind)
      {
        case VAR_KIND_STATE:
          assertStreamReturn(NULL, scalar_idx < modelData->nStates, NAN,
                            "getMinFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nStates);
          revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realVarsData[revIndex->array_idx].attribute.min, revIndex->dim_idx);

        case VAR_KIND_VARIABLE:
          assertStreamReturn(NULL, scalar_idx < modelData->nVariablesReal, NAN,
                            "getMinFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nVariablesReal);
          revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realVarsData[revIndex->array_idx].attribute.min, revIndex->dim_idx);

        case VAR_KIND_PARAMETER:
          assertStreamReturn(NULL, scalar_idx < modelData->nParametersReal, NAN,
                            "getMinFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nParametersReal);
          revIndex = &simulationInfo->realParamsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realParameterData[revIndex->array_idx].attribute.min, revIndex->dim_idx);

        default:
          raiseStreamPrint(NULL,
            "getMinFromScalarIdx not implemented for variables of kind %s.",
            var_kind_names[kind]);
          return NAN;
      }
      break;

    default:
      raiseStreamPrint(NULL, "getMinFromScalarIdx only implemented for VAR_TYPE_REAL.");
      return NAN;
  }
}

/**
 * @brief Get max attribute by scalar (flattened) index.
 *
 * Look up array index and dimension from reverse index map based on variable
 * kind.
 * Performs simple out of bounds check.
 *
 * TODO: Implement for integers, booleans and strings.
 *
 * @param simulationInfo  Simulation info with reverse map.
 * @param modelData       Model data containing max.
 * @param type            Variable data type.
 * @param kind            Kind of variable to get max for.
 *                        If it's not known if it is a state or algebraic variable use `VAR_KIND_VARIABLE`.
 * @param scalar_idx      Scalar index.
 * @return modelica_real  max attribute value
 */
modelica_real getMaxFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                  const MODEL_DATA *modelData,
                                  enum var_type type,
                                  enum var_kind kind,
                                  size_t scalar_idx)
{
  array_index_t* revIndex;

  switch (type) {
    case VAR_TYPE_REAL:
      switch(kind)
      {
        case VAR_KIND_STATE:
          assertStreamReturn(NULL, scalar_idx < modelData->nStates, NAN,
                            "getMaxFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nStates);
          revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realVarsData[revIndex->array_idx].attribute.max, revIndex->dim_idx);

        case VAR_KIND_VARIABLE:
          assertStreamReturn(NULL, scalar_idx < modelData->nVariablesReal, NAN,
                            "getMaxFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nVariablesReal);
          revIndex = &simulationInfo->realVarsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realVarsData[revIndex->array_idx].attribute.max, revIndex->dim_idx);

        case VAR_KIND_PARAMETER:
          assertStreamReturn(NULL, scalar_idx < modelData->nParametersReal, NAN,
                            "getMaxFromScalarIdx: scalar_idx %zu out of bounds [0, %zu)",
                            scalar_idx, (size_t)modelData->nParametersReal);
          revIndex = &simulationInfo->realParamsReverseIndex[scalar_idx];
          return real_attribute_get(&modelData->realParameterData[revIndex->array_idx].attribute.max, revIndex->dim_idx);

        default:
          raiseStreamPrint(NULL,
            "getMaxFromScalarIdx not implemented for variables of kind %s.",
            var_kind_names[kind]);
          return NAN;
      }
      break;

    default:
      raiseStreamPrint(NULL, "getMaxFromScalarIdx only implemented for VAR_TYPE_REAL.");
      return NAN;
  }
}

#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0 || defined(OMC_FMI_DAE_MODE) || \
    !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
static const SYSTEM_STATIC_DATA* systemStaticData(threadData_t *threadData, const SYSTEM_STATIC_DATA *systems,
                                                  size_t n, int equationIndex)
{
  const SYSTEM_STATIC_DATA *sys = findSystemStaticData(systems, n, equationIndex);
  if (!sys) {
    raiseStreamPrint(threadData, "The init file has no static data of the system %d.", equationIndex);
    return NULL;
  }
  return sys;
}

/* The scalar index of element `element` of the Real variable or parameter
 * `arrayIndex`. */
static size_t realScalarIndex(const SIMULATION_INFO *simulationInfo, enum var_kind kind, int arrayIndex, int element)
{
  const size_t *first = kind == VAR_KIND_PARAMETER ? simulationInfo->realParamsIndex : simulationInfo->realVarsIndex;
  return first[arrayIndex] + element;
}

/* The positions of the systems in the init file must cover all of them. */
static void checkPositions(threadData_t *threadData, const char *what, const char *set, long n)
{
  long i;
  for (i = 0; i < n; i++) {
    if (!set[i]) {
      raiseStreamPrint(threadData, "The init file has no %s system at position %ld.", what, i);
      return;
    }
  }
}
#endif

#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0 || defined(OMC_FMI_DAE_MODE)
static modelica_real integerAttribute(integer_array a, int element)
{
  return integer_get(a, base_array_nr_of_elements(a) == 1 ? 0 : element);
}

/**
 * @brief The nominal, min and max of the iteration variables of a nonlinear
 * system, and the patterns of its Jacobian, from the init file.
 */
void initializeStaticNLSData(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* sysData,
                             modelica_boolean initSparsePattern, modelica_boolean initNonlinearPattern)
{
  const STATIC_MODEL_DATA *s = data->modelData->staticData;
  const SYSTEM_STATIC_DATA *sys = systemStaticData(threadData, s ? s->nonlinearSystems : NULL,
                                                   s ? s->nNonlinearSystems : 0, (int) sysData->equationIndex);
  const JACOBIAN_SPARSITY *jac = findJacobianSparsity(data->modelData, sys->jacobian);
  unsigned int i;
  for (i = 0; i < sys->count; i++) {
    const int kind = sys->values[3 * i], index = sys->values[3 * i + 1], element = sys->values[3 * i + 2];
    if (kind == 1 || kind == 2) {
      const enum var_kind k = kind == 2 ? VAR_KIND_PARAMETER : VAR_KIND_VARIABLE;
      const size_t scalar = realScalarIndex(data->simulationInfo, k, index, element);
      sysData->positiveNominal[i] = getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, k, scalar);
      sysData->nominalSign[i] = getNominalSignFromScalarIdx(data->simulationInfo, data->modelData, k, scalar);
      sysData->min[i] = getMinFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, k, scalar);
      sysData->max[i] = getMaxFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, k, scalar);
    } else if (kind == 3 || kind == 4) {
      const INTEGER_ATTRIBUTE *a = kind == 4 ? &data->modelData->integerParameterData[index].attribute
                                             : &data->modelData->integerVarsData[index].attribute;
      sysData->positiveNominal[i] = 1.0;
      sysData->min[i] = integerAttribute(a->min, element);
      sysData->max[i] = integerAttribute(a->max, element);
    } else {
      sysData->positiveNominal[i] = 1.0;
      sysData->min[i] = -DBL_MAX;
      sysData->max[i] = DBL_MAX;
    }
  }
  if (initSparsePattern) {
    sysData->sparsePattern = jac && jac->pattern ? omc_jacobian_sparsity(data, threadData, sys->jacobian) : NULL;
  }
  if (initNonlinearPattern && jac && jac->nonlinearPattern) {
    sysData->nonlinearPattern = copyNonlinearPattern(jac->nonlinearPattern);
  }
}

void freeStaticNLSData(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* sysData)
{
  freeSparsePattern(sysData->sparsePattern);
  sysData->sparsePattern = NULL;
}

/**
 * @brief The nonlinear systems from the init file and the functions of the
 * generated code.
 */
void nonlinearSystemsFromInitFile(DATA *data, threadData_t *threadData)
{
  const STATIC_MODEL_DATA *s = data->modelData->staticData;
  const long n = data->modelData->nNonLinearSystems;
  char *set = (char*) calloc(n + 1, 1);
  size_t i;
  for (i = 0; s && i < s->nNonlinearSystems; i++) {
    const SYSTEM_STATIC_DATA *r = &s->nonlinearSystems[i];
    const NONLINEAR_SYSTEM_FUNCTIONS *f;
    NONLINEAR_SYSTEM_DATA *sys;
    if (r->position < 0 || r->position >= n) {
      free(set);
      raiseStreamPrint(threadData, "The init file has nonlinear system %d at position %d of %ld.", r->equationIndex, r->position, n);
      return;
    }
    f = &data->callback->nonlinearSystemFunctions[r->position];
    sys = &data->simulationInfo->nonlinearSystemData[r->position];
    sys->equationIndex = r->equationIndex;
    sys->size = r->size;
    sys->matrixFormat = (SOLVER_MATRIX_FORMAT) r->matrixFormat;
    sys->homotopySupport = (r->flags & 1) != 0;
    sys->mixedSystem = (r->flags & 2) != 0;
    sys->jacobianIndex = r->jacobianIndex;
    sys->residualFunc = f->residualFunc;
    sys->residualFuncConstraints = f->residualFuncConstraints;
    sys->residualFuncColumn = f->residualFuncColumn;
    sys->strictTearingFunctionCall = f->strictTearingFunctionCall;
    sys->analyticalJacobianColumn = f->analyticalJacobianColumn;
    sys->initialAnalyticalJacobian = f->initialAnalyticalJacobian;
    sys->initializeStaticNLSData = f->initializeStaticNLSData ? f->initializeStaticNLSData : initializeStaticNLSData;
    sys->freeStaticNLSData = f->freeStaticNLSData ? f->freeStaticNLSData : freeStaticNLSData;
    sys->getIterationVars = f->getIterationVars;
    sys->checkConstraints = f->checkConstraints;
    sys->updateSize = f->updateSize;
    sys->torn_plus_residual_size = r->numEquations;
    sys->eqn_simcode_indices = (int*) malloc((r->numEquations + 1) * sizeof(int));
    memcpy(sys->eqn_simcode_indices, r->equations, r->numEquations * sizeof(int));
    set[r->position] = 1;
  }
  checkPositions(threadData, "nonlinear", set, n);
  free(set);
}
#endif

#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
/**
 * @brief The nominal, min and max of the iteration variables of a linear
 * system, from the init file.
 */
void initializeStaticLSData(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData)
{
  const STATIC_MODEL_DATA *s = data->modelData->staticData;
  const SYSTEM_STATIC_DATA *sys = systemStaticData(threadData, s ? s->linearSystems : NULL,
                                                   s ? s->nLinearSystems : 0, (int) linearSystemData->equationIndex);
  unsigned int r;
  int k, len, i = 0;
  for (r = 0; r < sys->count; r++) {
    const int *run = &sys->values[5 * r];
    const enum var_kind kind = run[4] == 2 ? VAR_KIND_PARAMETER : VAR_KIND_VARIABLE;
    /* -1: a whole resizable array, its size at runtime */
    len = run[3] >= 0 ? run[3]
        : (int) (realScalarIndex(data->simulationInfo, kind, run[1] + 1, 0) - realScalarIndex(data->simulationInfo, kind, run[1], 0));
    for (k = 0; k < len; k++, i++) {
      if (run[4] == 0) {
        linearSystemData->positiveNominal[i] = 1.0;
        linearSystemData->min[i] = -DBL_MAX;
        linearSystemData->max[i] = DBL_MAX;
      } else {
        const size_t scalar = realScalarIndex(data->simulationInfo, kind, run[1], run[2] + k);
        linearSystemData->positiveNominal[i] = getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, kind, scalar);
        linearSystemData->min[i] = getMinFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, kind, scalar);
        linearSystemData->max[i] = getMaxFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, kind, scalar);
      }
    }
  }
}

/**
 * @brief The linear systems from the init file and the functions of the
 * generated code.
 */
void linearSystemsFromInitFile(DATA *data, threadData_t *threadData)
{
  const STATIC_MODEL_DATA *s = data->modelData->staticData;
  const long n = data->modelData->nLinearSystems;
  char *set = (char*) calloc(n + 1, 1);
  size_t i;
  for (i = 0; s && i < s->nLinearSystems; i++) {
    const SYSTEM_STATIC_DATA *r = &s->linearSystems[i];
    const LINEAR_SYSTEM_FUNCTIONS *f;
    LINEAR_SYSTEM_DATA *sys;
    if (r->position < 0 || r->position >= n) {
      free(set);
      raiseStreamPrint(threadData, "The init file has linear system %d at position %d of %ld.", r->equationIndex, r->position, n);
      return;
    }
    f = &data->callback->linearSystemFunctions[r->position];
    sys = &data->simulationInfo->linearSystemData[r->position];
    sys->equationIndex = r->equationIndex;
    sys->size = r->size;
    sys->nnz = r->nnz;
    sys->matrixFormat = (SOLVER_MATRIX_FORMAT) r->matrixFormat;
    sys->method = r->method;
    sys->jacobianIndex = r->jacobianIndex;
    sys->setA = f->setA;
    sys->setb = f->setb;
    sys->residualFunc = f->residualFunc;
    sys->analyticalJacobianColumn = f->analyticalJacobianColumn;
    sys->initialAnalyticalJacobian = f->initialAnalyticalJacobian;
    sys->strictTearingFunctionCall = f->strictTearingFunctionCall;
    sys->checkConstraints = f->checkConstraints;
    sys->updateSize = f->updateSize;
    set[r->position] = 1;
  }
  checkPositions(threadData, "linear", set, n);
  free(set);
}
#endif
