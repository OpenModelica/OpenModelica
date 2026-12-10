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

/* The errors of the C runtime's data-type functions in wasm: an error sets
   errorState of this library's thread data and keeps the first message, which
   the caller reports. */
#include <stdarg.h>
#include <stdio.h>

#include "openmodelica.h"
#include "gc/omc_gc.h"
#include "util/division.h"
#include "util/omc_error.h"

static threadData_t thread;
static char message[2048];

const FILE_INFO omc_dummyFileInfo = omc_dummyFileInfo_val;

static void raise_va(const char *format, va_list ap)
{
  if (!thread.errorState) {
    vsnprintf(message, sizeof(message), format, ap);
  }
  thread.errorState = 1;
}

static void assert_function(threadData_t *threadData, FILE_INFO info, const char *msg, ...)
{
  va_list ap;
  va_start(ap, msg);
  raise_va(msg, ap);
  va_end(ap);
}

void (*omc_assert)(threadData_t*, FILE_INFO, const char*, ...) = assert_function;

void omc_check_failed(const char *file, int line, const char *func, const char *expr)
{
  omc_assert(NULL, omc_dummyFileInfo, "%s:%d: %s: Assertion `%s` failed.", file, line, func, expr);
}

void raiseStreamPrint(threadData_t *threadData, const char *format, ...)
{
  va_list ap;
  va_start(ap, format);
  raise_va(format, ap);
  va_end(ap);
}

modelica_real division_error(threadData_t *threadData, modelica_real b, const char *division_str, const char *file, long line)
{
  raiseStreamPrint(threadData, "division by zero in partial equation: %s", division_str);
  return b;
}

modelica_real __OMC_DIV_SIM_SLOW(threadData_t *threadData, const modelica_real a, const modelica_real b, const char *msg,
                                 const int *equationIndexes, modelica_boolean noThrowDivZero, const modelica_real time_,
                                 const modelica_boolean initial_)
{
  if (b == 0.0 && initial_ && a == 0.0) {
    return 0.0;
  }
  if (b == 0.0 && !noThrowDivZero) {
    raiseStreamPrint(threadData, "division by zero at time %.16g, (a=%.16g) / (b=%.16g), where divisor b expression is: %s",
                     time_, a, b, msg);
  }
  return a / b;
}

void mmc_do_out_of_memory(void)
{
  __builtin_trap();
}

threadData_t* omc_data_types_thread_data(void)
{
  return &thread;
}

const char* omc_data_types_message(void)
{
  return message;
}

void omc_data_types_clear(void)
{
  thread.errorState = 0;
  message[0] = '\0';
}
