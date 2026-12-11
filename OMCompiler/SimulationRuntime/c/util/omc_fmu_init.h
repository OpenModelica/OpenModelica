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
 * resources/<prefix>_init.bin of a C FMU 2.0 or 3.0: the default experiment
 * and the info and attributes of the variables of the MODEL_DATA arrays,
 * written by omc (Compiler/SimCode/SerializeInitBin.mo). It has the format of
 * the init file of a simulation (omc_init_bin.h) without the alias and
 * sensitivity variables, the descriptions and the units.
 */

#ifndef OMC_FMU_INIT_H
#define OMC_FMU_INIT_H

#include "../simulation_data.h"
#include "omc_init_bin.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct OMC_FMU_INIT OMC_FMU_INIT;

/* Opens <resourcesDir>/<modelFilePrefix>_init.bin and checks all of it against
 * the sizes in modelData. Never NULL; omc_fmu_init_error says if it failed. */
OMC_FMU_INIT* omc_fmu_init_load(const MODEL_DATA *modelData);
const char* omc_fmu_init_error(const OMC_FMU_INIT *init);
void omc_fmu_init_free(OMC_FMU_INIT *init);

/* The default experiment. */
void omc_fmu_init_experiment(const OMC_FMU_INIT *init, SIMULATION_INFO *simulationInfo);
/* The file as omc_fmu_init_load read it, until the first omc_fmu_init_variables. */
const omc_init_bin* omc_fmu_init_bin(const OMC_FMU_INIT *init);
/* With startOnly, the start attributes, else also the info, dimensions and
 * other attributes. Each call reads the file again. */
void omc_fmu_init_variables(OMC_FMU_INIT *init, MODEL_DATA *modelData, int startOnly);

#ifdef __cplusplus
}
#endif

#endif
