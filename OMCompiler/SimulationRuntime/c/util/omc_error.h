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


#ifndef OMC_ERROR_H
#define OMC_ERROR_H

#include "../openmodelica.h"
#include "omc_msvc.h"

#include <setjmp.h>
#include <stdio.h>
#include <stdarg.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct _FILE_INFO
{
  OMC_W(const char* filename);
  int lineStart;
  int colStart;
  int lineEnd;
  int colEnd;
  int readonly;
} FILE_INFO;

#define omc_dummyFileInfo_val {"",0,0,0,0,0}
DLLDataDirection extern const FILE_INFO omc_dummyFileInfo;

DLLExport extern void printInfo(FILE *stream, FILE_INFO info);
// Defined in omc_error.c
DLLDataDirection extern void (*omc_assert)(threadData_t*, FILE_INFO, const char*, ...);
DLLDataDirection extern void (*omc_assert_warning)(FILE_INFO, const char*, ...);
DLLDataDirection extern void (*omc_terminate)(FILE_INFO, const char*, ...);
DLLDataDirection extern void (*omc_throw)(threadData_t*) __attribute__ ((noreturn));

// Defined in simulation_omc_assert.c
DLLDataDirection extern void (*omc_assert_withEquationIndexes)(threadData_t*,FILE_INFO, const int*, const char*, ...);
DLLDataDirection extern void (*omc_assert_warning_withEquationIndexes)(FILE_INFO, const int*, const char*, ...);

void initDumpSystem(void);
void deactivateLogging(void);
void reactivateLogging(void);
void omc_assert_function(threadData_t*,FILE_INFO info, const char *msg, ...);
/* Reports an assertion that equation code other than C found violated, as
 * assertCommon of the C templates does inline. Bit 0 of flags is the level
 * warning, bit 1 an assertion that is never held (a when-body). raise is
 * omc_assert_withEquationIndexes or, for a warning,
 * omc_assert_warning_withEquationIndexes. valueFormat and values give the
 * values of the variables in the condition. */
/* A function of any type: the raise, warning and terminate functions of the
 * helpers below, which cast it back to its type. */
typedef void (*omc_any_function)(void);
/* The simulation arm of the code generator's assertCommonVar, for native code:
 * `format` has one conversion, %d when isInteger and else a double's. `warning`
 * is omc_assert_warning. */
void omc_assert_model_error(threadData_t *threadData, const int *equationIndexes, omc_any_function warning,
                            modelica_boolean noThrowAsserts, modelica_boolean *needToReThrow,
                            modelica_boolean initial, double time, const char *format, int isInteger, double value);
void omc_invalid_root(threadData_t *threadData, const char *file, int line, double base, double exponent);
/* The messages of a nonlinear system's equation and residual function. */
void omc_nls_solving_message(int index, double time);
/* The casual tearing set `index` of the strict set `strict` (dynamic tearing). */
void omc_nls_casual_message(int index, int strict, double time);
/* debugString of nonlinearSystem.h. */
void omc_info_string(int stream, const char *message);
void omc_nls_failed(threadData_t *threadData, int index, double time);
void omc_nls_iteration_var_not_finite(threadData_t *threadData, int index, const char *name, double value,
                                      double *res, int size, double time);
/* A block of OMC_LOG_INIT messages. */
void omc_init_message_open(const char *message);
void omc_init_message_close(void);
/* What the generated code of a model without the feature does. */
void omc_no_optimica(void);
const char* omc_linearization_message(const char *msg);
void omc_assert_base_clocks(threadData_t *threadData, long nBaseClocks, long initialized);
void omc_unknown_base_partition(int kind, long idx);
void omc_inferred_clock_warning(void);
void omc_assert_state_sets(int nStateSets, int index);
/* The ASUB of an array literal with an index out of bounds. */
void omc_index_out_of_bounds(threadData_t *threadData, const char *array, int index, int n);
void omc_assert_message(threadData_t *threadData, omc_any_function raise, const int *equationIndexes, const char *msg);
void omc_print(const char *s);
void omc_inconsistent_initial_equation(double res, const char *exp);
void omc_ls_solving_message(int index, double time);
void omc_ls_casual_message(int index, int strict, double time);
void omc_ls_failed(threadData_t *threadData, int index, double time);
void omc_division_by_zero(threadData_t *threadData, const char *desc);
void omc_start_message_real(const char *name, double value);
void omc_start_message_integer(const char *name, int value);
/* The message of a reinit: `format` has one conversion for a double. */
void omc_reinit_message(const char *format, double value);
/* `terminate` is omc_terminate. */
void omc_terminate_message(omc_any_function terminate, const char *file, int lineStart, int colStart, int lineEnd, int colEnd,
                           int readonly, const char *msg);
void omc_assert_equation(threadData_t *threadData, const char *file, int lineStart, int colStart, int lineEnd,
                         int colEnd, int readonly, const int *equationIndexes, int flags, omc_any_function raise,
                         modelica_boolean noThrowAsserts, modelica_boolean *needToReThrow, modelica_boolean initial,
                         double time, const char *cond, const char *valueFormat, const double *values,
                         const char *msg);
/* An assert of a function: `head` has one conversion per input, or is NULL for
   the message alone. */
void omc_assert_in_function(threadData_t *threadData, const char *file, int lineStart, int colStart, int lineEnd,
                         int colEnd, int readonly, int warning, const char *head, const char *cond,
                         const char *valueFormat, const double *values, const char *msg);
/* functionBodyExternalFunction around body(threadData, frame): the jump
   buffer for ModelicaError and the mark of the external Strings. Returns 1 if
   the external function raised. */
int omc_external_call(threadData_t *threadData, void (*body)(threadData_t*, void*), void *frame);
/* The log line of an equation for the min, max or nominal attribute of
   variable `name`. */
void omc_attribute_message(const char *attribute, const base_array_t *values, int isInteger, int isScalar,
                           const char *name);
/* A model error in a function: `format` has one conversion. */
void omc_assert_value(threadData_t *threadData, const char *format, int isInteger, double value);
void omc_assert_warning_function(FILE_INFO info,  const char *msg, ...);
/* omc reads its own copy of the message buffer, so an assert in a function
   library dlopened into it reports through these instead of to stderr. The
   raise still belongs to this runtime: the frame owes its releases. */
void omc_set_assert_reporters(void (*err)(threadData_t*, FILE_INFO, const char*, va_list),
                              void (*warn)(FILE_INFO, const char*, va_list));
void omc_terminate_function(FILE_INFO info, const char *msg, ...);
void omc_throw_function(threadData_t*) __attribute__ ((noreturn));
void omc_throw_again(threadData_t*) __attribute__ ((noreturn));
/* threadData, else the calling thread's from mmc_thread_data_key. If there is
   none, print pendingMessage (or the formatted message) and why, then exit. */
threadData_t* omc_thread_data(threadData_t *threadData, const char *pendingMessage);
threadData_t* omc_thread_data_va(threadData_t *threadData, const char *format, va_list args);

enum OMC_LOG_STREAM
{
  OMC_LOG_UNKNOWN = 0,
  OMC_LOG_STDOUT,
  OMC_LOG_ASSERT,

  OMC_LOG_DASSL,
  OMC_LOG_DASSL_STATES,
  OMC_LOG_DEBUG,
  OMC_LOG_DELAY,
  OMC_LOG_DIVISION,
  OMC_LOG_DSS,
  OMC_LOG_DSS_JAC,
  OMC_LOG_DT,
  OMC_LOG_DT_CONS,
  OMC_LOG_EVENTS,
  OMC_LOG_EVENTS_V,
  OMC_LOG_GBODE,
  OMC_LOG_GBODE_V,
  OMC_LOG_GBODE_NLS,
  OMC_LOG_GBODE_NLS_V,
  OMC_LOG_GBODE_STATES,
  OMC_LOG_INIT,
  OMC_LOG_INIT_HOMOTOPY,
  OMC_LOG_INIT_V,
  OMC_LOG_IPOPT,
  OMC_LOG_IPOPT_FULL,
  OMC_LOG_IPOPT_JAC,
  OMC_LOG_IPOPT_HESSE,
  OMC_LOG_IPOPT_ERROR,
  OMC_LOG_JAC,
  OMC_LOG_LS,
  OMC_LOG_LS_V,
  OMC_LOG_MIXED,
  OMC_LOG_MOO,
  OMC_LOG_NLS,
  OMC_LOG_NLS_V,
  OMC_LOG_NLS_HOMOTOPY,
  OMC_LOG_NLS_JAC,
  OMC_LOG_NLS_JAC_TEST,
  OMC_LOG_NLS_JAC_SUMS,
  OMC_LOG_NLS_NEWTON_DIAGNOSTICS,
  OMC_LOG_NLS_DERIVATIVE_TEST,
  OMC_LOG_NLS_SVD,
  OMC_LOG_NLS_SVD_V,
  OMC_LOG_NLS_RES,
  OMC_LOG_NLS_EXTRAPOLATE,
  OMC_LOG_RES_INIT,
  OMC_LOG_RT,
  OMC_LOG_SIMULATION,
  OMC_LOG_SOLVER,
  OMC_LOG_SOLVER_V,
  OMC_LOG_SOLVER_CONTEXT,
  OMC_LOG_SOTI,
  OMC_LOG_SPATIALDISTR,
  OMC_LOG_STATS,
  OMC_LOG_STATS_V,
  OMC_LOG_SUCCESS,
  OMC_LOG_SYNCHRONOUS,
  OMC_LOG_ZEROCROSSINGS,

  OMC_SIM_LOG_MAX
};

enum OMC_LOG_TYPE
{
  OMC_LOG_TYPE_UNKNOWN = 0,
  OMC_LOG_TYPE_INFO,
  OMC_LOG_TYPE_WARNING,
  OMC_LOG_TYPE_ERROR,
  OMC_LOG_TYPE_ASSERT,
  OMC_LOG_TYPE_DEBUG,
  OMC_LOG_TYPE_MAX
};

DLLDataDirection extern const int firstOMCErrorStream;
DLLDataDirection extern const char *OMC_LOG_STREAM_NAME[OMC_SIM_LOG_MAX];
DLLDataDirection extern const char *OMC_LOG_STREAM_DESC[OMC_SIM_LOG_MAX];
DLLDataDirection extern const char *OMC_LOG_STREAM_DETAILED_DESC[OMC_SIM_LOG_MAX];
DLLDataDirection extern const char *OMC_LOG_TYPE_DESC[OMC_LOG_TYPE_MAX];

DLLDataDirection extern int omc_useStream[OMC_SIM_LOG_MAX];
DLLDataDirection extern int omc_showAllWarnings;

/* A message that is shown in LOG_STDOUT or LOG_ASSERT, but belongs to `stream`,
 * e.g. the warning of a solver. An FMU logs it in the category of `stream`. */
#define OMC_LOG_STDOUT_OF(stream)    (64 + (stream))
#define OMC_LOG_ASSERT_OF(stream)    (128 + (stream))
/* The stream that shows a message, and the stream it belongs to. */
#define OMC_LOG_SHOWN(stream)        ((stream) < 64 ? (stream) : (stream) < 128 ? OMC_LOG_STDOUT : OMC_LOG_ASSERT)
#define OMC_LOG_OWNER(stream)        ((stream) & 63)

#define OMC_ACTIVE_STREAM(stream)    (omc_useStream[OMC_LOG_SHOWN(stream)])
#define OMC_ACTIVE_WARNING_STREAM(stream)    (omc_showAllWarnings || OMC_ACTIVE_STREAM(stream))

extern void (*messageFunction)(int type, int stream, FILE_INFO info, int indentNext, char *msg, int subline, const int *indexes);
DLLDataDirection extern void (*messageClose)(int stream);
extern void (*messageCloseWarning)(int stream);

#if !defined(OMC_MINIMAL_LOGGING)
extern void infoStreamPrint(int stream, int indentNext, const char *format, ...) __attribute__ ((format (printf, 3, 4)));
extern void va_infoStreamPrint(int stream, int indentNext, const char *format, va_list ap);
extern void infoStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, ...) __attribute__ ((format (printf, 5, 6)));
extern void warningStreamPrint(int stream, int indentNext, const char *format, ...) __attribute__ ((format (printf, 3, 4)));
extern void va_warningStreamPrint(int stream, int indentNext, const char *format,va_list ap);
extern void warningStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, ...) __attribute__ ((format (printf, 5, 6)));
extern void va_warningStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format,va_list ap);
extern void warningStreamPrintWithLimit(int stream, int indentNext, unsigned long nDisplayed, unsigned long maxWarnDisplays, const char *format, ...) __attribute__ ((format (printf, 5, 6)));
extern void warningStreamPrintLimitReached(int stream, int indentNext, unsigned long maxWarnDisplays);
extern void errorStreamPrint(int stream, int indentNext, const char *format, ...) __attribute__ ((format (printf, 3, 4)));
extern void va_errorStreamPrint(int stream, int indentNext, const char *format, va_list ap);
extern void va_errorStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format,va_list ap);
#else
static inline void infoStreamPrint(int stream, int indentNext, const char *format, ...) {}
static inline void va_infoStreamPrint(int stream, int indentNext, const char *format, va_list ap) {}
static inline void infoStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, ...) {}
static inline void warningStreamPrint(int stream, int indentNext, const char *format, ...) {}
static inline void va_warningStreamPrint(int stream, int indentNext, const char *format,va_list ap) {}
static inline void warningStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, ...) {}
static inline void va_warningStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format,va_list ap) {}
static inline void warningStreamPrintWithLimit(int stream, int indentNext, unsigned long nDisplayed, unsigned long maxWarnDisplays, const char *format, ...) {}
static inline void warningStreamPrintLimitReached(int stream, int indentNext, unsigned long maxWarnDisplays) {}
static inline void errorStreamPrint(int stream, int indentNext, const char *format, ...) {}
static inline void va_errorStreamPrint(int stream, int indentNext, const char *format, va_list ap) {}
static inline void va_errorStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format,va_list ap) {}
#endif

extern void va_throwStreamPrint(threadData_t *threadData, const char *format, va_list ap) __attribute__ ((noreturn));
extern void throwStreamPrint(threadData_t *threadData, const char *format, ...) __attribute__ ((format (printf, 2, 3), noreturn));
extern void throwStreamPrintWithEquationIndexes(threadData_t *threadData, FILE_INFO info, const int *indexes, const char *format, ...) __attribute__ ((format (printf, 4, 5), noreturn));

/* Raise instead of throw: generated code checks the flag and leaves through its
   own _return:, so no frame is skipped. */
extern void raiseStreamPrint(threadData_t *threadData, const char *format, ...) __attribute__ ((format (printf, 2, 3)));
extern void raiseStreamPrintWithEquationIndexes(threadData_t *threadData, FILE_INFO info, const int *indexes, const char *format, ...) __attribute__ ((format (printf, 4, 5)));
/* assertStreamPrint that raises: the function returns `value` (nothing in a void function). */
#define assertStreamReturn(threadData, cond, value, ...) \
  do { if (!(cond)) { raiseStreamPrint((threadData), __VA_ARGS__); return value; } } while (0)
/* The last model error a nonlinear solver swallowed without printing it. */
extern void omc_note_suppressed_error(threadData_t *threadData, const char *format, va_list args);
extern const char* omc_last_suppressed_error(void);
extern void omc_clear_last_suppressed_error(void);
/* OMC_ERROR_RAISED and OMC_ERROR_CLEAR in one, for a caller that cannot see the
   field: the Rust simulation runtime mirrors threadData_t only as far as
   `parent`, because what follows depends on build options. */
extern void omc_error_raise(threadData_t *threadData);
extern int omc_error_take(threadData_t *threadData);
extern jmp_buf *omc_external_jump_buffer(threadData_t *threadData);
#ifdef HAVE_VA_MACROS
#define assertStreamPrint(threadData, cond, ...) if (!(cond)) {throwStreamPrint((threadData), __VA_ARGS__); assert(0);}
#else
static void OMC_INLINE assertStreamPrint(threadData_t *threadData, int cond, const char *format, ...) __attribute__ ((format (printf, 3, 4)));
static void OMC_INLINE assertStreamPrint(threadData_t *threadData, int cond, const char *format, ...)
{
  va_list args;
  if (cond) return;
  va_start(args, format);
  va_throwStreamPrint(threadData,format,args);
  va_end(args);
}
#endif

/* A failed check in a runtime function sets the error state, as omc_assert
   does, and the function returns: the generated code checks the state. */
void omc_check_failed(const char *file, int line, const char *func, const char *expr);
#define omc_check(expr) \
  do { if (!(expr)) { omc_check_failed(__FILE__, __LINE__, __func__, #expr); return; } } while (0)
#define omc_check_return(expr, value) \
  do { if (!(expr)) { omc_check_failed(__FILE__, __LINE__, __func__, #expr); return (value); } } while (0)

#ifdef __cplusplus
}
#endif

#endif
