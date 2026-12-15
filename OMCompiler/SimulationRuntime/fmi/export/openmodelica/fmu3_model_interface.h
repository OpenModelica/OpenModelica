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
 * FMI 3.0 model interface for OpenModelica generated FMUs: the instance of the
 * FMI 3.0 C API (fmu3_model_interface.c) around the shared model instance.
 */

#ifndef __FMU3_MODEL_INTERFACE_H__
#define __FMU3_MODEL_INTERFACE_H__

#include "fmi3Functions.h"
#include "fmu_model_interface.h"

#ifdef __cplusplus
extern "C" {
#endif

/* make sure all compiler use the same alignment policies for structures */
#if defined _MSC_VER || defined __GNUC__
#pragma pack(push,8)
#endif

/* ---------------------------------------------------------------------------
 * FMI 3.0 wrapper around the internal model instance
 * ------------------------------------------------------------------------- */

/* Which FMI 3.0 interface an instance was created for. */
#define FMI3_INTERFACE_ME 0
#define FMI3_INTERFACE_CS 1
#define FMI3_INTERFACE_SE 2

/* Wrapper carrying the FMI 3.0 callback and environment around the internal
   model instance. */
typedef struct {
  ModelInstance      *comp;                 /* internal model instance */
  fmi3LogMessageCallback         logMessage;
  fmi3InstanceEnvironment        instanceEnvironment;
  fmi3IntermediateUpdateCallback intermediateUpdate; /* CS only, may be NULL */
  int                 interfaceType;        /* FMI3_INTERFACE_ME/CS/SE */
  int                 eventModeUsed;        /* CS only: master enabled Event Mode */
  int                 earlyReturnAllowed;   /* CS only: master allows early return */
} ModelInstance3;

/* reset alignment policy to the one set before reading this file */
#if defined _MSC_VER || defined __GNUC__
#pragma pack(pop)
#endif

#ifdef __cplusplus
}
#endif

#endif /* __FMU3_MODEL_INTERFACE_H__ */
