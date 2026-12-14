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

/* The functions of libm whose last bit differs between implementations, from
 * the host: the runtime module and the model compute what the C target does.
 * Linked ahead of libc, whose definitions it replaces. */

#define OMC_HOST_LIBM1(f)                                                              \
  __attribute__((import_module("omc_libm"), import_name(#f))) double omc_host_##f(double); \
  double f(double x) { return omc_host_##f(x); }

#define OMC_HOST_LIBM2(f)                                                                      \
  __attribute__((import_module("omc_libm"), import_name(#f))) double omc_host_##f(double, double); \
  double f(double x, double y) { return omc_host_##f(x, y); }

OMC_HOST_LIBM1(sin)
OMC_HOST_LIBM1(cos)
OMC_HOST_LIBM1(tan)
OMC_HOST_LIBM1(asin)
OMC_HOST_LIBM1(acos)
OMC_HOST_LIBM1(atan)
OMC_HOST_LIBM1(sinh)
OMC_HOST_LIBM1(cosh)
OMC_HOST_LIBM1(tanh)
OMC_HOST_LIBM1(asinh)
OMC_HOST_LIBM1(acosh)
OMC_HOST_LIBM1(atanh)
OMC_HOST_LIBM1(exp)
OMC_HOST_LIBM1(exp2)
OMC_HOST_LIBM1(expm1)
OMC_HOST_LIBM1(log)
OMC_HOST_LIBM1(log2)
OMC_HOST_LIBM1(log10)
OMC_HOST_LIBM1(log1p)
OMC_HOST_LIBM1(cbrt)
OMC_HOST_LIBM2(pow)
OMC_HOST_LIBM2(atan2)
OMC_HOST_LIBM2(hypot)
