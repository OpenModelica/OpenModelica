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

#ifndef _RATIONAL_H_
#define _RATIONAL_H_

#include "omc_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

/**
 * @brief Underlying integer type
 */
typedef long rat_int_t;
#define RAT_INT_ABS labs
#define RAT_INT_MIN LONG_MIN
#define RAT_FMT "%ld"

/**
 * @brief Rational number num/den
 */
typedef struct RATIONAL {
  OMC_W(rat_int_t num);  /**< numerator */
  OMC_W(rat_int_t den);  /**< denominator */
} RATIONAL;

RATIONAL makeRATIONAL(rat_int_t num, rat_int_t den);

RATIONAL addRat(RATIONAL r1, RATIONAL r2);
RATIONAL negRat(RATIONAL r);
RATIONAL subRat(RATIONAL r1, RATIONAL r2);
RATIONAL mulRat(RATIONAL r1, RATIONAL r2);
RATIONAL invRat(RATIONAL r);
RATIONAL divRat(RATIONAL r1, RATIONAL r2);

double rat2Real(RATIONAL r);
RATIONAL int2Rat(rat_int_t n);
rat_int_t ceilRat(RATIONAL r);
rat_int_t ceilRatStrict(RATIONAL r);
rat_int_t floorRat(RATIONAL r);
rat_int_t floorRatStrict(RATIONAL r);

#ifdef __cplusplus
}
#endif

#endif
