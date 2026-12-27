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

/* What the component interfaces need of an instance beyond the FMI 3.0 C API. */

#include "fmu3_model_interface.h"

size_t omc_fmu_n_values(const fmi3ValueReference vrs[], size_t n)
{
  size_t values = 0;
  for (size_t i = 0; i < n; i++) {
    int length = mapValueReference(&omc_fmu_model.arrays, vrs[i]);
    values += length < 0 ? 1 : length;
  }
  return values;
}

size_t omc_fmu_n_states(void)
{
  return NUMBER_OF_STATES;
}

size_t omc_fmu_n_event_indicators(void)
{
  return NUMBER_OF_EVENT_INDICATORS;
}

unsigned int omc_fmu_mode(fmi3Instance instance)
{
  return ((ModelInstance3 *)instance)->comp->state;
}

void omc_fmu_set_mode(fmi3Instance instance, unsigned int mode)
{
  ((ModelInstance3 *)instance)->comp->state = (ModelState)mode;
}

fmi3Status omc_fmu_set_input_derivatives(fmi3Instance instance, const fmi3ValueReference vrs[], size_t n,
    const fmi3Int32 orders[], const fmi3Float64 values[])
{
  return (fmi3Status)omcSetRealInputDerivatives(((ModelInstance3 *)instance)->comp, vrs, n, orders, values);
}
