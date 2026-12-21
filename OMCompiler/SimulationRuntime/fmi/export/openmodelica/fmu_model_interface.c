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
 * The model interface that FMI 2.0 and FMI 3.0 FMUs share, compiled once:
 * fmu2_model_interface.c and fmu3_model_interface.c are the C APIs of the two
 * versions on top of it. The model is omc_fmu_model (fmu_model.h).
 */

#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "fmu_model_interface.h"
#include "../simulation/arrayIndex.h"
#include "../simulation/solver/initialization/initialization.h"
#include "../simulation/solver/stateset.h"
#include "../simulation/solver/model_help.h"
#ifdef OMC_FMI_CO_SIMULATION
#include "../simulation/solver/cvode_solver.h"
#endif
#ifdef OMC_FMI_DAE_MODE
#include "../simulation/solver/dae_mode.h"
#endif
#ifdef OMC_FMI_HAVE_IDA
#include "../simulation/solver/ida_solver.h"
#endif
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
#include "../simulation/solver/nonlinearSystem.h"
#endif
#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
#include "../simulation/solver/linearSystem.h"
#endif
#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
#include "../simulation/solver/mixedSystem.h"
#endif
#include "../simulation/solver/delay.h"
#include "../simulation/solver/spatialDistribution.h"
#include "../simulation/solver/discrete_changes.h"
#include "../simulation/solver/epsilon.h"
#include "../simulation/solver/events.h"
#include "../simulation/simulation_info_json.h"
#include "../simulation/simulation_input.h"
#include "../simulation/solver/synchronous.h"
#include "../simulation/options.h"
#include "../util/simulation_options.h"
#include "../util/omc_error.h"
#include "../util/omc_fmu_init.h"
#include "../util/omc_fmu_paramdeps.h"
#include "../util/omc_mmap.h"
#include "../util/omc_file.h"

#define FMIX(name) omc##name
/* FMI 3.0 spells FMUState with a capital S, and Deserialize. */
#define FMU_STATE_STR(comp) FMIX_VERSIONED(comp, "FMUstate", "FMUState")
#define FMU_STATE_FN(comp, verb, rest) FMIX_VERSIONED(comp, "fmi2" verb "FMUstate" rest, "fmi3" verb "FMUState" rest)
#define FMU_DESERIALIZE_FN(comp, rest) FMIX_VERSIONED(comp, "fmi2DeSerializeFMUstate" rest, "fmi3DeserializeFMUState" rest)

static const char* logCategoriesNames[] = {"logEvents", "logSingularLinearSystems", "logNonlinearSystems", "logDynamicStateSelection",
    "logStatusWarning", "logStatusDiscard", "logStatusError", "logStatusFatal", "logStatusPending", "logAll", "logFmi2Call",
    "LOG_STDOUT", "LOG_ASSERT", "LOG_INIT", "LOG_SOLVER"};

const char* logCategoryName(ModelInstance *comp, int categoryIndex)
{
  if (categoryIndex == LOG_FMIX_CALL && comp->fmiVersion != 2) {
    return "logFmi3Call";
  }
  return logCategoriesNames[categoryIndex];
}

void omc_fmi3_logCallback(fmi3LogMessageCallback logMessage, fmi3InstanceEnvironment instanceEnvironment,
    fmi3Status status, const char* category, const char* message, ...)
{
  char buffer[2048];
  va_list args;
  if (!logMessage) {
    return;
  }
  va_start(args, message);
  vsnprintf(buffer, sizeof(buffer), message, args);
  va_end(args);
  logMessage(instanceEnvironment, status, category, buffer);
}

void omc_fmi3_logMessage(ModelInstance* comp, fmi3Status status, int categoryIndex, const char* message, ...)
{
  char buffer[2048];
  va_list args;
  if (!comp || !comp->logMessage) {
    return;
  }
  va_start(args, message);
  vsnprintf(buffer, sizeof(buffer), message, args);
  va_end(args);
  comp->logMessage(comp->instanceEnvironment, status, logCategoryName(comp, categoryIndex), buffer);
}

static fmiXReal* newReals(int n)
{
  return n > 0 ? (fmiXReal*)calloc(n, sizeof(fmiXReal)) : NULL;
}

/* The number that a sorted value reference map gives vr, or -1. */
int mapValueReference(const OMC_FMU_VR_MAP *map, fmiXValueReference vr)
{
  int lo = 0, hi = map->size;
  while (lo < hi) {
    int mid = lo + (hi - lo) / 2;
    if (map->vrs[mid] < vr) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo < map->size && map->vrs[lo] == vr ? map->values[lo] : -1;
}

/* The value references of a base type are the variables, the parameters and
 * then the aliases. callback->fmi<Type>AliasIndexes gives the value reference
 * an alias stands for, -1 - vr if it is negated. */
static fmiXReal getReal(ModelInstance* comp, fmiXValueReference vr)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesReal, nParams = data->modelData->nParametersReal;
  if (vr < nVars) {
    return data->localData[0]->realVars[vr];
  }
  if (vr < nVars + nParams) {
    return data->simulationInfo->realParameter[vr - nVars];
  }
  if (vr < nVars + nParams + data->modelData->nAliasRealArray) {
    int ix = data->callback->fmiRealAliasIndexes[vr - nVars - nParams];
    return ix >= 0 ? getReal(comp, ix) : -getReal(comp, -(ix + 1));
  }
  return NAN;
}

static fmiXStatus setReal(ModelInstance* comp, fmiXValueReference vr, fmiXReal value)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesReal, nParams = data->modelData->nParametersReal;
  if (vr < nVars) {
    /* The start value, until the end of initialization. */
    if (comp->state == model_state_instantiated || comp->state == model_state_initialization_mode) {
      put_real_element(value, 0, &data->modelData->realVarsData[vr].attribute.start);
    }
    data->localData[0]->realVars[vr] = value;
    return fmiXOK;
  }
  if (vr < nVars + nParams) {
    data->simulationInfo->realParameter[vr - nVars] = value;
    return fmiXOK;
  }
  if (vr < nVars + nParams + data->modelData->nAliasRealArray) {
    int ix = data->callback->fmiRealAliasIndexes[vr - nVars - nParams];
    return ix >= 0 ? setReal(comp, ix, value) : setReal(comp, -(ix + 1), -value);
  }
  return fmiXError;
}

static fmiXInteger getInteger(ModelInstance* comp, fmiXValueReference vr)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesInteger, nParams = data->modelData->nParametersInteger;
  if (vr < nVars) {
    return data->localData[0]->integerVars[vr];
  }
  if (vr < nVars + nParams) {
    return data->simulationInfo->integerParameter[vr - nVars];
  }
  if (vr < nVars + nParams + data->modelData->nAliasIntegerArray) {
    int ix = data->callback->fmiIntegerAliasIndexes[vr - nVars - nParams];
    return ix >= 0 ? getInteger(comp, ix) : -getInteger(comp, -(ix + 1));
  }
  return 0;
}

static fmiXStatus setInteger(ModelInstance* comp, fmiXValueReference vr, fmiXInteger value)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesInteger, nParams = data->modelData->nParametersInteger;
  if (vr < nVars) {
    if (comp->state == model_state_instantiated || comp->state == model_state_initialization_mode) {
      put_integer_element(value, 0, &data->modelData->integerVarsData[vr].attribute.start);
    }
    data->localData[0]->integerVars[vr] = value;
    return fmiXOK;
  }
  if (vr < nVars + nParams) {
    data->simulationInfo->integerParameter[vr - nVars] = value;
    return fmiXOK;
  }
  if (vr < nVars + nParams + data->modelData->nAliasIntegerArray) {
    int ix = data->callback->fmiIntegerAliasIndexes[vr - nVars - nParams];
    return ix >= 0 ? setInteger(comp, ix, value) : setInteger(comp, -(ix + 1), -value);
  }
  return fmiXError;
}

static fmiXBoolean getBoolean(ModelInstance* comp, fmiXValueReference vr)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesBoolean, nParams = data->modelData->nParametersBoolean;
  if (vr < nVars) {
    return data->localData[0]->booleanVars[vr];
  }
  if (vr < nVars + nParams) {
    return data->simulationInfo->booleanParameter[vr - nVars];
  }
  if (vr < nVars + nParams + data->modelData->nAliasBooleanArray) {
    int ix = data->callback->fmiBooleanAliasIndexes[vr - nVars - nParams];
    return ix >= 0 ? getBoolean(comp, ix) : !getBoolean(comp, -(ix + 1));
  }
  return fmiXFalse;
}

static fmiXStatus setBoolean(ModelInstance* comp, fmiXValueReference vr, fmiXBoolean value)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesBoolean, nParams = data->modelData->nParametersBoolean;
  if (vr < nVars) {
    data->localData[0]->booleanVars[vr] = value;
    return fmiXOK;
  }
  if (vr < nVars + nParams) {
    data->simulationInfo->booleanParameter[vr - nVars] = value;
    return fmiXOK;
  }
  if (vr < nVars + nParams + data->modelData->nAliasBooleanArray) {
    int ix = data->callback->fmiBooleanAliasIndexes[vr - nVars - nParams];
    return ix >= 0 ? setBoolean(comp, ix, value) : setBoolean(comp, -(ix + 1), !value);
  }
  return fmiXError;
}

static fmiXString getString(ModelInstance* comp, fmiXValueReference vr)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesString, nParams = data->modelData->nParametersString;
  if (vr < nVars) {
    return omc_string_data(data->localData[0]->stringVars[vr]);
  }
  if (vr < nVars + nParams) {
    return omc_string_data(data->simulationInfo->stringParameter[vr - nVars]);
  }
  if (vr < nVars + nParams + data->modelData->nAliasStringArray) {
    int ix = data->callback->fmiStringAliasIndexes[vr - nVars - nParams];
    return getString(comp, ix >= 0 ? ix : -(ix + 1));
  }
  return "";
}

static fmiXStatus setString(ModelInstance* comp, fmiXValueReference vr, fmiXString value)
{
  DATA *data = comp->fmuData;
  long nVars = data->modelData->nVariablesString, nParams = data->modelData->nParametersString;
  if (vr < nVars) {
    omc_string_move(&data->localData[0]->stringVars[vr], omc_string_new(value));
    return fmiXOK;
  }
  if (vr < nVars + nParams) {
    omc_string_move(&data->simulationInfo->stringParameter[vr - nVars], omc_string_new(value));
    return fmiXOK;
  }
  if (vr < nVars + nParams + data->modelData->nAliasStringArray) {
    int ix = data->callback->fmiStringAliasIndexes[vr - nVars - nParams];
    return setString(comp, ix >= 0 ? ix : -(ix + 1), value);
  }
  return fmiXError;
}

#ifdef OMC_FMI_CO_SIMULATION
/**
  * @brief Skips to a given character or end of string.
 *
  * @param str            Null terminated string.
  * @param c              Character to move pointer to.
  * @return const char*   Position of character `c` or `\0`.
 */
static inline const char* skipTo(const char *str, char c)
{
  while(*str != c && *str != '\0') {
    str++;
  }
  return str;
}

/**
  * @brief Puts double quotes around a string
 *
  * @param str      Null terminated string.
  * @return char*   Newly allocated string with double quotes around `str`.
  *                 Needs to be freed with `free`
 */
static inline char* quote(const char *str)
{
  size_t len = strlen(str) + 3; // +2 for quotes, +1 for null terminator
  char* tmp = (char*) malloc(len);
  if (tmp == NULL) {
    return NULL;
  }
  snprintf(tmp, len, "\"%s\"", str);
  return tmp;
 }

/**
 * @brief Parse and sets the solver method string
 *
 * @param  solverInfo   Solver info to set solver method in.
 * @param  str          string that starts at solver method string
 * @return const char*  input string skipped to endline
 */
static inline const char* setSolverMethod(SOLVER_INFO *solverInfo, const char *str)
{
  /* Variables */
  int i;
  char* value;
  solverInfo->solverMethod = S_UNKNOWN;
  for(i=1; i<S_MAX; i++)
  {
    value = quote(SOLVER_METHOD_NAME[i]);
    if (value == NULL) {
      continue;
    }
    if (strncmp(str, value, strlen(SOLVER_METHOD_NAME[i]) + 2) == 0)
    {
      solverInfo->solverMethod = i;
      free(value);
      break;
    }
    free(value);
  }
  return skipTo(str, '\n');
}

/**
 * @brief parses flags from resources/modelName_flags.json
 *
 * @param solverInfo
 * @param str           string read from file
 */
void parseFlags(SOLVER_INFO *solverInfo, const char *str)
{
  /* Variables */
  int i, k;
  const int k_max = 1000;
  char* value;

  str = skipTo(str, '\"');
  k = 0;
  while(*str != '\0' && k < k_max)
  {
    k++;
    for(i=1; i<FMU_FLAG_MAX; i++)
    {
      // map the fmu flags to regular flags
      value = quote(FLAG_NAME[FMU_FLAG_MAP[i]]);
      if (value == NULL) {
        /* If allocation failed, skip this entry */
        continue;
      }

      if (strncmp(str, value, strlen(FLAG_NAME[FMU_FLAG_MAP[i]]) + 2) == 0)
      {
        str = skipTo(str, ':');
        str = skipTo(str, '\"');

        switch(i) {
          case FMU_FLAG_SOLVER: str = setSolverMethod(solverInfo, str); break;
          default: str = skipTo(str, '\n'); break;
        }
      }

      free(value);
    }
    str = skipTo(str, '\"');
   }
}

/**
 * @brief Initialize solver data.
 *
 * Reads optional FMU simulation flags from <fmiPrefix>.fmu/resources/<fmiPrefix>_flags.json.
 * Initialize solver euler or CVODE (the default).
 *
 * @param comp          FMU component.
 * @return int          Return 0 on success and -1 when an error occurred.
 */
static int fmuInitializeSolverData(ModelInstance* comp)
{
  /* Variables */
  DATA* data;
  threadData_t* threadData;
  SOLVER_INFO* solverInfo;

  int retValue;

  data = comp->fmuData;
  threadData = comp->threadData;

  /* Allocate memory */
  solverInfo = (SOLVER_INFO*) calloc(1, sizeof(SOLVER_INFO));

  /* Initialize solverInfo */
  solverInfo->currentTime = 0;
  solverInfo->currentStepSize = 0;
  solverInfo->laststep = 0;
  solverInfo->solverMethod = S_CVODE;
  solverInfo->solverRootFinding = 0;
  solverInfo->solverNoEquidistantGrid = FALSE;
  solverInfo->lastdesiredStep = solverInfo->currentTime + solverInfo->currentStepSize;
  solverInfo->eventLst = allocList(eventListAlloc, eventListFree, eventListCopy);
  solverInfo->didEventStep = 0;
  solverInfo->stateEvents = 0;
  solverInfo->sampleEvents = 0;

  /* read fmu flags from flags.json */
  size_t filename_len = strlen(comp->fmuData->modelData->resourcesDir) + strlen(comp->fmuData->modelData->modelFilePrefix) + 13;
  char* flags_filename = calloc(filename_len, sizeof(char));
  snprintf(flags_filename, filename_len, "%s/%s_flags.json",
           comp->fmuData->modelData->resourcesDir,
           comp->fmuData->modelData->modelFilePrefix);
  FILTERED_LOG(comp, fmiXOK, LOG_STREAM_SOLVER, FMIX_STR(comp, "Instantiate: Trying to find simulation settings %s."), flags_filename)

  if( omc_file_exists( flags_filename) )
  {
    FILTERED_LOG(comp, fmiXOK, LOG_STREAM_SOLVER, FMIX_STR(comp, "Instantiate: Found simulation settings %s."), flags_filename)
    omc_mmap_read mmap_reader = {0};
    mmap_reader = omc_mmap_open_read(flags_filename);
    parseFlags(solverInfo, mmap_reader.data);
    omc_mmap_close_read(mmap_reader);
  }
  else
  {
    FILTERED_LOG(comp, fmiXOK, LOG_STREAM_SOLVER, FMIX_STR(comp, "Instantiate: Using default simulation settings."))
  }

#ifdef OMC_FMI_HAVE_IDA
  /* IDA is the only method that integrates the residual form of a --daeMode model. */
  if (compiledInDAEMode)
  {
    solverInfo->solverMethod = S_IDA;
  }
  else
#endif
  /* If no states are present, we can use Euler's method since it is doing nothing. */
  if (data->modelData->nStates < 1)
  {
    FILTERED_LOG(comp, fmiXOK, LOG_STREAM_SOLVER, FMIX_STR(comp, "Instantiate: No states present, continuing without ODE solver."))
    solverInfo->solverMethod = S_EULER;
  }

  switch (solverInfo->solverMethod)
  {
    case S_EULER:
      /* Needs no initialization */
      retValue = 0;
      break;
    case S_CVODE:
    {
      CVODE_SOLVER* cvodeData = NULL;
      FILTERED_LOG(comp, fmiXOK, LOG_STREAM_SOLVER, "Initializing CVODE ODE Solver")
      cvodeData = (CVODE_SOLVER*) calloc(1, sizeof(CVODE_SOLVER));
      if (!cvodeData) {
        FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "Instantiate: Out of memory."))
        freeList(solverInfo->eventLst);
        free(solverInfo);
        return -1;
      } else {
        cvodeData->freeSolverMemory = free;
        retValue = cvode_solver_initial(data, threadData, solverInfo, cvodeData);
      }
      solverInfo->solverData = cvodeData;
    }
      break;
    case S_IDA:
#ifdef OMC_FMI_HAVE_IDA
    {
      IDA_SOLVER* idaData = (IDA_SOLVER*) calloc(1, sizeof(IDA_SOLVER));
      if (!idaData) {
        FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "Instantiate: Out of memory."))
        freeList(solverInfo->eventLst);
        free(solverInfo);
        free(flags_filename);
        return -1;
      }
      FILTERED_LOG(comp, fmiXOK, LOG_STREAM_SOLVER, "Initializing IDA DAE Solver")
      retValue = ida_solver_initial(data, threadData, solverInfo, idaData);
      solverInfo->solverData = idaData;
    }
#else
      solverInfo->solverData = NULL;
      FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "Instantiate: FMU not compiled with SUNDIALS IDA but solver IDA selected."))
      retValue = -1;
#endif /* OMC_FMI_HAVE_IDA */
      break;
    default:
      FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "Instantiate: Unknown solver method."))
      retValue = -1;
  }

  free(flags_filename);

  comp->solverInfo = solverInfo;

  return retValue;
}

/**
 * @brief Deinitialize solver data.
 *
 * Use for solver data allocated with fmuInitializeSolverData.
 * Frees everything inside comp->solverInfo.
 *
 * @param comp          FMU component.
 * @return int          Return 0 on success and -1 else.
 */
static int fmuDeInitializeSolverData(ModelInstance* comp)
{
  /* Variables */
  DATA* data;
  threadData_t* threadData;
  SOLVER_INFO* solverInfo;
  int retValue;

  data = comp->fmuData;
  threadData = comp->threadData;
  solverInfo = comp->solverInfo;

  /* Log function call */
  FILTERED_LOG(comp, fmiXOK, LOG_STREAM_SOLVER, FMIX_STR(comp, "FreeInstance: Freeing solver data."))

  switch (solverInfo->solverMethod)
  {
    case S_EULER:
      /* Needs no freeing */
      retValue = 0;
      break;
    case S_CVODE:
      retValue = cvode_solver_deinitial(solverInfo->solverData);
      break;
    case S_IDA:
#ifdef OMC_FMI_HAVE_IDA
      ida_solver_deinitial(solverInfo->solverData);
      free(solverInfo->solverData);
      retValue = 0;
#else
      retValue = -1;
#endif /* OMC_FMI_HAVE_IDA */
      break;
    default:
      FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "FreeInstance: Unknown solver method."))
      retValue = -1;
  }

  freeList(comp->solverInfo->eventLst);
  free(comp->solverInfo);
  comp->solverInfo = NULL;

  return retValue;
}

/* As updateSolverNominals: the solver gets the nominals and the tolerance. */
static void fmuSetSolverNominals(ModelInstance* comp)
{
  if (comp->solverInfo && comp->solverInfo->solverMethod == S_CVODE) {
    cvode_solver_setNominals(comp->fmuData, comp->threadData, comp->solverInfo->solverData);
  }
#ifdef OMC_FMI_HAVE_IDA
  if (comp->solverInfo && comp->solverInfo->solverMethod == S_IDA) {
    ida_solver_setNominals(comp->fmuData, comp->threadData, comp->solverInfo->solverData);
  }
#endif
}
#endif /* OMC_FMI_CO_SIMULATION */

/* An FMI 3.0 Model Exchange FMU of a --daeMode model serves fmi-ls-dae. */
#ifdef OMC_FMI_LS_DAE
/* fmi-ls-dae: an FMI 3.0 Model Exchange instance of a --daeMode model. */
static int lsDAE(ModelInstance *comp)
{
  return compiledInDAEMode && comp->fmiVersion == 3 && comp->type == OMC_ME;
}

/* ODE mode: der(x) and the algebraic variables from the residual. */
static void solveDAEModeUnknowns(ModelInstance *comp)
{
  if (comp->daeMode || comp->daeSolved) {
    return;
  }
  if (solveDAEModeExplicit(comp->fmuData, comp->threadData, comp->daeNLS)) {
    throwStreamPrint(comp->threadData, "The derivatives of the DAE-mode model could not be solved for (the Newton iteration over the residual did not converge).");
  }
  comp->daeSolved = 1;
}
#define DAE_MODE_CHANGED(comp) ((comp)->daeSolved = 0)
#else
#define DAE_MODE_CHANGED(comp)
#endif

/* A --daeMode model has its continuous equations in the DAE residual function,
 * not in functionODE. In Co-Simulation IDA owns the states, their derivatives
 * and the algebraic DAE variables. In Model Exchange the importer owns them in
 * DAE mode; in ODE mode the residual is solved for them. */
static void evalDAEModeContinuous(ModelInstance* comp)
{
#ifdef OMC_FMI_DAE_MODE
  if (!compiledInDAEMode) {
    return;
  }
#ifdef OMC_FMI_LS_DAE
  if (lsDAE(comp)) {
    solveDAEModeUnknowns(comp);
    comp->fmuData->simulationInfo->daeModeData->evaluateDAEResiduals(comp->fmuData, comp->threadData, EVAL_DYNAMIC | EVAL_ALGEBRAIC);
    return;
  }
#endif
  comp->fmuData->simulationInfo->daeModeData->evaluateDAEResiduals(comp->fmuData, comp->threadData, EVAL_ALGEBRAIC | EVAL_ZEROCROSS);
#endif
}

#ifdef OMC_FMI_LS_DAE
/* The event iteration of a Model Exchange FMU evaluates the discrete part of
 * the residual function, after the unknowns are solved for again in ODE mode,
 * as ida_event_update does. */
static int fmuDAEModeEventUpdate(DATA *data, threadData_t *threadData)
{
  ModelInstance *comp = (ModelInstance*) data->simulationInfo->daeModeData->solverData;
  DAE_MODE_CHANGED(comp);
  solveDAEModeUnknowns(comp);
  return evaluateDAEResiduals_wrapperEventUpdate(data, threadData);
}
#endif

/* The simulation's updateContinuousSystem, for simulationUpdate and findRoot;
 * the importer sets the inputs. */
static void fmuUpdateContinuousSystem(DATA *data, threadData_t *threadData)
{
  ModelInstance *comp = (ModelInstance*) threadData->fmiComponent;
  data->callback->functionODE(data, threadData);
  evalDAEModeContinuous(comp);
  if (OMC_ERROR_RAISED()) return;
  data->callback->functionAlgebraics(data, threadData);
  if (OMC_ERROR_RAISED()) return;
  data->callback->output_function(data, threadData);
  data->callback->setc_function(data, threadData);
  data->callback->setb_function(data, threadData);
  data->callback->function_storeDelayed(data, threadData);
  storePreValues(data);
}

/* The instance gets its own callbacks: IDA sets functionDAE in Co-Simulation. */
static void setupCallbacks(ModelInstance *comp)
{
  if (!comp->callbacks) {
    comp->callbacks = malloc(sizeof(*comp->callbacks));
  }
  memcpy(comp->callbacks, comp->fmuData->callback, sizeof(*comp->callbacks));
  comp->callbacks->updateContinuousSystem = fmuUpdateContinuousSystem;
#ifdef OMC_FMI_LS_DAE
  if (lsDAE(comp)) {
    comp->callbacks->functionDAE = fmuDAEModeEventUpdate;
    comp->callbacks->function_ZeroCrossingsEquations = evaluateDAEResiduals_wrapperZeroCrossingsEquations;
  }
#endif
  comp->fmuData->callback = comp->callbacks;
}

// ---------------------------------------------------------------------------
// Private helpers used below to validate function arguments
// ---------------------------------------------------------------------------
static fmiXBoolean isModelExchange(ModelInstance *comp)
{
  return (OMC_ME == comp->type);
}

static fmiXBoolean isCoSimulation(ModelInstance *comp)
{
  return (OMC_CS == comp->type);
}

const char* stateToString(ModelInstance *comp)
{
  if (comp->state == model_state_configuration_mode)
    return "model_state_configuration_mode";
  if (comp->state == model_state_cs_event_mode)
    return "model_state_cs_event_mode";

  if (isModelExchange(comp))
  {
    switch (comp->state)
    {
      case model_state_start_end:               return "model_state_start_end";
      case model_state_instantiated:            return "model_state_instantiated";
      case model_state_initialization_mode:     return "model_state_initialization_mode";
      case model_state_cs_step_complete:        return "model_state_cs_step_complete (invalid!)";
      case model_state_cs_step_in_progress:     return "model_state_cs_step_in_progress (invalid!)";
      case model_state_cs_step_failed:          return "model_state_cs_step_failed (invalid!)";
      case model_state_cs_step_canceled:        return "model_state_cs_step_canceled (invalid!)";
      case model_state_me_event_mode:           return "model_state_me_event_mode";
      case model_state_me_continuous_time_mode: return "model_state_me_continuous_time_mode";
      case model_state_terminated:              return "model_state_terminated";
      case model_state_error:                   return "model_state_error";
      case model_state_fatal:                   return "model_state_fatal";
    }
  }

  if (isCoSimulation(comp))
  {
    switch (comp->state)
    {
      case model_state_start_end:               return "model_state_start_end";
      case model_state_instantiated:            return "model_state_instantiated";
      case model_state_initialization_mode:     return "model_state_initialization_mode";
      case model_state_cs_step_complete:        return "model_state_cs_step_complete";
      case model_state_cs_step_in_progress:     return "model_state_cs_step_in_progress";
      case model_state_cs_step_failed:          return "model_state_cs_step_failed";
      case model_state_cs_step_canceled:        return "model_state_cs_step_canceled";
      case model_state_me_event_mode:           return "model_state_me_event_mode (invalid!)";
      case model_state_me_continuous_time_mode: return "model_state_me_continuous_time_mode (invalid!)";
      case model_state_terminated:              return "model_state_terminated";
      case model_state_error:                   return "model_state_error";
      case model_state_fatal:                   return "model_state_fatal";
    }
  }

  return "Unknown";
}

static fmiXBoolean invalidNumber(ModelInstance *comp, const char *func, const char *arg, int n, int nExpected)
{
  if (n != nExpected)
  {
    comp->state = model_state_error;
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: Invalid argument %s = %d. Expected %d.", func, arg, n, nExpected)
    return fmiXTrue;
  }
  return fmiXFalse;
}

fmiXBoolean invalidState(ModelInstance *comp, const char *func, int meStates, int csStates)
{
  if (!comp)
    return fmiXTrue;

  if (isModelExchange(comp))
  {
    if (!(comp->state & meStates))
    {
      FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: Illegal model exchange call sequence. %s is not allowed in %s state.", func, func, stateToString(comp))
      comp->state = model_state_error;
      return fmiXTrue;
    }
  }

  if (isCoSimulation(comp))
  {
    if (!(comp->state & csStates))
    {
      FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: Illegal co-simulation call sequence. %s is not allowed in %s state.", func, func, stateToString(comp))
      comp->state = model_state_error;
      return fmiXTrue;
    }
  }

  return fmiXFalse;
}

fmiXBoolean nullPointer(ModelInstance* comp, const char *func, const char *arg, const void *p)
{
  if (!p)
  {
    comp->state = model_state_error;
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: Invalid argument %s = NULL.", func, arg)
    return fmiXTrue;
  }
  return fmiXFalse;
}

fmiXBoolean vrOutOfRange(ModelInstance *comp, const char *func, fmiXValueReference vr, int end)
{
  if (vr >= end) {
    comp->state = model_state_error;
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: Illegal value reference %u.", func, vr)
    return fmiXTrue;
  }
  return fmiXFalse;
}

fmiXStatus unsupportedFunction(ModelInstance *comp, const char *func)
{
  FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: Function not implemented.", func)
  return fmiXError;
}

/**
 * @brief Helper for macro FILTERED_LOG
 *
 * @param comp            Pointer to FMU component.
 * @param categoryIndex   Logging category index.
 * @return fmiXBoolean    Return `fmiXTrue` if logging category is enabled,
 *                        otherwise return `fmiXFalse`.
 */
fmiXBoolean isCategoryLogged(ModelInstance *comp, int categoryIndex)
{
  if (categoryIndex < NUMBER_OF_CATEGORIES && comp->logCategories[categoryIndex]) {
    return fmiXTrue;
  }
  return fmiXFalse;
}

static void setLogCategories(ModelInstance *comp, fmiXBoolean loggingOn)
{
  int i;
  for (i = 0; i < NUMBER_OF_CATEGORIES; i++) {
    comp->logCategories[i] = loggingOn;
  }
}

/* A message for the logger: '#' escaped, since it marks a value reference
 * (FMI 2.0 2.1.5, FMI 3.0 2.3.1), and without a trailing line break. */
static void logRuntimeMessage(ModelInstance *c, fmiXStatus status, int categoryIndex, FILE_INFO info, const char *msg)
{
  size_t len = strlen(msg), hashes = 0, i, j;
  char *escaped = NULL;
  if (len > 0 && msg[len - 1] == '\n') {
    len--;
  }
  for (i = 0; i < len; i++) {
    hashes += msg[i] == '#';
  }
  if (hashes > 0 || msg[len] != '\0') {
    escaped = (char*) malloc(len + hashes + 1);
    if (!escaped) {
      return;
    }
    for (i = j = 0; i < len; i++) {
      if (msg[i] == '#') {
        escaped[j++] = '#';
      }
      escaped[j++] = msg[i];
    }
    escaped[j] = '\0';
    msg = escaped;
  }
  if (info.lineStart) {
    FILTERED_LOG(c, status, categoryIndex, "%s:%d: %s", info.filename, info.lineStart, msg)
  } else {
    FILTERED_LOG(c, status, categoryIndex, "%s", msg)
  }
  free(escaped);
}

static void omc_assert_fmi_common(threadData_t *threadData, fmiXStatus status, int categoryIndex, FILE_INFO info, const char *msg, va_list args)
{
  ModelInstance* c = threadData ? (ModelInstance*) threadData->fmiComponent : NULL;
  char str[2048];
  if (c && !isCategoryLogged(c, categoryIndex)) {
    return;
  }
  vsnprintf(str, sizeof(str), msg, args);
  if (c) {
    logRuntimeMessage(c, status, categoryIndex, info, str);
  } else {
    printInfo(stderr, info);
    fputs("Modelica Assert: ", stderr);
    fputs(str, stderr);
    fputs("!\n", stderr);
  }
}

/* Returns whether the error goes back to a solver. In a nonlinear solve or the
 * integrator's right-hand side the solver may still recover, as with
 * omc_assert_function. Like -lv LOG_NLS in the simulation executable, the
 * message is only debug output then. */
static int va_omc_assert_fmi_report(threadData_t *threadData, FILE_INFO info, const char *msg, va_list args)
{
  int toSolver = threadData && (threadData->currentErrorStage == ERROR_NONLINEARSOLVER ||
                                threadData->currentErrorStage == ERROR_INTEGRATOR);
  if (toSolver) {
    omc_assert_fmi_common(threadData, fmiXOK,
        threadData->currentErrorStage == ERROR_NONLINEARSOLVER ? LOG_NONLINEARSYSTEMS : LOG_STREAM_SOLVER,
        info, msg, args);
  } else {
    omc_assert_fmi_common(threadData, fmiXError, LOG_STATUSERROR, info, msg, args);
  }
  return toSolver;
}

static void omc_assert_fmi(threadData_t *threadData, FILE_INFO info, const char *msg, ...)
{
  va_list args;
  int toSolver;
  va_start(args, msg);
  toSolver = va_omc_assert_fmi_report(threadData, info, msg, args);
  va_end(args);
  if (toSolver) {
    OMC_ERROR_RAISE();
  } else if (threadData) {
    OMC_THROW_INTERNAL();
  } else {
    OMC_THROW();
  }
}

/* The control flow of omc_assert_simulation_withEquationIndexes. */
static void omc_assert_fmi_withEquationIndexes(threadData_t *threadData, FILE_INFO info, const int *indexes, const char *msg, ...)
{
  va_list args;
  va_start(args, msg);
  va_omc_assert_fmi_report(threadData, info, msg, args);
  va_end(args);
  OMC_ERROR_RAISE();
}

static void omc_assert_fmi_warning(FILE_INFO info, const char *msg, ...)
{
  va_list args;
  va_start(args, msg);
  omc_assert_fmi_common((threadData_t*)pthread_getspecific(mmc_thread_data_key), fmiXWarning, LOG_STATUSWARNING, info, msg, args);
  va_end(args);
}

static void omc_assert_fmi_warning_withEquationIndexes(FILE_INFO info, const int *indexes, const char *msg, ...)
{
  va_list args;
  va_start(args, msg);
  omc_assert_fmi_common((threadData_t*)pthread_getspecific(mmc_thread_data_key), fmiXWarning, LOG_STATUSWARNING, info, msg, args);
  va_end(args);
}

static void (*messageFunctionNext)(int type, int stream, FILE_INFO info, int indentNext, char *msg, int subline, const int *indexes);

/* The runtime streams that have a log category: the FMI category of their
 * messages (FMI 3.0, 2.4.5), or an FMU specific one of the same name. A mixed
 * system has discrete unknowns, which make it nonlinear. */
static const struct { int stream; int category; } fmuStreamCategories[] = {
  {OMC_LOG_EVENTS, LOG_EVENTS},
  {OMC_LOG_LS, LOG_SINGULARLINEARSYSTEMS},
  {OMC_LOG_NLS, LOG_NONLINEARSYSTEMS},
  {OMC_LOG_MIXED, LOG_NONLINEARSYSTEMS},
  {OMC_LOG_DSS, LOG_DYNAMICSTATESELECTION},
  {OMC_LOG_STDOUT, LOG_STREAM_STDOUT},
  {OMC_LOG_ASSERT, LOG_STREAM_ASSERT},
  {OMC_LOG_INIT, LOG_STREAM_INIT},
  {OMC_LOG_SOLVER, LOG_STREAM_SOLVER}
};
#define NUMBER_OF_STREAM_CATEGORIES (sizeof(fmuStreamCategories) / sizeof(fmuStreamCategories[0]))

static int streamCategory(int stream)
{
  size_t i;
  for (i = 0; i < NUMBER_OF_STREAM_CATEGORIES; i++) {
    if (fmuStreamCategories[i].stream == stream) {
      return fmuStreamCategories[i].category;
    }
  }
  return -1;
}

/* The runtime's messages go to the logger, in the category of the stream they
 * belong to (OMC_LOG_OWNER). Errors go to logStatusError, and the warnings of
 * LOG_STDOUT and LOG_ASSERT themselves to logStatusWarning. The information of
 * LOG_LS is not about singular systems. A held assert() is only logged. Keep
 * the first one until the event update settles it, for the logger if it fails
 * the call. */
static void messageFunctionFMI(int type, int stream, FILE_INFO info, int indentNext, char *msg, int subline, const int *indexes)
{
  threadData_t *threadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key);
  ModelInstance* c = threadData ? (ModelInstance*) threadData->fmiComponent : NULL;
  int shown = OMC_LOG_SHOWN(stream), owner = OMC_LOG_OWNER(stream);
  fmiXStatus status = fmiXOK;
  int category = -1;
  if (!c) {
    messageFunctionNext(type, stream, info, indentNext, msg, subline, indexes);
    return;
  }
  if (c->fmuData && c->fmuData->simulationInfo && c->fmuData->simulationInfo->noThrowAsserts &&
      shown == OMC_LOG_ASSERT && type == OMC_LOG_TYPE_INFO && !c->_held_assert[0]) {
    if (info.lineStart) {
      snprintf(c->_held_assert, sizeof(c->_held_assert), "%s:%d: %s", info.filename, info.lineStart, msg);
    } else {
      snprintf(c->_held_assert, sizeof(c->_held_assert), "%s", msg);
    }
  }
  if ((type == OMC_LOG_TYPE_ERROR || type == OMC_LOG_TYPE_DEBUG) && shown == OMC_LOG_ASSERT &&
      (threadData->currentErrorStage == ERROR_NONLINEARSOLVER || threadData->currentErrorStage == ERROR_INTEGRATOR)) {
    /* An assert or the reason of throwStreamPrint, which a solver may still
     * recover from, as in va_omc_assert_fmi_report. */
    category = threadData->currentErrorStage == ERROR_NONLINEARSOLVER ? LOG_NONLINEARSYSTEMS : LOG_STREAM_SOLVER;
  } else if (type == OMC_LOG_TYPE_ERROR || (type == OMC_LOG_TYPE_DEBUG && shown == OMC_LOG_ASSERT)) {
    status = fmiXError;
    category = LOG_STATUSERROR;
  } else if (type == OMC_LOG_TYPE_WARNING) {
    status = fmiXWarning;
    category = owner == OMC_LOG_STDOUT || owner == OMC_LOG_ASSERT ? -1 : streamCategory(owner);
    if (category < 0) {
      category = LOG_STATUSWARNING;
    }
  } else if (owner != OMC_LOG_LS) {
    category = streamCategory(owner);
  }
  if (category >= 0 && isCategoryLogged(c, category)) {
    logRuntimeMessage(c, status, category, info, msg);
  }
}

/* Modelica 8.3.8: the simulation stops once the current step or event
   iteration has completed, so only record the request. */
static void omc_terminate_fmi(FILE_INFO info, const char *msg, ...)
{
  threadData_t *threadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key);
  ModelInstance* c = threadData ? (ModelInstance*) threadData->fmiComponent : NULL;
  const char *str;
  va_list ap;
  va_start(ap, msg);
  GC_vasprintf(&str, msg, ap);
  va_end(ap);
  if (c) {
    c->_terminate_simulation_requested = 1;
    if (isCategoryLogged(c, LOG_EVENTS)) {
      char line[2048];
      snprintf(line, sizeof(line), "terminate(): %s", str);
      logRuntimeMessage(c, fmiXOK, LOG_EVENTS, info, line);
    }
  } else {
    printInfo(stderr, info);
    fprintf(stderr, "Modelica Terminate: %s!\n", str);
  }
}

// ---------------------------------------------------------------------------
// Private helpers functions
// ---------------------------------------------------------------------------
/* Code without a threadData argument (warning asserts, terminate, ModelicaError)
   finds it through the key. The importer may call from any thread. */
void setThreadData(ModelInstance* comp)
{
  size_t i;
#if defined(OM_HAVE_PTHREADS)
  pthread_setspecific(mmc_thread_data_key, comp->threadData);
#endif
  /* The instances share omc_useStream. LOG_STDOUT and LOG_ASSERT stay on:
   * messageFunctionFMI filters them, and holdAsserts uses LOG_ASSERT. */
  for (i = 0; i < NUMBER_OF_STREAM_CATEGORIES; i++) {
    if (fmuStreamCategories[i].stream != OMC_LOG_STDOUT && fmuStreamCategories[i].stream != OMC_LOG_ASSERT) {
      omc_useStream[fmuStreamCategories[i].stream] = isCategoryLogged(comp, fmuStreamCategories[i].category);
    }
  }
}

static void holdAsserts(ModelInstance *comp, int hold);
static void releaseAsserts(ModelInstance *comp);

/* The slot (omc_fmu_paramdeps.h) of value reference vr of a variable of type ty,
 * through aliases; -1 if there is none. */
static long variableSlot(ModelInstance *comp, int ty, fmiXValueReference vr)
{
  MODEL_DATA *md = comp->fmuData->modelData;
  const int *aliases;
  long first, nAliases, v = (long) vr;
  switch (ty) {
  case OMC_SLOT_REAL:
    first = md->nVariablesReal + md->nParametersReal;
    nAliases = md->nAliasReal;
    aliases = comp->fmuData->callback->fmiRealAliasIndexes;
    break;
  case OMC_SLOT_INTEGER:
    first = md->nVariablesInteger + md->nParametersInteger;
    nAliases = md->nAliasInteger;
    aliases = comp->fmuData->callback->fmiIntegerAliasIndexes;
    break;
  case OMC_SLOT_BOOLEAN:
    first = md->nVariablesBoolean + md->nParametersBoolean;
    nAliases = md->nAliasBoolean;
    aliases = comp->fmuData->callback->fmiBooleanAliasIndexes;
    break;
  default:
    first = md->nVariablesString + md->nParametersString;
    nAliases = md->nAliasString;
    aliases = comp->fmuData->callback->fmiStringAliasIndexes;
    break;
  }
  if (v >= first) {
    if (!aliases || v - first >= nAliases) {
      return -1;
    }
    v = aliases[v - first];
    v = v >= 0 ? v : -(v + 1);
  }
  return v < first ? (long) OMC_SLOT(v, ty) : -1;
}

static int isParameterSlot(ModelInstance *comp, long slot)
{
  MODEL_DATA *md = comp->fmuData->modelData;
  long index = slot / 8;
  switch (slot % 8) {
  case OMC_SLOT_REAL: return index >= md->nVariablesReal;
  case OMC_SLOT_INTEGER: return index >= md->nVariablesInteger;
  case OMC_SLOT_BOOLEAN: return index >= md->nVariablesBoolean;
  case OMC_SLOT_STRING: return index >= md->nVariablesString;
  default: return 0;
  }
}

#ifdef OMC_FMI_LS_DAE
/* der(x) or an algebraic DAE variable: the unknowns of the residual. */
static int isDAEModeUnknown(ModelInstance *comp, long index)
{
  long i, nStates = comp->fmuData->modelData->nStates;
  DAEMODE_DATA *daeModeData = comp->fmuData->simulationInfo->daeModeData;
  if (index >= nStates && index < 2*nStates) {
    return 1;
  }
  for (i = 0; i < daeModeData->nAlgebraicDAEVars; i++) {
    if (daeModeData->algIndexes[i] == index) {
      return 1;
    }
  }
  return 0;
}
#endif

/* FMI 2.0 and 3.0: whether the importer may set the variable now, by the
 * causality, variability and initial attributes of modelDescription.xml. */
static fmiXBoolean settableNow(ModelInstance *comp, long slot)
{
  unsigned char f = slot >= 0 && (size_t) slot < comp->paramDeps->nSlots ? comp->paramDeps->flags[slot] : 0;
#ifdef OMC_FMI_LS_DAE
  /* fmi-ls-dae: the importer solves for der(x) and the algebraic variables */
  if (comp->daeMode && (comp->state & (model_state_me_event_mode | model_state_me_continuous_time_mode)) &&
      slot >= 0 && slot % 8 == OMC_SLOT_REAL && isDAEModeUnknown(comp, slot / 8)) {
    return fmiXTrue;
  }
#endif
  switch (comp->state) {
  case model_state_instantiated:
    return (f & (OMC_PARAMDEPS_INITIAL_EXACT | OMC_PARAMDEPS_INITIAL_APPROX | OMC_PARAMDEPS_INPUT)) != 0;
  case model_state_initialization_mode:
    return (f & (OMC_PARAMDEPS_INITIAL_EXACT | OMC_PARAMDEPS_INPUT)) != 0;
  case model_state_cs_step_complete:
    /* FMI 3.0 2.4.7: with Event Mode, only Event Mode changes discrete inputs
     * and tunable parameters. */
    if (comp->_event_mode_used) {
      return (f & OMC_PARAMDEPS_INPUT) && (f & OMC_PARAMDEPS_CONTINUOUS);
    }
    /* fall through */
  case model_state_cs_event_mode:
  case model_state_me_event_mode:
    return (f & (OMC_PARAMDEPS_INPUT | OMC_PARAMDEPS_TUNABLE)) != 0;
  case model_state_me_continuous_time_mode:
    return (f & OMC_PARAMDEPS_INPUT) && (f & OMC_PARAMDEPS_CONTINUOUS);
  default:
    return fmiXFalse;
  }
}

/* Checks that the importer may set value reference vr now and records the
 * write: before the end of initialization for SetFMUstate, after it as a
 * tunable parameter to update. */
static fmiXStatus recordSet(ModelInstance *comp, const char *func, int ty, fmiXValueReference vr)
{
  long slot;
  if (!comp->paramDeps->checked) {
    return fmiXOK;
  }
  /* FMI 2.0.1 and later, and FMI 3.0.2: also a continuous-time state may be set
   * in Continuous-Time Mode. The states come first among the Real variables. */
  if (comp->state == model_state_me_continuous_time_mode && ty == OMC_SLOT_REAL && vr < (fmiXValueReference)NUMBER_OF_STATES) {
    return fmiXOK;
  }
  slot = variableSlot(comp, ty, vr);
  if (!settableNow(comp, slot)) {
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: Variable #%u# cannot be set in state %s.", func, vr, stateToString(comp))
    return fmiXError;
  }
  if (comp->state & (model_state_instantiated | model_state_initialization_mode)) {
    if (isParameterSlot(comp, slot)) {
      comp->slotSetBeforeInit[slot] = 1;
    }
  } else if (comp->paramDeps->flags[slot] & OMC_PARAMDEPS_TUNABLE) {
    comp->slotDirty[slot] = 1;
    comp->_tunable_dirty = 1;
  }
  return fmiXOK;
}

/* Without Event Mode (FMI 2.0 2.2.7, FMI 3.0 2.4.7 and 4.1.1) a discrete input
 * or tunable parameter that changes at a communication point is an event that
 * the FMU handles, a changed continuous input is not. With Event Mode only
 * Event Mode may change them. This assumes no set during a step: revisit it if
 * the FMU ever declares providesIntermediateUpdate="true". The discrete Real
 * variables are the first ranges of modelData->discreteChangeRanges. */
static void noteStepModeChange(ModelInstance *comp, int ty, fmiXValueReference vr)
{
  const long *r = comp->fmuData->modelData->discreteChangeRanges;
  const size_t *index = comp->fmuData->simulationInfo->realVarsIndex;
  long slot = variableSlot(comp, ty, vr);
  long k, n;
  if (slot >= 0 && slot % 8 == OMC_SLOT_REAL && !isParameterSlot(comp, slot)) {
    for (n = *r++, k = 0; k < n; k++, r += 2) {
      if ((long) index[r[0]] <= slot / 8 && slot / 8 < (long) index[r[1]]) {
        comp->_step_event = 1;
      }
    }
    return;
  }
  comp->_step_event = 1;
}

/* Evaluates the parameter equations that depend on the tunable parameters set
 * since the last call. */
static void applyTunableParameters(ModelInstance *comp)
{
  if (!comp->_tunable_dirty) {
    return;
  }
  comp->_tunable_dirty = 0;
  comp->_tunable_applied = 1;
  if (omc_fmu_paramdeps_select(comp->paramDeps, comp->slotDirty, comp->eqMask)) {
    memset(comp->slotDirty, 0, comp->paramDeps->nSlots);
    comp->fmuData->callback->updateTunableParameters(comp->fmuData, comp->threadData, comp->eqMask);
  } else {
    memset(comp->slotDirty, 0, comp->paramDeps->nSlots);
  }
}

static fmiXStatus spatialHistoryError(ModelInstance* comp, const char* func)
{
  fmiXStatus status = comp->state == model_state_me_continuous_time_mode ? fmiXDiscard : fmiXError;
  FILTERED_LOG(comp, status, status == fmiXDiscard ? LOG_STATUSDISCARD : LOG_STATUSERROR, "%s: spatialDistribution transport history exhausted at time %.15g; use smaller integration steps.",
               func, comp->fmuData->localData[0]->timeValue)
  return status;
}

fmiXStatus internalEventUpdate(fmiXComponent c, EventInfo* eventInfo)
{
  int i, done=0;
  ModelInstance* comp = (ModelInstance *)c;
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp = threadData->mmc_jumper;
  fmiXReal nextSampleEvent;
  fmiXBoolean nextSampleEventDefined;
  modelica_boolean nextTimerDefined;
  fmiXReal nextTimerActivationTime;
  int syncRet;

  if (nullPointer(comp, "internalEventUpdate", "eventInfo", eventInfo)) {
    return fmiXError;
  }

  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "internalEventUpdate: Start Event Update! Next Sample Event %g", eventInfo->nextEventTime)

  comp->_step_event = 0;
  setThreadData(comp);
  /* try */
  OMC_TRY_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = threadData->simulationJumpBuffer;
    /* As simulationUpdate does, hold a violated assert() over the event: the event
     * makes the point it was raised for obsolete. The window spans the whole
     * iteration the master drives, not one pass of it, so `_event_found` and
     * `needToReThrow` accumulate over the passes and are settled by the last. */
    holdAsserts(comp, 1);
    spatialDistributionNeedsHistory(comp->fmuData, TRUE);
    applyTunableParameters(comp);
    if (comp->_tunable_applied) {
      eventInfo->nominalsOfContinuousStatesChanged = fmiXTrue;
      if (!isCoSimulation(comp)) {
        comp->_tunable_applied = 0;
      }
    }

    /* simulationUpdate's order: the timers (a tick coincident with an event samples
     * the values before it), then the event, then the timers again below. */
    if (comp->_need_update) {
      comp->fmuData->callback->functionODE(comp->fmuData, comp->threadData);
      evalDAEModeContinuous(comp);
      comp->fmuData->callback->functionAlgebraics(comp->fmuData, comp->threadData);
      /* the update below raises the same violation again */
      comp->_held_assert_logged |= comp->fmuData->simulationInfo->needToReThrow;
      holdAsserts(comp, 1);
    }
    if (comp->fmuData->modelData->nSpatialDistributions > 0 && !comp->_event_found) {
      evalDAEModeContinuous(comp);
      if (storeSpatialDistributionStep(comp->fmuData, threadData)) goto event_update_cleanup;
    }
    syncRet = handleTimersFMI(comp->fmuData, comp->threadData, comp->fmuData->localData[0]->timeValue, &nextTimerDefined, &nextTimerActivationTime);
    if (syncRet != 0) {
      eventInfo->valuesOfContinuousStatesChanged = fmiXTrue;
      comp->_event_found = 1;
    }

#if !defined(OMC_NO_STATESELECTION)
    if (stateSelection(comp->fmuData, comp->threadData, 1, 1)) {
      FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "internalEventUpdate: Need to iterate state values changed!")
      /* if new set is calculated reinit the solver */
      eventInfo->valuesOfContinuousStatesChanged = fmiXTrue;
    }
#endif

    /* store pre-values after events are handled, this will override pre values
     * soon and there is no chance of event triggering for conditons change(u) (i.e) u <> pre(u)
     *https://github.com/OpenModelica/OpenModelica/issues/13811
     */
    //storePreValues(comp->fmuData);

    /* activate sample event */
    for(i=0; i<comp->fmuData->modelData->nSamples; ++i) {
      if (comp->fmuData->simulationInfo->nextSampleTimes[i] <= comp->fmuData->localData[0]->timeValue) {
        comp->fmuData->simulationInfo->samples[i] = 1;
        comp->_event_found = 1;
        infoStreamPrint(OMC_LOG_EVENTS, 0, "[%ld] sample(%g, %g)", comp->fmuData->modelData->samplesInfo[i].index, comp->fmuData->modelData->samplesInfo[i].start, comp->fmuData->modelData->samplesInfo[i].interval);
      }
    }

    /* fix issue https://github.com/OpenModelica/OpenModelica/issues/12350
     * we need to update discreteSystem during event update, before evaluating functionDAE
    */
    comp->_held_assert_logged |= comp->fmuData->simulationInfo->needToReThrow;
    holdAsserts(comp, 1);
    updateDiscreteSystem(comp->fmuData, threadData);
    /* The event iteration moved something, so this really is an event: the FMU has
     * no checkEvents() of its own, and by the time updateDiscreteSystem returns the
     * pre-values it settled make the checks below see nothing. */
    if (comp->fmuData->simulationInfo->discreteStateChanged) {
      comp->_event_found = 1;
    }

    comp->fmuData->callback->functionDAE(comp->fmuData, comp->threadData);

    /* deactivate sample events */
    for(i=0; i<comp->fmuData->modelData->nSamples; ++i) {
      if (comp->fmuData->simulationInfo->samples[i]) {
        comp->fmuData->simulationInfo->samples[i] = 0;
        advanceSample(comp->fmuData, i);
      }
    }

    /* Handle clock timers */
    syncRet = handleTimersFMI(comp->fmuData, comp->threadData, comp->fmuData->localData[0]->timeValue, &nextTimerDefined, &nextTimerActivationTime);

    if (syncRet != 0) {
      comp->_event_found = 1;
    }

    if (checkForDiscreteChanges(comp->fmuData, comp->threadData) || comp->fmuData->simulationInfo->needToIterate || checkRelations(comp->fmuData) || syncRet==2 ) {
      FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "internalEventUpdate: Need to iterate(discrete changes)!")
      comp->_event_found = 1;
      eventInfo->newDiscreteStatesNeeded = fmiXTrue;
      eventInfo->valuesOfContinuousStatesChanged = fmiXTrue;
      eventInfo->terminateSimulation = fmiXFalse;
    } else {
      eventInfo->newDiscreteStatesNeeded = fmiXFalse;
      eventInfo->terminateSimulation = fmiXFalse;
    }
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "internalEventUpdate: newDiscreteStatesNeeded %s",eventInfo->newDiscreteStatesNeeded?"true":"false");

    if (comp->fmuData->modelData->nSpatialDistributions > 0 && !eventInfo->newDiscreteStatesNeeded) {
      evalDAEModeContinuous(comp);
      if (storeSpatialDistributionStep(comp->fmuData, threadData)) goto event_update_cleanup;
    }

    /* TODO: check the event iteration for relation
     * in FMI import and export. This is an workaround,
     * since the iteration seem not starting.
     */
    storePreValues(comp->fmuData);
    updateRelationsPre(comp->fmuData);
    /* due to an event overwrite old values */
    overwriteOldSimulationData(comp->fmuData);

    updateNextSampleEvent(comp->fmuData, comp->threadData);
    nextSampleEventDefined = getNextSampleTimeFMU(comp->fmuData, &nextSampleEvent);

    /* Get next event time */
    if (nextSampleEventDefined && !nextTimerDefined) {
      eventInfo->nextEventTimeDefined = fmiXTrue;
      eventInfo->nextEventTime = nextSampleEvent;
    }
    else if (!nextSampleEventDefined && nextTimerDefined) {
      eventInfo->nextEventTimeDefined = fmiXTrue;
      eventInfo->nextEventTime = nextTimerActivationTime;
    }
    else if (nextSampleEventDefined && nextTimerDefined) {
      eventInfo->nextEventTimeDefined = fmiXTrue;
      eventInfo->nextEventTime = fmin(nextSampleEvent,nextTimerActivationTime);
    }
    else {
      if (eventInfo->nextEventTime <= comp->fmuData->localData[0]->timeValue) {
        eventInfo->nextEventTimeDefined = fmiXFalse;
      }
    }
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "internalEventUpdate: Checked for Sample Events! Next Sample Event %g",eventInfo->nextEventTime)

    /* Check if ignored assert throw was actually a valid throw */
    releaseAsserts(comp);
    if (comp->fmuData->simulationInfo->needToReThrow && !eventInfo->newDiscreteStatesNeeded) {
      comp->fmuData->simulationInfo->needToReThrow = 0;
      comp->_held_assert_logged = 0;
      if (comp->_event_found) {
        comp->_held_assert[0] = '\0';
        infoStreamPrint(OMC_LOG_ASSERT, 0, "Found event, previous asserts are ignored.");
      } else {
        errorStreamPrint(OMC_LOG_ASSERT, 0, "No event found, but assert was triggered. Throwing now!");
        if (comp->_held_assert[0]) {
          logRuntimeMessage(comp, fmiXError, LOG_STATUSERROR, omc_dummyFileInfo, comp->_held_assert);
          comp->_held_assert[0] = '\0';
        }
        omc_throw(threadData);
      }
    }

    done=1;

event_update_cleanup:
  ;
  /* catch */
  OMC_CATCH_INTERNAL(simulationJumpBuffer)
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); done = 0; }
  threadData->mmc_jumper = old_jmp;
  releaseAsserts(comp);

  if (done) {
#ifdef OMC_FMI_LS_DAE
    if (lsDAE(comp)) {
      comp->_need_update = 1;
      DAE_MODE_CHANGED(comp);
    }
#endif
    if (comp->_terminate_simulation_requested && !eventInfo->newDiscreteStatesNeeded) {
      comp->_terminate_simulation_requested = 0;
      eventInfo->terminateSimulation = fmiXTrue;
      FILTERED_LOG(comp, fmiXOK, LOG_EVENTS, "internalEventUpdate: terminate simulation requested by the model.")
    }
    return fmiXOK;
  }

  if (spatialDistributionNeedsHistory(comp->fmuData, FALSE)) return spatialHistoryError(comp, "internalEventUpdate");
  FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "internalEventUpdate: terminated by an assertion.")
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXError;
}


fmiXStatus internalEventIteration(fmiXComponent c, EventInfo *eventInfo)
{
  fmiXStatus status = fmiXOK;
  ((ModelInstance *)c)->_event_found = 0;
  eventInfo->newDiscreteStatesNeeded = fmiXTrue;
  eventInfo->terminateSimulation     = fmiXFalse;
  while (eventInfo->newDiscreteStatesNeeded && !eventInfo->terminateSimulation && status != fmiXError) {
    status = internalEventUpdate((ModelInstance *)c, eventInfo);
  }
  return status;
}

/********************************************************************
 * Private helpers for (modelica_)string array handling             *
 ********************************************************************/

  /* size of array of strings is not known at compile-time!      */
  /* figure out total size by repeatedly scanning with strlen(). */
  /* this code relies on the assumption of 1 char = 1 byte.      */

/* A modelica_string array is an array of pointers; what goes into the serialized
   state is the bytes they point at, one NUL-terminated run per element. */
size_t getStringArraySize(const modelica_string *stringArray, int elements) {
    size_t totalSize = 0;
    for (int j = 0; j < elements; j++) {
        totalSize += (stringArray[j] ? omc_string_len(stringArray[j]) : 0) + 1;
    }
    return totalSize;
}

size_t copyStringArray(char* destination, const modelica_string *stringArray, int elements) {
    size_t copiedBytes = 0;
    for (int j = 0; j < elements; j++) {
        const char *str = stringArray[j] ? omc_string_data(stringArray[j]) : "";
        size_t len = strlen(str) + 1;
        memcpy(destination + copiedBytes, str, len);
        copiedBytes += len;
    }
    return copiedBytes;
}

/* Reads a serialized FMU state. After a read past the end, ok is 0 and nothing more is read. */
typedef struct {
    const char *p;
    size_t left;
    int ok;
} STATE_READER;

static void readStateBytes(STATE_READER *r, void *destination, size_t n) {
    if (!r->ok || r->left < n) {
        r->ok = 0;
        return;
    }
    memcpy(destination, r->p, n);
    r->p += n;
    r->left -= n;
}

/* The dual of copyStringArray: rebuild counted strings the state buffer owns. */
static void readStateStrings(STATE_READER *r, modelica_string *destination, int elements) {
    for (int j = 0; j < elements && r->ok; j++) {
        const char *end = (const char *) memchr(r->p, '\0', r->left);
        if (!end) {
            r->ok = 0;
            return;
        }
        omc_string_move(destination + j, omc_string_new_len(r->p, end - r->p));
        r->left -= end - r->p + 1;
        r->p = end + 1;
    }
}

/**
 * @brief Open C's `noThrowAsserts` for one evaluation.
 *
 * The master cannot say which of its evaluations is an accepted point, so a held
 * violation is logged once and stays quiet until an event settles it.
 */
static void holdAsserts(ModelInstance *comp, int hold)
{
  comp->fmuData->simulationInfo->noThrowAsserts = hold;
  omc_useStream[OMC_LOG_ASSERT] = !hold || !comp->_held_assert_logged;
}

/**
 * @brief Close the window, latching whether it caught a violation.
 */
static void releaseAsserts(ModelInstance *comp)
{
  comp->_held_assert_logged |= comp->fmuData->simulationInfo->needToReThrow;
  comp->fmuData->simulationInfo->noThrowAsserts = 0;
  omc_useStream[OMC_LOG_ASSERT] = 1;
}

/**
 * @brief Helper function for the Get functions to update the component if needed.
 *
 * @param comp          FMI component
 * @param func          Name of the Get function calling this function.
 * @return fmiXStatus   Returns fmiXError if an error was caught, fmiXOK otherwise.
 */
fmiXStatus updateIfNeeded(ModelInstance *comp, const char *func)
{
  /* Variables */
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp=threadData->mmc_jumper;
  int success = 0;

  /* Instantiated has start values only: nothing is evaluated before initialization. */
  if (comp->_need_update && comp->state != model_state_instantiated)
  {
    setThreadData(comp);

    /* TRY */
    OMC_TRY_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = threadData->simulationJumpBuffer;

    if (model_state_initialization_mode == comp->state)
    {
      DAE_MODE_CHANGED(comp);
      initialization(comp->fmuData, comp->threadData, "fmi", "", 0.0);
    }
    else
    {
      /* As in simulationUpdate, a violated assert() is held (needToReThrow);
       * completedIntegratorStep turns it into an event, Event Mode evaluates live. */
      holdAsserts(comp, (comp->state & (model_state_me_continuous_time_mode | model_state_cs_step_in_progress | model_state_cs_step_complete)) != 0);
      spatialDistributionNeedsHistory(comp->fmuData, TRUE);
      applyTunableParameters(comp);
      comp->fmuData->callback->functionODE(comp->fmuData, comp->threadData);
      evalDAEModeContinuous(comp);
      if (OMC_ERROR_RAISED()) goto update_cleanup;
      overwriteOldSimulationData(comp->fmuData);
      comp->fmuData->callback->functionAlgebraics(comp->fmuData, comp->threadData);
      if (OMC_ERROR_RAISED()) goto update_cleanup;
      comp->fmuData->callback->output_function(comp->fmuData, comp->threadData);
      comp->fmuData->callback->function_storeDelayed(comp->fmuData, comp->threadData);
      storePreValues(comp->fmuData);
      releaseAsserts(comp);
    }
    comp->_need_update = 0;
    success = 1;

update_cleanup:
    ;
    /* CATCH */
    OMC_CATCH_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = old_jmp;
    if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); success = 0; }

    releaseAsserts(comp);
    if (!success)
    {
      if (spatialDistributionNeedsHistory(comp->fmuData, FALSE)) return spatialHistoryError(comp, func);
      FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: terminated by an assertion.", func)
      // TODO: Check if fmiXError or fmiXDiscard should be returned
      return fmiXError;
    }
  }

  return fmiXOK;
}


#ifdef OMC_FMI_LS_DAE
/* fmi-ls-dae: residual i at the values the importer set. Outside of
 * initialization it evaluates only the residual: a DAE-mode importer reads it
 * at its Newton iterates, which must not reach the delay buffers. */
fmiXStatus internalGetDAEResidual(ModelInstance *comp, long i, fmiXReal *value)
{
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp = threadData->mmc_jumper;
  int done = 0;
  int meStates = model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error;
  int csStates = model_state_initialization_mode|model_state_cs_step_complete|model_state_cs_step_failed|model_state_cs_step_canceled|model_state_terminated|model_state_error;

  if (invalidState(comp, FMIX_STR(comp, "GetFloat64"), meStates, csStates))
    return fmiXError;
  if (model_state_initialization_mode == comp->state && updateIfNeeded(comp, FMIX_STR(comp, "GetFloat64")) != fmiXOK)
    return fmiXError;

  setThreadData(comp);
  /* try */
  OMC_TRY_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = threadData->simulationJumpBuffer;
    holdAsserts(comp, (comp->state & (model_state_me_continuous_time_mode | model_state_cs_step_complete)) != 0);
    applyTunableParameters(comp);
    if (isModelExchange(comp)) {
      solveDAEModeUnknowns(comp);
    }
    comp->fmuData->simulationInfo->daeModeData->evaluateDAEResiduals(comp->fmuData, threadData, EVAL_DYNAMIC);
    releaseAsserts(comp);
    *value = comp->fmuData->simulationInfo->daeModeData->residualVars[i];
    done = 1;
  /* catch */
  OMC_CATCH_INTERNAL(simulationJumpBuffer)
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); done = 0; }
  threadData->mmc_jumper = old_jmp;
  releaseAsserts(comp);

  if (!done) {
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMIX_STR(comp, "GetFloat64: terminated by an assertion."))
    return fmiXError;
  }
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetFloat64: residual %ld = %.16g"), i, *value)
  return fmiXOK;
}
#endif

/***************************************************
Common Functions
****************************************************/
/* The index of a declared category, or NUMBER_OF_CATEGORIES. FMI 3.0 declares
 * no logStatusPending and no logAll. */
static int categoryIndex(ModelInstance *comp, const char *name)
{
  int j;
  for (j = 0; j < NUMBER_OF_CATEGORIES; j++) {
    if ((comp->fmiVersion == 2 || (j != LOG_STATUSPENDING && j != LOG_ALL)) && strcmp(logCategoryName(comp, j), name) == 0) {
      break;
    }
  }
  return j;
}

fmiXStatus FMIX(SetDebugLogging)(fmiXComponent c, fmiXBoolean loggingOn, size_t nCategories, const fmiXString categories[])
{
  int i, j;
  ModelInstance *comp = (ModelInstance *)c;

  if (invalidState(comp, FMIX_STR(comp, "SetDebugLogging"), CONFIGURATION_MODE_STATE|model_state_instantiated|model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error, CONFIGURATION_MODE_STATE|model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete|CS_EVENT_MODE_STATE|model_state_cs_step_in_progress|model_state_cs_step_failed|model_state_cs_step_canceled|model_state_terminated|model_state_error))
    return fmiXError;

  /* FMI 2.0.5 2.1.5 and FMI 3.0 2.3.1: set the named categories, or all of
   * them without names, and keep the others. logAll names all of them. */
  if (nCategories == 0) {
    setLogCategories(comp, loggingOn);
  }
  for (i = 0; i < nCategories; i++) {
    j = categoryIndex(comp, categories[i]);
    if (j == LOG_ALL) {
      setLogCategories(comp, loggingOn);
    } else if (j < NUMBER_OF_CATEGORIES) {
      comp->logCategories[j] = loggingOn;
    } else {
      FILTERED_LOG(comp, fmiXWarning, LOG_STATUSWARNING,
          "logging category '%s' is not supported by model", categories[i]);
    }
  }

  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetDebugLogging"))
  return fmiXOK;
}

/* An FMU has no -lv_system and no -lvMaxWarn: every system logs while it is
 * solved, and a repeated warning shows as often as in a simulation. */
static void initSystemLogging(DATA *data)
{
  long i;
  data->simulationInfo->maxWarnDisplays = DEFAULT_FLAG_LV_MAX_WARN;
#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
  for (i = 0; i < data->modelData->nLinearSystems; i++) {
    data->simulationInfo->linearSystemData[i].logActive = 1;
  }
#endif
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
  for (i = 0; i < data->modelData->nNonLinearSystems; i++) {
    data->simulationInfo->nonlinearSystemData[i].logActive = 1;
  }
#endif
#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
  for (i = 0; i < data->modelData->nMixedSystems; i++) {
    data->simulationInfo->mixedSystemData[i].logActive = 1;
  }
#endif
}

/* FMI 2.0 passes logger and its componentEnvironment, FMI 3.0 logMessage and
 * its instanceEnvironment. */
ModelInstance* FMIX(Instantiate)(int fmiVersion, fmiXString instanceName, OMC_FmuType fmuType, fmiXString fmuGUID, fmiXString fmuResourceLocation,
    fmi2CallbackLogger logger, fmi3LogMessageCallback logMessage, void* environment, fmiXBoolean visible, fmiXBoolean loggingOn)
#define INSTANTIATE_ERROR(...) do { \
    if (fmiVersion == 2) logger(environment, instanceName, fmi2Error, "logStatusError", "fmi2Instantiate: " __VA_ARGS__); \
    else omc_fmi3_logCallback(logMessage, environment, fmi3Error, "logStatusError", "fmi3Instantiate: " __VA_ARGS__); \
  } while (0)
{
  /*
  TODO: We should set the interface, but we can't until it's no longer a global variable.
  * The problem is that we might overwrite the main simulation's copy of the interface...
  */
  ModelInstance *comp;
  OMC_FMU_INIT *init;
  /* FMI 3.0 allows logMessage = NULL; the FMI 3.0 log helpers then log nothing. */
  mmc_init_nogc();
  omc_alloc_interface.init();

  // ignoring arguments: fmuResourceLocation, visible
  if (!instanceName || strlen(instanceName) == 0) {
    INSTANTIATE_ERROR("Missing instance name.");
    return NULL;
  }
  if (strcmp(fmuGUID, MODEL_GUID) != 0) {
    INSTANTIATE_ERROR("Wrong GUID %s. Expected %s.", fmuGUID, MODEL_GUID);
    return NULL;
  }
  if (fmuType == OMC_CS && !omc_fmu_model.coSimulation) {
    INSTANTIATE_ERROR("The FMU has no Co-Simulation interface.");
    return NULL;
  }
  comp = (ModelInstance *)calloc(1, sizeof(ModelInstance));
  if (!comp) {
    INSTANTIATE_ERROR("Out of memory.");
    return NULL;
  }
  comp->fmiVersion = fmiVersion;
  if (fmiVersion == 2) {
    comp->logger = logger;
    comp->componentEnvironment = environment;
  } else {
    comp->logMessage = logMessage;
    comp->instanceEnvironment = environment;
  }

  DATA* fmudata = NULL;
  MODEL_DATA* modelData = NULL;
  SIMULATION_INFO* simInfo = NULL;
  threadData_t *threadData = NULL;

  comp->state = model_state_start_end;
  comp->instanceName = (fmiXString)calloc(1 + strlen(instanceName), sizeof(char));
  comp->GUID = (fmiXString)calloc(1 + strlen(fmuGUID), sizeof(char));
  fmudata = (DATA *)calloc(1, sizeof(DATA));
  modelData = (MODEL_DATA *)calloc(1, sizeof(MODEL_DATA));
  simInfo = (SIMULATION_INFO *)calloc(1, sizeof(SIMULATION_INFO));
  threadData = (threadData_t *)calloc(1, sizeof(threadData_t));

  /* Every allocation has to be checked before any of them is dereferenced below. */
  if (!comp->instanceName || !comp->GUID || !fmudata || !modelData || !simInfo || !threadData) {
    INSTANTIATE_ERROR("Out of memory.");
    free(threadData);
    free(simInfo);
    free(modelData);
    free(fmudata);
    free((void*)comp->GUID);
    free((void*)comp->instanceName);
    free(comp);
    return NULL;
  }

  memset(threadData, 0, sizeof(threadData_t));
  fmudata->modelData = modelData;
  fmudata->simulationInfo = simInfo;
  /*
  pthread_key_create(&fmu_thread_data_key,NULL);
  pthread_setspecific(fmu_thread_data_key, threadData);
  */

  comp->threadData = threadData;
  comp->fmuData = fmudata;
  threadData->fmiComponent = comp;

  setLogCategories(comp, loggingOn);

  setThreadData(comp);
  omc_assert = omc_assert_fmi;
  omc_assert_warning = omc_assert_fmi_warning;
  omc_assert_withEquationIndexes = omc_assert_fmi_withEquationIndexes;
  omc_assert_warning_withEquationIndexes = omc_assert_fmi_warning_withEquationIndexes;
  omc_terminate = omc_terminate_fmi;
  if (messageFunction != messageFunctionFMI) {
    messageFunctionNext = messageFunction;
    messageFunction = messageFunctionFMI;
  }

  strcpy((char*)comp->instanceName, (const char*)instanceName);
  comp->type = fmuType;
  strcpy((char*)comp->GUID, (const char*)fmuGUID);
  comp->state = model_state_instantiated;

  /* Add the resourcesDir */
  fmuResourceLocation = OpenModelica_parseFmuResourcePath(fmuResourceLocation);
  if (fmuResourceLocation) {
    comp->fmuData->modelData->resourcesDir = calloc(1 + strlen(fmuResourceLocation), sizeof(char));
    strcpy(comp->fmuData->modelData->resourcesDir, fmuResourceLocation);
    free((void*)fmuResourceLocation);
  } else {
    FILTERED_LOG(comp, fmiXOK, LOG_STATUSWARNING, FMIX_STR(comp, "Instantiate: Ignoring unknown resource URI: %s"), fmuResourceLocation)
  }

  /* initialize modelData */
  omc_useStream[OMC_LOG_STDOUT] = 1;
  omc_useStream[OMC_LOG_ASSERT] = 1;
  omc_fmu_setupDataStruc(comp->fmuData, comp->threadData);
  init = omc_fmu_init_load(comp->fmuData->modelData);
  if (omc_fmu_init_error(init)) {
    INSTANTIATE_ERROR("%s", omc_fmu_init_error(init));
    omc_fmu_init_free(init);
    free(comp->fmuData->modelData->resourcesDir);
    free(threadData);
    free(simInfo);
    free(modelData);
    free(fmudata);
    free((void*)comp->GUID);
    free((void*)comp->instanceName);
    free(comp);
    return NULL;
  }
  readModelSizes(comp->fmuData->modelData, &omc_fmu_init_bin(init)->model);
  comp->paramDeps = omc_fmu_paramdeps_load(comp->fmuData->modelData);
  if (comp->paramDeps->error[0]) {
    INSTANTIATE_ERROR("%s", comp->paramDeps->error);
    omc_fmu_paramdeps_free(comp->paramDeps);
    omc_fmu_init_free(init);
    free(comp->fmuData->modelData->resourcesDir);
    free(threadData);
    free(simInfo);
    free(modelData);
    free(fmudata);
    free((void*)comp->GUID);
    free((void*)comp->instanceName);
    free(comp);
    return NULL;
  }
#undef INSTANTIATE_ERROR
  setupCallbacks(comp);
  /*
   * load the simulation settings before initializing the DataStruct for fmus
   * fix issue #11855, always take the startTime provided in modeldescription.xml
   * to handle model that have startTime > 0 (e.g) startTime = 0.2
   */
  omc_fmu_init_experiment(init, comp->fmuData->simulationInfo);
  allocModelDataVars(comp->fmuData->modelData, FALSE, comp->threadData);
  readStaticModelData(comp->fmuData->modelData, omc_fmu_init_bin(init));
  scalarAllocArrayAttributes(comp->fmuData->modelData);
  if (comp->fmuData->callback->updateStructuralParameters) {
    comp->fmuData->callback->updateStructuralParameters(comp->fmuData, comp->threadData);
  }
  calculateAllScalarLength(comp->fmuData->modelData);

  /* setup model data with default start data */
  omc_fmu_init_variables(init, comp->fmuData->modelData, 1);
  initializeDataStruc(comp->fmuData, comp->threadData);
#ifdef OMC_FMI_LS_DAE
  if (lsDAE(comp)) {
    comp->fmuData->simulationInfo->daeModeData->solverData = comp;
    comp->daeNLS = initDAEModeExplicitNLS(comp->fmuData, comp->threadData);
  }
#endif
  omc_fmu_paramdeps_resize(comp->paramDeps, comp->fmuData->modelData);
  comp->slotDirty = (unsigned char*) calloc(comp->paramDeps->nSlots + 1, 1);
  comp->slotSetBeforeInit = (unsigned char*) calloc(comp->paramDeps->nSlots + 1, 1);
  comp->eqMask = (unsigned char*) calloc(comp->paramDeps->nEqs + 1, 1);

  setAllParamsToStart(comp->fmuData->simulationInfo, comp->fmuData->modelData);
  setAllVarsToStart(comp->fmuData->localData[0], comp->fmuData->simulationInfo, comp->fmuData->modelData);
  omc_fmu_init_variables(init, comp->fmuData->modelData, 0);
  omc_fmu_init_free(init);


#if !defined(OMC_MINIMAL_METADATA)
  modelInfoInit(&(comp->fmuData->modelData->modelDataXml));
#endif

#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
  /* allocate memory for non-linear system solvers */
  initializeNonlinearSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
  /* allocate memory for non-linear system solvers */
  initializeLinearSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
  /* allocate memory for mixed system solvers */
  initializeMixedSystems(comp->fmuData, comp->threadData);
#endif
  initSystemLogging(comp->fmuData);
#if !defined(OMC_NO_STATESELECTION)
  /* allocate memory for state selection */
  initializeStateSetJacobians(comp->fmuData, comp->threadData);
#endif
  if (OMC_ERROR_RAISED()) {
    return NULL;
  }

  /* allocate memory for Jacobian */
  comp->_has_jacobian = 0;
  comp->fmiDerJac = NULL;
  if (comp->fmuData->callback->initialPartialFMIDER != NULL)
  {
    comp->fmiDerJac = (JACOBIAN*) calloc(1, sizeof(JACOBIAN));
    if (! comp->fmuData->callback->initialPartialFMIDER(comp->fmuData, comp->threadData, comp->fmiDerJac))
    {
      comp->_has_jacobian = 1;
    }
  }

  /* allocate memory for Jacobian during initialization DAE */
  comp->_has_jacobian_intialization = 0;
  comp->fmiDerJacInitialization = NULL;
  if (comp->fmuData->callback->initialPartialFMIDERINIT != NULL)
  {
    comp->fmiDerJacInitialization = (JACOBIAN*) calloc(1, sizeof(JACOBIAN));
    if (! comp->fmuData->callback->initialPartialFMIDERINIT(comp->fmuData, comp->threadData, comp->fmiDerJacInitialization))
    {
      comp->_has_jacobian_intialization = 1;
    }
  }

  // int cols = comp->fmiDerJac->sizeCols;
  // int rows = comp->fmiDerJac->sizeRows;
  // printf("\nFMIDER number of rows and colums");
  // printf("\nNumber of rows   : %i", rows);
  // printf("\nNumber of columns: %i", cols);
  // printf("\n");

  // int cols_ = comp->fmiDerJacInitialization->sizeCols;
  // int rows_ = comp->fmiDerJacInitialization->sizeRows;
  // printf("\nFMIDER INITIALIZATION number of rows and colums");
  // printf("\nNumber of rows   : %i", rows_);
  // printf("\nNumber of columns: %i", cols_);
  // printf("\n");

  comp->states = newReals(NUMBER_OF_STATES);
  comp->states_der = newReals(NUMBER_OF_STATES);
  comp->input_real_derivative = newReals(NUMBER_OF_REAL_INPUTS);
  comp->input_real_start = newReals(NUMBER_OF_REAL_INPUTS);

  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);

  if (isCoSimulation(comp)) {
    omc_fmu_model.coSimulation->initializeSolver(comp);
  }

  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "Instantiate: GUID=%s"), fmuGUID)
  return comp;
}

void FMIX(FreeInstance)(fmiXComponent c)
{
  ModelInstance *comp = (ModelInstance *)c;

  int meStates = CONFIGURATION_MODE_STATE|model_state_instantiated|model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error;
  int csStates = CONFIGURATION_MODE_STATE|model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete|CS_EVENT_MODE_STATE|model_state_cs_step_failed|model_state_cs_step_canceled|model_state_terminated|model_state_error;

  if (invalidState(comp, FMIX_STR(comp, "FreeInstance"), meStates, csStates))
    return;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "FreeInstance..."))

  /* Free CS simulator (CVODE & co) first, while the model data it references
   * (e.g. the states array wrapped by the solver's N_Vector y) is still alive. */
  if (comp->solverInfo) {
    omc_fmu_model.coSimulation->freeSolver(comp);
  }

  setThreadData(comp);
  /* call external objects destructors */
  comp->fmuData->callback->callExternalObjectDestructors(comp->fmuData, comp->threadData);
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
  /* free nonlinear system data */
  freeNonlinearSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
  /* free mixed system data */
  freeMixedSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
  /* free linear system data */
  freeLinearSystems(comp->fmuData, comp->threadData);
#endif
  /* free data struct */
  deInitializeDataStruc(comp->fmuData);

  /* Free jacobian data */
  if (comp->_has_jacobian == 1) {
    free(comp->fmiDerJac->seedVars); comp->fmiDerJac->seedVars = NULL;
    free(comp->fmiDerJac->resultVars); comp->fmiDerJac->resultVars = NULL;
    free(comp->fmiDerJac->tmpVars); comp->fmiDerJac->tmpVars = NULL;

    free(comp->fmiDerJac->sparsePattern->leadindex); comp->fmiDerJac->sparsePattern->leadindex = NULL;
    free(comp->fmiDerJac->sparsePattern->index); comp->fmiDerJac->sparsePattern->index = NULL;
    free(comp->fmiDerJac->sparsePattern->colorCols); comp->fmiDerJac->sparsePattern->colorCols = NULL;
    free(comp->fmiDerJac->sparsePattern); comp->fmiDerJac->sparsePattern = NULL;

    free(comp->fmiDerJac); comp->fmiDerJac=NULL;
  }


  /* Free jacobian data */
  if (comp->_has_jacobian_intialization == 1) {
    free(comp->fmiDerJacInitialization->seedVars); comp->fmiDerJacInitialization->seedVars = NULL;
    free(comp->fmiDerJacInitialization->resultVars); comp->fmiDerJacInitialization->resultVars = NULL;
    free(comp->fmiDerJacInitialization->tmpVars); comp->fmiDerJacInitialization->tmpVars = NULL;

    free(comp->fmiDerJacInitialization->sparsePattern->leadindex); comp->fmiDerJacInitialization->sparsePattern->leadindex = NULL;
    free(comp->fmiDerJacInitialization->sparsePattern->index); comp->fmiDerJacInitialization->sparsePattern->index = NULL;
    free(comp->fmiDerJacInitialization->sparsePattern->colorCols); comp->fmiDerJacInitialization->sparsePattern->colorCols = NULL;
    free(comp->fmiDerJacInitialization->sparsePattern); comp->fmiDerJacInitialization->sparsePattern = NULL;

    free(comp->fmiDerJacInitialization); comp->fmiDerJacInitialization=NULL;
  }

  free(comp->states); comp->states = NULL;
  free(comp->states_der); comp->states_der = NULL;
  free(comp->input_real_derivative); comp->input_real_derivative = NULL;
  free(comp->input_real_start); comp->input_real_start = NULL;
  free(comp->slotDirty);
  free(comp->slotSetBeforeInit);
  free(comp->eqMask);
#ifdef OMC_FMI_LS_DAE
  freeDAEModeExplicitNLS(comp->daeNLS);
#endif
  free(comp->callbacks);
  omc_fmu_paramdeps_free(comp->paramDeps);

  free(comp->fmuData->modelData->resourcesDir);

  /* free simuation data */
  free(comp->fmuData->modelData);
  free(comp->fmuData->simulationInfo);

  /* free fmuData */
  free(comp->threadData);
  free(comp->fmuData);
  /* free instanceName & GUID */
  free((void*)comp->instanceName);
  free((void*)comp->GUID);
  /* free comp */
  free(comp);
}

fmiXStatus FMIX(SetupExperiment)(fmiXComponent c, fmiXBoolean toleranceDefined, fmiXReal tolerance, fmiXReal startTime, fmiXBoolean stopTimeDefined, fmiXReal stopTime)
{
  ModelInstance *comp = (ModelInstance *)c;

  if (invalidState(comp, FMIX_STR(comp, "SetupExperiment"), model_state_instantiated, model_state_instantiated))
    return fmiXError;

  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL,
    FMIX_STR(comp, "SetupExperiment: toleranceDefined=%d tolerance=%g startTime=%g stopTimeDefined=%d stopTime=%g"),
    toleranceDefined, tolerance, startTime, stopTimeDefined, stopTime)

  comp->toleranceDefined = toleranceDefined;
  comp->tolerance = tolerance;
  if (toleranceDefined) {
    comp->fmuData->simulationInfo->tolerance = tolerance;
  }
  comp->startTime = startTime;
  comp->stopTimeDefined = stopTimeDefined;
  comp->stopTime = stopTime;
  /* fix issue https://github.com/OpenModelica/OpenModelica/issues/12561
    update the startTime values provided by users (e.g) OMSimulator test.fmu --startTime=2.5
  */
  comp->fmuData->localData[0]->timeValue = startTime;
  return fmiXOK;
}

fmiXStatus FMIX(EnterInitializationMode)(fmiXComponent c)
{
  ModelInstance *comp = (ModelInstance *)c;

  if (invalidState(comp, FMIX_STR(comp, "EnterInitializationMode"), model_state_instantiated, model_state_instantiated))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "EnterInitializationMode..."))

  setZCtol(comp->fmuData->simulationInfo->tolerance); /* set zero-crossing tolerance */
  setStartToCurrentValues(comp->fmuData);
  copyStartValuestoInitValues(comp->fmuData);
  comp->state = model_state_initialization_mode;

  return fmiXOK;
}

fmiXStatus FMIX(ExitInitializationMode)(fmiXComponent c)
{
  fmiXStatus res = fmiXError;
  ModelInstance *comp = (ModelInstance *)c;
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp = threadData->mmc_jumper;
  fmiXReal nextSampleEvent;
  fmiXBoolean nextSampleEventDefined;
  int done=0;

  threadData->currentErrorStage = ERROR_SIMULATION;
  if (invalidState(comp, FMIX_STR(comp, "ExitInitializationMode"), model_state_initialization_mode, model_state_initialization_mode))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "ExitInitializationMode..."))

  setThreadData(comp);

  /* try */
  OMC_TRY_INTERNAL(simulationJumpBuffer)
  threadData->mmc_jumper = threadData->simulationJumpBuffer;

  if (comp->_need_update)
  {
    DAE_MODE_CHANGED(comp);
    if (initialization(comp->fmuData, comp->threadData, "fmi", "", 0.0))
    {
      comp->state = model_state_error;
      OMC_RESTORE_INTERNAL(simulationJumpBuffer);
      threadData->mmc_jumper = old_jmp;
      FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMIX_STR(comp, "ExitInitializationMode: failed"))
      return fmiXError;
    }
  }

  /* The nominals and the tolerance are known now. */
  if (comp->solverInfo) {
    omc_fmu_model.coSimulation->setSolverNominals(comp);
  }

  /* use defined stopTime, if stopTimeDefined is given to calculate the sample events beforehand.
   * TODO: when stopTime is not defined we use an arbitrary constant 100.0, maybe issue a warning
   */
  initSample(comp->fmuData, comp->threadData, comp->fmuData->localData[0]->timeValue, comp->stopTimeDefined ? comp->stopTime : 100.0 /* default stopTime */);
  /* overwrite old values due to an event */
  overwriteOldSimulationData(comp->fmuData);

  comp->eventInfo.terminateSimulation = fmiXFalse;
  comp->eventInfo.valuesOfContinuousStatesChanged = fmiXTrue;

  /* get next event time (sample calls) */
  nextSampleEventDefined = getNextSampleTimeFMU(comp->fmuData, &nextSampleEvent);
  if (nextSampleEventDefined)
  {
    comp->eventInfo.nextEventTimeDefined = fmiXTrue;
    comp->eventInfo.nextEventTime = nextSampleEvent;
    res = internalEventUpdate(comp, &(comp->eventInfo));
  }
  else
  {
    comp->eventInfo.nextEventTimeDefined = fmiXFalse;
    res = fmiXOK;
  }

  done = res == fmiXOK;
  /* catch */
  OMC_CATCH_INTERNAL(simulationJumpBuffer)
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); done = 0; }
  threadData->mmc_jumper = old_jmp;

  if (!done)
  {
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMIX_STR(comp, "ExitInitializationMode: terminated by an assertion."))
    comp->state = model_state_error;
    return fmiXError;
  }

  comp->state = isCoSimulation(comp) ? model_state_cs_step_complete : model_state_me_event_mode;
  /* Only an event update schedules the first clock tick. */
  comp->_step_event = isCoSimulation(comp);

  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "ExitInitializationMode: succeed"))
  return res;
}

/*
 * fmiXStatus FMIX(Terminate)(fmiXComponent c);
 * Informs the FMU that the simulation run is terminated. After calling this function, the final
 * values of all variables can be inquired with the Get functions. It is not allowed
 * to call this function after one of the functions returned with a status flag of fmiXError or
 * fmiXFatal.
 *
 */
fmiXStatus FMIX(Terminate)(fmiXComponent c)
{
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, FMIX_STR(comp, "Terminate"), model_state_me_event_mode|model_state_me_continuous_time_mode, model_state_cs_step_complete|CS_EVENT_MODE_STATE|model_state_cs_step_failed))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "Terminate..."))

  comp->state = model_state_terminated;
  return fmiXOK;
}

/*!
 * Is called by the environment to reset the FMU after a simulation run. Before starting a new run, EnterInitializationMode has to be called.
 */
fmiXStatus FMIX(Reset)(fmiXComponent c)
{
  ModelInstance* comp = (ModelInstance *)c;
  modelica_boolean modelDataVarsFreed = FALSE;
  OMC_FMU_INIT *init;
  if (invalidState(comp, FMIX_STR(comp, "Reset"), CONFIGURATION_MODE_STATE|model_state_instantiated|model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error, CONFIGURATION_MODE_STATE|model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete|CS_EVENT_MODE_STATE|model_state_cs_step_failed|model_state_cs_step_canceled|model_state_terminated|model_state_error))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "Reset"))

  setThreadData(comp);
  /* Free CS simulator (CVODE & co) first, while the model data it references
   * (e.g. the states array wrapped by the solver's N_Vector y) is still alive,
   * see #16319/#14074/#8615. */
  if (comp->solverInfo) {
    omc_fmu_model.coSimulation->freeSolver(comp);
  }

  /* Free modelData */
  if (!(comp->state & model_state_terminated)) {
    /* call external objects destructors */
    comp->fmuData->callback->callExternalObjectDestructors(comp->fmuData, comp->threadData);
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
    /* free nonlinear system data */
    freeNonlinearSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
    /* free mixed system data */
    freeMixedSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
    /* free linear system data */
    freeLinearSystems(comp->fmuData, comp->threadData);
#endif
    /* free data struct */
    deInitializeDataStruc(comp->fmuData);
    modelDataVarsFreed = TRUE;
  }

  /* Initialize modelData */
  omc_useStream[OMC_LOG_STDOUT] = 1;
  omc_useStream[OMC_LOG_ASSERT] = 1;
  omc_fmu_setupDataStruc(comp->fmuData, comp->threadData);
  setupCallbacks(comp);
  init = omc_fmu_init_load(comp->fmuData->modelData);
  if (omc_fmu_init_error(init)) {
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMIX_STR(comp, "Reset: %s"), omc_fmu_init_error(init))
    omc_fmu_init_free(init);
    comp->state = model_state_error;
    return fmiXError;
  }
  readModelSizes(comp->fmuData->modelData, &omc_fmu_init_bin(init)->model);
  if (modelDataVarsFreed) {
    /* deInitializeDataStruc freed the var data arrays; re-allocate them before they are
     * initialized and filled again, mirroring Instantiate. */
    allocModelDataVars(comp->fmuData->modelData, FALSE, comp->threadData);
    readStaticModelData(comp->fmuData->modelData, omc_fmu_init_bin(init));
    scalarAllocArrayAttributes(comp->fmuData->modelData);
    if (comp->fmuData->callback->updateStructuralParameters) {
      comp->fmuData->callback->updateStructuralParameters(comp->fmuData, comp->threadData);
    }
    calculateAllScalarLength(comp->fmuData->modelData);
  }
  omc_fmu_init_experiment(init, comp->fmuData->simulationInfo);
  initializeDataStruc(comp->fmuData, comp->threadData);
#ifdef OMC_FMI_LS_DAE
  if (lsDAE(comp)) {
    comp->fmuData->simulationInfo->daeModeData->solverData = comp;
    /* The system points into daeModeData, which initializeDataStruc made anew. */
    freeDAEModeExplicitNLS(comp->daeNLS);
    comp->daeNLS = initDAEModeExplicitNLS(comp->fmuData, comp->threadData);
  }
#endif

  /* reset model data with default start data */
  omc_fmu_init_variables(init, comp->fmuData->modelData, 1);
  setAllParamsToStart(comp->fmuData->simulationInfo, comp->fmuData->modelData);
  setAllVarsToStart(comp->fmuData->localData[0], comp->fmuData->simulationInfo ,comp->fmuData->modelData);
  omc_fmu_init_variables(init, comp->fmuData->modelData, 0);
  omc_fmu_init_free(init);
#if !defined(OMC_MINIMAL_METADATA)
  modelInfoInit(&(comp->fmuData->modelData->modelDataXml));
#endif

#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
  /* allocate memory for non-linear system solvers */
  initializeNonlinearSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
  /* allocate memory for non-linear system solvers */
  initializeLinearSystems(comp->fmuData, comp->threadData);
#endif
#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
  /* allocate memory for mixed system solvers */
  initializeMixedSystems(comp->fmuData, comp->threadData);
#endif
  initSystemLogging(comp->fmuData);
#if !defined(OMC_NO_STATESELECTION)
  /* allocate memory for state selection */
  initializeStateSetJacobians(comp->fmuData, comp->threadData);
#endif
  if (comp->threadData->errorState) {
    return fmiXError;
  }

  if (isCoSimulation(comp)) {
    omc_fmu_model.coSimulation->initializeSolver(comp);
  }

  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  comp->_terminate_simulation_requested = 0;
  memset(comp->slotDirty, 0, comp->paramDeps->nSlots);
  memset(comp->slotSetBeforeInit, 0, comp->paramDeps->nSlots);
  comp->_tunable_dirty = 0;
  comp->_tunable_applied = 0;
  comp->_step_event = 0;
  comp->terminated = fmiXFalse;
  comp->state = model_state_instantiated;
  return fmiXOK;
}

fmiXStatus FMIX(GetReal)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXReal value[])
{
  /* Variables */
  int i;
  ModelInstance *comp = (ModelInstance*)c;

  // Model exchange
  // - initialization mode (2) for a variable with causality = "output", or continuous-time states or state derivatives
  // - event mode
  // - continuous-time mode
  // - terminated
  // - error (7) always, but retrieved values are usable for debugging only
  int meStates = GET_ME_STATES(comp);

  // Co-simulation
  // - initialization mode (2) for a variable with causality = "output" or continuous-time states or state derivatives (if element <Derivatives> is present)
  // - stepComplete
  // - stepFailed (8) always, but if status is other than terminated, retrieved values are useable for debugging only
  // - stepCanceled (7) always, but retrieved values are usable for debugging only
  // - terminated
  // - error (7) always, but retrieved values are usable for debugging only
  int csStates = GET_CS_STATES(comp);

  /* Check for valid call sequence */
  if (invalidState(comp, FMIX_STR(comp, "GetReal"), meStates, csStates))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetReal"), "vr[]", vr))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetReal"), "value[]", value))
    return fmiXError;

  if (NUMBER_OF_REALS > 0) {
    fmiXStatus status = updateIfNeeded(comp, FMIX_STR(comp, "GetReal"));
    if (status != fmiXOK) return status;
  }

  for (i = 0; i < nvr; i++)
  {
    if (comp->fmiVersion == 2 && vr[i] == FMI2_TIME_VR) {
      value[i] = comp->fmuData->localData[0]->timeValue;
      continue;
    }
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetReal"), vr[i], NUMBER_OF_REALS)) {
      return fmiXError;
    }
    value[i] = getReal(comp, vr[i]);
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetReal: #r%u# = %.16g"), vr[i], value[i])
  }
  return fmiXOK;
}

fmiXStatus FMIX(GetInteger)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXInteger value[])
{
  /* Variables */
  int i;
  ModelInstance *comp = (ModelInstance *)c;

  /* Check for valid call sequence */
  int meStates = GET_ME_STATES(comp);
  int csStates = GET_CS_STATES(comp);
  if (invalidState(comp, FMIX_STR(comp, "GetInteger"), meStates, csStates))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetInteger"), "vr[]", vr))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetInteger"), "value[]", value))
    return fmiXError;

  if (NUMBER_OF_INTEGERS == 0)
    return fmiXOK;
  if (updateIfNeeded(comp, FMIX_STR(comp, "GetInteger")) != fmiXOK)
    return fmiXError;

  for (i = 0; i < nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetInteger"), vr[i], NUMBER_OF_INTEGERS)) {
      return fmiXError;
    }
    value[i] = getInteger(comp, vr[i]);
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetInteger: #i%u# = %d"), vr[i], value[i])
  }
  return fmiXOK;
}

fmiXStatus FMIX(GetBoolean)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXBoolean value[])
{
  /* Variables */
  int i;
  ModelInstance *comp = (ModelInstance *)c;

  /* Check for valid call sequence */
  int meStates = GET_ME_STATES(comp);
  int csStates = GET_CS_STATES(comp);
  if (invalidState(comp, FMIX_STR(comp, "GetBoolean"), meStates, csStates))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetBoolean"), "vr[]", vr))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetBoolean"), "value[]", value))
    return fmiXError;

  if (NUMBER_OF_BOOLEANS == 0)
    return fmiXOK;
  if (updateIfNeeded(comp, FMIX_STR(comp, "GetBoolean")) != fmiXOK)
    return fmiXError;

  for (i = 0; i < nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetBoolean"), vr[i], NUMBER_OF_BOOLEANS)) {
      return fmiXError;
    }
    value[i] = getBoolean(comp, vr[i]);
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetBoolean: #b%u# = %s"), vr[i], value[i]? "true" : "false")
  }
  return fmiXOK;
}

fmiXStatus FMIX(GetString)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXString value[])
{
  /* Variables */
  int i;
  ModelInstance *comp = (ModelInstance *)c;

  /* Check for valid call sequence */
  int meStates = GET_ME_STATES(comp);
  int csStates = GET_CS_STATES(comp);
  if (invalidState(comp, FMIX_STR(comp, "GetString"), meStates, csStates))
    return fmiXError;
  if (nvr>0 && nullPointer(comp, FMIX_STR(comp, "GetString"), "vr[]", vr))
    return fmiXError;
  if (nvr>0 && nullPointer(comp, FMIX_STR(comp, "GetString"), "value[]", value))
    return fmiXError;

  if (NUMBER_OF_STRINGS == 0)
    return fmiXOK;
  if (updateIfNeeded(comp, FMIX_STR(comp, "GetString")) != fmiXOK)
    return fmiXError;

  for (i=0; i<nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetString"), vr[i], NUMBER_OF_STRINGS))
      return fmiXError;
    value[i] = getString(comp, vr[i]);
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetString: #s%u# = '%s'"), vr[i], value[i])
  }
  return fmiXOK;
}

fmiXStatus FMIX(SetReal)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXReal value[])
{
  int i;
  ModelInstance *comp = (ModelInstance *)c;

  // Model exchange
  // - instantiated (1) for a variable with variability != "constant" that has initial = "exact" or "approx"
  // - initialization mode (3) for a variable with variability != "constant" that has initial = "exact", or causality = "input"
  // - event mode (4) for a variable with causality = "input", or (causality = "parameter" and variability = "tunable")
  // - continuous-time mode (5) for a variable with causality = "input" and variability = "continuous"
  int meStates = SET_REAL_ME_STATES;

  // Co-simulation
  // - instantiated (1) for a variable with variability != "constant" that has initial = "exact" or "approx"
  // - initialization mode (3) for a variable with variability != "constant" that has initial = "exact", or causality = "input"
  // - stepComplete (6) for a variable with causality = "input" or (causality = "parameter" and variability = "tunable")
  int csStates = SET_REAL_CS_STATES;

  if (invalidState(comp, FMIX_STR(comp, "SetReal"), meStates, csStates))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "SetReal"), "vr[]", vr))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "SetReal"), "value[]", value))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetReal: nvr = %zu"), nvr)
  // no check whether setting the value is allowed in the current state
  for (i = 0; i < nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "SetReal"), vr[i], NUMBER_OF_REALS+NUMBER_OF_STATES))
      return fmiXError;
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetReal: #r%u# = %.16g"), vr[i], value[i])
    if (recordSet(comp, FMIX_STR(comp, "SetReal"), OMC_SLOT_REAL, vr[i]) != fmiXOK)
      return fmiXError;
    if (comp->state == model_state_cs_step_complete && getReal(comp, vr[i]) != value[i])
      noteStepModeChange(comp, OMC_SLOT_REAL, vr[i]);
    if (setReal(comp, vr[i], value[i]) != fmiXOK)
      return fmiXError;
  }
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXOK;
}

fmiXStatus FMIX(SetInteger)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXInteger value[])
{
  int i;
  ModelInstance *comp = (ModelInstance *)c;
  int meStates = SET_DISCRETE_ME_STATES;
  int csStates = SET_DISCRETE_CS_STATES;

  if (invalidState(comp, FMIX_STR(comp, "SetInteger"), meStates, csStates))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "SetInteger"), "vr[]", vr))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "SetInteger"), "value[]", value))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetInteger: nvr = %zu"), nvr)

  for (i = 0; i < nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "SetInteger"), vr[i], NUMBER_OF_INTEGERS))
      return fmiXError;
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetInteger: #i%u# = %d"), vr[i], value[i])
    if (recordSet(comp, FMIX_STR(comp, "SetInteger"), OMC_SLOT_INTEGER, vr[i]) != fmiXOK)
      return fmiXError;
    if (comp->state == model_state_cs_step_complete && getInteger(comp, vr[i]) != value[i])
      noteStepModeChange(comp, OMC_SLOT_INTEGER, vr[i]);
    if (setInteger(comp, vr[i], value[i]) != fmiXOK)
      return fmiXError;
  }
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXOK;
}

fmiXStatus FMIX(SetBoolean)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXBoolean value[]) {
  int i;
  ModelInstance *comp = (ModelInstance *)c;
  int meStates = SET_DISCRETE_ME_STATES;
  int csStates = SET_DISCRETE_CS_STATES;

  if (invalidState(comp, FMIX_STR(comp, "SetBoolean"), meStates, csStates))
    return fmiXError;
  if (nvr>0 && nullPointer(comp, FMIX_STR(comp, "SetBoolean"), "vr[]", vr))
    return fmiXError;
  if (nvr>0 && nullPointer(comp, FMIX_STR(comp, "SetBoolean"), "value[]", value))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetBoolean: nvr = %zu"), nvr)

  for (i = 0; i < nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "SetBoolean"), vr[i], NUMBER_OF_BOOLEANS))
      return fmiXError;
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetBoolean: #b%u# = %s"), vr[i], value[i] ? "true" : "false")
    if (recordSet(comp, FMIX_STR(comp, "SetBoolean"), OMC_SLOT_BOOLEAN, vr[i]) != fmiXOK)
      return fmiXError;
    if (comp->state == model_state_cs_step_complete && !getBoolean(comp, vr[i]) != !value[i])
      noteStepModeChange(comp, OMC_SLOT_BOOLEAN, vr[i]);
    if (setBoolean(comp, vr[i], value[i]) != fmiXOK)
      return fmiXError;
  }
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXOK;
}

fmiXStatus FMIX(SetString)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXString value[])
{
  int i;
  ModelInstance *comp = (ModelInstance *)c;
  int meStates = SET_DISCRETE_ME_STATES;
  int csStates = SET_DISCRETE_CS_STATES;

  if (invalidState(comp, FMIX_STR(comp, "SetString"), meStates, csStates))
    return fmiXError;
  if (nvr>0 && nullPointer(comp, FMIX_STR(comp, "SetString"), "vr[]", vr))
    return fmiXError;
  if (nvr>0 && nullPointer(comp, FMIX_STR(comp, "SetString"), "value[]", value))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetString: nvr = %zu"), nvr)

  for (i = 0; i < nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "SetString"), vr[i], NUMBER_OF_STRINGS))
      return fmiXError;
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetString: #s%u# = '%s'"), vr[i], value[i])
    if (recordSet(comp, FMIX_STR(comp, "SetString"), OMC_SLOT_STRING, vr[i]) != fmiXOK)
      return fmiXError;
    if (comp->state == model_state_cs_step_complete) {
      fmiXString old = getString(comp, vr[i]);
      if (strcmp(old ? old : "", value[i] ? value[i] : ""))
        noteStepModeChange(comp, OMC_SLOT_STRING, vr[i]);
    }
    if (setString(comp, vr[i], value[i]) != fmiXOK)
      return fmiXError;
  }
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXOK;
}

fmiXStatus FMIX(FreeFMUstate)(fmiXComponent c, fmiXFMUstate* FMUstate);

fmiXStatus FMIX(GetFMUstate)(fmiXComponent c, fmiXFMUstate* FMUstate)
{
  ModelInstance *comp = (ModelInstance *) c;
  int meStates = FMU_STATE_ME_STATES;
  int csStates = FMU_STATE_CS_STATES(comp);

  if (invalidState(comp, FMU_STATE_FN(comp, "Get", ""), meStates, csStates))
    return fmiXError;
  if (nullPointer(comp, FMU_STATE_FN(comp, "Get", ""), FMU_STATE_STR(comp), FMUstate))
    return fmiXError;
  if (comp->_tunable_dirty) {
    comp->_need_update = 1;
    DAE_MODE_CHANGED(comp);
    if (updateIfNeeded(comp, FMU_STATE_FN(comp, "Get", "")) != fmiXOK)
      return fmiXError;
  }
  /* Restoring a state this instance saved restores all its parameters. */
  memset(comp->slotSetBeforeInit, 0, comp->paramDeps->nSlots);

  INTERNAL_FMU_STATE* internal_state = (INTERNAL_FMU_STATE*) calloc(1, sizeof(INTERNAL_FMU_STATE));
  internal_state->mode = comp->state;
  internal_state->simulationData = allocRingBuffer(SIZERINGBUFFER, sizeof(SIMULATION_DATA));

  DATA* fmudata = (DATA *) comp->fmuData;

  /* prepare RingBuffer, by allocating memory for real Vars
   * copy the ring buffer data to INTERNAL_FMU_STATE
  */
  SIMULATION_DATA tmpSimData = {0};
  for (int i = 0; i < SIZERINGBUFFER; i++)
  {
    tmpSimData.timeValue = fmudata->localData[i]->timeValue;
    /* allocate memory for all Real variables */
    tmpSimData.realVars = (modelica_real *)calloc(fmudata->modelData->nVariablesReal, sizeof(modelica_real));
    memcpy(tmpSimData.realVars, fmudata->localData[i]->realVars, sizeof(modelica_real)*fmudata->modelData->nVariablesReal);
    /* allocate memory for all Integer variables */
    tmpSimData.integerVars = (modelica_integer*)calloc(fmudata->modelData->nVariablesInteger, sizeof(modelica_integer));
    memcpy(tmpSimData.integerVars, fmudata->localData[i]->integerVars, sizeof(modelica_integer)*fmudata->modelData->nVariablesInteger);
    /* allocate memory for all boolean variables */
    tmpSimData.booleanVars = (modelica_boolean*)calloc(fmudata->modelData->nVariablesBoolean, sizeof(modelica_boolean));
    memcpy(tmpSimData.booleanVars, fmudata->localData[i]->booleanVars, sizeof(modelica_boolean)*fmudata->modelData->nVariablesBoolean);
    /* allocate memory for all string variables */
    #if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
      tmpSimData.stringVars = (modelica_string*) omc_alloc_interface.malloc_uncollectable(fmudata->modelData->nVariablesString * sizeof(modelica_string));
      omc_string_slots_store(tmpSimData.stringVars, fmudata->localData[i]->stringVars, fmudata->modelData->nVariablesString);
    #endif
    appendRingData(internal_state->simulationData, &tmpSimData);
  }

  // copy real parameter variables
  internal_state->realParameter = (modelica_real*)calloc(fmudata->modelData->nParametersReal, sizeof(modelica_real));
  for (int i = 0; i < fmudata->modelData->nParametersReal; ++i)
  {
    internal_state->realParameter[i] = fmudata->simulationInfo->realParameter[i];
    // infoStreamPrint(OMC_LOG_STDOUT, 0, "Copy Real parameter %s = %g", fmudata->modelData->realParameterData[i].info.name, internal_state->realParameter[i]);
  }

  // copy Integer parameter variables
  internal_state->integerParameter = (modelica_integer*)calloc(fmudata->modelData->nParametersInteger, sizeof(modelica_integer));
  for (int i = 0; i < fmudata->modelData->nParametersInteger; ++i)
  {
    internal_state->integerParameter[i] = fmudata->simulationInfo->integerParameter[i];
    // infoStreamPrint(OMC_LOG_STDOUT, 0, "Copy Integer parameter %s = %ld", fmudata->modelData->integerParameterData[i].info.name, (long)internal_state->integerParameter[i]);
  }

  // copy Boolean parameter variables
  internal_state->booleanParameter = (modelica_boolean*)calloc(fmudata->modelData->nParametersBoolean, sizeof(modelica_boolean));
  for (int i = 0; i < fmudata->modelData->nParametersBoolean; ++i)
  {
    internal_state->booleanParameter[i] = fmudata->simulationInfo->booleanParameter[i];
    // infoStreamPrint(OMC_LOG_STDOUT, 0, "Copy Boolean parameter %s = %s", fmudata->modelData->booleanParameterData[i].info.name, internal_state->booleanParameter[i] ? "true" : "false");
  }

  // copy String parameter variables
  internal_state->stringParameter = (modelica_string*) omc_alloc_interface.malloc_uncollectable(fmudata->modelData->nParametersString * sizeof(modelica_string));
  for (int i = 0; i < fmudata->modelData->nParametersString; ++i)
  {
    omc_string_store(&internal_state->stringParameter[i], fmudata->simulationInfo->stringParameter[i]);
    // infoStreamPrint(OMC_LOG_STDOUT, 0, "Copy String parameter %s = %s", fmudata->modelData->stringParameterData[i].info.name, MMC_STRINGDATA(internal_state->stringParameter[i]));
  }

  //infoRingBuffer( fmudata->simulationData);
  //printRingBufferSimulationData(fmudata->simulationData, fmudata); // original ringBuffer data
  //printRingBufferSimulationData(internal_state->simulationData, fmudata); // copied ringBuffer data

  internal_state->nHistory = delayStateWords(fmudata, NULL) + spatialDistributionStateWords(fmudata, NULL);
  internal_state->history = (double*) calloc(internal_state->nHistory ? internal_state->nHistory : 1, sizeof(double));
  spatialDistributionStateWords(fmudata, internal_state->history + delayStateWords(fmudata, internal_state->history));

  /* release previous fmu state if existent */
  /* TODO: ideally, previous state's memory should be re-used instead of re-allocation */
  if (*FMUstate != NULL) FMIX(FreeFMUstate)(c, FMUstate);

  // return the fmu state
  *FMUstate = (fmiXFMUstate) internal_state;
  return fmiXOK;
}

fmiXStatus FMIX(SetFMUstate)(fmiXComponent c, fmiXFMUstate FMUstate)
{
  ModelInstance *comp = (ModelInstance *) c;
  fmiXStatus status = fmiXOK;

  int meStates = FMU_STATE_ME_STATES;
  int csStates = FMU_STATE_CS_STATES(comp);

  if (invalidState(comp, FMU_STATE_FN(comp, "Set", ""), meStates, csStates))
    return fmiXError;
  if (nullPointer(comp, FMU_STATE_FN(comp, "Set", ""), FMU_STATE_STR(comp), FMUstate))
    return fmiXError;

  INTERNAL_FMU_STATE * internal_state = (INTERNAL_FMU_STATE *) FMUstate;
  DATA* fmudata = (DATA *) comp->fmuData;

  //printRingBufferSimulationData(internal_state->simulationData, fmudata); // copied ringBuffer data

  /* The parameters come from the state, except those the importer set before
   * the end of initialization and the values calculated from them: those keep
   * their current values (#15216). */
  OMC_FMU_PARAMDEPS *deps = comp->paramDeps;
  MODEL_DATA *md = fmudata->modelData;
  unsigned char *keep = (unsigned char*) malloc(deps->nSlots + 1);
  unsigned char *mask = (unsigned char*) calloc(deps->nEqs + 1, 1);
  modelica_real *curReal = (modelica_real*) malloc((md->nVariablesReal + 1) * sizeof(modelica_real));
  modelica_integer *curInt = (modelica_integer*) malloc((md->nVariablesInteger + 1) * sizeof(modelica_integer));
  modelica_boolean *curBool = (modelica_boolean*) malloc((md->nVariablesBoolean + 1) * sizeof(modelica_boolean));
  if (!keep || !mask || !curReal || !curInt || !curBool) { status = fmiXError; goto cleanup; }
  if (deps->checked) {
    memcpy(keep, comp->slotSetBeforeInit, deps->nSlots);
    omc_fmu_paramdeps_select(deps, keep, mask);
  } else {
    memset(keep, 1, deps->nSlots);
  }
  memcpy(curReal, fmudata->localData[0]->realVars, md->nVariablesReal * sizeof(modelica_real));
  memcpy(curInt, fmudata->localData[0]->integerVars, md->nVariablesInteger * sizeof(modelica_integer));
  memcpy(curBool, fmudata->localData[0]->booleanVars, md->nVariablesBoolean * sizeof(modelica_boolean));

  // override the SIMULATION_DATA with INTERNAL_FMU_STATE
  for (int i = 0; i < ringBufferLength(internal_state->simulationData); i++)
  {
    SIMULATION_DATA *sdata = (SIMULATION_DATA *)getRingData(internal_state->simulationData, i);
    fmudata->localData[i]->timeValue = sdata->timeValue;
    memcpy(fmudata->localData[i]->realVars, sdata->realVars, sizeof(modelica_real)*fmudata->modelData->nVariablesReal);
    memcpy(fmudata->localData[i]->integerVars, sdata->integerVars, sizeof(modelica_integer)*fmudata->modelData->nVariablesInteger);
    memcpy(fmudata->localData[i]->booleanVars, sdata->booleanVars, sizeof(modelica_boolean)*fmudata->modelData->nVariablesBoolean);
    omc_string_slots_store(fmudata->localData[i]->stringVars, sdata->stringVars, fmudata->modelData->nVariablesString);
  }

  {
    long k = setDelayStateWords(fmudata, internal_state->history, internal_state->nHistory, 1);
    if (k < 0 || setSpatialDistributionStateWords(fmudata, internal_state->history + k, internal_state->nHistory - k, 1) < 0) {
      status = fmiXError;
      goto cleanup;
    }
  }

  for (long i = 0; i < md->nParametersReal; i++) {
    if (!keep[OMC_SLOT(md->nVariablesReal + i, OMC_SLOT_REAL)]) fmudata->simulationInfo->realParameter[i] = internal_state->realParameter[i];
  }
  for (long i = 0; i < md->nParametersInteger; i++) {
    if (!keep[OMC_SLOT(md->nVariablesInteger + i, OMC_SLOT_INTEGER)]) fmudata->simulationInfo->integerParameter[i] = internal_state->integerParameter[i];
  }
  for (long i = 0; i < md->nParametersBoolean; i++) {
    if (!keep[OMC_SLOT(md->nVariablesBoolean + i, OMC_SLOT_BOOLEAN)]) fmudata->simulationInfo->booleanParameter[i] = internal_state->booleanParameter[i];
  }
  for (long i = 0; i < md->nParametersString; i++) {
    if (!keep[OMC_SLOT(md->nVariablesString + i, OMC_SLOT_STRING)]) omc_string_store(&fmudata->simulationInfo->stringParameter[i], internal_state->stringParameter[i]);
  }
  for (int r = 0; r < ringBufferLength(internal_state->simulationData); r++) {
    for (long i = 0; i < md->nVariablesReal; i++) {
      if (keep[OMC_SLOT(i, OMC_SLOT_REAL)]) fmudata->localData[r]->realVars[i] = curReal[i];
    }
    for (long i = 0; i < md->nVariablesInteger; i++) {
      if (keep[OMC_SLOT(i, OMC_SLOT_INTEGER)]) fmudata->localData[r]->integerVars[i] = curInt[i];
    }
    for (long i = 0; i < md->nVariablesBoolean; i++) {
      if (keep[OMC_SLOT(i, OMC_SLOT_BOOLEAN)]) fmudata->localData[r]->booleanVars[i] = curBool[i];
    }
  }
  /* Calculate again what the tunable parameters reach, min, max and nominal too. */
  for (size_t k = 0; k < deps->nSlots; k++) {
    comp->slotDirty[k] = (deps->flags[k] & OMC_PARAMDEPS_TUNABLE) != 0;
  }
  comp->_tunable_dirty = 1;
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  /* After an error the instance continues in the mode the state was taken in. */
  if (comp->state == model_state_error && (internal_state->mode & (isCoSimulation(comp) ? csStates : meStates))) {
    comp->state = internal_state->mode;
    comp->terminated = fmiXFalse;
  }
  if (!(comp->state & (model_state_instantiated | model_state_initialization_mode)) &&
      updateIfNeeded(comp, FMU_STATE_FN(comp, "Set", "")) != fmiXOK) {
    status = fmiXError;
    goto cleanup;
  }

  /* The next step restarts the solver from the restored states, as after an event. */
  if (status == fmiXOK && isCoSimulation(comp) && comp->solverInfo) {
    comp->solverInfo->currentTime = comp->fmuData->localData[0]->timeValue;
    comp->solverInfo->didEventStep = 1;
    listClear(comp->solverInfo->eventLst);
    omc_fmu_model.coSimulation->setSolverNominals(comp);
  }

cleanup:
  free(keep);
  free(mask);
  free(curReal);
  free(curInt);
  free(curBool);

  /* FMI 2.0, 4.2.3: a discarded step is redone by restoring an FMU state. */
  if (comp->fmiVersion == 2 && status == fmiXOK && comp->state == model_state_cs_step_failed) {
    comp->state = model_state_cs_step_complete;
    comp->terminated = fmiXFalse;
  }
  return status;
}

static void freeInternalState(ModelInstance *comp, INTERNAL_FMU_STATE *internal_state)
{
  for (int i = 0; i < ringBufferLength(internal_state->simulationData); i++)
  {
    SIMULATION_DATA *sdata = (SIMULATION_DATA *)getRingData(internal_state->simulationData, i);
    free(sdata->realVars);
    free(sdata->integerVars);
    free(sdata->booleanVars);
    omc_string_slots_release(sdata->stringVars, comp->fmuData->modelData->nVariablesString);
    free(sdata->stringVars);
  }
  freeRingBuffer(internal_state->simulationData);
  free(internal_state->realParameter);
  free(internal_state->integerParameter);
  free(internal_state->booleanParameter);
  omc_string_slots_release(internal_state->stringParameter, comp->fmuData->modelData->nParametersString);
  free(internal_state->stringParameter);
  free(internal_state->history);
  free(internal_state);
}

fmiXStatus FMIX(FreeFMUstate)(fmiXComponent c, fmiXFMUstate* FMUstate)
{
  ModelInstance *comp = (ModelInstance *) c;
  int meStates = FMU_STATE_ME_STATES;
  int csStates = FMU_STATE_CS_STATES(comp);

  /* A null pointer is ignored (FMI 2.0, 2.1.8). */
  if (FMUstate == NULL || *FMUstate == NULL)
    return fmiXOK;
  if (invalidState(comp, FMU_STATE_FN(comp, "Free", ""), meStates, csStates))
    return fmiXError;

  freeInternalState(comp, (INTERNAL_FMU_STATE*) *FMUstate);
  *FMUstate = NULL;
  return fmiXOK;
}

fmiXStatus FMIX(SerializedFMUstateSize)(fmiXComponent c, fmiXFMUstate FMUstate, size_t *size)
{
  /* portable serialization is tricky. for now only x86_64 tested!          */
  /* TODO: make serialization format architecture- & endianness-independent */

  ModelInstance *comp = (ModelInstance *) c;
  if (!comp || nullPointer(comp, FMU_STATE_FN(comp, "Serialized", "Size"), FMU_STATE_STR(comp), FMUstate) ||
      nullPointer(comp, FMU_STATE_FN(comp, "Serialized", "Size"), "size", size))
    return fmiXError;
  DATA *fmudata = (DATA *) comp->fmuData;
  INTERNAL_FMU_STATE *internal_state = (INTERNAL_FMU_STATE *) FMUstate;

  size_t stateSize = sizeof(ModelState);

  /* space for ringbuffer / simulation data contents */
  stateSize += ringBufferLength(internal_state->simulationData)    /* timeValue */
                   * sizeof(modelica_real);
  stateSize += ringBufferLength(internal_state->simulationData)    /* realVars */
                   * fmudata->modelData->nVariablesReal
                   * sizeof(modelica_real);
  stateSize += ringBufferLength(internal_state->simulationData)    /* integerVars */
                   * fmudata->modelData->nVariablesInteger
                   * sizeof(modelica_integer);
  stateSize += ringBufferLength(internal_state->simulationData)    /* booleanVars */
                   * fmudata->modelData->nVariablesBoolean
                   * sizeof(modelica_boolean);
                                                            /* stringVars */
  for (int i = 0; i < ringBufferLength(internal_state->simulationData); i++) {
    SIMULATION_DATA *sdata = (SIMULATION_DATA *)getRingData(internal_state->simulationData, i);
    stateSize += getStringArraySize(sdata->stringVars,
                                    fmudata->modelData->nVariablesString);
  }

  /* space for model parameters */
  stateSize += fmudata->modelData->nParametersReal * sizeof(modelica_real);
  stateSize += fmudata->modelData->nParametersInteger * sizeof(modelica_integer);
  stateSize += fmudata->modelData->nParametersBoolean * sizeof(modelica_boolean);
  stateSize += getStringArraySize(internal_state->stringParameter,
                                  fmudata->modelData->nParametersString);

  stateSize += sizeof(size_t) + internal_state->nHistory * sizeof(double);

  *size = stateSize;
  return fmiXOK;
}

fmiXStatus FMIX(SerializeFMUstate)(fmiXComponent c, fmiXFMUstate FMUstate, fmiXByte serializedState[], size_t size)
{
  /* portable serialization is tricky. for now only x86_64 tested!          */
  /* TODO: make serialization format architecture- & endianness-independent */

  ModelInstance *comp = (ModelInstance *) c;
  size_t needed = 0;
  if (!comp || nullPointer(comp, FMU_STATE_FN(comp, "Serialize", ""), FMU_STATE_STR(comp), FMUstate) ||
      nullPointer(comp, FMU_STATE_FN(comp, "Serialize", ""), "serializedState", serializedState) ||
      FMIX(SerializedFMUstateSize)(c, FMUstate, &needed) != fmiXOK)
    return fmiXError;
  if (size != needed) {
    comp->state = model_state_error;
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMU_STATE_FN(comp, "Serialize", ": Invalid argument size = %zu. Expected %zu."), size, needed)
    return fmiXError;
  }
  DATA *fmudata = (DATA *) comp->fmuData;
  INTERNAL_FMU_STATE *internal_state = (INTERNAL_FMU_STATE *) FMUstate;

  /* assumption sizeof(fmiXByte) == sizeof(char) */
  /* probably true for most modern platforms     */
  fmiXByte *currElement = serializedState;
  memcpy(currElement, &internal_state->mode, sizeof(ModelState));
  currElement += sizeof(ModelState);
  for (int i = 0; i < ringBufferLength(internal_state->simulationData); i++) {
    SIMULATION_DATA *sdata =
                        (SIMULATION_DATA *)getRingData(internal_state->simulationData, i);
    memcpy(currElement, &(sdata->timeValue), sizeof(modelica_real));
    currElement += sizeof(modelica_real);
    memcpy(currElement, sdata->realVars,
                        sizeof(modelica_real)*fmudata->modelData->nVariablesReal);
    currElement += sizeof(modelica_real)*fmudata->modelData->nVariablesReal;
    memcpy(currElement, sdata->integerVars,
                        sizeof(modelica_integer)*fmudata->modelData->nVariablesInteger);
    currElement += sizeof(modelica_integer)*fmudata->modelData->nVariablesInteger;
    memcpy(currElement, sdata->booleanVars,
                        sizeof(modelica_boolean)*fmudata->modelData->nVariablesBoolean);
    currElement += sizeof(modelica_boolean)*fmudata->modelData->nVariablesBoolean;

    currElement += copyStringArray((char *)currElement, sdata->stringVars,
                                   fmudata->modelData->nVariablesString);
  }
  memcpy(currElement, internal_state->realParameter,
                      sizeof(modelica_real)*fmudata->modelData->nParametersReal);
  currElement += sizeof(modelica_real)*fmudata->modelData->nParametersReal;
  memcpy(currElement, internal_state->integerParameter,
                      sizeof(modelica_integer)*fmudata->modelData->nParametersInteger);
  currElement += sizeof(modelica_integer)*fmudata->modelData->nParametersInteger;
  memcpy(currElement, internal_state->booleanParameter,
                      sizeof(modelica_boolean)*fmudata->modelData->nParametersBoolean);
  currElement += sizeof(modelica_boolean)*fmudata->modelData->nParametersBoolean;
  currElement += copyStringArray((char *)currElement, internal_state->stringParameter,
                                 fmudata->modelData->nParametersString);
  memcpy(currElement, &internal_state->nHistory, sizeof(size_t));
  currElement += sizeof(size_t);
  memcpy(currElement, internal_state->history, internal_state->nHistory * sizeof(double));

  return fmiXOK;
}

fmiXStatus FMIX(DeSerializeFMUstate)(fmiXComponent c, const fmiXByte serializedState[], size_t size, fmiXFMUstate* FMUstate)
{
  /* portable serialization is tricky. for now only x86_64 tested!          */
  /* TODO: make serialization format architecture- & endianness-independent */

  ModelInstance *comp = (ModelInstance *) c;
  if (!comp || nullPointer(comp, FMU_DESERIALIZE_FN(comp, ""), "serializedState", serializedState) ||
      nullPointer(comp, FMU_DESERIALIZE_FN(comp, ""), FMU_STATE_STR(comp), FMUstate))
    return fmiXError;
  DATA *fmudata = (DATA *) comp->fmuData;
  MODEL_DATA *md = fmudata->modelData;
  STATE_READER r = {(const char *) serializedState, size, 1};
  INTERNAL_FMU_STATE *internal_state =
            (INTERNAL_FMU_STATE *) calloc(1, sizeof(INTERNAL_FMU_STATE));
  internal_state->simulationData = allocRingBuffer(SIZERINGBUFFER, sizeof(SIMULATION_DATA));

  readStateBytes(&r, &internal_state->mode, sizeof(ModelState));
  if ((internal_state->mode & (internal_state->mode - 1)) || !(internal_state->mode & (FMU_STATE_ME_STATES | FMU_STATE_CS_STATES(comp))))
    r.ok = 0;

  SIMULATION_DATA tmpSimData = {0};
  for (int i = 0; i < SIZERINGBUFFER; i++) {
    tmpSimData.realVars = (modelica_real *) calloc(md->nVariablesReal, sizeof(modelica_real));
    tmpSimData.integerVars = (modelica_integer *) calloc(md->nVariablesInteger, sizeof(modelica_integer));
    tmpSimData.booleanVars = (modelica_boolean *) calloc(md->nVariablesBoolean, sizeof(modelica_boolean));
    tmpSimData.stringVars = (modelica_string *) calloc(md->nVariablesString, sizeof(modelica_string));
    readStateBytes(&r, &tmpSimData.timeValue, sizeof(modelica_real));
    readStateBytes(&r, tmpSimData.realVars, sizeof(modelica_real) * md->nVariablesReal);
    readStateBytes(&r, tmpSimData.integerVars, sizeof(modelica_integer) * md->nVariablesInteger);
    readStateBytes(&r, tmpSimData.booleanVars, sizeof(modelica_boolean) * md->nVariablesBoolean);
    readStateStrings(&r, tmpSimData.stringVars, md->nVariablesString);
    appendRingData(internal_state->simulationData, &tmpSimData);
  }

  internal_state->realParameter = (modelica_real *) calloc(md->nParametersReal, sizeof(modelica_real));
  internal_state->integerParameter = (modelica_integer *) calloc(md->nParametersInteger, sizeof(modelica_integer));
  internal_state->booleanParameter = (modelica_boolean *) calloc(md->nParametersBoolean, sizeof(modelica_boolean));
  internal_state->stringParameter = (modelica_string *) calloc(md->nParametersString, sizeof(modelica_string));
  readStateBytes(&r, internal_state->realParameter, sizeof(modelica_real) * md->nParametersReal);
  readStateBytes(&r, internal_state->integerParameter, sizeof(modelica_integer) * md->nParametersInteger);
  readStateBytes(&r, internal_state->booleanParameter, sizeof(modelica_boolean) * md->nParametersBoolean);
  readStateStrings(&r, internal_state->stringParameter, md->nParametersString);

  /* delay() and spatialDistribution() histories */
  readStateBytes(&r, &internal_state->nHistory, sizeof(size_t));
  if (internal_state->nHistory > r.left / sizeof(double)) {
    r.ok = 0;
    internal_state->nHistory = 0;
  }
  internal_state->history = (double*) calloc(internal_state->nHistory ? internal_state->nHistory : 1, sizeof(double));
  readStateBytes(&r, internal_state->history, internal_state->nHistory * sizeof(double));

  if (r.ok && r.left == 0) {
    long k = setDelayStateWords(fmudata, internal_state->history, internal_state->nHistory, 0);
    r.ok = k >= 0 && setSpatialDistributionStateWords(fmudata, internal_state->history + k, internal_state->nHistory - k, 0) == (long) (internal_state->nHistory - k);
  }
  if (!r.ok || r.left != 0) {
    freeInternalState(comp, internal_state);
    comp->state = model_state_error;
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMU_DESERIALIZE_FN(comp, ": The serialized state does not match size = %zu or this model."), size)
    return fmiXError;
  }

  *FMUstate = (fmiXFMUstate) internal_state;
  return fmiXOK;
}

fmiXStatus FMIX(GetDirectionalDerivativeForInitialization)(fmiXComponent c,
    const fmiXValueReference vUnknown_ref[], size_t nUnknown,
    const fmiXValueReference vKnown_ref[] , size_t nKnown,
    const fmiXReal dvKnown[], fmiXReal dvUnknown[])
{
  ModelInstance *comp = (ModelInstance *)c;
  DATA* fmudata = (DATA *) comp->fmuData;
  threadData_t* td = comp->threadData;

  /***************************************/
  /* This code assumes that the FMU variables are always sorted,
     states first and then derivatives.
     This is true for the actual OMC FMUs.
     The input values references are mapped with mapInputReference2InputNumber
     and mapOutputReference2OutputNumber functions
  */
  /* eval constant part of jacobian */

  int i,j;

  int independent = comp->fmiDerJacInitialization->sizeCols;
  int dependent = comp->fmiDerJacInitialization->sizeRows;

  /* TODO: Evaluate only once for one evaluation of jacobian */
  if (comp->fmiDerJacInitialization->constColEqns != NULL) {
    comp->fmiDerJacInitialization->constColEqns(fmudata, td, comp->fmiDerJacInitialization, NULL);
  }

  /* clear out the seeds */
  for (i = 0; i < independent; i++)
  {
    comp->fmiDerJacInitialization->seedVars[i] = 0;
  }

  for (i = 0; i < nKnown; i++)
  {
    // map the known ValueReferences to an internal index
    int idx = mapValueReference(&omc_fmu_model.initialKnowns, vKnown_ref[i]);
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetDirectionalDerivative input index during initialization"), idx, independent))
      return fmiXError;
    /* Put the supplied value in the seeds */
    comp->fmiDerJacInitialization->seedVars[idx] = dvKnown[i];
  }

  /* Call the Jacobian evaluation function. This function evaluates the whole column of the Jacobian.
   * More efficient code could only evaluate the equations needed for the
   * known variables only */
  setThreadData(comp);
  fmudata->callback->functionJacFMIDERINIT_column(fmudata, td, comp->fmiDerJacInitialization, NULL);

  /* Write the results to dvUnknown array */
  for (i=0;i<nUnknown; i++)
  {
    // map the Unknown ValueReferences to an internal index
    int idx = mapValueReference(&omc_fmu_model.initialUnknowns, vUnknown_ref[i]);
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetDirectionalDerivative output index during initialization"), idx, dependent))
      return fmiXError;
    dvUnknown[i] = comp->fmiDerJacInitialization->resultVars[idx];
  }

  return fmiXOK;
}

/* Time or a parameter: knowns that the dependencies do not list, so the partial
 * derivatives with respect to them are zero (FMI 3.0, ModelStructure). */
static fmiXBoolean isKnownWithoutColumn(const MODEL_DATA *modelData, fmiXValueReference vr)
{
  if (vr == FMI3_TIME_VR) return fmiXTrue;
  return vr >= modelData->nVariablesReal && vr < modelData->nVariablesReal + modelData->nParametersReal;
}

fmiXStatus FMIX(GetDirectionalDerivative)(fmiXComponent c,
    const fmiXValueReference vUnknown_ref[], size_t nUnknown,
    const fmiXValueReference vKnown_ref[] , size_t nKnown,
    const fmiXReal dvKnown[], fmiXReal dvUnknown[])
{
  ModelInstance *comp = (ModelInstance *)c;
  DATA* fmudata = (DATA *) comp->fmuData;
  MODEL_DATA* modelData = (MODEL_DATA*) fmudata->modelData;
  threadData_t* td = comp->threadData;

  int i;

  int independent = modelData->nStates+modelData->nInputVars;
  int dependent = modelData->nStates+modelData->nOutputVars;

  if (invalidState(comp, FMIX_STR(comp, "GetDirectionalDerivative"), DERIVATIVE_ME_STATES, DERIVATIVE_CS_STATES))
    return fmiXError;
  if (!comp->_has_jacobian)
    return unsupportedFunction(comp, FMIX_STR(comp, "GetDirectionalDerivative"));

  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetDirectionalDerivative"))

  if (updateIfNeeded(comp, FMIX_STR(comp, "GetDirectionalDerivative")) != fmiXOK)
    return fmiXError;

  if (model_state_initialization_mode == comp->state)
  {
    // directional derivative in initialization mode
    return FMIX(GetDirectionalDerivativeForInitialization)(c, vUnknown_ref, nUnknown, vKnown_ref, nKnown, dvKnown, dvUnknown);
  }

  /***************************************/
  /* This code assumes that the FMU variables are always sorted,
     states first and then derivatives.
     This is true for the actual OMC FMUs.
     The input values references are mapped with mapInputReference2InputNumber
     and mapOutputReference2OutputNumber functions
  */
  /* eval constant part of jacobian */
  /* TODO: Evaluate only once for one evaluation of jacobian */
  if (comp->fmiDerJac->constColEqns != NULL) {
    comp->fmiDerJac->constColEqns(fmudata, td, comp->fmiDerJac, NULL);
  }

  /* clear out the seeds */
  for (i=0;i<independent; i++) {
    comp->fmiDerJac->seedVars[i]=0;
  }
  for (i=0;i<nKnown; i++) {
    int idx = vKnown_ref[i];
    /* if idx is > nStates it's an input so we need a mapping */
    if (idx >= modelData->nStates){
      idx = mapValueReference(&omc_fmu_model.realInputs, vKnown_ref[i]);
      if (idx < 0 && isKnownWithoutColumn(modelData, vKnown_ref[i]))
        continue;
      idx = idx < 0 ? independent : modelData->nStates + idx;
    }
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetDirectionalDerivative input index"), idx, independent))
      return fmiXError;
    /* Put the supplied value in the seeds */
    comp->fmiDerJac->seedVars[idx]=dvKnown[i];
  }
  /* Call the Jacobian evaluation function. This function evaluates the whole column of the Jacobian.
   * More efficient code could only evaluate the equations needed for the
   * known variables only */
  setThreadData(comp);
  fmudata->callback->functionJacFMIDER_column(fmudata, td, comp->fmiDerJac, NULL);

  /* Write the results to dvUnknown array */
  for (i=0;i<nUnknown; i++) {
    /* derivatives are behind the states */
    int idx = vUnknown_ref[i] - modelData->nStates;
    /* if idx is > nStates it's an output so we need a mapping */
    if (idx >= modelData->nStates){
      idx = mapValueReference(&omc_fmu_model.realOutputs, vUnknown_ref[i]);
      idx = idx < 0 ? dependent : modelData->nStates + idx;
    }
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetDirectionalDerivative output index"), idx, dependent))
      return fmiXError;
    dvUnknown[i] = comp->fmiDerJac->resultVars[idx];
  }
  /***************************************/
  return fmiXOK;
}



/***************************************************
Functions for Model Exchange
****************************************************/
fmiXStatus FMIX(EnterEventMode)(fmiXComponent c)
{
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, FMIX_STR(comp, "EnterEventMode"), model_state_me_event_mode|model_state_me_continuous_time_mode, 0))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_EVENTS, FMIX_STR(comp, "EnterEventMode"))
  comp->state = model_state_me_event_mode;
  comp->fmuData->simulationInfo->needToReThrow = 0;
  comp->_event_found = 0;

  // Reset eventInfo
  comp->eventInfo.newDiscreteStatesNeeded = fmiXFalse;
  comp->eventInfo.terminateSimulation = fmiXFalse;
  comp->eventInfo.nominalsOfContinuousStatesChanged = fmiXFalse;
  comp->eventInfo.valuesOfContinuousStatesChanged = fmiXFalse;
  comp->eventInfo.nextEventTimeDefined = fmiXFalse;
  comp->eventInfo.nextEventTime = 0;

  return fmiXOK;
}

fmiXStatus FMIX(NewDiscreteStates)(fmiXComponent c, EventInfo* eventInfo)
{
  ModelInstance *comp = (ModelInstance *)c;
  double nextSampleEvent = 0;
  fmiXStatus returnValue = fmiXOK;

  if (invalidState(comp, FMIX_STR(comp, "NewDiscreteStates"), model_state_me_event_mode, 0))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "NewDiscreteStates"))

  /* All fields are return values (FMI 2.0.4, section 3.2.2). */
  if (eventInfo) {
    memset(eventInfo, 0, sizeof(EventInfo));
  }
  returnValue = internalEventUpdate(comp, eventInfo);

  return returnValue;
}

fmiXStatus FMIX(EnterContinuousTimeMode)(fmiXComponent c)
{
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, FMIX_STR(comp, "EnterContinuousTimeMode"), model_state_me_event_mode, 0))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "EnterContinuousTimeMode"))
  comp->state = model_state_me_continuous_time_mode;
  return fmiXOK;
}

fmiXStatus internal_CompletedIntegratorStep(fmiXComponent c, const char *func, fmiXBoolean noSetFMUStatePriorToCurrentPoint, fmiXBoolean* enterEventMode, fmiXBoolean* terminateSimulation)
{
  int done=0;
  ModelInstance *comp = (ModelInstance *)c;
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp=threadData->mmc_jumper;

  if (nullPointer(comp, func, "enterEventMode", enterEventMode))
    return fmiXError;
  if (nullPointer(comp, func, "terminateSimulation", terminateSimulation))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, func)

  setThreadData(comp);

  /* try */
  OMC_TRY_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = threadData->simulationJumpBuffer;
    holdAsserts(comp, 1);
    spatialDistributionNeedsHistory(comp->fmuData, TRUE);
    if (comp->fmuData->modelData->nSpatialDistributions > 0)
      comp->fmuData->callback->functionODE(comp->fmuData, threadData);
    evalDAEModeContinuous(comp);
    if (OMC_ERROR_RAISED()) goto completed_step_cleanup;
    comp->fmuData->callback->functionAlgebraics(comp->fmuData, comp->threadData);
    if (OMC_ERROR_RAISED()) goto completed_step_cleanup;
    comp->fmuData->callback->output_function(comp->fmuData, comp->threadData);
    comp->fmuData->callback->function_storeDelayed(comp->fmuData, comp->threadData);
    if (comp->fmuData->callback->function_storeSpatialDistribution(comp->fmuData, threadData)) goto completed_step_cleanup;
    storePreValues(comp->fmuData);
    releaseAsserts(comp);
    *enterEventMode = fmiXFalse;
    *terminateSimulation = fmiXFalse;
    if (comp->fmuData->simulationInfo->needToReThrow)
    {
      /* A held assert() asks for Event Mode. */
      comp->fmuData->simulationInfo->needToReThrow = 0;
      *enterEventMode = fmiXTrue;
      FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "%s: Need to iterate, an assertion was violated at this point!", func)
    }
    /******** check state selection ********/
#if !defined(OMC_NO_STATESELECTION)
    if (stateSelection(comp->fmuData, comp->threadData, 1, 0))
    {
      /* if new set is calculated reinit the solver */
      *enterEventMode = fmiXTrue;
      FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "%s: Need to iterate state values changed!", func)
    }
#endif
    /* TODO: fix the extrapolation in non-linear system
     *       then we can stop to save all variables in
     *       in the whole ringbuffer
     */
    overwriteOldSimulationData(comp->fmuData);
    comp->_need_update = 1;
    done=1;
completed_step_cleanup:
  ;
  /* catch */
  OMC_CATCH_INTERNAL(simulationJumpBuffer)
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); done = 0; }
  threadData->mmc_jumper = old_jmp;
  releaseAsserts(comp);

  if (done) {
    if (comp->_terminate_simulation_requested) {
      comp->_terminate_simulation_requested = 0;
      *terminateSimulation = fmiXTrue;
      FILTERED_LOG(comp, fmiXOK, LOG_EVENTS, "%s: terminate simulation requested by the model.", func)
    }
    return fmiXOK;
  }

  if (spatialDistributionNeedsHistory(comp->fmuData, FALSE)) {
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: spatialDistribution transport history exhausted at an accepted step.", func)
    return fmiXError;
  }
  FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: terminated by an assertion.", func)
  return fmiXError;
}

fmiXStatus FMIX(CompletedIntegratorStep)(fmiXComponent c, fmiXBoolean noSetFMUStatePriorToCurrentPoint, fmiXBoolean* enterEventMode, fmiXBoolean* terminateSimulation)
{
  ModelInstance *comp = (ModelInstance *)c;

  if (invalidState(comp, FMIX_STR(comp, "CompletedIntegratorStep"), model_state_me_continuous_time_mode, 0))
    return fmiXError;

  return internal_CompletedIntegratorStep(c, FMIX_STR(comp, "CompletedIntegratorStep"), noSetFMUStatePriorToCurrentPoint, enterEventMode, terminateSimulation);
}

fmiXStatus FMIX(SetTime)(fmiXComponent c, fmiXReal t)
{
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, FMIX_STR(comp, "SetTime"), SET_TIME_ME_STATES(comp), 0))
    return fmiXError;
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetTime: time=%.16g"), t)
  comp->fmuData->localData[0]->timeValue = t;
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXOK;
}

fmiXStatus internalSetContinuousStates(fmiXComponent c, const fmiXReal x[], size_t nx)
{
  ModelInstance *comp = (ModelInstance *)c;
  int i;
  if (invalidNumber(comp, FMIX_STR(comp, "SetContinuousStates"), "nx", nx, NUMBER_OF_STATES))
    return fmiXError;
  if (nullPointer(comp, FMIX_STR(comp, "SetContinuousStates"), "x[]", x))
    return fmiXError;
  for (i = 0; i < nx; i++) {
    fmiXValueReference vr = omc_fmu_model.vrStates[i];
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetContinuousStates: #r%u# = %.16g"), vr, x[i])
    if (vr >= (fmiXValueReference)NUMBER_OF_REALS || setReal(comp, vr, x[i]) != fmiXOK) {
      return fmiXError;
    }
  }
  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXOK;
}

fmiXStatus FMIX(SetContinuousStates)(fmiXComponent c, const fmiXReal x[], size_t nx)
{
  ModelInstance *comp = (ModelInstance *)c;
  /* According to FMI RC2 specification SetContinuousStates should only be allowed in Continuous-Time Mode.
   * The following code is done only to make the FMUs compatible with Dymola because Dymola is trying to call SetContinuousStates after EnterInitializationMode.
   */
  if (invalidState(comp, FMIX_STR(comp, "SetContinuousStates"), SET_CONTINUOUS_STATES_ME_STATES(comp), 0))
    return fmiXError;

  return internalSetContinuousStates(c, x, nx);
}

fmiXStatus internalGetDerivatives(fmiXComponent c, const char *func, fmiXReal derivatives[], size_t nx)
{
  int i, done=0;
  ModelInstance* comp = (ModelInstance *)c;
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp = threadData->mmc_jumper;
  if (invalidNumber(comp, func, "nx", nx, NUMBER_OF_STATES))
    return fmiXError;
  if (nullPointer(comp, func, "derivatives[]", derivatives))
    return fmiXError;

  setThreadData(comp);
  /* try */
  OMC_TRY_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = threadData->simulationJumpBuffer;

    /* A violated assert() is held, see updateIfNeeded. */
    holdAsserts(comp, (comp->state & (model_state_me_continuous_time_mode | model_state_cs_step_in_progress | model_state_cs_step_complete)) != 0);
    if (comp->_need_update)
    {
      spatialDistributionNeedsHistory(comp->fmuData, TRUE);
      comp->fmuData->callback->functionODE(comp->fmuData, comp->threadData);
      evalDAEModeContinuous(comp);
      if (!OMC_ERROR_RAISED()) overwriteOldSimulationData(comp->fmuData);
    }
    releaseAsserts(comp);

    for (i = 0; i < nx; i++) {
      fmiXValueReference vr = omc_fmu_model.vrStatesDerivatives[i];
      derivatives[i] = getReal(comp, vr);
      FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "%s: #r%u# = %.16g", func, vr, derivatives[i])
    }

    done=1;
  /* catch */
  OMC_CATCH_INTERNAL(simulationJumpBuffer)
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); done = 0; }

  threadData->mmc_jumper = old_jmp;
  releaseAsserts(comp);

  if (done) {
    return fmiXOK;
  }
  if (spatialDistributionNeedsHistory(comp->fmuData, FALSE)) return spatialHistoryError(comp, func);
  FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "%s: terminated by an assertion.", func)
  return fmiXError;
}

fmiXStatus FMIX(GetDerivatives)(fmiXComponent c, fmiXReal derivatives[], size_t nx)
{
  ModelInstance* comp = (ModelInstance *)c;
  if (invalidState(comp, FMIX_STR(comp, "GetDerivatives"), model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error, 0))
    return fmiXError;

  return internalGetDerivatives(c, FMIX_STR(comp, "GetDerivatives"), derivatives, nx);
}

fmiXStatus internalGetEventIndicators(fmiXComponent c, const char *func, fmiXReal eventIndicators[], size_t nx)
{
  int i, done=0;
  ModelInstance *comp = (ModelInstance *)c;
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp = threadData->mmc_jumper;
  if (invalidNumber(comp, func, "nx", nx, NUMBER_OF_EVENT_INDICATORS))
    return fmiXError;

  setThreadData(comp);
  /* try */
  OMC_TRY_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = threadData->simulationJumpBuffer;

    if (nx > 0) {
      /* eval needed equations*/
      /* A violated assert() is held, see updateIfNeeded. */
      holdAsserts(comp, (comp->state & (model_state_me_continuous_time_mode | model_state_cs_step_in_progress | model_state_cs_step_complete)) != 0);
      if (comp->_need_update)
      {
        spatialDistributionNeedsHistory(comp->fmuData, TRUE);
        comp->fmuData->callback->functionODE(comp->fmuData, comp->threadData);
        evalDAEModeContinuous(comp);
        if (!OMC_ERROR_RAISED()) comp->_need_update = 0;
      }
      releaseAsserts(comp);
      comp->fmuData->callback->function_ZeroCrossings(comp->fmuData, comp->threadData, comp->fmuData->simulationInfo->zeroCrossings);
      for (i = 0; i < nx; i++) {
        eventIndicators[i] = comp->fmuData->simulationInfo->zeroCrossings[i];
        FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "%s: z%d = %.16g", func, i, eventIndicators[i])
      }
    }
    done=1;

  /* catch */
  OMC_CATCH_INTERNAL(simulationJumpBuffer)
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); done = 0; }
  threadData->mmc_jumper = old_jmp;
  releaseAsserts(comp);

  if (done) {
    return fmiXOK;
  }
  if (spatialDistributionNeedsHistory(comp->fmuData, FALSE)) return spatialHistoryError(comp, func);
  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, "%s: terminated by an assertion.", func)
  return fmiXError;
}

fmiXStatus FMIX(GetEventIndicators)(fmiXComponent c, fmiXReal eventIndicators[], size_t nx)
{
  ModelInstance *comp = (ModelInstance *)c;
  /* According to FMI RC2 specification GetEventIndicators should only be allowed in Event Mode, Continuous-Time Mode & terminated.
   * The following code is done only to make the FMUs compatible with Dymola because Dymola is trying to call GetEventIndicators after EnterInitializationMode.
   */
  if (invalidState(comp, FMIX_STR(comp, "GetEventIndicators"), model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error, 0))
  /*if (invalidState(comp, FMIX_STR(comp, "GetEventIndicators"), model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error))*/
    return fmiXError;

  return internalGetEventIndicators(c, FMIX_STR(comp, "GetEventIndicators"), eventIndicators, nx);
}

fmiXStatus internalGetContinuousStates(fmiXComponent c, fmiXReal x[], size_t nx)
{
  int i;
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidNumber(comp, FMIX_STR(comp, "GetContinuousStates"), "nx", nx, NUMBER_OF_STATES))
    return fmiXError;
  if (nullPointer(comp, FMIX_STR(comp, "GetContinuousStates"), "states[]", x))
    return fmiXError;
  for (i = 0; i < nx; i++)
  {
    fmiXValueReference vr = omc_fmu_model.vrStates[i];
    x[i] = getReal(comp, vr);
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetContinuousStates: #r%u# = %.16g"), vr, x[i])
  }
  return fmiXOK;
}

fmiXStatus FMIX(GetContinuousStates)(fmiXComponent c, fmiXReal x[], size_t nx)
{
  int i;
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, FMIX_STR(comp, "GetContinuousStates"), model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error, 0))
    return fmiXError;

  return internalGetContinuousStates(c, x, nx);
}

fmiXStatus internalGetNominalsOfContinuousStates(fmiXComponent c, fmiXReal x_nominal[], size_t nx)
{
  int i;
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidNumber(comp, FMIX_STR(comp, "GetNominalsOfContinuousStates"), "nx", nx, NUMBER_OF_STATES))
    return fmiXError;
  if (nullPointer(comp, FMIX_STR(comp, "GetNominalsOfContinuousStates"), "x_nominal[]", x_nominal))
    return fmiXError;
  for (i = 0; i < nx; i++)
  {
    x_nominal[i] = getPositiveNominalFromScalarIdx(comp->fmuData->simulationInfo, comp->fmuData->modelData, VAR_KIND_STATE, i);
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetNominalsOfContinuousStates: x_nominal[%d] = %.16g"), i, x_nominal[i])
  }
  return fmiXOK;
}

fmiXStatus FMIX(GetNominalsOfContinuousStates)(fmiXComponent c, fmiXReal x_nominal[], size_t nx)
{
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, FMIX_STR(comp, "GetNominalsOfContinuousStates"), GET_NOMINALS_ME_STATES(comp), 0))
    return fmiXError;

  return internalGetNominalsOfContinuousStates(c, x_nominal, nx);
}

/***************************************************
Functions for Co-Simulation
****************************************************/
fmiXStatus FMIX(SetRealInputDerivatives)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXInteger order[], const fmiXReal value[])
{
  /* Variables */
  int i;
  int mappedIndex;
  ModelInstance *comp = (ModelInstance*)c;

  /* Check for valid call sequence */
  if (invalidState(comp, FMIX_STR(comp, "SetRealInputDerivatives"), 0, model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "SetRealInputDerivatives"), "vr[]", vr))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "SetRealInputDerivatives"), "value[]", value))
    return fmiXError;

  FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetRealInputDerivatives: nvr = %zu"), nvr)

  if (NUMBER_OF_REAL_INPUTS > 0) {
    for (i = 0; i < nvr; i++)
    {
      if (order[i] > 1) // currently first order derivative is supported
        return fmiXError;
      if (vrOutOfRange(comp, FMIX_STR(comp, "SetRealInputDerivatives"), vr[i], NUMBER_OF_REALS))
        return fmiXError;
      // check valueReference is an input of type Real
      mappedIndex = mapValueReference(&omc_fmu_model.realInputs, vr[i]);
      if (mappedIndex == -1)
        return fmiXError;
      comp->input_real_derivative[mappedIndex] = value[i]; // store the values in an external array
      FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "SetRealInputDerivatives: #r%u# = %.16g"), vr[i], value[i])
    }
  }

  comp->_need_update = 1;
  DAE_MODE_CHANGED(comp);
  return fmiXOK;
}

fmiXStatus FMIX(GetRealOutputDerivatives)(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXInteger order[], fmiXReal value[])
{
  /* Variables */
  int i;
  ModelInstance *comp = (ModelInstance*)c;

  /* Check for valid call sequence */
  if (invalidState(comp, FMIX_STR(comp, "GetRealOutputDerivatives"), 0, GET_OUTPUT_DERIVATIVES_CS_STATES))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetRealOutputDerivatives"), "vr[]", vr))
    return fmiXError;
  if (nvr > 0 && nullPointer(comp, FMIX_STR(comp, "GetRealOutputDerivatives"), "value[]", value))
    return fmiXError;

  if (NUMBER_OF_REALS == 0)
    return fmiXOK;
  if (updateIfNeeded(comp, FMIX_STR(comp, "GetRealOutputDerivatives")) != fmiXOK)
    return fmiXError;

  for (i = 0; i < nvr; i++)
  {
    if (vrOutOfRange(comp, FMIX_STR(comp, "GetRealOutputDerivatives"), vr[i], NUMBER_OF_REALS)) {
      return fmiXError;
    }
    int mappedVR = mapValueReference(&omc_fmu_model.outputDerivatives, vr[i]);
    if (mappedVR < 0) {
      FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMIX_STR(comp, "GetRealOutputDerivatives: #r%u# is not an output with a derivative."), vr[i])
      return fmiXError;
    }
    value[i] = getReal(comp, mappedVR);
    FILTERED_LOG(comp, fmiXOK, LOG_FMIX_CALL, FMIX_STR(comp, "GetRealOutputDerivatives: #r%u# = %.16g"), vr[i], value[i])
  }
  return fmiXOK;
}

#ifdef OMC_FMI_CO_SIMULATION
/**
 * @brief Internal Co-Simulation step, called from fmi2DoStep and fmi3DoStep.
 *
 * Compute time step to next communication point with explicit Euler or CVODE.
 *
 * When @p eventModeUsed and @p earlyReturnAllowed are both true (FMI 3.0
 * Co-Simulation with Event Mode), the step stops at the first encountered event
 * (state event, time event or state-selection event) and reports it through
 * @p eventEncountered / @p earlyReturn / @p lastSuccessfulTime instead of
 * resolving it internally. The master is then expected to call
 * fmi3EnterEventMode / fmi3UpdateDiscreteStates / fmi3EnterStepMode and resume
 * with a new step from @p lastSuccessfulTime. Otherwise events are handled
 * internally (FMI 2.0 behaviour) and the step always advances to the
 * communication point.
 *
 * @param c                                  FMU component instance.
 * @param currentCommunicationPoint          Current communication point of the master algorithm.
 * @param communicationStepSize              Communication step size.
 * @param noSetFMUStatePriorToCurrentPoint   Unused.
 * @param eventModeUsed                      True if the importer uses FMI 3.0 Co-Simulation Event Mode for this instance.
 * @param earlyReturnAllowed                 True if the master allows the step to return early on a deferred event; only relevant when @p eventModeUsed is true.
 * @param eventEncountered                   Output, may be NULL. Set to fmiXTrue if an event was encountered and deferred to the master.
 * @param terminateSimulationOut             Output, may be NULL. Set to fmiXTrue if the simulation should terminate.
 * @param earlyReturn                        Output, may be NULL. Set to fmiXTrue if the step returned before reaching the requested communication point due to a deferred event.
 * @param lastSuccessfulTime                 Output, may be NULL. Simulation time actually reached by this step.
 * @return fmiXStatus                        Returns fmiXOK if the step (or partial step up to a deferred event) completed successfully, fmiXError/fmiXFatal otherwise.
 */
static fmiXStatus doStepInternal(ModelInstance* c, fmiXReal currentCommunicationPoint,
    fmiXReal communicationStepSize, fmiXBoolean noSetFMUStatePriorToCurrentPoint,
    fmiXBoolean eventModeUsed, fmiXBoolean earlyReturnAllowed,
    fmiXBoolean* eventEncountered, fmiXBoolean* terminateSimulationOut,
    fmiXBoolean* earlyReturn, fmiXReal* lastSuccessfulTime)
{
  ModelInstance *comp = (ModelInstance *)c;
  threadData_t *threadData = comp->threadData;
  jmp_buf *old_jmp = threadData->mmc_jumper;
  int i;
  int flag;
  int done = 0;
  fmiXBoolean ev = fmiXFalse;   /* event encountered and deferred to the master */
  fmiXBoolean term = fmiXFalse; /* simulation terminated by an internal event */

  fmiXStatus status = fmiXOK;
  fmiXReal* states = comp->states;
  fmiXReal* states_der = comp->states_der;
  fmiXReal* realInputDerivatives = comp->input_real_start;
  const OMC_FMU_VR_MAP *inputs = &omc_fmu_model.realInputs;
  fmiXReal t = comp->fmuData->localData[0]->timeValue;
  fmiXReal tNext, tEnd;

  EventInfo eventInfo;

  if (eventEncountered)       *eventEncountered = fmiXFalse;
  if (terminateSimulationOut) *terminateSimulationOut = fmiXFalse;
  if (earlyReturn)            *earlyReturn = fmiXFalse;
  if (lastSuccessfulTime)     *lastSuccessfulTime = currentCommunicationPoint + communicationStepSize;

  if (invalidState(comp, FMIX_STR(comp, "DoStep"), 0, model_state_cs_step_complete))
    return fmiXError;

  tEnd = currentCommunicationPoint + communicationStepSize;
  if (comp->stopTimeDefined && tEnd > comp->stopTime)
  {
    /* The sum of the two arguments can round one ulp past the stop time. */
    if (tEnd > nextafter(comp->stopTime, INFINITY))
    {
      FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, "DoStep: The step from %.16g with size %.16g ends %.16g after the stop time %.16g.",
                   currentCommunicationPoint, communicationStepSize, tEnd - comp->stopTime, comp->stopTime)
      return fmiXError;
    }
    tEnd = comp->stopTime;
  }

  setThreadData(comp);

  /* try */
  OMC_TRY_INTERNAL(simulationJumpBuffer)
    threadData->mmc_jumper = threadData->simulationJumpBuffer;

  spatialDistributionNeedsHistory(comp->fmuData, TRUE);
  eventInfo.newDiscreteStatesNeeded           = fmiXFalse;
  eventInfo.terminateSimulation               = fmiXFalse;
  eventInfo.nominalsOfContinuousStatesChanged = fmiXFalse;
  eventInfo.valuesOfContinuousStatesChanged   = fmiXTrue;
  eventInfo.nextEventTimeDefined              = comp->eventInfo.nextEventTimeDefined;
  eventInfo.nextEventTime                     = comp->eventInfo.nextEventTime;

  comp->fmuData->localData[0]->timeValue = currentCommunicationPoint;

  // copy the input values
  for (i = 0; i < inputs->size; i++)
  {
    realInputDerivatives[inputs->values[i]] = getReal(comp, inputs->vrs[i]);
  }

  if (comp->_step_event || comp->_tunable_dirty || comp->_tunable_applied) {
    status = internalEventIteration(c, &eventInfo);
    if (eventInfo.terminateSimulation) {
      term = fmiXTrue;
      done = 1;
      goto doStep_cleanup;
    }
    if (status != fmiXOK) goto doStep_cleanup;
    if (comp->_tunable_applied || comp->_event_found) {
      comp->_tunable_applied = 0;
      comp->solverInfo->didEventStep = 1;
    }
  }

  /* Integration loop: a solver step and simulationUpdate, as in the simulation */
  while (status == fmiXOK && comp->fmuData->localData[0]->timeValue < tEnd)
  {
    DATA *data = comp->fmuData;
    SOLVER_INFO *solverInfo = comp->solverInfo;
    fire_timer_t syncRet;
    int eventType;

    // set the real Inputs with output_derivative values
    for (i = 0; i < inputs->size; i++)
    {
      int mappedIndex = inputs->values[i];
      double dt = data->localData[0]->timeValue - t;
      double new_input_value = realInputDerivatives[mappedIndex] + comp->input_real_derivative[mappedIndex] * dt;
      if (setReal(comp, inputs->vrs[i], new_input_value) != fmiXOK)
      {
        status = fmiXError;
        goto doStep_cleanup;
      }
    }

    if (NUMBER_OF_STATES > 0) {
      status = internalGetDerivatives(c, FMIX_STR(comp, "DoStep"), states_der, NUMBER_OF_STATES);
      if (status != fmiXOK) goto doStep_cleanup;

      status = internalGetContinuousStates(c, states, NUMBER_OF_STATES);
      if (status != fmiXOK) goto doStep_cleanup;
    }

    solverInfo->currentTime = data->localData[0]->timeValue;
    solverInfo->currentStepSize = tEnd - solverInfo->currentTime;
    checkForSynchronous(data, solverInfo);
    checkForSampleEvent(data, solverInfo);
    tNext = solverInfo->currentTime + solverInfo->currentStepSize;
    storeOldValues(data);

    switch(solverInfo->solverMethod)
    {
      case S_EULER:
        for (i = 0; i < NUMBER_OF_STATES; i++)
        {
          states[i] = states[i] + (tNext - data->localData[0]->timeValue) * states_der[i];
        }
        break;
      case S_CVODE:
        flag = cvode_solver_step(data, threadData, solverInfo);
        memcpy(states, data->localData[0]->realVars, NUMBER_OF_STATES * sizeof(fmiXReal));
        if (flag != 0)
        {
          FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "DoStep: CVODE integrator step failed with flag %d at time %.15g."), flag, solverInfo->currentTime)
          status = fmiXFatal;
          goto doStep_cleanup;
        }
        /* CVODE stopped at a root of the event indicators */
        if (solverInfo->currentTime < tNext)
        {
          tNext = solverInfo->currentTime;
        }
        break;
      case S_IDA:
#ifdef OMC_FMI_HAVE_IDA
        flag = ida_solver_step(data, threadData, solverInfo);
        memcpy(states, data->localData[0]->realVars, NUMBER_OF_STATES * sizeof(fmiXReal));
        if (flag != 0)
        {
          FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "DoStep: IDA integrator step failed with flag %d at time %.15g."), flag, solverInfo->currentTime)
          status = fmiXFatal;
          goto doStep_cleanup;
        }
        /* IDA stopped at a root of the event indicators */
        if (solverInfo->currentTime < tNext)
        {
          tNext = solverInfo->currentTime;
        }
#else
        FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "DoStep: FMU not compiled with SUNDIALS IDA but solver IDA selected."))
        status = fmiXFatal;
        goto doStep_cleanup;
#endif /* OMC_FMI_HAVE_IDA */
        break;
      default:
        FILTERED_LOG(comp, fmiXFatal, LOG_STATUSFATAL, FMIX_STR(comp, "DoStep: Unknown solver method %d."), solverInfo->solverMethod)
        status = fmiXFatal;
        goto doStep_cleanup;
    }

    // update time
    data->localData[0]->timeValue = tNext;
    solverInfo->currentTime = tNext;
    DAE_MODE_CHANGED(comp);

    // set the real Inputs with output_derivative values
    for (i = 0; i < inputs->size; i++)
    {
      int mappedIndex = inputs->values[i];
      double dt = data->localData[0]->timeValue - t;
      double new_input_value = realInputDerivatives[mappedIndex] + comp->input_real_derivative[mappedIndex] * dt;
      if (setReal(comp, inputs->vrs[i], new_input_value) != fmiXOK)
      {
        status = fmiXError;
        goto doStep_cleanup;
      }
    }

    /* set the continuous states */
    if (NUMBER_OF_STATES > 0) {
      status = internalSetContinuousStates(c, states, NUMBER_OF_STATES);
      if (status != fmiXOK) goto doStep_cleanup;
    }

    syncRet = simulationUpdateStart(data, threadData, solverInfo, &eventType);
    if (OMC_ERROR_RAISED()) goto doStep_cleanup;

    if ((eventType > 0 || syncRet == TIMER_FIRED_EVENT) && eventModeUsed &&
        (earlyReturnAllowed || data->localData[0]->timeValue >= tEnd))
    {
      /* FMI 3.0 Co-Simulation with Event Mode: the importer handles the event
         in Event Mode. An event inside the step is only left to it if it
         allows an early return. */
      listClear(solverInfo->eventLst);
      data->simulationInfo->sampleActivated = 0;
      data->simulationInfo->noThrowAsserts = 0;
      data->simulationInfo->needToReThrow = 0;
      comp->_held_assert[0] = '\0';
      ev = fmiXTrue;
      FILTERED_LOG(comp, fmiXOK, LOG_EVENTS, FMIX_STR(comp, "DoStep: event encountered at %g, deferring to the master"), data->localData[0]->timeValue)
      break;
    }

    simulationUpdateEvents(data, threadData, solverInfo, syncRet, eventType);
    data->simulationInfo->needToReThrow = 0;
    comp->_held_assert[0] = '\0';
    comp->_need_update = 1;
    if (comp->_terminate_simulation_requested) {
      comp->_terminate_simulation_requested = 0;
      term = fmiXTrue;
      break;
    }
  }

  comp->eventInfo.nextEventTimeDefined = eventInfo.nextEventTimeDefined;
  comp->eventInfo.nextEventTime = eventInfo.nextEventTime;
  done = 1;

  /* catch */
  OMC_CATCH_INTERNAL(simulationJumpBuffer)

doStep_cleanup:
  if (OMC_ERROR_RAISED()) { OMC_ERROR_CLEAR(); done = 0; }
  threadData->mmc_jumper = old_jmp;

  if ((!done || status >= fmiXError) && spatialDistributionNeedsHistory(comp->fmuData, 0)) {
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMIX_STR(comp, "DoStep: spatialDistribution transport history exhausted at time %.15g. Restart the simulation with smaller communication steps."),
                 comp->fmuData->localData[0]->timeValue)
  }

  if (!done && status == fmiXOK)
  {
    if (comp->_held_assert[0]) {
      logRuntimeMessage(comp, fmiXError, LOG_STATUSERROR, omc_dummyFileInfo, comp->_held_assert);
      comp->_held_assert[0] = '\0';
    }
    FILTERED_LOG(comp, fmiXError, LOG_STATUSERROR, FMIX_STR(comp, "DoStep: terminated by an assertion."))
    status = fmiXError;
  }

  if (status <= fmiXWarning)
  {
    fmiXReal reached = comp->fmuData->localData[0]->timeValue;
    if (lastSuccessfulTime)     *lastSuccessfulTime = reached;
    if (eventEncountered)       *eventEncountered = ev;
    if (terminateSimulationOut) *terminateSimulationOut = term;
    /* An early return happened when the step stopped (for an event) before the
       requested communication point. */
    if (earlyReturn)            *earlyReturn = (ev && reached < tEnd) ? fmiXTrue : fmiXFalse;
  }

  return status;
}

const OMC_FMU_CO_SIMULATION omc_fmu_co_simulation = {
  fmuInitializeSolverData,
  fmuDeInitializeSolverData,
  fmuSetSolverNominals,
  doStepInternal
};
#endif /* OMC_FMI_CO_SIMULATION */
