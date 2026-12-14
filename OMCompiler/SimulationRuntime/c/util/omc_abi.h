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

#ifndef OMC_ABI_H
#define OMC_ABI_H

#include <stdint.h>

/* A pointer, size_t or long member of a struct that generated code reads:
 * 8 bytes, aligned to 8, on every target. The structs then have the layout
 * of LP64 also on 32-bit targets and Windows, and generated code does not
 * depend on the target. Member access and initializers are unchanged. */
#define OMC_W(...) union { __VA_ARGS__; uint64_t OMC_ABI_NAME(omc_w_, __LINE__); }

/* An rtclock_t member, 16 bytes on every target. */
#define OMC_W16(...) union { __VA_ARGS__; uint64_t OMC_ABI_NAME(omc_w16_, __LINE__)[2]; }

/* An array of n pointers, 8 bytes each on every target. */
#define OMC_W_ARRAY(n, ...) union { __VA_ARGS__; uint64_t OMC_ABI_NAME(omc_wa_, __LINE__)[n]; }

#define OMC_ABI_NAME(prefix, line) OMC_ABI_NAME2(prefix, line)
#define OMC_ABI_NAME2(prefix, line) prefix##line

#endif
