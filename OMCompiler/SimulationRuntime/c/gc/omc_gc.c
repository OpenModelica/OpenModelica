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
 * Adrian Pop [Adrian.Pop@liu.se]
 * This file defines the allocation interface of the runtime.
 *
 *
 */

#include "../omc_simulation_settings.h"
#include "omc_gc.h"
#include "../util/omc_error.h"
#include "../util/omc_file.h"
#include "../util/omc_init.h"

static mmc_GC_state_type x_mmc_GC_state = {0};
mmc_GC_state_type *mmc_GC_state = &x_mmc_GC_state;

void mmc_do_out_of_memory(void)
{
  threadData_t *threadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key);
#if (defined(OMC_MINIMAL_RUNTIME) || defined(OMC_FMI_RUNTIME))
  omc_assert(threadData, omc_dummyFileInfo, "Out of memory!");
#else
  omc_assert_warning(omc_dummyFileInfo, "Out of memory! Faking a stack overflow.");
  mmc_do_stackoverflow(threadData);
#endif
  abort();  // Silence invalid noreturn warning. This is never reached.
}

