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

#ifndef OMC_FMU_MODEL_H
#define OMC_FMU_MODEL_H

#include "../simulation_data.h"

#ifdef __cplusplus
extern "C" {
#endif

/* The Co-Simulation solver of fmu_model_interface.c. */
typedef struct OMC_FMU_CO_SIMULATION OMC_FMU_CO_SIMULATION;
extern const OMC_FMU_CO_SIMULATION omc_fmu_co_simulation;

/* Value references, sorted, and the number each one maps to. */
typedef struct {
  int size;
  const unsigned int *vrs;
  const int *values;
} OMC_FMU_VR_MAP;

/* What the FMI interface needs to know of the model. The generated
 * <model>_FMU.c defines it, so the interface is the same for all models. */
typedef struct {
  const char *guid;
  int nStates;                /* without the dummy state */
  int nEventIndicators;
  int nReals;
  int nRealInputs;
  int nIntegers;
  int nBooleans;
  int nStrings;
  int nExternalObjects;
  int nClocks;
  int nExternalFunctions;
  const unsigned int *vrStates;
  const unsigned int *vrStatesDerivatives;
  OMC_FMU_VR_MAP realInputs;        /* the number of the input */
  OMC_FMU_VR_MAP realOutputs;       /* the number of the output */
  OMC_FMU_VR_MAP outputDerivatives; /* the value reference of the derivative */
  OMC_FMU_VR_MAP initialUnknowns;   /* the index in the FMIDERINIT Jacobian */
  OMC_FMU_VR_MAP initialKnowns;     /* the index in the FMIDERINIT Jacobian */
  OMC_FMU_VR_MAP directionalKnowns;   /* FMI 3.0: the FMIDER seed index */
  OMC_FMU_VR_MAP directionalUnknowns; /* FMI 3.0: the FMIDER result index */
  OMC_FMU_VR_MAP adjointKnowns;       /* FMI 3.0: the FMIDERADJ result index */
  OMC_FMU_VR_MAP adjointUnknowns;     /* FMI 3.0: the FMIDERADJ seed index */
  OMC_FMU_VR_MAP arrays;            /* FMI 3.0: the number of elements */
  int fmi3DirectionalUsesJacobianMap;
  /* NULL if the model has no external functions that the importer sets. */
  int (*setExternalFunction)(unsigned int vr, const void *value);
  /* &omc_fmu_co_simulation, or NULL for an FMU without Co-Simulation: its
     link then leaves out the integrators. */
  const OMC_FMU_CO_SIMULATION *coSimulation;
} OMC_FMU_MODEL;

extern const OMC_FMU_MODEL omc_fmu_model;
extern void omc_fmu_setupDataStruc(DATA *data, threadData_t *threadData);

#define MODEL_GUID                  (omc_fmu_model.guid)
#define NUMBER_OF_STATES            (omc_fmu_model.nStates)
#define NUMBER_OF_EVENT_INDICATORS  (omc_fmu_model.nEventIndicators)
#define NUMBER_OF_REALS             (omc_fmu_model.nReals)
#define NUMBER_OF_REAL_INPUTS       (omc_fmu_model.nRealInputs)
#define NUMBER_OF_INTEGERS          (omc_fmu_model.nIntegers)
#define NUMBER_OF_BOOLEANS          (omc_fmu_model.nBooleans)
#define NUMBER_OF_STRINGS           (omc_fmu_model.nStrings)
#define NUMBER_OF_EXTERNALOBJECTS   (omc_fmu_model.nExternalObjects)
#define NUMBER_OF_CLOCKS            (omc_fmu_model.nClocks)
#define NUMBER_OF_EXTERNALFUNCTIONS (omc_fmu_model.nExternalFunctions)

/* FMI 3.0 value references are unique over all base types: the per-type value
 * references of FMI 2.0 shifted by the offsets below. Time follows the clocks,
 * then the event indicators. */
#define FMI3_REAL_VR_OFFSET           0
#define FMI3_INTEGER_VR_OFFSET        (NUMBER_OF_REALS)
#define FMI3_BOOLEAN_VR_OFFSET        (FMI3_INTEGER_VR_OFFSET + NUMBER_OF_INTEGERS)
#define FMI3_STRING_VR_OFFSET         (FMI3_BOOLEAN_VR_OFFSET + NUMBER_OF_BOOLEANS)
#define FMI3_BINARY_VR_OFFSET         (FMI3_STRING_VR_OFFSET + NUMBER_OF_STRINGS)
#define FMI3_CLOCK_VR_OFFSET          (FMI3_BINARY_VR_OFFSET + NUMBER_OF_EXTERNALOBJECTS)
#define FMI3_TIME_VR                  (FMI3_CLOCK_VR_OFFSET + NUMBER_OF_CLOCKS)
#define FMI3_EVENT_INDICATOR_VR_START (FMI3_TIME_VR + 1)
/* modelDescription.xml lists time only when the model has no other variable. */
#define FMI2_TIME_VR                  FMI3_TIME_VR

#ifdef __cplusplus
}
#endif

#endif
