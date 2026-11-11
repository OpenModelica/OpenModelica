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

#include "setjmp.h"
#include <stdio.h>
#include <stdlib.h>
#include "omc_error.h"
#include <string.h>
#include "omc_init.h"
#include "simulation_options.h"
#include "ModelicaUtilitiesExtra.h"
#include "real_array.h"
#include "integer_array.h"

const FILE_INFO omc_dummyFileInfo = omc_dummyFileInfo_val;

void (*omc_assert)(threadData_t*,FILE_INFO info,const char *msg,...) = omc_assert_function;
void (*omc_assert_warning)(FILE_INFO info,const char *msg,...) = omc_assert_warning_function;
void (*omc_terminate)(FILE_INFO info,const char *msg,...) = omc_terminate_function;
void (*omc_throw)(threadData_t*) __attribute__ ((noreturn)) = omc_throw_function;

/* An error raised from code that got no threadData (ModelicaError, an external
   function's assert) finds it through mmc_thread_data_key. Without it there is no
   jump buffer to leave through, so report and exit rather than crash. The key
   comes up empty when the executable or an external library linked its own copy
   of the pthread library: each copy keeps its own thread-specific values. */
threadData_t* omc_thread_data(threadData_t *threadData, const char *pendingMessage)
{
  if (threadData) {
    return threadData;
  }
  threadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key);
  if (threadData) {
    return threadData;
  }
  if (pendingMessage) {
    fprintf(stderr, "%s\n", pendingMessage);
  }
  fputs("Internal error: the calling thread has no OpenModelica thread data, so the error "
        "cannot be handled and the simulation is aborted.\n"
        "This happens when the simulation executable or an external library links its "
        "own copy of the pthread library (e.g. a static libwinpthread) instead of the "
        "one the OpenModelica runtime uses.\n", stderr);
  fflush(NULL);
  exit(1);
}


const int firstOMCErrorStream = 1;
/* OMC_LOG_STDOUT_OF and OMC_LOG_ASSERT_OF need a stream to fit in 6 bits. */
typedef char omc_log_streams_fit_in_6_bits[OMC_SIM_LOG_MAX <= 64 ? 1 : -1];

const char *OMC_LOG_STREAM_NAME[OMC_SIM_LOG_MAX] = {
  "LOG_UNKNOWN",
  "LOG_STDOUT",
  "LOG_ASSERT",

  "LOG_DASSL",
  "LOG_DASSL_STATES",
  "LOG_DEBUG",
  "LOG_DELAY",
  "LOG_DIVISION",
  "LOG_DSS",
  "LOG_DSS_JAC",
  "LOG_DT",
  "LOG_DT_CONS",
  "LOG_EVENTS",
  "LOG_EVENTS_V",
  "LOG_GBODE",
  "LOG_GBODE_V",
  "LOG_GBODE_NLS",
  "LOG_GBODE_NLS_V",
  "LOG_GBODE_STATES",
  "LOG_INIT",
  "LOG_INIT_HOMOTOPY",
  "LOG_INIT_V",
  "LOG_IPOPT",
  "LOG_IPOPT_FULL",
  "LOG_IPOPT_JAC",
  "LOG_IPOPT_HESSE",
  "LOG_IPOPT_ERROR",
  "LOG_JAC",
  "LOG_LS",
  "LOG_LS_V",
  "LOG_MIXED",
  "LOG_MOO",
  "LOG_NLS",
  "LOG_NLS_V",
  "LOG_NLS_HOMOTOPY",
  "LOG_NLS_JAC",
  "LOG_NLS_JAC_TEST",
  "LOG_NLS_JAC_SUMS",
  "LOG_NLS_NEWTON_DIAGNOSTICS",
  "LOG_NLS_DERIVATIVE_TEST",
  "LOG_NLS_SVD",
  "LOG_NLS_SVD_V",
  "LOG_NLS_RES",
  "LOG_NLS_EXTRAPOLATE",
  "LOG_RES_INIT",
  "LOG_RT",
  "LOG_SIMULATION",
  "LOG_SOLVER",
  "LOG_SOLVER_V",
  "LOG_SOLVER_CONTEXT",
  "LOG_SOTI",
  "LOG_SPATIALDISTR",
  "LOG_STATS",
  "LOG_STATS_V",
  "LOG_SUCCESS",
  "LOG_SYNCHRONOUS",
  "LOG_ZEROCROSSINGS",
};

const char *OMC_LOG_STREAM_DESC[OMC_SIM_LOG_MAX] = {
  "unknown",
  "this stream is always active, can be disabled with -lv=-LOG_STDOUT",         /* OMC_LOG_STDOUT */
  "this stream is always active, can be disabled with -lv=-LOG_ASSERT",         /* OMC_LOG_ASSERT */

  "additional information about dassl solver",                                  /* OMC_LOG_DASSL */
  "outputs the states at every dassl call",                                     /* OMC_LOG_DASSL_STATES */
  "additional debug information",                                               /* OMC_LOG_DEBUG */
  "debug information for delay operator",                                       /* OMC_LOG_DELAY */
  "Log division by zero",                                                       /* OMC_LOG_DIVISION */
  "outputs information about dynamic state selection",                          /* OMC_LOG_DSS */
  "outputs jacobian of the dynamic state selection",                            /* OMC_LOG_DSS_JAC */
  "additional information about dynamic tearing",                               /* OMC_LOG_DT */
  "additional information about dynamic tearing (local and global constraints)",/* OMC_LOG_DT_CONS */
  "additional information during event iteration",                              /* OMC_LOG_EVENTS */
  "verbose logging of event system",                                            /* OMC_LOG_EVENTS_V */
  "information about GBODE solver",                                             /* OMC_LOG_GBODE */
  "verbose information about GBODE solver",                                     /* OMC_LOG_GBODE_V */
  "log non-linear solver process of GBODE solver",                              /* OMC_LOG_GBODE_NLS */
  "verbose log non-linear solver process of GBODE solver",                      /* OMC_LOG_GBODE_NLS_V */
  "output states at every GBODE call",                                          /* OMC_LOG_GBODE_STATES */
  "additional information during initialization",                               /* OMC_LOG_INIT */
  "log homotopy initialization",                                                /* OMC_LOG_INIT_HOMOTOPY */
  "verbose information during initialization",                                  /* OMC_LOG_INIT_V */
  "information from Ipopt",                                                     /* OMC_LOG_IPOPT */
  "more information from Ipopt",                                                /* OMC_LOG_IPOPT_FULL*/
  "check jacobian matrix with Ipopt",                                           /* OMC_LOG_IPOPT_JAC*/
  "check hessian matrix with Ipopt",                                            /* OMC_LOG_IPOPT_HESSE*/
  "print max error in the optimization",                                        /* OMC_LOG_IPOPT_ERROR*/
  "outputs the jacobian matrix used by ODE solvers",                            /* OMC_LOG_JAC */
  "logging for linear systems",                                                 /* OMC_LOG_LS */
  "verbose logging of linear systems",                                          /* OMC_LOG_LS_V */
  "logging for mixed systems",                                                  /* OMC_LOG_MIXED */
  "logging for dynamic optimization library MOO",                               /* OMC_LOG_MOO */
  "logging for nonlinear systems",                                              /* OMC_LOG_NLS */
  "verbose logging of nonlinear systems",                                       /* OMC_LOG_NLS_V */
  "logging of homotopy solver for nonlinear systems",                           /* OMC_LOG_NLS_HOMOTOPY */
  "outputs the jacobian of nonlinear systems",                                  /* OMC_LOG_NLS_JAC */
  "tests the analytical jacobian of nonlinear systems",                         /* OMC_LOG_NLS_JAC_TEST */
  "tests the absolute sums of rows and cols in Kinsol Jacobian",                /* OMC_LOG_NLS_JAC_SUMS */
  "newton diagnostics (see: https://doi.org/10.1016/j.amc.2021.125991)",        /* OMC_LOG_NLS_NEWTON_DIAGNOSTICS */
  "test derivatives in KINSOL nonlinear systems",                               /* OMC_LOG_NLS_DERIVATIVE_TEST */
  "perform a SVD analysis in KINSOL nonlinear systems",                         /* OMC_LOG_NLS_SVD */
  "perform a SVD analysis in KINSOL nonlinear systems (verbose)",               /* OMC_LOG_NLS_SVD_V */
  "outputs every evaluation of the residual function",                          /* OMC_LOG_NLS_RES */
  "outputs debug information about extrapolate process",                        /* OMC_LOG_NLS_EXTRAPOLATE */
  "outputs residuals of the initialization",                                    /* OMC_LOG_RES_INIT */
  "additional information regarding real-time processes",                       /* OMC_LOG_RT */
  "additional information about simulation process",                            /* OMC_LOG_SIMULATION */
  "additional information about solver process",                                /* OMC_LOG_SOLVER */
  "verbose information about the integration process",                          /* OMC_LOG_SOLVER_V */
  "context information during the solver process",                              /* OMC_LOG_SOLVER_CONTEXT" */
  "final solution of the initialization",                                       /* OMC_LOG_SOTI */
  "logging of internal operations for spatialDistribution",                     /* OMC_LOG_SPATIALDISTR */
  "additional statistics about timer/events/solver",                            /* OMC_LOG_STATS */
  "additional statistics for OMC_LOG_STATS",                                    /* OMC_LOG_STATS_V */
  "this stream is always active, unless deactivated with -lv=-LOG_SUCCESS",     /* OMC_LOG_SUCCESS */
  "log clocks and sub-clocks for synchronous features",                         /* OMC_LOG_SYNCHRONOUS */
  "additional information about the zerocrossings"                              /* OMC_LOG_ZEROCROSSINGS */
};

const char *OMC_LOG_TYPE_DESC[OMC_LOG_TYPE_MAX] = {
  "unknown",
  "info",
  "warning",
  "error",
  "assert",
  "debug"
};

int omc_useStream[OMC_SIM_LOG_MAX];         /* 1 if LOG is enabled, otherwise 0 */
static int backupUseStream[OMC_SIM_LOG_MAX];   /* Backup of omc_useStream */
static int omc_level[OMC_SIM_LOG_MAX];
static int omc_lastType[OMC_SIM_LOG_MAX];
static int omc_lastStream = OMC_LOG_UNKNOWN;
int omc_showAllWarnings = 0;
static int streamsActive = 1;              /* 1 if info streams from omc_useStream are active, 0 if deactivated */

void initDumpSystem(void)
{
  int i;

  for(i=0; i<OMC_SIM_LOG_MAX; ++i)
  {
    omc_useStream[i] = 0;
    omc_level[i] = 0;
    omc_lastType[i] = 0;
  }

  omc_useStream[OMC_LOG_STDOUT] = 1;
  omc_useStream[OMC_LOG_ASSERT] = 1;
  omc_useStream[OMC_LOG_SUCCESS] = 1;
}

/* Deactivates streams for logging except for stdout, assert and success. */
void deactivateLogging(void)
{
  int i;

  if (streamsActive == 0)
  {
    return;   /* Do nothing if already inactive */
  }

  for(i=0; i<OMC_SIM_LOG_MAX; ++i)
  {
    if (i != OMC_LOG_STDOUT && i != OMC_LOG_ASSERT && i != OMC_LOG_SUCCESS)
    {
      backupUseStream[i] = omc_useStream[i];
      /*
      if (omc_useStream[i] != 0) {
        printf("Stream %s deactivated\n",LOG_STREAM_NAME[i]);
      }
      */
      omc_useStream[i] = 0;
      }
  }

  omc_useStream[OMC_LOG_STDOUT] = 1;
  omc_useStream[OMC_LOG_ASSERT] = 1;
  omc_useStream[OMC_LOG_SUCCESS] = 1;

  streamsActive = 0;  /* Deactivate info streams */
  //infoStreamPrint(OMC_LOG_STDOUT,0,"Deactivated logging");
}

/* Resets streams to backup after deactivateLogging() was used. */
void reactivateLogging(void)
{
  int i;

  if (streamsActive == 1)
  {
    return;   /* Do nothing if already active */
  }

  for(i=0; i<OMC_SIM_LOG_MAX; ++i)
  {
    if (i != OMC_LOG_STDOUT && i != OMC_LOG_ASSERT && i != OMC_LOG_SUCCESS)
    {
      omc_useStream[i] = backupUseStream[i];
      /*
      if (omc_useStream[i] != 0) {
        printf("Stream %s reactivated\n",LOG_STREAM_NAME[i]);
      }
      */
    }
  }

  streamsActive = 1;  /* Activate info streams */
  //infoStreamPrint(OMC_LOG_STDOUT,0,"Reactivated logging");
}

void printInfo(FILE *stream, FILE_INFO info)
{
  fprintf(stream, "[%s:%d:%d-%d:%d:%s]", info.filename, info.lineStart, info.colStart, info.lineEnd, info.colEnd, info.readonly ? "readonly" : "writable");
}

static void (*omc_assert_reporter)(threadData_t*, FILE_INFO, const char*, va_list) = NULL;
static void (*omc_assert_warning_reporter)(FILE_INFO, const char*, va_list) = NULL;

void omc_set_assert_reporters(void (*err)(threadData_t*, FILE_INFO, const char*, va_list),
                              void (*warn)(FILE_INFO, const char*, va_list))
{
  omc_assert_reporter = err;
  omc_assert_warning_reporter = warn;
}

void omc_assert_function(threadData_t* threadData, FILE_INFO info, const char *msg, ...)
{
  va_list ap;
  va_start(ap,msg);
  if (omc_assert_reporter) {
    omc_assert_reporter(threadData, info, msg, ap);
  } else {
    printInfo(stderr, info);
    fputs("Modelica Assert: ", stderr);
    vfprintf(stderr,msg,ap);
    fputs("!\n", stderr);
  }
  va_end(ap);
  fflush(NULL);
  threadData = omc_thread_data(threadData, NULL);
  OMC_ERROR_RAISE();
}

void omc_check_failed(const char *file, int line, const char *func, const char *expr)
{
  omc_assert(NULL, omc_dummyFileInfo, "%s:%d: %s: Assertion `%s` failed.", file, line, func, expr);
}

void omc_assert_warning_function(FILE_INFO info, const char *msg, ...)
{
  va_list ap;
  va_start(ap,msg);
  if (omc_assert_warning_reporter) {
    omc_assert_warning_reporter(info, msg, ap);
  } else {
    printInfo(stderr, info);
    fputs("Warning, assertion triggered: ", stderr);
    vfprintf(stderr,msg,ap);
    fputs("!\n", stderr);
  }
  va_end(ap);
  fflush(NULL);
}

void omc_throw_function(threadData_t *threadData)
{
  /* Unlike a model's assert this jumps: it ends the run, and no generated frame
     is on the stack to owe a release. */
  threadData = omc_thread_data(threadData, NULL);
  OMC_THROW_INTERNAL();
}

void omc_terminate_function(FILE_INFO info, const char *msg, ...)
{
  va_list ap;
  va_start(ap,msg);
  printInfo(stderr, info);
  fputs("Modelica Terminate: ", stderr);
  vfprintf(stderr,msg,ap);
  fputs("!\n", stderr);
  va_end(ap);
  fflush(NULL);
  omc_throw_function(NULL);
}

void messageText(int type, int stream, FILE_INFO info, int indentNext, char *msg, int subline, const int *indexes)
{
  int i;
  int len;

  stream = OMC_LOG_SHOWN(stream);
  printf("%-17s | ", (subline || (omc_lastStream == stream && omc_level[stream] > 0)) ? "|" : OMC_LOG_STREAM_NAME[stream]);
  printf("%-7s | ", (subline || (omc_lastStream == stream && omc_lastType[stream] == type && omc_level[stream] > 0)) ? "|" : OMC_LOG_TYPE_DESC[type]);
  omc_lastType[stream] = type;
  omc_lastStream = stream;

  for(i=0; i<omc_level[stream]; ++i)
      printf("| ");

  if (info.filename && strlen(info.filename) > 0) {
    // Print to stdout because we are using printf down below as well.
    printInfo(stdout, info);
    printf("\n");

    printf("%-17s | ", "|");
    printf("%-7s | ", "|");
  }

  for(i=0; msg[i]; i++)
  {
    if(msg[i] == '\n')
    {
      msg[i] = '\0';
      printf("%s\n", msg);
      if (msg[i+1]) {
        messageText(type, stream, omc_dummyFileInfo, 0, &msg[i+1], 1, indexes);
      }
      return;
    }
  }

  len = strlen(msg);
  if (len>0 && msg[len-1]=='\n') {
    printf("%s", msg);
  } else {
    printf("%s\n", msg);
  }
  fflush(NULL);
  if (indentNext) omc_level[stream]++;
}

/**
 * @brief Close messages.
 *
 * Use for active streams to reduce level of indentation by one.
 *
 * @param stream Log stream.
 */
static void messageCloseText(int stream)
{
  if(OMC_ACTIVE_STREAM(stream)) {
    omc_level[OMC_LOG_SHOWN(stream)]--;
  }
}

/**
 * @brief Close warning messages.
 *
 * Use for warning messages that indented the stream either because the stream is active
 * or showAllWarnings is true.
 *
 * @param stream Log stream.
 */
static void messageCloseTextWarning(int stream)
{
  if (OMC_ACTIVE_WARNING_STREAM(stream)) {
    omc_level[OMC_LOG_SHOWN(stream)]--;
  }
}

void (*messageFunction)(int type, int stream, FILE_INFO info, int indentNext, char *msg, int subline, const int *indexes) = messageText;
/**
 * @brief Close messages.
 * See messageCloseText() for more info.
 */
void (*messageClose)(int stream) = messageCloseText;
/**
 * @brief Close warning messages.
 * See messageCloseTextWarning() for more info.
 */
void (*messageCloseWarning)(int stream) = messageCloseTextWarning;

#define SIZE_LOG_BUFFER 2048

#if !defined(OMC_MINIMAL_LOGGING)
void va_infoStreamPrint(int stream, int indentNext, const char *format, va_list args)
{
  if (OMC_ACTIVE_STREAM(stream)) {
    char logBuffer[SIZE_LOG_BUFFER];
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    messageFunction(OMC_LOG_TYPE_INFO, stream, omc_dummyFileInfo, indentNext, logBuffer, 0, NULL);
  }
}

void infoStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, ...)
{
  if (OMC_ACTIVE_STREAM(stream)) {
    char logBuffer[SIZE_LOG_BUFFER];
    va_list args;
    va_start(args, format);
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    va_end(args);
    messageFunction(OMC_LOG_TYPE_INFO, stream, info, indentNext, logBuffer, 0, indexes);
  }
}

void infoStreamPrint(int stream, int indentNext, const char *format, ...)
{
  if (OMC_ACTIVE_STREAM(stream)) {
    char logBuffer[SIZE_LOG_BUFFER];
    va_list args;
    va_start(args, format);
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    va_end(args);
    messageFunction(OMC_LOG_TYPE_INFO, stream, omc_dummyFileInfo, indentNext, logBuffer, 0, NULL);
  }
}

void warningStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, ...)
{
  if (OMC_ACTIVE_WARNING_STREAM(stream)) {
    char logBuffer[SIZE_LOG_BUFFER];
    va_list args;
    va_start(args, format);
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    va_end(args);
    messageFunction(OMC_LOG_TYPE_WARNING, stream, info, indentNext, logBuffer, 0, indexes);
  }
}

/**
 * @brief Print warning to stream until limit is reached.
 *
 * If `nDisplayed` is larger than user specified display limit for warnings
 * a info is displayed and no warning will be printed.
 *
 * @param stream          Stream to print to.
 * @param indentNext      Will increase indentation level by one if true.
 * @param nDisplayed      Number of times this warning was displayed.
 * @param maxWarnDisplays Maximum allowed warning displays.
 * @param format          Format string with message to print.
 * @param ...             Arguments for format string.
 */
void warningStreamPrintWithLimit(int stream, int indentNext, unsigned long nDisplayed, unsigned long maxWarnDisplays, const char *format, ...) {

  if (!OMC_ACTIVE_WARNING_STREAM(stream)) {
    return;
  }

  va_list args;

  /* Display warning */
  if (nDisplayed <= maxWarnDisplays) {
    va_start(args, format);
    va_warningStreamPrint(stream, indentNext, format, args);
  }
  if (nDisplayed == maxWarnDisplays) {
    warningStreamPrintLimitReached(stream, indentNext, maxWarnDisplays);
  }
}

/**
 * @brief Tell that a repeated warning reached its display limit.
 *
 * For a warning that is displayed with its own sublines, so it cannot use
 * warningStreamPrintWithLimit.
 *
 * @param stream          Stream of warning.
 * @param indentNext      Will increase indentation level by one if true.
 * @param maxWarnDisplays Maximum allowed warning displays.
 */
void warningStreamPrintLimitReached(int stream, int indentNext, unsigned long maxWarnDisplays) {
  infoStreamPrint(stream, indentNext, "Too many warnings, reached display limit of %lu. "
                                      "Suppressing further warning messages of the same type.", maxWarnDisplays);
  infoStreamPrint(stream, indentNext, "Change limit with simulation flag -%s=<newLimit>", FLAG_NAME[FLAG_LV_MAX_WARN]);
}

/**
 * @brief Print warning to stream.
 *
 * Prints message only if stream is active or global variable showAllWarnings is true.
 *
 * Use messageCloseWarning to close message, if indentNext is true.
 *
 * @param stream      Stream to print to.
 * @param indentNext  Will increase indentation level by one if true.
 * @param format      Format string with message to print.
 * @param ...         Arguments for format string.
 */
void warningStreamPrint(int stream, int indentNext, const char *format, ...)
{
  if (OMC_ACTIVE_WARNING_STREAM(stream)) {
    char logBuffer[SIZE_LOG_BUFFER];
    va_list args;
    va_start(args, format);
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    va_end(args);
    messageFunction(OMC_LOG_TYPE_WARNING, stream, omc_dummyFileInfo, indentNext, logBuffer, 0, NULL);
  }
}

void va_warningStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, va_list args)
{
  if (OMC_ACTIVE_WARNING_STREAM(stream)) {
    char logBuffer[SIZE_LOG_BUFFER];
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    messageFunction(OMC_LOG_TYPE_WARNING, stream, info, indentNext, logBuffer, 0, indexes);
  }
}

void va_warningStreamPrint(int stream, int indentNext, const char *format, va_list args)
{
  if (OMC_ACTIVE_WARNING_STREAM(stream)) {
    char logBuffer[SIZE_LOG_BUFFER];
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    messageFunction(OMC_LOG_TYPE_WARNING, stream, omc_dummyFileInfo, indentNext, logBuffer, 0, NULL);
  }
}

void errorStreamPrint(int stream, int indentNext, const char *format, ...)
{
  char logBuffer[SIZE_LOG_BUFFER];
  va_list args;
  va_start(args, format);
  vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
  va_end(args);
  messageFunction(OMC_LOG_TYPE_ERROR, stream, omc_dummyFileInfo, indentNext, logBuffer, 0, NULL);
}

void va_errorStreamPrint(int stream, int indentNext, const char *format, va_list args)
{
  char logBuffer[SIZE_LOG_BUFFER];
  vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
  messageFunction(OMC_LOG_TYPE_ERROR, stream, omc_dummyFileInfo, indentNext, logBuffer, 0, NULL);
}

void va_errorStreamPrintWithEquationIndexes(int stream, FILE_INFO info, int indentNext, const int *indexes, const char *format, va_list args)
{

  char logBuffer[SIZE_LOG_BUFFER];
  vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
  messageFunction(OMC_LOG_TYPE_ERROR, stream, info, indentNext, logBuffer, 0, indexes);
}
#endif

#if !defined(OMC_MINIMAL_LOGGING)
/* A throw inside the nonlinear solver is a trial point it steps away from, so
 * the message goes on OMC_LOG_NLS, as in omc_assert_simulation(). Not the
 * integrator region: the failed-algebraic-solve throw is raised there. */
static inline int throwPrintsMessage(threadData_t *threadData)
{
  if (!omc_useStream[OMC_LOG_ASSERT]) {
    return 0;
  }
  if (threadData->currentErrorStage == ERROR_NONLINEARSOLVER) {
    return OMC_ACTIVE_STREAM(OMC_LOG_NLS);
  }
  return 1;
}
#endif

#if defined(_MSC_VER)
static __declspec(thread) char lastSuppressedError[SIZE_LOG_BUFFER];
#else
static __thread char lastSuppressedError[SIZE_LOG_BUFFER];
#endif

void omc_note_suppressed_error(threadData_t *threadData, const char *format, va_list args)
{
  if (threadData && threadData->currentErrorStage == ERROR_NONLINEARSOLVER) {
    vsnprintf(lastSuppressedError, SIZE_LOG_BUFFER, format, args);
  }
}

const char* omc_last_suppressed_error(void)
{
  return lastSuppressedError;
}

void omc_clear_last_suppressed_error(void)
{
  lastSuppressedError[0] = '\0';
}

static inline jmp_buf* getBestJumpBuffer(threadData_t *threadData)
{
  if (threadData->externalJumpBuffer) {
    return threadData->externalJumpBuffer;
  }
  switch (threadData->currentErrorStage) {
  case ERROR_EVENTSEARCH:
  case ERROR_SIMULATION:
  case ERROR_NONLINEARSOLVER:
  case ERROR_INTEGRATOR:
  case ERROR_OPTIMIZE:
    if (threadData->simulationJumpBuffer) {
      return threadData->simulationJumpBuffer;
    }
    fprintf(stderr, "getBestJumpBuffer got simulationJumpBuffer=%p\n", (void*)threadData->simulationJumpBuffer);
    abort();
  case ERROR_EVENTHANDLING:
  default:
    if (threadData->globalJumpBuffer) {
      return threadData->globalJumpBuffer;
    }
    if (threadData->mmc_jumper) {
      return threadData->mmc_jumper;
    }
    fprintf(stderr, "getBestJumpBuffer got mmc_jumper=%p, globalJumpBuffer=%p\n", (void*)threadData->mmc_jumper, (void*)threadData->globalJumpBuffer);
    abort();
  }
}

/* The jump of throwStreamPrint, for an error whose message was already given:
   one that another thread ran into on behalf of this one. */
void omc_throw_again(threadData_t *threadData)
{
  threadData = omc_thread_data(threadData, NULL);
  longjmp(*getBestJumpBuffer(threadData), 1);
}

/* omc_thread_data() that reports the message being thrown, formatted only when
   the lookup fails. */
threadData_t* omc_thread_data_va(threadData_t *threadData, const char *format, va_list args)
{
  if (!threadData && !(threadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key))) {
    char msg[SIZE_LOG_BUFFER];
    va_list copy;
    va_copy(copy, args);
    vsnprintf(msg, SIZE_LOG_BUFFER, format, copy);
    va_end(copy);
    threadData = omc_thread_data(NULL, msg);
  }
  return threadData;
}

/**
 * @brief Variadic stream print and throw.
 *
 * Print message to OMC_LOG_ASSERT.
 *
 * @param threadData  Thread data for throwing.
 * @param format      Format string.
 * @param args        Variadic argument list for format string
 */
void va_throwStreamPrint(threadData_t *threadData, const char *format, va_list args)
{
  threadData = omc_thread_data_va(threadData, format, args);
#if !defined(OMC_MINIMAL_LOGGING)
  if (throwPrintsMessage(threadData)) {
    char logBuffer[SIZE_LOG_BUFFER];
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    messageFunction(OMC_LOG_TYPE_DEBUG, OMC_LOG_ASSERT, omc_dummyFileInfo, 0, logBuffer, 0, NULL);
  } else {
    omc_note_suppressed_error(threadData, format, args);
  }
#endif
  longjmp(*getBestJumpBuffer(threadData), 1);
}

/**
 * @brief Print message to OMC_LOG_ASSERT and throw.
 *
 * @param threadData  Thread data for throwing.
 * @param format      Format string.
 * @param ...         Additional arguments for format string.
 */
void throwStreamPrint(threadData_t *threadData, const char *format, ...)
{
#if !defined(OMC_MINIMAL_LOGGING)
  va_list args;
  va_start(args, format);
  va_throwStreamPrint(threadData, format, args);
  va_end(args);
#else
  threadData = omc_thread_data(threadData, format);
  longjmp(*getBestJumpBuffer(threadData), 1);
#endif
}

/* A raise lands at the nearest checker, which retries the step. During event
   handling there is nothing left to retry from, so jump to the stage's landing. */
void omc_external_error(threadData_t *threadData)
{
  if (threadData->currentErrorStage == ERROR_EVENTHANDLING) {
    longjmp(*getBestJumpBuffer(threadData), 1);
  }
  OMC_ERROR_RAISE();
}

void omc_error_raise(threadData_t *threadData)
{
  threadData->errorState = 1;
}

int omc_error_take(threadData_t *threadData)
{
  int raised = threadData->errorState;
  threadData->errorState = 0;
  return raised;
}

jmp_buf *omc_external_jump_buffer(threadData_t *threadData)
{
  return threadData->externalJumpBuffer;
}

/* The raising counterparts of throwStreamPrint*, for generated code: they
   return, so the caller leaves through its own _return: and runs its releases. */
void raiseStreamPrint(threadData_t *threadData, const char *format, ...)
{
  va_list args;
  va_start(args, format);
  threadData = omc_thread_data_va(threadData, format, args);
  va_end(args);
#if !defined(OMC_MINIMAL_LOGGING)
  if (throwPrintsMessage(threadData)) {
    char logBuffer[SIZE_LOG_BUFFER];
    va_start(args, format);
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    va_end(args);
    messageFunction(OMC_LOG_TYPE_DEBUG, OMC_LOG_ASSERT, omc_dummyFileInfo, 0, logBuffer, 0, NULL);
  } else {
    va_start(args, format);
    omc_note_suppressed_error(threadData, format, args);
    va_end(args);
  }
#endif
  OMC_ERROR_RAISE();
}

void raiseStreamPrintWithEquationIndexes(threadData_t *threadData, FILE_INFO info, const int *indexes, const char *format, ...)
{
  va_list args;
  va_start(args, format);
  threadData = omc_thread_data_va(threadData, format, args);
  va_end(args);
#if !defined(OMC_MINIMAL_LOGGING)
  if (throwPrintsMessage(threadData)) {
    char logBuffer[SIZE_LOG_BUFFER];
    va_start(args, format);
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    va_end(args);
    messageFunction(OMC_LOG_TYPE_DEBUG, OMC_LOG_ASSERT, info, 0, logBuffer, 0, indexes);
  } else {
    va_start(args, format);
    omc_note_suppressed_error(threadData, format, args);
    va_end(args);
  }
#endif
  OMC_ERROR_RAISE();
}

/**
 * @brief Print message with equation indices to OMC_LOG_ASSERT stream and throw.
 *
 * @param threadData    Thread data for throwing.
 * @param info          File info, can be omc_dummyFileInfo.
 * @param indexes       Equation indices.
 * @param format        Format string.
 * @param ...           Additional arguments for format string.
 */
void throwStreamPrintWithEquationIndexes(threadData_t *threadData, FILE_INFO info, const int *indexes, const char *format, ...)
{
  va_list args;
  va_start(args, format);
  threadData = omc_thread_data_va(threadData, format, args);
  va_end(args);
#if !defined(OMC_MINIMAL_LOGGING)
  if (throwPrintsMessage(threadData)) {
    char logBuffer[SIZE_LOG_BUFFER];
    va_start(args, format);
    vsnprintf(logBuffer, SIZE_LOG_BUFFER, format, args);
    va_end(args);
    messageFunction(OMC_LOG_TYPE_DEBUG, OMC_LOG_ASSERT, info, 0, logBuffer, 0, indexes);
  } else {
    va_start(args, format);
    omc_note_suppressed_error(threadData, format, args);
    va_end(args);
  }
#endif
  longjmp(*getBestJumpBuffer(threadData), 1);
}

/* The text of `values` as `format` lays them out: `%.16g` takes a value as a
 * double, `%d` as an int and `%s` as true or false. */
static char* assertValuesText(const char *format, const double *values)
{
  size_t size = strlen(format) + 1, len = 0;
  const char *p;
  char *out;
  for (p = format; *p; p++) {
    if (*p == '%') size += 32;
  }
  out = (char*) malloc(size);
  for (p = format; *p; p++) {
    if (*p != '%') {
      out[len++] = *p;
    } else if (p[1] == '%') {
      out[len++] = *p++;
    } else {
      while (*p != 'g' && *p != 'd' && *p != 's') p++;
      if (*p == 'g') {
        len += snprintf(out + len, size - len, "%.16g", *values++);
      } else if (*p == 'd') {
        len += snprintf(out + len, size - len, "%d", (int) *values++);
      } else {
        len += snprintf(out + len, size - len, "%s", *values++ ? "true" : "false");
      }
    }
  }
  out[len] = '\0';
  return out;
}

void omc_assert_model_error(threadData_t *threadData, const int *equationIndexes, omc_any_function warning,
                            modelica_boolean noThrowAsserts, modelica_boolean *needToReThrow,
                            modelica_boolean initial, double time, const char *format, int isInteger, double value)
{
  static const char violated[] = "The following assertion has been violated %sat time %f";
  FILE_INFO info = omc_dummyFileInfo;
  const char *when = initial ? "during initialization " : "";
  if (noThrowAsserts) {
    infoStreamPrintWithEquationIndexes(OMC_LOG_ASSERT, info, 0, equationIndexes, violated, when, time);
    *needToReThrow = 1;
  } else {
    ((void (*)(FILE_INFO, const char*, ...)) warning)(info, violated, when, time);
    if (isInteger) {
      raiseStreamPrintWithEquationIndexes(threadData, info, equationIndexes, format, (int) value);
    } else {
      raiseStreamPrintWithEquationIndexes(threadData, info, equationIndexes, format, value);
    }
  }
}

void omc_invalid_root(threadData_t *threadData, const char *file, int line, double base, double exponent)
{
  raiseStreamPrint(threadData, "%s:%d: Invalid root: (%g)^(%g)", file, line, base, exponent);
}

void omc_nls_solving_message(int index, double time)
{
  infoStreamPrint(OMC_LOG_DT, 0, "Solving nonlinear system %d (STRICT TEARING SET if tearing enabled) at time = %18.10e", index, time);
}

void omc_nls_casual_message(int index, int strict, double time)
{
  infoStreamPrint(OMC_LOG_DT, 0, "Solving nonlinear system %d (CASUAL TEARING SET, strict: %d) at time = %18.10e", index, strict, time);
}

void omc_info_string(int stream, const char *message)
{
  infoStreamPrint(stream, 0, "%s", message);
}

void omc_nls_failed(threadData_t *threadData, int index, double time)
{
  const int indexes[2] = {1, index};
  raiseStreamPrintWithEquationIndexes(threadData, omc_dummyFileInfo, indexes, "Solving non-linear system %d failed at time=%.15g.\nFor more information please use -lv LOG_NLS.", index, time);
}

void omc_nls_iteration_var_not_finite(threadData_t *threadData, int index, const char *name, double value,
                                      double *res, int size, double time)
{
  const int equationIndexes[2] = {1, index};
  int j;
  errorStreamPrint(OMC_LOG_NLS, 0, "residualFunc%d: Iteration variable `%s` is %g.", index, name, value);
  for (j = 0; j < size; j++) {
    res[j] = NAN;
  }
  raiseStreamPrintWithEquationIndexes(threadData, omc_dummyFileInfo, equationIndexes, "residualFunc%d failed at time=%.15g.\nFor more information please use -lv LOG_NLS.", index, time);
}

void omc_init_message_open(const char *message)
{
  infoStreamPrint(OMC_LOG_INIT, 1, "%s", message);
}

void omc_init_message_close(void)
{
  messageClose(OMC_LOG_INIT);
}

void omc_no_optimica(void)
{
  throwStreamPrint(NULL, "The model was not compiled with -g=Optimica and the corresponding goal function. The optimization solver cannot be used.");
}

/* A linear model frame that is not available: the message, and no frame. */
const char* omc_linearization_message(const char *msg)
{
  errorStreamPrint(OMC_LOG_STDOUT, 0, "%s", msg);
  return "";
}

void omc_assert_base_clocks(threadData_t *threadData, long nBaseClocks, long initialized)
{
  assertStreamPrint(threadData, nBaseClocks == initialized, "Number of base clocks doesn't match number of clocks that are initialized! Code generation error!");
}

/* kind: 0 base partition, 1 base-clock partition, 2 sub-clock partition */
void omc_unknown_base_partition(int kind, long idx)
{
  static const char *names[] = {"base", "base-clock", "sub-clock"};
  throwStreamPrint(NULL, "Internal Error: unknown %s partition %ld", names[kind], idx);
}

void omc_inconsistent_initial_equation(double res, const char *exp)
{
  errorStreamPrint(OMC_LOG_INIT, 0, "The initialization problem is inconsistent due to the following equation: 0 != %g = %s", res, exp);
}

void omc_index_out_of_bounds(threadData_t *threadData, const char *array, int index, int n)
{
  raiseStreamPrint(threadData, "Index %ld out of bounds [1..%d] for array %s", (long) index, n, array);
}

/* omc_assert(threadData, omc_dummyFileInfo, msg) of a function, or of an
 * equation `raise`, which is omc_assert_withEquationIndexes. */
void omc_assert_message(threadData_t *threadData, omc_any_function raise, const int *equationIndexes, const char *msg)
{
  if (raise) {
    ((void (*)(threadData_t*, FILE_INFO, const int*, const char*, ...)) raise)(threadData, omc_dummyFileInfo, equationIndexes, "%s", msg);
  } else {
    omc_assert(threadData, omc_dummyFileInfo, "%s", msg);
  }
}

void omc_assert_state_sets(int nStateSets, int index)
{
  assertStreamPrint(NULL, nStateSets > index, "Internal Error: nStateSets mismatch!");
}

void omc_inferred_clock_warning(void)
{
  warningStreamPrint(OMC_LOG_STDOUT, 0, "Inferred clock, using default clock 'Clock(intervalCounter=1, resolution=1)'");
}

void omc_ls_solving_message(int index, double time)
{
  infoStreamPrint(OMC_LOG_DT, 0, "Solving linear system %d (STRICT TEARING SET if tearing enabled) at time = %18.10e", index, time);
}

void omc_ls_casual_message(int index, int strict, double time)
{
  infoStreamPrint(OMC_LOG_DT, 0, "Solving linear system %d (CASUAL TEARING SET, strict: %d) at time = %18.10e", index, strict, time);
}

void omc_ls_failed(threadData_t *threadData, int index, double time)
{
  const int indexes[2] = {1, index};
  raiseStreamPrintWithEquationIndexes(threadData, omc_dummyFileInfo, indexes, "Solving linear system %d failed at time=%.15g.\nFor more information please use -lv LOG_LS.", index, time);
}

void omc_division_by_zero(threadData_t *threadData, const char *desc)
{
  raiseStreamPrint(threadData, "Division by zero %s", desc);
}

void omc_start_message_real(const char *name, double value)
{
  infoStreamPrint(OMC_LOG_INIT_V, 0, "updated start value: %s(start=%g)", name, value);
}

void omc_start_message_integer(const char *name, int value)
{
  infoStreamPrint(OMC_LOG_INIT_V, 0, "updated start value: %s(start=%d)", name, value);
}

void omc_reinit_message(const char *format, double value)
{
  infoStreamPrint(OMC_LOG_EVENTS, 0, format, value);
}

/* `print(s)`: fputs(s, stdout). */
void omc_print(const char *s)
{
  fputs(s, stdout);
}

void omc_terminate_message(omc_any_function terminate, const char *file, int lineStart, int colStart, int lineEnd, int colEnd,
                           int readonly, const char *msg)
{
  FILE_INFO info = {file, lineStart, colStart, lineEnd, colEnd, readonly};
  ((void (*)(FILE_INFO, const char*, ...)) terminate)(info, "%s", msg);
}

void omc_assert_equation(threadData_t *threadData, const char *file, int lineStart, int colStart, int lineEnd,
                         int colEnd, int readonly, const int *equationIndexes, int flags, omc_any_function raise,
                         modelica_boolean noThrowAsserts, modelica_boolean *needToReThrow, modelica_boolean initial,
                         double time, const char *cond, const char *valueFormat, const double *values,
                         const char *msg)
{
  static const char format[] = "The following assertion has been violated %sat time %f\n(%s%s) --> \"%s\"";
  FILE_INFO info = {file, lineStart, colStart, lineEnd, colEnd, readonly};
  const int warning = flags & 1, neverHeld = flags & 2;
  const char *when = initial ? "during initialization " : "";
  char *valueText = assertValuesText(valueFormat, values);
  if (noThrowAsserts && !neverHeld) {
    infoStreamPrintWithEquationIndexes(OMC_LOG_ASSERT, info, 0, equationIndexes, format, when, time, cond, valueText, msg);
    if (!warning) {
      *needToReThrow = 1;
    }
  } else if (warning) {
    ((void (*)(FILE_INFO, const int*, const char*, ...)) raise)(info, equationIndexes, format, when, time, cond, valueText, msg);
  } else {
    ((void (*)(threadData_t*, FILE_INFO, const int*, const char*, ...)) raise)(threadData, info, equationIndexes, format, when, time, cond, valueText, msg);
  }
  free(valueText);
}

void omc_assert_in_function(threadData_t *threadData, const char *file, int lineStart, int colStart, int lineEnd,
                         int colEnd, int readonly, int warning, const char *head, const char *cond,
                         const char *valueFormat, const double *values, const char *msg)
{
  static const char format[] = "%s%s%s) --> \"%s\"";
  FILE_INFO info = {file, lineStart, colStart, lineEnd, colEnd, readonly};
  char *headText, *valueText;
  size_t inputs = 0;
  const char *p;
  if (head == NULL) {
    if (warning) {
      omc_assert_warning(info, "%s", msg);
    } else {
      omc_assert(threadData, info, "%s", msg);
    }
    return;
  }
  for (p = head; *p; p++) {
    if (*p == '%' && p[1] != '%') {
      inputs++;
    } else if (*p == '%') {
      p++;
    }
  }
  headText = assertValuesText(head, values);
  valueText = assertValuesText(valueFormat, values + inputs);
  if (warning) {
    omc_assert_warning(info, format, headText, cond, valueText, msg);
  } else {
    omc_assert(threadData, info, format, headText, cond, valueText, msg);
  }
  free(headText);
  free(valueText);
}

int omc_external_call(threadData_t *threadData, void (*body)(threadData_t*, void*), void *frame)
{
  jmp_buf omc_ext_jmp_, *omc_ext_old_ = threadData->externalJumpBuffer;
  size_t omc_ext_strings_ = omc_external_strings_mark();
  volatile int omc_ext_threw_ = 0;
  threadData->externalJumpBuffer = &omc_ext_jmp_;
  if (setjmp(omc_ext_jmp_) == 0) {
    body(threadData, frame);
  } else {
    omc_ext_threw_ = 1;
  }
  threadData->externalJumpBuffer = omc_ext_old_;
  omc_external_strings_release(omc_ext_strings_);
  if (omc_ext_threw_) {
    omc_external_error(threadData);
  }
  return omc_ext_threw_;
}

void omc_attribute_message(const char *attribute, const base_array_t *values, int isInteger, int isScalar,
                           const char *name)
{
  char buffer[2048];
  if (!omc_useStream[OMC_LOG_INIT_V]) {
    return;
  }
  if (isInteger) {
    integer_vector_to_string(values, isScalar, buffer, 2048);
  } else {
    real_vector_to_string(values, isScalar, buffer, 2048);
  }
  infoStreamPrint(OMC_LOG_INIT_V, 0, "%s(%s=%s)", name, attribute, buffer);
}

void omc_assert_value(threadData_t *threadData, const char *format, int isInteger, double value)
{
  if (isInteger) {
    omc_assert(threadData, omc_dummyFileInfo, format, (int) value);
  } else {
    omc_assert(threadData, omc_dummyFileInfo, format, value);
  }
}
