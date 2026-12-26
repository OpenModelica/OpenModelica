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

#include "util/omc_msvc.h"

#ifndef NO_INTERACTIVE_DEPENDENCY
  #if defined(__MINGW32__) || defined(_MSC_VER)
    #include <winsock2.h>
  #else
    #include <netinet/in.h>
    #include <sys/socket.h>
    #include <unistd.h>
    typedef int SOCKET;
    #define INVALID_SOCKET (-1)
    #define closesocket close
  #endif
#endif

#include <errno.h>
#include <float.h>
#include <limits.h>
#include <math.h>
#include <setjmp.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef _MSC_VER
  #include <regex.h>
#endif

#include "util/omc_error.h"
#include "util/omc_file.h"
#include "util/omc_numbers.h"
#include "util/omc_str_utils.h"
#include "util/omc_strdup.h"
#include "simulation_data.h"
#include "openmodelica_func.h"

#include "linearization/linearize.h"
#include "options.h"
#include "simulation_runtime.h"
#include "simulation_input.h"
#include "arrayIndex.h"
#include "simulation/results/simulation_result_ia.h"
#include "simulation/results/simulation_result_rust.h"
#include "simulation/solver/solver_main.h"
#include "simulation_info_json.h"
#include "modelinfo.h"
#include "simulation/solver/events.h"
#include "simulation/solver/model_help.h"
#include "simulation/solver/mixedSystem.h"
#include "simulation/solver/linearSystem.h"
#include "simulation/solver/nonlinearSystem.h"
#include "util/rtclock.h"
#include "omc_config.h"
#include "simulation/solver/initialization/initialization.h"
#include "simulation/solver/dae_mode.h"
#include "dataReconciliation/dataReconciliation.h"

#ifndef NO_INTERACTIVE_DEPENDENCY
  static SOCKET communicationSocket = INVALID_SOCKET;
  static int isXMLTCP = 0;
#endif

int sim_noemit = 0;           /* Flag for not emitting data */

static void startSolver(SIMULATION_RUN *run, DATA* simData, threadData_t *threadData, const char *init_initMethod,
      const char *init_file, double init_time, int cpuTime, const char *argv_0);

#ifndef NO_INTERACTIVE_DEPENDENCY
static const char* socketErrorString(void)
{
#if defined(__MINGW32__) || defined(_MSC_VER)
  static char msg[32];
  snprintf(msg, sizeof(msg), "Winsock error %d", WSAGetLastError());
  return msg;
#else
  return strerror(errno);
#endif
}

/* Connect to the port of -port on this computer, where e.g. OMEdit listens. */
static void openCommunicationPort(int port)
{
  struct sockaddr_in addr;
#if defined(__MINGW32__) || defined(_MSC_VER)
  WSADATA wsaData;
  if (WSAStartup(MAKEWORD(1, 1), &wsaData) != 0) {
    fprintf(stderr, "Failed to start the windows sockets!\n");
    EXIT(1);
  }
#endif

  communicationSocket = socket(AF_INET, SOCK_STREAM, 0);
  if (communicationSocket == INVALID_SOCKET) {
    fprintf(stderr, "Failed to create TCP socket: %s\n", socketErrorString());
    EXIT(1);
  }

  memset(&addr, 0, sizeof(addr));
  addr.sin_family = AF_INET;
  addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  addr.sin_port = htons((unsigned short) port);
  if (connect(communicationSocket, (struct sockaddr*) &addr, sizeof(addr)) != 0) {
    fprintf(stderr, "Failed to connect to 127.0.0.1 on port %d: %s\n", port, socketErrorString());
    closeCommunicationPort();
  }
}

static void sendToCommunicationPort(const char *msg, size_t size)
{
  if (communicationSocket != INVALID_SOCKET) {
    send(communicationSocket, msg, (int) size, 0);
  }
}
#endif

void closeCommunicationPort(void)
{
#ifndef NO_INTERACTIVE_DEPENDENCY
  if (communicationSocket != INVALID_SOCKET) {
    closesocket(communicationSocket);
    communicationSocket = INVALID_SOCKET;
#if defined(__MINGW32__) || defined(_MSC_VER)
    WSACleanup();
#endif
  }
#endif
}

static int isFlag(const char *flag, size_t length, const char *name)
{
  return strlen(name) == length && 0 == memcmp(flag, name, length);
}

/*! \fn void setGlobalVerboseLevel(int argc, char**argv)
 *
 *  \brief determine verboselevel by investigating flag -lv flags
 *
 *  Valid flags: see OMC_LOG_STREAM_NAME in omc_error.c
 */
void setGlobalVerboseLevel(int argc, char**argv)
{
  const char *flags = omc_flagValue[FLAG_LV];
  int i;

  if(omc_flag[FLAG_W])
    omc_showAllWarnings = 1;

  if(!flags)
  {
    /* default activated */
    omc_useStream[OMC_LOG_STDOUT] = 1;
    omc_useStream[OMC_LOG_ASSERT] = 1;
    omc_useStream[OMC_LOG_SUCCESS] = 1;
    return; // no lv flag given.
  }

  /* default activated, but it can be disabled with -LOG_STDOUT or -LOG_ASSERT */
  omc_useStream[OMC_LOG_STDOUT] = 1;
  omc_useStream[OMC_LOG_ASSERT] = 1;

  if(strstr(flags, "LOG_ALL") != NULL)
  {
    for(i=1; i<OMC_SIM_LOG_MAX; ++i)
      omc_useStream[i] = 1;
  }
  else
  {
    const char *flag;
    const char *end;

    for(flag=flags; flag!=NULL; flag = end ? end+1 : NULL)
    {
      int error = 1;
      size_t length;
      end = strchr(flag, ',');
      length = end ? (size_t) (end - flag) : strlen(flag);

      for(i=firstOMCErrorStream; i<OMC_SIM_LOG_MAX; ++i)
      {
        if(isFlag(flag, length, OMC_LOG_STREAM_NAME[i]))
        {
          omc_useStream[i] = 1;
          error = 0;
          break;
        }
        else if(*flag == '-' && isFlag(flag+1, length-1, OMC_LOG_STREAM_NAME[i]))
        {
          omc_useStream[i] = 0;
          error = 0;
          break;
        }
      }

      if(error)
      {
        warningStreamPrint(OMC_LOG_STDOUT, 1, "current options are:");
        for(i=firstOMCErrorStream; i<OMC_SIM_LOG_MAX; ++i)
          warningStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", OMC_LOG_STREAM_NAME[i], OMC_LOG_STREAM_DESC[i]);
        messageCloseWarning(OMC_LOG_STDOUT);
        raiseStreamPrint(NULL,"unrecognized option -lv %s", flags);
        return;
      }
    }
  }

  /* print OMC_LOG_GBODE if OMC_LOG_GBODE_V if active */
  if(omc_useStream[OMC_LOG_GBODE_V] == 1)
    omc_useStream[OMC_LOG_GBODE] = 1;

  /* print OMC_LOG_GBODE_NLS if OMC_LOG_GBODE_NLS_V if active */
  if(omc_useStream[OMC_LOG_GBODE_NLS_V] == 1)
    omc_useStream[OMC_LOG_GBODE_NLS] = 1;

  /* print OMC_LOG_INIT and OMC_LOG_SOTI if OMC_LOG_INIT_V is active */
  if(omc_useStream[OMC_LOG_INIT_V] == 1)
  {
    omc_useStream[OMC_LOG_INIT] = 1;
    omc_useStream[OMC_LOG_SOTI] = 1;
  }

  /* print OMC_LOG_INIT_HOMOTOPY if OMC_LOG_INIT is active */
  if(omc_useStream[OMC_LOG_INIT] == 1)
    omc_useStream[OMC_LOG_INIT_HOMOTOPY] = 1;

  /* print OMC_LOG_STATS if OMC_LOG_SOLVER if active */
  if(omc_useStream[OMC_LOG_SOLVER_V] == 1)
    omc_useStream[OMC_LOG_SOLVER] = 1;

  /* print OMC_LOG_STATS if OMC_LOG_SOLVER if active */
  if(omc_useStream[OMC_LOG_SOLVER] == 1)
    omc_useStream[OMC_LOG_STATS] = 1;

  /* print OMC_LOG_STATS if OMC_LOG_STATS_V if active */
  if(omc_useStream[OMC_LOG_STATS_V] == 1)
    omc_useStream[OMC_LOG_STATS] = 1;

  /* print OMC_LOG_NLS if OMC_LOG_NLS_V if active */
  if(omc_useStream[OMC_LOG_NLS_V])
    omc_useStream[OMC_LOG_NLS] = 1;

  /* print OMC_LOG_NLS if OMC_LOG_NLS_RES if active */
  if(omc_useStream[OMC_LOG_NLS_RES])
    omc_useStream[OMC_LOG_NLS] = 1;

  /* print OMC_LOG_EVENTS if OMC_LOG_EVENTS_V if active */
  if(omc_useStream[OMC_LOG_EVENTS_V]) {
    omc_useStream[OMC_LOG_EVENTS] = 1;
  }

  /* print OMC_LOG_NLS if OMC_LOG_NLS_JAC if active */
  if(omc_useStream[OMC_LOG_NLS_JAC])
    omc_useStream[OMC_LOG_NLS] = 1;

  /* print OMC_LOG_DSS if OMC_LOG_DSS_JAC if active */
  if(omc_useStream[OMC_LOG_DSS_JAC])
    omc_useStream[OMC_LOG_DSS] = 1;
}


/**
 * @brief Read value of flag lv_time to set time interval in which logging is active.
 *
 * @param simulationInfo    Simulation info struct
 */
void setGlobalLoggingTime(SIMULATION_INFO *simulationInfo)
{
  const char *flagStr = omc_flagValue[FLAG_LV_TIME];
  char *endptr;
  const char *secondPart;
  double loggingStartTime, loggingStopTime;

  /* Check if lv_time flag is given */
  if (flagStr==NULL || *flagStr=='\0')
  {
    /* default activated --> Log everything */
    simulationInfo->useLoggingTime = 0;
    return;
  }

  /* Parse flagStr */
  loggingStartTime = om_strtod(flagStr, &endptr);
  endptr = endptr+1;
  secondPart = endptr;
  loggingStopTime = om_strtod(secondPart, &endptr);
  if (*endptr)
  {
    raiseStreamPrint(NULL, "Simulation flag %s expects two real numbers, separated by a commas. Got: %s", FLAG_NAME[FLAG_LV_TIME], flagStr);
    return;
  }

  /* Check flag input */
  if (loggingStartTime > loggingStopTime)
  {
    raiseStreamPrint(NULL, "Simulation flag %s expects first number to be smaller then second number. Got: %s", FLAG_NAME[FLAG_LV_TIME], flagStr);
    return;
  }

  /* Save logging time */
  simulationInfo->useLoggingTime = 1;
  simulationInfo->loggingTimeRecord[0] = loggingStartTime;
  simulationInfo->loggingTimeRecord[1] = loggingStopTime;
  infoStreamPrint(OMC_LOG_STDOUT, 0, "Time dependent logging enabled. Activate logging in interval [%f, %f]", simulationInfo->loggingTimeRecord[0], simulationInfo->loggingTimeRecord[1]);

  /* Deactivate Logging */
  deactivateLogging();
}


static void readFlag(int *flag, int max, const char *value, const char *flagName, const char **names, const char **desc)
{
  int i;
  if (!value) {
    return; /* keep the default value */
  }

  for (i=1; i<max; ++i) {
    if (names[i] != NULL && 0 == strcmp(value, names[i])) {
      *flag = i;
      return;
    }
  }

  warningStreamPrint(OMC_LOG_STDOUT, 1, "unrecognized option %s=%s, current options are:", flagName, value);
  for (i=1; i<max; ++i) {
    if (names[i] != NULL) {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "%-19s [%s]", names[i], desc[i] != NULL ? desc[i] : "");
    }
  }
  messageCloseWarning(OMC_LOG_STDOUT);
  raiseStreamPrint(NULL,"see last warning");
  return;
}

static double getFlagReal(enum _FLAG flag, double res)
{
  const char *flagStr = omc_flagValue[flag];
  char *endptr;
  if (flagStr==NULL || *flagStr=='\0') {
    return res;
  }
  res = om_strtod(flagStr, &endptr);
  if (*endptr) {
    raiseStreamPrint(NULL, "Simulation flag %s expects a real number, got: %s", FLAG_NAME[flag], flagStr);
    return NAN;
  }
  return res;
}

static int getFlagInt(enum _FLAG flag, int res)
{
  const char *flagStr = omc_flagValue[flag];
  char *endptr;
  long val;
  if (flagStr==NULL || *flagStr=='\0') {
    return res;
  }
  errno = 0;
  val = strtol(flagStr, &endptr, 10);
  if (*endptr || errno || val < INT_MIN || val > INT_MAX) {
    raiseStreamPrint(NULL, "Simulation flag %s expects an integer, got: %s", FLAG_NAME[flag], flagStr);
    return -1;
  }
  return (int) val;
}

/* The variables of each type have their own struct, all with info and filterOutput. */
#ifndef _MSC_VER
#define FILTER_BY_NAME(re, vars, nVars, aliases, nAliases) \
  do { \
    for (mmc_sint_t i = 0; i < (nVars); i++) { \
      if (!(vars)[i].filterOutput) { \
        (vars)[i].filterOutput = regexec((re), (vars)[i].info.name, 0, NULL, 0) != 0; \
      } \
    } \
    filterAliasesByName((re), (aliases), (nAliases)); \
  } while (0)

static void filterAliasesByName(const regex_t *re, DATA_ALIAS *aliases, mmc_sint_t nAliases)
{
  for (mmc_sint_t i = 0; i < nAliases; i++) {
    if (!aliases[i].filterOutput && aliases[i].aliasType != ALIAS_TYPE_TIME) {
      aliases[i].filterOutput = regexec(re, aliases[i].info.name, 0, NULL, 0) != 0;
    }
  }
}
#endif

/* A kept alias needs its target in the result file, also a protected one. */
#define KEEP_ALIAS_TARGETS(vars, parameters, aliases, nAliases, keepParameters) \
  do { \
    for (mmc_sint_t i = 0; i < (nAliases); i++) { \
      if ((aliases)[i].filterOutput) { \
        continue; \
      } \
      if ((aliases)[i].aliasType == ALIAS_TYPE_VARIABLE) { \
        (vars)[(aliases)[i].nameID].filterOutput = 0; \
      } else if ((aliases)[i].aliasType == ALIAS_TYPE_PARAMETER && (keepParameters)) { \
        (parameters)[(aliases)[i].nameID].filterOutput = 0; \
      } \
    } \
  } while (0)

/**
 * @brief Mark variables that should be filterd from result file.
 *
 * Read the variable filter and mark variables that should not be part of the
 * result file. This phase is skipped for interactive simulations
 *
 * @param modelData                                   Model data containing filter property.
 * @param variableFilter                              Regex to filter variables.
 * @param resultFormatHasCheapAliasesAndParameters
 */
void initializeOutputFilter(MODEL_DATA *modelData, const char *variableFilter, int resultFormatHasCheapAliasesAndParameters)
{
  MODEL_DATA *m = modelData;
#ifndef _MSC_VER
  if (0 != strcmp(variableFilter, ".*")) {
    regex_t myregex;
    const char *filter;
    int rc;
    GC_asprintf(&filter, "^(%s)$", variableFilter);
    rc = regcomp(&myregex, filter, REG_EXTENDED);
    if (rc) {
      char err_buf[2048] = {0};
      regerror(rc, &myregex, err_buf, 2048);
      fprintf(stderr, "Failed to compile regular expression: %s with error: %s. Defaulting to outputting all variables.\n", filter, err_buf);
    } else {
      FILTER_BY_NAME(&myregex, m->realVarsData, m->nVariablesRealArray, m->realAlias, m->nAliasRealArray);
      FILTER_BY_NAME(&myregex, m->integerVarsData, m->nVariablesIntegerArray, m->integerAlias, m->nAliasIntegerArray);
      FILTER_BY_NAME(&myregex, m->booleanVarsData, m->nVariablesBooleanArray, m->booleanAlias, m->nAliasBooleanArray);
      FILTER_BY_NAME(&myregex, m->stringVarsData, m->nVariablesStringArray, m->stringAlias, m->nAliasStringArray);
      regfree(&myregex);
    }
    omc_rc_release((void*) filter);
  }
#endif
  KEEP_ALIAS_TARGETS(m->realVarsData, m->realParameterData, m->realAlias, m->nAliasRealArray, resultFormatHasCheapAliasesAndParameters);
  KEEP_ALIAS_TARGETS(m->integerVarsData, m->integerParameterData, m->integerAlias, m->nAliasIntegerArray, resultFormatHasCheapAliasesAndParameters);
  KEEP_ALIAS_TARGETS(m->booleanVarsData, m->booleanParameterData, m->booleanAlias, m->nAliasBooleanArray, resultFormatHasCheapAliasesAndParameters);
  KEEP_ALIAS_TARGETS(m->stringVarsData, m->stringParameterData, m->stringAlias, m->nAliasStringArray, resultFormatHasCheapAliasesAndParameters);
}

/**
 * Starts a non-interactive simulation
 */
static int startNonInteractiveSimulation(SIMULATION_RUN *run, int argc, char**argv, DATA* data, threadData_t *threadData)
{
  /* linear model option is set : <-l lintime> */
  int create_linearmodel = omc_flag[FLAG_L];
  data->modelData->create_linearmodel = create_linearmodel;
  const char* lintime = omc_flagValue[FLAG_L];

  /* activated measure time option with OMC_LOG_STATS */
  run->measureTimeFlag = measure_time_flag;
  if (!measure_time_flag && (OMC_ACTIVE_STREAM(OMC_LOG_STATS) || omc_flag[FLAG_CPU]))
  {
    measure_time_flag = 1;
  }
  measure_system_time = OMC_ACTIVE_STREAM(OMC_LOG_STATS_V) || OMC_ACTIVE_STREAM(OMC_LOG_LS_V) || omc_flag[FLAG_NLS_INFO];
  errno = 0;
  if (omc_flag[FLAG_ALARM]) {
    char *endptr;
    mmc_sint_t alarmVal = strtol(omc_flagValue[FLAG_ALARM],&endptr,10);
    if (errno || *endptr != 0) {
      raiseStreamPrint(threadData, "-alarm takes an integer argument (got '%s')", omc_flagValue[FLAG_ALARM]);
      return -1;
    }
    alarm(alarmVal);
  }

  /* calc numStep */
  setNumberOfSteps(data->simulationInfo);
  infoStreamPrint(OMC_LOG_SOLVER, 0, "numberOfIntervals = %ld", (long) data->simulationInfo->numSteps);

  { /* Setup the clock */
    enum omc_rt_clock_t clock = OMC_CLOCK_REALTIME;
    const char *clockName;
    if((clockName = omc_flagValue[FLAG_CLOCK]) != NULL) {
      if(0 == strcmp(clockName, "CPU")) {
        clock = OMC_CLOCK_CPUTIME;
      } else if(0 == strcmp(clockName, "RT")) {
        clock = OMC_CLOCK_REALTIME;
      } else if(0 == strcmp(clockName, "CYC")) {
        clock = OMC_CPU_CYCLES;
      } else {
        warningStreamPrint(OMC_LOG_STDOUT, 0, "[unknown clock-type] got %s, expected CPU|RT|CYC. Defaulting to RT.", clockName);
      }
    }
    if(rt_set_clock(clock)) {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "Chosen clock-type: %s not available for the current platform. Defaulting to real-time.", clockName);
    }
  }

  if(measure_time_flag) {
    rt_tick(SIM_TIMER_INFO_XML);
    modelInfoInit(&data->modelData->modelDataXml);
    rt_accumulate(SIM_TIMER_INFO_XML);
    rt_init(SIM_TIMER_FIRST_FUNCTION + data->modelData->modelDataXml.nFunctions + data->modelData->modelDataXml.nEquations + data->modelData->modelDataXml.nProfileBlocks + 4 /* sentinel */);
    rt_measure_overhead(SIM_TIMER_TOTAL);
    rt_clear(SIM_TIMER_TOTAL);
    rt_tick(SIM_TIMER_TOTAL);
    rt_clear(SIM_TIMER_PREINIT);
    rt_tick(SIM_TIMER_PREINIT);
    rt_clear(SIM_TIMER_OUTPUT);
    rt_clear(SIM_TIMER_EVENT);
    rt_clear(SIM_TIMER_INIT);
  }

  if(create_linearmodel)
  {
    if(lintime == NULL) {
      data->simulationInfo->stopTime = data->simulationInfo->startTime;
    } else {
      data->simulationInfo->stopTime = atof(lintime);
    }
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Linearization will be performed at point of time: %f", data->simulationInfo->stopTime);
  }

  /* set delta x for linearization */
  if(omc_flag[FLAG_DELTA_X_LINEARIZE]) {
    numericalDifferentiationDeltaXlinearize = atof(omc_flagValue[FLAG_DELTA_X_LINEARIZE]);
    infoStreamPrint(OMC_LOG_SOLVER, 0, "Set delta x for numerical differentiation of the linearization to %f", numericalDifferentiationDeltaXlinearize);
  }else{
    numericalDifferentiationDeltaXlinearize = sqrt(DBL_EPSILON*2e1);
  }

  /* set delta x for integration methods dassl, ida */
  if(omc_flag[FLAG_DELTA_X_SOLVER]) {
    numericalDifferentiationDeltaXsolver = atof(omc_flagValue[FLAG_DELTA_X_SOLVER]);
    infoStreamPrint(OMC_LOG_SOLVER, 0, "Set delta x for numerical differentiation of the integrator to %f", numericalDifferentiationDeltaXsolver);
  }else{
    numericalDifferentiationDeltaXsolver = sqrt(DBL_EPSILON);
  }

  if(omc_flag[FLAG_S]) {
    if (omc_flagValue[FLAG_S]) {
      omc_rc_release((void*) data->simulationInfo->solverMethod);
      data->simulationInfo->solverMethod = GC_strdup(omc_flagValue[FLAG_S]);
      infoStreamPrint(OMC_LOG_SOLVER, 0, "overwrite solver method: %s [from command line]", data->simulationInfo->solverMethod);
    }
  }

  // Create a result file
  if (omc_flagValue[FLAG_R]) {
    data->modelData->resultFileName = GC_strdup(omc_flagValue[FLAG_R]);
  } else {
    const char *result_file;
    int length;
    if (omc_flag[FLAG_OUTPUT_PATH]) { /* read the output path from the command line (if any) */
      length = GC_asprintf(&result_file, "%s/%s_res.%s", omc_flagValue[FLAG_OUTPUT_PATH], data->modelData->modelFilePrefix, data->simulationInfo->outputFormat);
    } else {
      length = GC_asprintf(&result_file, "%s_res.%s", data->modelData->modelFilePrefix, data->simulationInfo->outputFormat);
    }
    if (length < 0) {
      raiseStreamPrint(NULL, "simulation_runtime.c: Error: can not allocate memory.");
      return -1;
    }
    data->modelData->resultFileName = (char*) result_file;
  }

  data->modelData->resourcesDir = NULL;

  const char *init_initMethod = "";
  const char *init_file = "";
  const char *init_file_in_path = NULL;
  double init_time = 0.0;
  int cpuTime = omc_flag[FLAG_CPU];

  if(omc_flag[FLAG_IIM]) {
    init_initMethod = omc_flagValue[FLAG_IIM];
  }
  if(omc_flag[FLAG_IIF]) {
    init_file = omc_flagValue[FLAG_IIF];
    if (omc_flag[FLAG_INPUT_PATH] && !omc_file_exists(init_file)) {
      if (0 > GC_asprintf(&init_file_in_path, "%s/%s", omc_flagValue[FLAG_INPUT_PATH], omc_flagValue[FLAG_IIF])) {
        raiseStreamPrint(NULL, "simulation_runtime.c: Error: can not allocate memory.");
        return -1;
      }
      init_file = init_file_in_path;
    }
    if (!omc_file_exists(init_file)) {
      raiseStreamPrint(NULL, "Initialization file \"%s\" doesn't exist.", init_file);
      return -1;
    }
  }
  if(omc_flag[FLAG_IIT]) {
    init_time = atof(omc_flagValue[FLAG_IIT]);
  }
  if(omc_flag[FLAG_ILS]) {
    init_lambda_steps = atoi(omc_flagValue[FLAG_ILS]);
    if(init_lambda_steps <= 0) {
      init_lambda_steps = 0;
      infoStreamPrint(OMC_LOG_STDOUT, 0, "Number of lambda steps set to 0. Homotopy is disabled.");
    }
    else {
      infoStreamPrint(OMC_LOG_STDOUT, 0, "Number of lambda steps for homotopy approach changed to %d", init_lambda_steps);
    }
  }
  if(omc_flag[FLAG_MAX_BISECTION_ITERATIONS]) {
    maxBisectionIterations = atoi(omc_flagValue[FLAG_MAX_BISECTION_ITERATIONS]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Maximum number of bisection iterations changed to %d", maxBisectionIterations);
  }
  if(omc_flag[FLAG_MAX_EVENT_ITERATIONS]) {
    maxEventIterations = atoi(omc_flagValue[FLAG_MAX_EVENT_ITERATIONS]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Maximum number of event iterations changed to %d", maxEventIterations);
  }
  run->outputVariablesAtEnd = NULL;
  if (omc_flag[FLAG_OUTPUT] && omc_flagValue[FLAG_OUTPUT] && *omc_flagValue[FLAG_OUTPUT]) {
    run->outputVariablesAtEnd = omc_flagValue[FLAG_OUTPUT];
  }

  /* Check if logging should be enabled */
  if ((data->simulationInfo->useLoggingTime == 1) && (data->simulationInfo->startTime >= data->simulationInfo->loggingTimeRecord[0])) {
    reactivateLogging();
  }

  startSolver(run, data, threadData, init_initMethod, init_file, init_time, cpuTime, argv[0]);
  if (init_file_in_path) {
    omc_rc_release((void*) init_file_in_path);
  }

  return 0;
}

/* What follows the integration of a simulation. */
static void finishNonInteractiveSimulation(SIMULATION_RUN *run, DATA* data, threadData_t *threadData)
{
  int retVal = run->retVal;

  /* Check if logging should be disabled */
  if (data->simulationInfo->useLoggingTime == 1) {
    deactivateLogging();
  }

  if (omc_flag[FLAG_ALARM]) {
    alarm(0);
  }

  if (omc_flag[FLAG_DATA_RECONCILE] || omc_flag[FLAG_DATA_RECONCILE_BOUNDARY] || omc_flag[FLAG_DATA_RECONCILE_STATE]) {
    retVal = dataReconciliation(data, threadData, retVal);
  }

  if(0 == retVal && data->modelData->create_linearmodel) {
    rt_tick(SIM_TIMER_JACOBIAN);
    retVal = linearize(data, threadData);
    rt_accumulate(SIM_TIMER_JACOBIAN);
  }

  /* Use the saved state of measure_time_flag.
   * measure_time_flag is set to active when OMC_LOG_STATS is ON.
   * So before doing the profiling reset the measure_time_flag to its previous state.
   */
  measure_time_flag = run->measureTimeFlag;
  if (0 == retVal && measure_time_flag) {
    const char *prefix = data->modelData->modelFilePrefix;
    const char *plotFormat = omc_flagValue[FLAG_MEASURETIMEPLOTFORMAT];
    const char *output_path, *jsonInfo, *modelInfo, *plotFile;
    /* read the output path from the command line (if any) */
    GC_asprintf(&output_path, "%s%s", omc_flag[FLAG_OUTPUT_PATH] ? omc_flagValue[FLAG_OUTPUT_PATH] : "", omc_flag[FLAG_OUTPUT_PATH] ? "/" : "");
    GC_asprintf(&jsonInfo, "%s_prof.json", prefix);
    GC_asprintf(&modelInfo, "%s_prof.xml", prefix);
    GC_asprintf(&plotFile, "%s_prof.plt", prefix);
    rt_accumulate(SIM_TIMER_TOTAL);
    retVal = printModelInfo(data, threadData, output_path, modelInfo, plotFile, plotFormat ? plotFormat : "svg",
        data->simulationInfo->solverMethod, data->simulationInfo->outputFormat, data->modelData->resultFileName) && retVal;
    retVal = printModelInfoJSON(data, threadData, output_path, jsonInfo, data->modelData->resultFileName) && retVal;
    omc_rc_release((void*) output_path);
    omc_rc_release((void*) jsonInfo);
    omc_rc_release((void*) modelInfo);
    omc_rc_release((void*) plotFile);
  }

  run->retVal = retVal;
}

/*! \fn initializeResultData(DATA* simData, int cpuTime)
 *
 *  \param [ref] [simData]
 *  \param [int] [cpuTime]
 *
 *  This function initializes result object to emit data.
 */
int initializeResultData(DATA* simData, threadData_t *threadData, int cpuTime)
{
  int resultFormatHasCheapAliasesAndParameters = 0;
  int retVal = 0;
  mmc_sint_t maxSteps = 4 * simData->simulationInfo->numSteps;
  free((void*) sim_result.filename);
  sim_result.filename = omc_strdup(simData->modelData->resultFileName);
  sim_result.numpoints = maxSteps;
  sim_result.cpuTime = cpuTime;
  if (sim_noemit || 0 == strcmp("empty", simData->simulationInfo->outputFormat)) {
    /* Default is set to noemit */
  } else if(0 == strcmp("csv", simData->simulationInfo->outputFormat)
            || 0 == strcmp("mat", simData->simulationInfo->outputFormat)
            || 0 == strcmp("plt", simData->simulationInfo->outputFormat)
            || 0 == strcmp("arrow", simData->simulationInfo->outputFormat)) {
    sim_result.init = rust_result_init;
    sim_result.emit = rust_result_emit;
    sim_result.writeParameterData = rust_result_writeParameterData;
    sim_result.free = rust_result_free;
    resultFormatHasCheapAliasesAndParameters = 1;
#if !defined(OMC_MINIMAL_RUNTIME)
  } else if(0 == strcmp("ia", simData->simulationInfo->outputFormat)) {
    sim_result.init = ia_init;
    sim_result.emit = ia_emit;
    //sim_result.writeParameterData = ia_writeParameterData;
    sim_result.free = ia_free;
#endif
  } else {
    fprintf(stderr, "Unknown output format: %s\n", simData->simulationInfo->outputFormat);
    return 1;
  }
  initializeOutputFilter(simData->modelData, simData->simulationInfo->variableFilter, resultFormatHasCheapAliasesAndParameters);
  sim_result.init(&sim_result, simData, threadData);
  OMC_ERROR_CHECK_RETURN(1);
  infoStreamPrint(OMC_LOG_SOLVER, 0, "Allocated simulation result data storage for method '%s' and file='%s'", (char*) simData->simulationInfo->outputFormat, sim_result.filename);
  return 0;
}

/**
 * @brief Set up GBODE for the integration methods that are a shorthand for it.
 *
 * @param solverID  Integration method.
 * @return          S_GBODE for a shorthand, otherwise solverID.
 */
static enum SOLVER_METHOD resolveGbodeShorthand(enum SOLVER_METHOD solverID)
{
  enum GB_METHOD gbMethod;

  switch (solverID) {
    case S_RUNGEKUTTA:    gbMethod = RK_RUNGEKUTTA; break;
    case S_HEUN:          gbMethod = RK_HEUN; break;
    case S_IMPEULER:      gbMethod = RK_IMPL_EULER; break;
    case S_TRAPEZOID:     gbMethod = RK_TRAPEZOID; break;
    case S_IMPRUNGEKUTTA: gbMethod = RK_RADAU_IA_2; break;
    case S_IRKSCO:        gbMethod = RK_TRAPEZOID; break;
    case S_RUNGEKUTTASSC: gbMethod = RK_RKSSC; break;
    default:              return solverID;
  }

  omc_flag[FLAG_SR] = 1;
  omc_flagValue[FLAG_SR] = GB_METHOD_NAME[gbMethod];
  return S_GBODE;
}

static modelica_boolean noStatesPresent(DATA* data)
{
  if (compiledInDAEMode) {
    return data->simulationInfo->daeModeData->nResidualVars +
           data->simulationInfo->daeModeData->nAlgebraicDAEVars < 1;
  }
  return data->modelData->nStates < 1;
}

/**
 * @brief Read the integration method from its name.
 *
 * Throws if the method is unknown.
 *
 * @param method      Name of the integration method, e.g. from -s.
 * @param threadData  Thread data for error handling.
 * @return            The method; S_AUTO for an empty string.
 */
static enum SOLVER_METHOD readSolverMethod(const char* method, threadData_t *threadData)
{
  if ('\0' == *method) {
    return S_AUTO;
  }
  for (int i = 1; i < S_MAX; ++i) {
    if (0 == strcmp(SOLVER_METHOD_NAME[i], method)) {
      return (enum SOLVER_METHOD) i;
    }
  }

  warningStreamPrint(OMC_LOG_STDOUT, 0, "unrecognized option -s %s", method);
  warningStreamPrint(OMC_LOG_STDOUT, 0, "current options are:");
  for (int i = 1; i < S_MAX; ++i) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", SOLVER_METHOD_NAME[i], SOLVER_METHOD_DESC[i]);
  }
  raiseStreamPrint(threadData, "see last warning");
  return S_UNKNOWN;
}

/**
 * @brief Choose the integration method for -s=auto.
 *
 * @param data      Data object.
 * @param solverID  Integration method.
 * @return          The chosen method for S_AUTO, otherwise solverID.
 */
static enum SOLVER_METHOD resolveAutoSolver(DATA* data, enum SOLVER_METHOD solverID)
{
  if (solverID != S_AUTO) {
    return solverID;
  }
  if (noStatesPresent(data)) {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "-s=auto chooses solver method euler, because the model has no states.");
    return S_EULER;
  }
  if (compiledInDAEMode) {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "-s=auto chooses solver method ida, because the model was compiled with --daeMode.");
    return S_IDA;
  }
  infoStreamPrint(OMC_LOG_SOLVER, 0, "-s=auto chooses solver method cvode, the default ODE solver.");
  return S_CVODE;
}

/**
 * Calls the solver which is selected in the parameter string "method"
 * This function is used for interactive and non-interactive simulation
 * Parameter method:
 * "" & "auto" choose a solver, see resolveAutoSolver
 * "dassl" calls a DASSL Solver
 * "euler" calls an Euler solver
 * "rungekutta" and other shorthands call GBODE, see resolveGbodeShorthand
 */
static void startSolver(SIMULATION_RUN *run, DATA* simData, threadData_t *threadData, const char *init_initMethod,
      const char *init_file, double init_time, int cpuTime, const char *argv_0)
{
  enum SOLVER_METHOD solverID = S_UNKNOWN;

  run->integrating = FALSE;
  run->retVal = -1;
  if (initializeResultData(simData, threadData, cpuTime)) {
    return;
  }

  OMC_TRY_INTERNAL(mmc_jumper)

  simData->real_time_sync.scaling = getFlagReal(FLAG_RT, 0.0);

  solverID = readSolverMethod(simData->simulationInfo->solverMethod, threadData);
  if (solverID == S_DASSL) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "Integration method dassl is deprecated and will be removed in OpenModelica 2.0.0. Use ida instead.");
  }
  if (solverID != S_UNKNOWN) {
    solverID = resolveAutoSolver(simData, solverID);
    solverID = resolveGbodeShorthand(solverID);

    if (noStatesPresent(simData) && (compiledInDAEMode || solverID != S_OPTIMIZATION)) {
      if (solverID != S_EULER) {
        infoStreamPrint(OMC_LOG_SOLVER, 0, "The model has no states, solver method %s is replaced by euler.", SOLVER_METHOD_NAME[solverID]);
        solverID = S_EULER;
      }
      if (compiledInDAEMode) {
        simData->callback->functionDAE = evaluateDAEResiduals_wrapperEventUpdate;
        simData->callback->function_ZeroCrossingsEquations = evaluateDAEResiduals_wrapperZeroCrossingsEquations;
      }
    } else if (compiledInDAEMode && solverID != S_IDA) {
      raiseStreamPrint(threadData, "The model was compiled with --daeMode, which works only with -s=ida or -s=auto.");
      solverID = S_UNKNOWN;
    }
  }

  if (solverID != S_UNKNOWN && !OMC_ERROR_RAISED()) {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "recognized solver: %s", SOLVER_METHOD_NAME[solverID]);
    solver_main_start(simData, threadData, run, init_initMethod, init_file, init_time, solverID, argv_0);
  }

  OMC_CATCH_INTERNAL(mmc_jumper)
}

/**
 * @brief Set log activation from equationIndex and list from lv_system.
 *
 * Requires `nonlinsys[i].equationIndex` to be set already!
 *
 * @param data  Data object
 */
static void setLVSystems(DATA *data, threadData_t *threadData)
{
  int i;
  int N = 0; /* largest equationIndex */
  modelica_boolean* isSystemActive = NULL;
  const char* p;
  char* endptr;

  MIXED_SYSTEM_DATA *mixedsys = data->simulationInfo->mixedSystemData;
  LINEAR_SYSTEM_DATA *linsys = data->simulationInfo->linearSystemData;
  NONLINEAR_SYSTEM_DATA *nonlinsys = data->simulationInfo->nonlinearSystemData;

  if (omc_flag[FLAG_LV_SYSTEM]) {
    /* get largest equationIndex */
    for (i = 0; i < data->modelData->nMixedSystems; ++i)
      if (mixedsys[i].equationIndex > N)
        N = mixedsys[i].equationIndex;
    for (i = 0; i < data->modelData->nLinearSystems; ++i)
      if (linsys[i].equationIndex > N)
        N = linsys[i].equationIndex;
    for (i = 0; i < data->modelData->nNonLinearSystems; ++i)
      if (nonlinsys[i].equationIndex > N)
        N = nonlinsys[i].equationIndex;

    /* initialize isSystemActive with FALSE */
    isSystemActive = (modelica_boolean*) calloc(N+1, sizeof(modelica_boolean));
    assertStreamReturn(threadData, NULL != isSystemActive, , "setLVSystems: Out of memory.");

    /* set isSystemActive[i] to true for all i in lv_system */
    p = omc_flagValue[FLAG_LV_SYSTEM];
    do {
      errno = 0;
      i = strtol(p, &endptr, 10);
      if (errno == ERANGE) {
        raiseStreamPrint(threadData,
          "setLVSystems: %s takes equation indices (got '%s')",
          endptr, omc_flagValue[FLAG_LV_SYSTEM]);
        return;
      }
      if (i > N) {
        raiseStreamPrint(threadData,
          "setLVSystems: %d is not a valid equation index", i);
        return;
      }
      isSystemActive[i] = TRUE;
      p = endptr;
    } while(*(p++) == ',');

    /* activate corresponding system */
    for (i = 0; i < data->modelData->nMixedSystems; ++i) {
      mixedsys[i].logActive = isSystemActive[mixedsys[i].equationIndex];
      isSystemActive[mixedsys[i].equationIndex] = FALSE;
    }
    for (i = 0; i < data->modelData->nLinearSystems; ++i) {
      linsys[i].logActive = isSystemActive[linsys[i].equationIndex];
      isSystemActive[linsys[i].equationIndex] = FALSE;
    }
    for (i = 0; i < data->modelData->nNonLinearSystems; ++i) {
      nonlinsys[i].logActive = isSystemActive[nonlinsys[i].equationIndex];
      isSystemActive[nonlinsys[i].equationIndex] = FALSE;
    }

    for (i = 0; i <= N; ++i){
      if (isSystemActive[i]) {
        raiseStreamPrint(threadData,
          "setLVSystems: %d is not a valid equation index.", i);
        return;
      }
    }
    /* done */
    free(isSystemActive);
  } else {
    /* if no list is given then all systems are active */
    for (i = 0; i < data->modelData->nMixedSystems; ++i)
      mixedsys[i].logActive = TRUE;
    for (i = 0; i < data->modelData->nLinearSystems; ++i)
      linsys[i].logActive = TRUE;
    for (i = 0; i < data->modelData->nNonLinearSystems; ++i)
      nonlinsys[i].logActive = TRUE;
  }
}

/**
 * Initialization is the same for interactive or non-interactive simulation
 */
int initRuntimeAndSimulation(int argc, char**argv, DATA *data, threadData_t *threadData)
{
  int i;
  initDumpSystem();

  int checkArgumentsRes = checkCommandLineArguments(argc, argv);

#ifndef NO_INTERACTIVE_DEPENDENCY
  if(omc_flag[FLAG_PORT]) {
    openCommunicationPort(atoi(omc_flagValue[FLAG_PORT]));
  }
#endif

  int logFormatResult = setLogFormat(argc, argv);

#ifndef NO_INTERACTIVE_DEPENDENCY
  if (isXMLTCP && communicationSocket == INVALID_SOCKET) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "xmltcp log format requires a TCP-port to be passed (and successfully open)");
    EXIT(1);
  }
#endif

  if(logFormatResult || helpFlagSet(argc, argv) || checkArgumentsRes)
  {
    infoStreamPrint(OMC_LOG_STDOUT, 1, "usage: %s", argv[0]);

    for(i=1; i<FLAG_MAX; ++i)
    {
      if(omc_flagIsHidden(i)) {
        continue;
      }
      if(FLAG_TYPE[i] == FLAG_TYPE_FLAG) {
        infoStreamPrint(OMC_LOG_STDOUT, 0, "<-%s>\n  %s", FLAG_NAME[i], FLAG_DESC[i]);
      } else if(FLAG_TYPE[i] == FLAG_TYPE_OPTION) {
        infoStreamPrint(OMC_LOG_STDOUT, 0, "<-%s=value> or <-%s value>\n  %s", FLAG_NAME[i], FLAG_NAME[i], FLAG_DESC[i]);
      } else {
        warningStreamPrint(OMC_LOG_STDOUT, 0, "[unknown flag-type] <-%s>", FLAG_NAME[i]);
      }
    }

    messageClose(OMC_LOG_STDOUT);
    EXIT(1);
  }

  if(omc_flag[FLAG_HELP])
  {
    const char *option = omc_flagValue[FLAG_HELP];
    for(i=1; i<FLAG_MAX; ++i)
    {
      if(0 == strcmp(option, FLAG_NAME[i]))
      {
        int j;

        if(FLAG_TYPE[i] == FLAG_TYPE_FLAG)
          infoStreamPrint(OMC_LOG_STDOUT, 1, "detailed flag-description for: <-%s>\n%s", FLAG_NAME[i], FLAG_DETAILED_DESC[i]);
        else if(FLAG_TYPE[i] == FLAG_TYPE_OPTION)
          infoStreamPrint(OMC_LOG_STDOUT, 1, "detailed flag-description for: <-%s=value> or <-%s value>\n%s", FLAG_NAME[i], FLAG_NAME[i], FLAG_DETAILED_DESC[i]);
        else
          warningStreamPrint(OMC_LOG_STDOUT, 1, "[unknown flag-type] <-%s>", FLAG_NAME[i]);

        /* detailed information for some flags */
        switch(i)
        {
          case FLAG_IDA_LS:
            for(j=1; j<IDA_LS_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", IDA_LS_METHOD_NAME[j], IDA_LS_METHOD_DESC[j]);
            }
            break;

          case FLAG_IIM:
            for(j=1; j<IIM_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", INIT_METHOD_NAME[j], INIT_METHOD_DESC[j]);
            }
            break;

          case FLAG_JACOBIAN:
            for(j=1; j<JAC_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", JACOBIAN_METHOD_NAME[j], JACOBIAN_METHOD_DESC[j]);
            }
            break;

          case FLAG_LS:
            for(j=1; j<LS_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", LS_NAME[j], LS_DESC[j]);
            }
            break;

          case FLAG_LSS:
            for(j=1; j<LSS_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", LSS_NAME[j], LSS_DESC[j]);
            }
            break;

          case FLAG_LV:
            for(j=firstOMCErrorStream; j<OMC_SIM_LOG_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", OMC_LOG_STREAM_NAME[j], OMC_LOG_STREAM_DESC[j]);
            }
            break;

          case FLAG_NEWTON_STRATEGY:
            for(j=1; j<NEWTON_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", NEWTONSTRATEGY_NAME[j], NEWTONSTRATEGY_DESC[j]);
            }
            break;

          case FLAG_NLS:
            for(j=1; j<NLS_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", NLS_NAME[j], NLS_DESC[j]);
            }
            break;

          case FLAG_NLS_LS:
            for(j=1; j<NLS_LS_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", NLS_LS_METHOD_NAME[j], NLS_LS_METHOD_DESC[j]);
            }
            break;

          case FLAG_S:
            for(j=1; j<S_MAX; ++j) {
              infoStreamPrint(OMC_LOG_STDOUT, 0, "%-18s [%s]", SOLVER_METHOD_NAME[j], SOLVER_METHOD_DESC[j]);
            }
            break;
        }
        if(FLAG_TYPE[i] == FLAG_TYPE_FLAG || FLAG_TYPE[i] == FLAG_TYPE_OPTION) {
          messageClose(OMC_LOG_STDOUT);
        } else {
          messageCloseWarning(OMC_LOG_STDOUT);
        }

        EXIT(0);
      }
    }

    warningStreamPrint(OMC_LOG_STDOUT, 0, "invalid command line option: -help=%s", option);
    warningStreamPrint(OMC_LOG_STDOUT, 0, "use %s -help for a list of all command-line flags", argv[0]);
    EXIT(1);
  }

  setGlobalVerboseLevel(argc, argv);
  setGlobalLoggingTime(data->simulationInfo);
  OMC_ERROR_CHECK_RETURN(1);
  if(omc_flag[FLAG_LV_MAX_WARN]) {
    data->simulationInfo->maxWarnDisplays = atoi(omc_flagValue[FLAG_LV_MAX_WARN]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Display limit for repeating warnings changed to %lu.", data->simulationInfo->maxWarnDisplays);
  } else {
    data->simulationInfo->maxWarnDisplays = DEFAULT_FLAG_LV_MAX_WARN;
  }

  if (omc_flag[FLAG_LIST_VARIABLES]) {
    list_variables(data->modelData, threadData);
    EXIT(OMC_ERROR_RAISED() ? 1 : 0);
  }

  rt_tick(SIM_TIMER_INIT_XML);
  read_input(data->modelData, data->simulationInfo, FALSE, threadData);
  OMC_ERROR_CHECK_RETURN(1);
  /* derived sizes of resizable arrays from the start values, then the sizes
   * again with them (read_input computed them already without) */
  if (data->callback->updateStructuralParameters) {
    data->callback->updateStructuralParameters(data, threadData);
    calculateAllScalarLength(data->modelData);
  }
  rt_accumulate(SIM_TIMER_INIT_XML);
  data->simulationInfo->minStepSize = 4.0 * DBL_EPSILON * fmax(fabs(data->simulationInfo->startTime),fabs(data->simulationInfo->stopTime));

  initializeDataStruc(data, threadData);
  if(!data)
  {
    fprintf(stderr, "Error: Could not initialize the global data structure file\n");
    EXIT(1);
  }

  readFlag((int*)&data->simulationInfo->nlsMethod, NLS_MAX, omc_flagValue[FLAG_NLS], "-nls", NLS_NAME, NLS_DESC);
  readFlag((int*)&data->simulationInfo-> lsMethod,  LS_MAX, omc_flagValue[FLAG_LS ],  "-ls",  LS_NAME,  LS_DESC);
  readFlag((int*)&data->simulationInfo->lssMethod, LSS_MAX, omc_flagValue[FLAG_LSS], "-lss", LSS_NAME, LSS_DESC);
  readFlag((int*)&homBacktraceStrategy, HOM_BACK_STRAT_MAX, omc_flagValue[FLAG_HOMOTOPY_BACKTRACE_STRATEGY], "-homBacktraceStrategy", HOM_BACK_STRAT_NAME, HOM_BACK_STRAT_DESC);
  readFlag((int*)&data->simulationInfo->newtonStrategy, NEWTON_MAX, omc_flagValue[FLAG_NEWTON_STRATEGY], "-newton", NEWTONSTRATEGY_NAME, NEWTONSTRATEGY_DESC);
  data->simulationInfo->nlsCsvInfomation = omc_flag[FLAG_NLS_INFO];
  readFlag((int*)&data->simulationInfo->nlsLinearSolver, NLS_LS_MAX, omc_flagValue[FLAG_NLS_LS], "-nlsLS", NLS_LS_METHOD_NAME, NLS_LS_METHOD_DESC);
  OMC_ERROR_CHECK_RETURN(1);

  if(omc_flag[FLAG_HOMOTOPY_ADAPT_BEND]) {
    homAdaptBend = atof(omc_flagValue[FLAG_HOMOTOPY_ADAPT_BEND]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homAdaptBend changed to %f", homAdaptBend);
  }

  if(omc_flag[FLAG_HOMOTOPY_H_EPS]) {
    homHEps = atof(omc_flagValue[FLAG_HOMOTOPY_H_EPS]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homHEps changed to %f", homHEps);
  }

  if(omc_flag[FLAG_HOMOTOPY_MAX_LAMBDA_STEPS]) {
    homMaxLambdaSteps = atoi(omc_flagValue[FLAG_HOMOTOPY_MAX_LAMBDA_STEPS]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homMaxLambdaSteps changed to %d", homMaxLambdaSteps);
  }

  if(omc_flag[FLAG_HOMOTOPY_MAX_NEWTON_STEPS]) {
    homMaxNewtonSteps = atoi(omc_flagValue[FLAG_HOMOTOPY_MAX_NEWTON_STEPS]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homMaxNewtonSteps changed to %d", homMaxNewtonSteps);
  }

  if(omc_flag[FLAG_HOMOTOPY_MAX_TRIES]) {
    homMaxTries = atoi(omc_flagValue[FLAG_HOMOTOPY_MAX_TRIES]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homMaxTries changed to %d", homMaxTries);
  }

  if(omc_flag[FLAG_HOMOTOPY_TAU_DEC_FACTOR]) {
    homTauDecreasingFactor = atof(omc_flagValue[FLAG_HOMOTOPY_TAU_DEC_FACTOR]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homTauDecreasingFactor changed to %f", homTauDecreasingFactor);
  }

  if(omc_flag[FLAG_HOMOTOPY_TAU_DEC_FACTOR_PRED]) {
    homTauDecreasingFactorPredictor = atof(omc_flagValue[FLAG_HOMOTOPY_TAU_DEC_FACTOR_PRED]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homTauDecreasingFactorPredictor changed to %f", homTauDecreasingFactorPredictor);
  }

  if(omc_flag[FLAG_HOMOTOPY_TAU_INC_FACTOR]) {
    homTauIncreasingFactor = atof(omc_flagValue[FLAG_HOMOTOPY_TAU_INC_FACTOR]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homTauIncreasingFactor changed to %f", homTauIncreasingFactor);
  }

  if(omc_flag[FLAG_HOMOTOPY_TAU_INC_THRESHOLD]) {
    homTauIncreasingThreshold = atof(omc_flagValue[FLAG_HOMOTOPY_TAU_INC_THRESHOLD]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homTauIncreasingThreshold changed to %f", homTauIncreasingThreshold);
  }

  if(omc_flag[FLAG_HOMOTOPY_TAU_MAX]) {
    homTauMax = atof(omc_flagValue[FLAG_HOMOTOPY_TAU_MAX]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homTauMax changed to %f", homTauMax);
  }

  if(omc_flag[FLAG_HOMOTOPY_TAU_MIN]) {
    homTauMin = atof(omc_flagValue[FLAG_HOMOTOPY_TAU_MIN]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homTauMin changed to %f", homTauMin);
  }

  if(omc_flag[FLAG_HOMOTOPY_TAU_START]) {
    homTauStart = atof(omc_flagValue[FLAG_HOMOTOPY_TAU_START]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "homotopy parameter homTauStart changed to %f", homTauStart);
  }

  if(omc_flag[FLAG_LSS_MAX_DENSITY]) {
    linearSparseSolverMaxDensity = getFlagReal(FLAG_LSS_MAX_DENSITY, linearSparseSolverMaxDensity);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Maximum density for using linear sparse solver changed to %f", linearSparseSolverMaxDensity);
  }
  if(omc_flag[FLAG_LSS_MIN_SIZE]) {
    linearSparseSolverMinSize = getFlagInt(FLAG_LSS_MIN_SIZE, linearSparseSolverMinSize);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Minimum system size for using linear sparse solver changed to %d", linearSparseSolverMinSize);
  }
  if(omc_flag[FLAG_NLSS_MAX_DENSITY]) {
    nonlinearSparseSolverMaxDensity = getFlagReal(FLAG_NLSS_MAX_DENSITY, nonlinearSparseSolverMaxDensity);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Maximum density for using non-linear sparse solver changed to %f", nonlinearSparseSolverMaxDensity);
  }
  if(omc_flag[FLAG_NLSS_MIN_SIZE]) {
    nonlinearSparseSolverMinSize = getFlagInt(FLAG_NLSS_MIN_SIZE, nonlinearSparseSolverMinSize);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Minimum system size for using non-linear sparse solver changed to %d", nonlinearSparseSolverMinSize);
  }
  OMC_ERROR_CHECK_RETURN(1);
  if(omc_flag[FLAG_NEWTON_XTOL]) {
    newtonXTol = atof(omc_flagValue[FLAG_NEWTON_XTOL]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Tolerance for updating solution vector in Newton solver changed to %g", newtonXTol);
  }

  if(omc_flag[FLAG_NEWTON_FTOL]) {
    newtonFTol = atof(omc_flagValue[FLAG_NEWTON_FTOL]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Tolerance for accepting accuracy in Newton solver changed to %g", newtonFTol);
  }

  if(omc_flag[FLAG_NEWTON_MAX_STEPS]) {
    newtonMaxSteps = atoi(omc_flagValue[FLAG_NEWTON_MAX_STEPS]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Maximum number of Newton steps for GBODE changed to %d", newtonMaxSteps);
  }

  if(omc_flag[FLAG_NEWTON_MAX_STEP_FACTOR]) {
    maxStepFactor = atof(omc_flagValue[FLAG_NEWTON_MAX_STEP_FACTOR]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Maximum step size factor for a Newton step changed to %g", newtonFTol);
  }

  if(omc_flag[FLAG_NEWTON_JAC_UPDATES]) {
    int i = 0, j = 0;
    const char* p = omc_flagValue[FLAG_NEWTON_JAC_UPDATES];
    char* endptr;
    do {
      errno = 0;
      i = strtol(p, &endptr, 10);
      if (errno == ERANGE) {
        raiseStreamPrint(threadData,
          "newtonJacUpdates: takes non-negative integers (got '%s')", omc_flagValue[FLAG_NEWTON_JAC_UPDATES]);
        return -1;
      }
      assertStreamReturn(threadData, i >= 0, -1, "jac update must be non-negative, got %d", i);
      maxJacUpdate[j++] = i;
      p = endptr;
    } while(*(p++) == ',' && i < 4);
  }

  if(omc_flag[FLAG_STEADY_STATE_TOL]) {
    steadyStateTol = atof(omc_flagValue[FLAG_STEADY_STATE_TOL]);
    infoStreamPrint(OMC_LOG_STDOUT, 0, "Tolerance for steady state detection changed to %g", steadyStateTol);
  }

  if(omc_flag[FLAG_DAE_MODE]) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "The daeMode flag is *deprecated*, because it is not needed any more.\n"
      "If a model is compiled in \"DAEmode\" with compiler flag --daeMode, then it simulates automatically in DAE mode.");
  }

  /* set log activation from equationIndex and lv_system */
  setLVSystems(data, threadData);
  OMC_ERROR_CHECK_RETURN(1);

  /* Resizable systems and Jacobians are sized by structural parameters, which
   * initializeModel only assigns later. */
  setAllParamsToStart(data->simulationInfo, data->modelData);

  /* initialize static data of mixed/linear/non-linear system solvers */
  initializeMixedSystems(data, threadData);
  initializeLinearSystems(data, threadData);
  initializeNonlinearSystems(data, threadData);
  OMC_ERROR_CHECK_RETURN(1);

  sim_noemit = omc_flag[FLAG_NOEMIT];

#ifndef NO_INTERACTIVE_DEPENDENCY
  if(omc_flag[FLAG_PORT]) {
    if(0 != strcmp("ia", data->simulationInfo->outputFormat)) {
      communicateStatus("Starting", 0.0, data->simulationInfo->startTime, 0);
    }
  }
#endif
  // ppriv - NO_INTERACTIVE_DEPENDENCY - for simpler debugging in Visual Studio

  return 0;
}

static DATA *SimulationRuntime_printStatus_data = NULL;
void SimulationRuntime_printStatus(int sig)
{
  DATA *data = SimulationRuntime_printStatus_data;
  printf("<status>\n");
  printf("<model>%s</model>\n", data->modelData->modelFilePrefix);
  printf("<phase>UNKNOWN</phase>\n");
  printf("<currentStepSize>%g</currentStepSize>\n", data->simulationInfo->stepSize);
  printf("<oldTime>%.12g</oldTime>\n", data->localData[1]->timeValue);
  printf("<oldTime2>%.12g</oldTime2>\n", data->localData[2]->timeValue);
  printf("<diffOldTime>%g</diffOldTime>\n", data->localData[1]->timeValue-data->localData[2]->timeValue);
  printf("<currentTime>%g</currentTime>\n", data->localData[0]->timeValue);
  printf("<diffCurrentTime>%g</diffCurrentTime>\n", data->localData[0]->timeValue-data->localData[1]->timeValue);
  printf("</status>\n");
}

void communicateMsg(char id, unsigned int size, const char *data)
{
#ifndef NO_INTERACTIVE_DEPENDENCY
  if(communicationSocket != INVALID_SOCKET)
  {
    size_t msgSize = sizeof(char) + sizeof(unsigned int) + size;
    char* msg = (char*) mmc_check_out_of_memory(malloc(msgSize));
    memcpy(msg+0, &id, sizeof(char));
    memcpy(msg+sizeof(char), &size, sizeof(unsigned int));
    memcpy(msg+sizeof(char)+sizeof(unsigned int), data, size);
    sendToCommunicationPort(msg, msgSize);
    free(msg);
  }
#endif
}

/**
 * @brief Parses the commandline (program options) and sets some
 * values. See initRuntimeAndSimulation for more info.
 * This allows generated simulation code to check-on/read options and flags before
 * it calls the main _main_SimulationRuntime function to do the simulation.
 *
 * @param argc
 * @param argv  This gets overwritten on Windows!!
 * @param data
 * @param threadData
 * @return int    Returns 0 on success. Returns 1 otherwise.
 *
 * Note: The function will overwrite argv to its wide character representation. Not sure
 * if this is a good idea. However, I am leaving it as it was for now.
 */
int _main_initRuntimeAndSimulation(int argc, char**argv, DATA *data, threadData_t *threadData) {

  // FIXME this looks like it's just a wrapper!

  if (initRuntimeAndSimulation(argc, argv, data, threadData)) //initRuntimeAndSimulation returns 1 if an error occurs
    return 1;

  return 0;
}

static void freeSimulation(DATA *data, threadData_t *threadData)
{
  freeMixedSystems(data, threadData);        /* free mixed system data */
  freeLinearSystems(data, threadData);       /* free linear system data */
  freeNonlinearSystems(data, threadData);    /* free nonlinear system data */

  data->callback->callExternalObjectDestructors(data, threadData);
  deInitializeDataStruc(data);
  fflush(NULL);

  closeCommunicationPort();
}

/**
 * @brief Start a simulation, which advanceSimulationRun continues.
 *
 * @param run         The simulation.
 * @param argc        Number of program options.
 * @param argv        Program options, see _main_initRuntimeAndSimulation.
 * @param data
 * @param threadData
 * @return int        0 on success, otherwise the simulation is over.
 */
int startSimulationRun(SIMULATION_RUN *run, int argc, char**argv, DATA *data, threadData_t *threadData)
{
  /* sighandler_t oldhandler = different type on all platforms... */
#ifdef SIGUSR1
  SimulationRuntime_printStatus_data = data; /* Global, but at least we get something back; doesn't matter which simulation run */
  signal(SIGUSR1, SimulationRuntime_printStatus);
#endif

  if (startNonInteractiveSimulation(run, argc, argv, data, threadData)) {
    freeSimulation(data, threadData);
    return -1;
  }
  return 0;
}

/**
 * @brief Continue a simulation for a limited time.
 *
 * @param run         The simulation.
 * @param data
 * @param threadData
 * @param budget      Seconds after which it returns between two steps, INFINITY to run to the end.
 * @return            TRUE until the simulation is over, then run->retVal is its result.
 */
modelica_boolean advanceSimulationRun(SIMULATION_RUN *run, DATA *data, threadData_t *threadData, double budget)
{
  if (run->integrating) {
    OMC_TRY_INTERNAL(mmc_jumper)
    solver_main_advance(data, threadData, run, budget);
    OMC_CATCH_INTERNAL(mmc_jumper)

    if (run->integrating) {
      return TRUE;
    }
  }

  deinitializeResultData(data, threadData);
  finishNonInteractiveSimulation(run, data, threadData);
  freeSimulation(data, threadData);
  return FALSE;
}

/* \brief main function for simulator
 *
 * The arguments for the main function are:
 * -v verbose = debug
 * -vf = flags set verbosity flags
 * -f init_file.txt use input data from init file.
 * -r res.plt write result to file.
 */

int _main_SimulationRuntime(int argc, char**argv, DATA *data, threadData_t *threadData)
{
  SIMULATION_RUN run;

  if (startSimulationRun(&run, argc, argv, data, threadData)) {
    return -1;
  }
  while (advanceSimulationRun(&run, data, threadData, INFINITY)) {}
  return run.retVal;
}

#ifndef OMC_HAVE_MOO

int _main_OptimizationRuntime(int argc, char**argv, DATA *data, threadData_t *threadData) {
  errorStreamPrint(OMC_LOG_STDOUT, 0, "MOO has not been built and can not be called: Set -DOM_OMC_ENABLE_MOO=ON to build MOO.");
  return -1;
}

#endif // OMC_HAVE_MOO

#if !defined(OMC_MINIMAL_RUNTIME)
const char* prettyPrintNanoSec(int64_t ns, int *v)
{
  if (ns > 100000000000L || ns < -100000000000L) {
    *v = ns / 1000000000L;
    return "s";
  } if (ns > 100000000L || ns < -100000000L) {
    *v = ns / 1000000L;
    return "ms";
  } else if (ns > 100000L || ns < -100000L) {
    *v = ns / 1000L;
    return "µs";
  } else {
    *v = ns;
    return "ns";
  }
}
#endif

#ifndef NO_INTERACTIVE_DEPENDENCY
static char *xmlTcpText = NULL;
static size_t xmlTcpLength = 0;
static size_t xmlTcpCapacity = 0;
static int numOpenTags=0;

static void appendXMLTCP(const char *text)
{
  size_t length = strlen(text);
  if (xmlTcpLength + length > xmlTcpCapacity) {
    xmlTcpCapacity = 2*(xmlTcpLength + length);
    xmlTcpText = (char*) mmc_check_out_of_memory(realloc(xmlTcpText, xmlTcpCapacity));
  }
  memcpy(xmlTcpText + xmlTcpLength, text, length);
  xmlTcpLength += length;
}

static void appendEscapedXMLTCP(const char *msg)
{
  while (*msg) {
    if (*msg == '&') {
      appendXMLTCP("&amp;");
    } else if (*msg == '<') {
      appendXMLTCP("&lt;");
    } else if (*msg == '>') {
      appendXMLTCP("&gt;");
    } else if (*msg == '"') {
      appendXMLTCP("&quot;");
    } else if (*msg == '\n') {
      appendXMLTCP("&#10;"); /* a reader of XML changes a line break in an attribute to a space */
    } else {
      const char text[2] = {*msg, '\0'};
      appendXMLTCP(text);
    }
    msg++;
  }
}

static void sendXMLTCPIfClosed(void)
{
  if (numOpenTags==0) {
    sendToCommunicationPort(xmlTcpText, xmlTcpLength);
    xmlTcpLength = 0;
  }
}

static void messageXMLTCP(int type, int stream, FILE_INFO info, int indentNext, char *msg, int subline, const int *indexes)
{
  numOpenTags++;
  appendXMLTCP("<message stream=\"");
  appendXMLTCP(OMC_LOG_STREAM_NAME[stream]);
  appendXMLTCP("\" type=\"");
  appendXMLTCP(OMC_LOG_TYPE_DESC[type]);
  appendXMLTCP("\" text=\"");
  appendEscapedXMLTCP(msg);
  if (indexes) {
    int i;
    appendXMLTCP("\">\n");
    for (i=1; i<=*indexes; i++) {
      char used[64];
      snprintf(used, sizeof(used), "<used index=\"%d\" />\n", indexes[i]);
      appendXMLTCP(used);
    }
    if (!indentNext) {
      numOpenTags--;
      appendXMLTCP("</message>\n");
    }
  } else {
    if (indentNext) {
      appendXMLTCP("\">\n");
    } else {
      numOpenTags--;
      appendXMLTCP("\" />\n");
    }
  }
  sendXMLTCPIfClosed();
}

static void messageCloseXMLTCP(int stream)
{
  if (OMC_ACTIVE_STREAM(stream)) {
    numOpenTags--;
    appendXMLTCP("</message>\n");
    sendXMLTCPIfClosed();
  }
}

static void messageCloseXMLTCPWarning(int stream)
{
  if (OMC_ACTIVE_WARNING_STREAM(stream)) {
    numOpenTags--;
    appendXMLTCP("</message>\n");
    sendXMLTCPIfClosed();
  }
}
#endif

static void printEscapedXML(const char *msg)
{
  while (*msg) {
    if (*msg == '&') fputs("&amp;", stdout);
    else if (*msg == '<') fputs("&lt;", stdout);
    else if (*msg == '>') fputs("&gt;", stdout);
    else if (*msg == '"') fputs("&quot;", stdout);
    else if (*msg == '\n') fputs("&#10;", stdout);
    else fputc(*msg, stdout);
    msg++;
  }
}

static void messageXML(int type, int stream, FILE_INFO info, int indentNext, char *msg, int subline, const int *indexes)
{
  printf("<message stream=\"%s\" type=\"%s\" text=\"", OMC_LOG_STREAM_NAME[stream], OMC_LOG_TYPE_DESC[type]);
  printEscapedXML(msg);
  if (indexes) {
    int i;
    printf("\">\n");
    for (i=1; i<=*indexes; i++) {
      printf("<used index=\"%d\" />\n", indexes[i]);
    }
    if (!indentNext) {
      fputs("</message>\n",stdout);
    }
  } else {
    fputs(indentNext ? "\">\n" : "\" />\n", stdout);
  }
  fflush(stdout);
}

static void messageCloseXML(int stream)
{
  if (OMC_ACTIVE_STREAM(stream)) {
    fputs("</message>\n", stdout);
    fflush(stdout);
  }
}

static void messageCloseXMLWarning(int stream)
{
  if (OMC_ACTIVE_WARNING_STREAM(stream)) {
    fputs("</message>\n", stdout);
    fflush(stdout);
  }
}

void setStreamPrintXML(int isXML)
{
  if (isXML==1) {
    messageFunction = messageXML;
    messageClose = messageCloseXML;
    messageCloseWarning = messageCloseXMLWarning;
#ifndef NO_INTERACTIVE_DEPENDENCY
  } else if (isXML==2) {
    messageFunction = messageXMLTCP;
    messageClose = messageCloseXMLTCP;
    messageCloseWarning = messageCloseXMLTCPWarning;
    isXMLTCP = 1;
#endif
  } else {
    /* Already set... */
  }
}

/**
 * @brief Send status via XMLTCP or TCP.
 *
 * @param phase               Simulation phase.
 * @param completionPercent   Percentage of simulation progress: 0.0 to 1.0
 * @param currentTime         Current simulation time.
 * @param currentStepSize     Current solver step size.
 */
void communicateStatus(const char *phase, double completionPercent, double currentTime, double currentStepSize)
{
#ifndef NO_INTERACTIVE_DEPENDENCY
  if (communicationSocket != INVALID_SOCKET) {
    const char *msg;
    int progress = (int)(completionPercent*10000);
    int length;
    if (isXMLTCP) {
      length = GC_asprintf(&msg, "<status phase=\"%s\" currentStepSize=\"%g\" time=\"%g\" progress=\"%d\" />\n", phase, currentStepSize, currentTime, progress);
    } else {
      length = GC_asprintf(&msg, "%d %s\n", progress, phase);
    }
    if (length >= 0) {
      sendToCommunicationPort(msg, length);
      omc_rc_release((void*) msg);
    }
  }
#endif
}
