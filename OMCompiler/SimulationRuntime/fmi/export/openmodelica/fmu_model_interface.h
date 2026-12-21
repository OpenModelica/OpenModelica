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
 * The model instance that the FMI 2.0 and FMI 3.0 interfaces share
 * (fmu_model_interface.c): fmu2_model_interface.c and fmu3_model_interface.c
 * are the C APIs of the two versions on top of it.
 */

#ifndef OMC_FMU_MODEL_INTERFACE_H
#define OMC_FMU_MODEL_INTERFACE_H

#include "fmi2FunctionTypes.h"
#include "fmi3FunctionTypes.h"
#include "../simulation_data.h"
#include "../simulation/solver/solver_main.h"
#include "../util/omc_fmu_paramdeps.h"
#include "fmu_model.h"

#ifdef __cplusplus
extern "C" {
#endif

/* make sure all compiler use the same alignment policies for structures */
#if defined _MSC_VER || defined __GNUC__
#pragma pack(push,8)
#endif

/* An FMI 3.0 Model Exchange instance of a --daeMode model serves fmi-ls-dae. */
#ifdef OMC_FMI_DAE_MODE
#define OMC_FMI_LS_DAE 1
#endif

// categories of logging supported by model.
// Value is the index in logCategories of a ModelInstance.
#define LOG_EVENTS                      0
#define LOG_SINGULARLINEARSYSTEMS       1
#define LOG_NONLINEARSYSTEMS            2
#define LOG_DYNAMICSTATESELECTION       3
#define LOG_STATUSWARNING               4
#define LOG_STATUSDISCARD               5
#define LOG_STATUSERROR                 6
#define LOG_STATUSFATAL                 7
#define LOG_STATUSPENDING               8
#define LOG_ALL                         9
#define LOG_FMIX_CALL                   10 /* logFmi2Call or logFmi3Call */

#define NUMBER_OF_CATEGORIES 11

typedef enum {
  model_state_start_end               = 1<<0,  /* ME and CS */
  model_state_instantiated            = 1<<1,  /* ME and CS */
  model_state_initialization_mode     = 1<<2,  /* ME and CS */
  model_state_cs_step_complete        = 1<<3,  /* CS only */
  model_state_cs_step_in_progress     = 1<<4,  /* CS only */
  model_state_cs_step_failed          = 1<<5,  /* CS only */
  model_state_cs_step_canceled        = 1<<6,  /* CS only */
  model_state_me_event_mode           = 1<<7,  /* ME only */
  model_state_me_continuous_time_mode = 1<<8,  /* ME only */
  model_state_terminated              = 1<<9,  /* ME and CS */
  model_state_error                   = 1<<10, /* ME and CS */
  model_state_fatal                   = 1<<11, /* ME and CS */
  model_state_configuration_mode      = 1<<12, /* ME and CS, FMI 3.0 Configuration Mode */
  model_state_cs_event_mode           = 1<<13  /* CS only, FMI 3.0 Event Mode */
} ModelState;

/* The values of fmi2Type. */
typedef enum {
  OMC_ME = 0,   /* Model Exchange */
  OMC_CS = 1    /* Co-Simulation */
} OMC_FmuType;

/* The types of the shared interface. Status, Real, Integer, String and value
 * reference have the same values in FMI 2.0 and 3.0; Boolean is fmi2Boolean
 * and Byte is fmi2Byte. */
typedef int fmiXStatus;
enum {
  fmiXOK,
  fmiXWarning,
  fmiXDiscard,
  fmiXError,
  fmiXFatal
};
typedef double fmiXReal;
typedef int fmiXInteger;
typedef int fmiXBoolean;
typedef const char* fmiXString;
typedef char fmiXByte;
typedef unsigned int fmiXValueReference;
typedef void* fmiXFMUstate;
#define fmiXTrue 1
#define fmiXFalse 0

/* The fields of fmi2EventInfo, and what fmi3UpdateDiscreteStates reports. */
typedef struct {
  fmiXBoolean newDiscreteStatesNeeded;
  fmiXBoolean terminateSimulation;
  fmiXBoolean nominalsOfContinuousStatesChanged;
  fmiXBoolean valuesOfContinuousStatesChanged;
  fmiXBoolean nextEventTimeDefined;
  fmiXReal nextEventTime;
} EventInfo;

typedef struct {
  int fmiVersion;                   /* 2 or 3 */
  fmiXString instanceName;
  OMC_FmuType type;
  fmiXString GUID;
  fmi2CallbackLogger logger;        /* FMI 2.0 */
  fmi2ComponentEnvironment componentEnvironment;
  fmi3LogMessageCallback logMessage; /* FMI 3.0 */
  fmi3InstanceEnvironment instanceEnvironment;
  fmiXBoolean logCategories[NUMBER_OF_CATEGORIES];
  ModelState state;
  EventInfo eventInfo;
  SOLVER_INFO* solverInfo;

  DATA* fmuData;
  threadData_t *threadData;
  fmiXBoolean toleranceDefined;
  fmiXReal tolerance;
  fmiXReal startTime;
  fmiXBoolean stopTimeDefined;
  fmiXReal stopTime;

  int _need_update;
  int _held_assert_logged;
  char _held_assert[2048];   /* the first held assert() not yet settled */
  int _event_found;
  int _terminate_simulation_requested;
  fmiXBoolean terminated;
  fmiXReal lastSuccessfulTime;
  int _has_jacobian;
  int _has_jacobian_intialization;
  JACOBIAN* fmiDerJac;
  JACOBIAN* fmiDerJacInitialization;
  /* Adjoint (transposed) counterpart of fmiDerJac, used by fmi3GetAdjointDerivative.
   * Only available for models compiled with the new (NB) backend, which is the
   * only backend that generates the symbolic adjoint (vector-Jacobian product)
   * code needed here; the old backend never sets initialPartialFMIDERADJ. */
  int _has_jacobian_adjoint;
  JACOBIAN* fmiDerJacAdj;

  fmiXReal* states;
  fmiXReal* states_der;
  fmiXReal* input_real_derivative;
  fmiXReal* input_real_start;       /* CS: the Real inputs at the start of the step */

  OMC_FMU_PARAMDEPS* paramDeps;
  unsigned char* slotDirty;         /* tunable parameters set since the last update, and what depends on them */
  unsigned char* slotSetBeforeInit; /* set by the importer before the end of initialization */
  unsigned char* eqMask;
  int _tunable_dirty;
  int _tunable_applied;
  int _event_mode_used;            /* CS: the importer uses Event Mode */
  int _step_event;                 /* CS: the next step starts with an event update */

  /* fmi-ls-dae */
  fmiXBoolean daeMode;              /* the importer sets der(x) and the algebraic variables */
  int daeSolved;                    /* ODE mode: der(x) and the algebraic variables solved at this point */
  struct NONLINEAR_SYSTEM_DATA* daeNLS; /* ODE mode: F = 0 in der(x) and z, see initDAEModeExplicitNLS */

  struct OpenModelicaGeneratedFunctionCallbacks* callbacks;
} ModelInstance;

typedef ModelInstance* fmiXComponent;

typedef struct {
  ModelState mode;
  RINGBUFFER* simulationData;
  modelica_real* realParameter;
  modelica_integer* integerParameter;
  modelica_boolean* booleanParameter;
  modelica_string* stringParameter;
  /* delay() and spatialDistribution() histories, see delayStateWords */
  double* history;
  size_t nHistory;
} INTERNAL_FMU_STATE;

/* The name of a function or message of the version of the instance. */
#define FMIX_VERSIONED(comp, fmi2, fmi3) ((comp)->fmiVersion == 2 ? (fmi2) : (fmi3))
#define FMIX_STR(comp, name) FMIX_VERSIONED(comp, "fmi2" name, "fmi3" name)

/* The states in which a call is allowed. FMI 3.0 narrowed some of them; the
 * states that only FMI 3.0 has do not occur in an FMI 2.0 instance. */
#define CONFIGURATION_MODE_STATE model_state_configuration_mode
#define CS_EVENT_MODE_STATE model_state_cs_event_mode
#define SET_DISCRETE_ME_STATES (model_state_instantiated|model_state_initialization_mode|model_state_me_event_mode)
#define SET_DISCRETE_CS_STATES (model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete|model_state_cs_event_mode)
#define FMU_STATE_ME_STATES (model_state_instantiated|model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error)
/* FMI 3.0.2, 2.3.1: after fmi3Error the FMU is in Terminated, where the FMU state calls are allowed. */
#define FMU_STATE_CS_STATES(comp) FMIX_VERSIONED(comp, \
  model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete|model_state_cs_step_failed|model_state_cs_step_canceled|model_state_terminated|model_state_error, \
  model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete|model_state_cs_event_mode|model_state_terminated|model_state_error)
/* FMI 3.0 returns the start values, or what was set, in Instantiated
   (modelica/fmi-standard#2174, after 3.0.2). */
#define GET_INSTANTIATED_STATE(comp) FMIX_VERSIONED(comp, 0, model_state_instantiated)
#define SET_TIME_ME_STATES(comp) FMIX_VERSIONED(comp, model_state_me_event_mode|model_state_me_continuous_time_mode, model_state_me_continuous_time_mode)
#define SET_CONTINUOUS_STATES_ME_STATES(comp) FMIX_VERSIONED(comp, \
  model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode, \
  model_state_me_continuous_time_mode)
#define GET_NOMINALS_ME_STATES(comp) FMIX_VERSIONED(comp, \
  model_state_instantiated|model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error, \
  model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error)

/* The directional and adjoint derivatives, and fmi3Get{VariableType} after Instantiated. */
#define DERIVATIVE_ME_STATES (model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode|model_state_terminated|model_state_error)
#define DERIVATIVE_CS_STATES (model_state_initialization_mode|model_state_cs_step_complete|CS_EVENT_MODE_STATE|model_state_cs_step_failed|model_state_cs_step_canceled|model_state_terminated|model_state_error)
#define GET_ME_STATES(comp) (GET_INSTANTIATED_STATE(comp)|DERIVATIVE_ME_STATES)
#define GET_CS_STATES(comp) (GET_INSTANTIATED_STATE(comp)|DERIVATIVE_CS_STATES)
#define SET_REAL_ME_STATES (model_state_instantiated|model_state_initialization_mode|model_state_me_event_mode|model_state_me_continuous_time_mode)
#define SET_REAL_CS_STATES (model_state_instantiated|model_state_initialization_mode|model_state_cs_step_complete|CS_EVENT_MODE_STATE)
#define GET_OUTPUT_DERIVATIVES_CS_STATES (model_state_cs_step_complete|model_state_cs_step_failed|model_state_cs_step_canceled|model_state_terminated|model_state_error)

const char* logCategoryName(ModelInstance *comp, int categoryIndex);
fmiXBoolean isCategoryLogged(ModelInstance *comp, int categoryIndex);

/* Format a printf-style message and forward it to the FMI 3.0 log callback. */
void omc_fmi3_logMessage(ModelInstance* comp, fmi3Status status, int categoryIndex, const char* message, ...);
/* Same, but for a raw callback when no ModelInstance exists yet (instantiation). */
void omc_fmi3_logCallback(fmi3LogMessageCallback logMessage, fmi3InstanceEnvironment instanceEnvironment,
    fmi3Status status, const char* category, const char* message, ...);

/* A message that is always sent. FMI 2.0 formats it in the logger.
   The format is part of ...: C17 forbids an empty ... */
#define FMIX_LOG(comp, status, categoryIndex, ...) do { \
    if ((comp)->fmiVersion == 2) { \
      (comp)->logger((comp)->componentEnvironment, (comp)->instanceName, (fmi2Status)(status), \
          logCategoryName(comp, categoryIndex), __VA_ARGS__); \
    } else { \
      omc_fmi3_logMessage(comp, (fmi3Status)(status), categoryIndex, __VA_ARGS__); \
    } \
  } while (0)

/**
 * @brief Logs a message if its category is active.
 *
 * Prevents evaluation of arguments if logging category is disabled.
 *
 * @param instance        FMU instance.
 * @param status          fmiXStatus.
 * @param categoryIndex   Category name index, see logCategoryName.
 * @param ...             Pointer to null-terminated format string to log,
 *                        followed by the arguments specifying data to log.
 */
#define FILTERED_LOG(instance, status, categoryIndex, ...) if (isCategoryLogged(instance, categoryIndex)) { \
    FMIX_LOG(instance, status, categoryIndex, __VA_ARGS__); }

/* The interface. The FMI 2.0 and 3.0 C APIs check the arguments of their own
 * version and call these. */
ModelInstance* omcInstantiate(int fmiVersion, fmiXString instanceName, OMC_FmuType fmuType, fmiXString fmuGUID, fmiXString fmuResourceLocation,
    fmi2CallbackLogger logger, fmi3LogMessageCallback logMessage, void* environment, fmiXBoolean visible, fmiXBoolean loggingOn);
fmiXStatus omcSetDebugLogging(fmiXComponent c, fmiXBoolean loggingOn, size_t nCategories, const fmiXString categories[]);
void omcFreeInstance(fmiXComponent c);
fmiXStatus omcSetupExperiment(fmiXComponent c, fmiXBoolean toleranceDefined, fmiXReal tolerance, fmiXReal startTime, fmiXBoolean stopTimeDefined, fmiXReal stopTime);
fmiXStatus omcEnterInitializationMode(fmiXComponent c);
fmiXStatus omcExitInitializationMode(fmiXComponent c);
fmiXStatus omcTerminate(fmiXComponent c);
fmiXStatus omcReset(fmiXComponent c);
fmiXStatus omcGetReal(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXReal value[]);
fmiXStatus omcGetInteger(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXInteger value[]);
fmiXStatus omcGetBoolean(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXBoolean value[]);
fmiXStatus omcGetString(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, fmiXString value[]);
fmiXStatus omcSetReal(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXReal value[]);
fmiXStatus omcSetInteger(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXInteger value[]);
fmiXStatus omcSetBoolean(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXBoolean value[]);
fmiXStatus omcSetString(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXString value[]);
fmiXStatus omcFreeFMUstate(fmiXComponent c, fmiXFMUstate* FMUstate);
fmiXStatus omcGetFMUstate(fmiXComponent c, fmiXFMUstate* FMUstate);
fmiXStatus omcSetFMUstate(fmiXComponent c, fmiXFMUstate FMUstate);
fmiXStatus omcSerializedFMUstateSize(fmiXComponent c, fmiXFMUstate FMUstate, size_t *size);
fmiXStatus omcSerializeFMUstate(fmiXComponent c, fmiXFMUstate FMUstate, fmiXByte serializedState[], size_t size);
fmiXStatus omcDeSerializeFMUstate(fmiXComponent c, const fmiXByte serializedState[], size_t size, fmiXFMUstate* FMUstate);
fmiXStatus omcGetDirectionalDerivativeForInitialization(fmiXComponent c, const fmiXValueReference vUnknown_ref[], size_t nUnknown, const fmiXValueReference vKnown_ref[], size_t nKnown, const fmiXReal dvKnown[], fmiXReal dvUnknown[]);
fmiXStatus omcGetDirectionalDerivative(fmiXComponent c, const fmiXValueReference vUnknown_ref[], size_t nUnknown, const fmiXValueReference vKnown_ref[], size_t nKnown, const fmiXReal dvKnown[], fmiXReal dvUnknown[]);
fmiXStatus omcEnterEventMode(fmiXComponent c);
fmiXStatus omcNewDiscreteStates(fmiXComponent c, EventInfo* eventInfo);
fmiXStatus omcEnterContinuousTimeMode(fmiXComponent c);
fmiXStatus omcCompletedIntegratorStep(fmiXComponent c, fmiXBoolean noSetFMUStatePriorToCurrentPoint, fmiXBoolean* enterEventMode, fmiXBoolean* terminateSimulation);
fmiXStatus omcSetTime(fmiXComponent c, fmiXReal t);
fmiXStatus omcSetContinuousStates(fmiXComponent c, const fmiXReal x[], size_t nx);
fmiXStatus omcGetDerivatives(fmiXComponent c, fmiXReal derivatives[], size_t nx);
fmiXStatus omcGetEventIndicators(fmiXComponent c, fmiXReal eventIndicators[], size_t nx);
fmiXStatus omcGetContinuousStates(fmiXComponent c, fmiXReal x[], size_t nx);
fmiXStatus omcGetNominalsOfContinuousStates(fmiXComponent c, fmiXReal x_nominal[], size_t nx);
fmiXStatus omcSetRealInputDerivatives(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXInteger order[], const fmiXReal value[]);
fmiXStatus omcGetRealOutputDerivatives(fmiXComponent c, const fmiXValueReference vr[], size_t nvr, const fmiXInteger order[], fmiXReal value[]);

/* What the C APIs share of the checks and of the Co-Simulation step. */
fmiXBoolean invalidState(ModelInstance *comp, const char *func, int meStates, int csStates);
fmiXBoolean nullPointer(ModelInstance* comp, const char *func, const char *arg, const void *p);
fmiXBoolean vrOutOfRange(ModelInstance *comp, const char *func, fmiXValueReference vr, int end);
fmiXStatus unsupportedFunction(ModelInstance *comp, const char *func);
int mapValueReference(const OMC_FMU_VR_MAP *map, fmiXValueReference vr);
void setThreadData(ModelInstance* comp);
fmiXStatus updateIfNeeded(ModelInstance *comp, const char *func);
fmiXStatus internalEventUpdate(fmiXComponent c, EventInfo* eventInfo);
fmiXStatus internalGetEventIndicators(fmiXComponent c, const char *func, fmiXReal eventIndicators[], size_t nx);
fmiXStatus internalGetDAEResidual(ModelInstance *comp, long i, fmiXReal *value);

struct OMC_FMU_CO_SIMULATION {
  int (*initializeSolver)(ModelInstance* comp);
  int (*freeSolver)(ModelInstance* comp);
  void (*setSolverNominals)(ModelInstance* comp);
  fmiXStatus (*doStep)(ModelInstance* c, fmiXReal currentCommunicationPoint,
      fmiXReal communicationStepSize, fmiXBoolean noSetFMUStatePriorToCurrentPoint,
      fmiXBoolean eventModeUsed, fmiXBoolean earlyReturnAllowed,
      fmiXBoolean* eventEncountered, fmiXBoolean* terminateSimulationOut,
      fmiXBoolean* earlyReturn, fmiXReal* lastSuccessfulTime);
};

/* reset alignment policy to the one set before reading this file */
#if defined _MSC_VER || defined __GNUC__
#pragma pack(pop)
#endif

#ifdef __cplusplus
}
#endif

#endif
