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

#ifndef OMC_ARRAY_INDEX_H
#define OMC_ARRAY_INDEX_H

#include "../simulation_data.h"
#include "../util/varinfo.h"

#ifdef __cplusplus
extern "C"
{
#endif

  void allocateArrayIndexMaps(MODEL_DATA *modelData,
                              SIMULATION_INFO *simulationInfo,
                              threadData_t *threadData);

  void freeArrayIndexMaps(SIMULATION_INFO *simulationInfo);

  void allocateArrayReverseIndexMaps(MODEL_DATA *modelData,
                                     SIMULATION_INFO *simulationInfo,
                                     threadData_t *threadData);

  void freeArrayReverseIndexMaps(SIMULATION_INFO *simulationInfo);

  size_t calculateLength(DIMENSION_INFO *dimensionInfo,
                         STATIC_INTEGER_DATA *integerParameterData,
                         long nParametersIntegerArray);

  void printFlattenedNames(FILE *stream,
                           const char *separator,
                           const char *name,
                           DIMENSION_INFO *dimension_info);

  int printArrayElementName(char *buffer,
                            size_t buffer_size,
                            const char *name,
                            const DIMENSION_INFO *dimension_info,
                            size_t linear_address,
                            modelica_boolean derivativeSubscriptInside);

  size_t multiDimArrayToLinearIndex(DIMENSION_INFO *dimension,
                                    size_t *array_index);

  size_t *linearToMultiDimArrayIndex(DIMENSION_INFO *dimension,
                                     size_t linear_address);

  void printMultiDimArrayIndex(DIMENSION_INFO *dimension_info,
                               size_t linear_address,
                               char* buffer,
                               size_t buffer_size);

  size_t attributeElementIndex(const base_array_t *attribute,
                               size_t dim_idx);

  void calculateAllScalarLength(MODEL_DATA *modelData);

  char *omc_array_element_name(const char *name, int ndims, const modelica_integer *dims, size_t k);
  void computeVarIndices(SIMULATION_INFO *simulationInfo,
                         MODEL_DATA *modelData);

  void computeVarsReverseIndex(void *variableData,
                               enum var_type type,
                               size_t num_variables,
                               array_index_t* reverseIndex);

  void computeVarReverseIndices(SIMULATION_INFO *simulationInfo,
                                MODEL_DATA *modelData);

  modelica_real getStartFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                      const MODEL_DATA *modelData,
                                      enum var_type type,
                                      enum var_kind kind,
                                      size_t scalar_idx);

  modelica_real getPositiveNominalFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                                const MODEL_DATA *modelData,
                                                enum var_kind kind,
                                                size_t scalar_idx);

  modelica_real getNominalSignFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                            const MODEL_DATA *modelData,
                                            enum var_kind kind,
                                            size_t scalar_idx);

  void setPositiveNominalFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                       MODEL_DATA *modelData,
                                       enum var_kind kind,
                                       size_t scalar_idx,
                                       modelica_real positiveNominal);

  modelica_real getMinFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                    const MODEL_DATA *modelData,
                                    enum var_type type,
                                    enum var_kind kind,
                                    size_t scalar_idx);

  modelica_real getMaxFromScalarIdx(const SIMULATION_INFO *simulationInfo,
                                    const MODEL_DATA *modelData,
                                    enum var_type type,
                                    enum var_kind kind,
                                    size_t scalar_idx);

#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0 || defined(OMC_FMI_DAE_MODE)
  void initializeStaticNLSData(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* sysData,
                               modelica_boolean initSparsePattern, modelica_boolean initNonlinearPattern);
  void freeStaticNLSData(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* sysData);
  void nonlinearSystemsFromInitFile(DATA *data, threadData_t *threadData);
#endif
#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
  void initializeStaticLSData(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData);
  void linearSystemsFromInitFile(DATA *data, threadData_t *threadData);
#endif

#ifdef __cplusplus
}
#endif

#endif
