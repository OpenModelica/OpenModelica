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
 * The FMI 2.0 C API on the model interface that it shares with FMI 3.0
 * (fmu_model_interface.c).
 */

#include "fmu2_dummy_model_defines.h" // get's replaced in SimCodeMain.mo
#include "fmi2Functions.h"
#include "fmu_model_interface.h"

fmi2Component fmi2Instantiate(fmi2String instanceName, fmi2Type fmuType, fmi2String fmuGUID, fmi2String fmuResourceLocation,
    const fmi2CallbackFunctions* functions, fmi2Boolean visible, fmi2Boolean loggingOn)
{
  if (!functions || !functions->logger) {
    return NULL;
  }
  return omcInstantiate(2, instanceName, (OMC_FmuType)fmuType, fmuGUID, fmuResourceLocation, functions->logger, NULL,
                        functions->componentEnvironment, visible, loggingOn);
}

fmi2Status fmi2SetDebugLogging(fmi2Component c, fmi2Boolean loggingOn, size_t nCategories, const fmi2String categories[])
{
  return (fmi2Status)omcSetDebugLogging((ModelInstance*)c, loggingOn, nCategories, categories);
}

void fmi2FreeInstance(fmi2Component c)
{
  omcFreeInstance((ModelInstance*)c);
}

fmi2Status fmi2SetupExperiment(fmi2Component c, fmi2Boolean toleranceDefined, fmi2Real tolerance, fmi2Real startTime, fmi2Boolean stopTimeDefined, fmi2Real stopTime)
{
  return (fmi2Status)omcSetupExperiment((ModelInstance*)c, toleranceDefined, tolerance, startTime, stopTimeDefined, stopTime);
}

fmi2Status fmi2EnterInitializationMode(fmi2Component c)
{
  return (fmi2Status)omcEnterInitializationMode((ModelInstance*)c);
}

fmi2Status fmi2ExitInitializationMode(fmi2Component c)
{
  return (fmi2Status)omcExitInitializationMode((ModelInstance*)c);
}

fmi2Status fmi2Terminate(fmi2Component c)
{
  return (fmi2Status)omcTerminate((ModelInstance*)c);
}

fmi2Status fmi2Reset(fmi2Component c)
{
  return (fmi2Status)omcReset((ModelInstance*)c);
}

fmi2Status fmi2GetReal(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, fmi2Real value[])
{
  return (fmi2Status)omcGetReal((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2GetInteger(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, fmi2Integer value[])
{
  return (fmi2Status)omcGetInteger((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2GetBoolean(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, fmi2Boolean value[])
{
  return (fmi2Status)omcGetBoolean((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2GetString(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, fmi2String value[])
{
  return (fmi2Status)omcGetString((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2SetReal(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, const fmi2Real value[])
{
  return (fmi2Status)omcSetReal((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2SetInteger(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, const fmi2Integer value[])
{
  return (fmi2Status)omcSetInteger((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2SetBoolean(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, const fmi2Boolean value[])
{
  return (fmi2Status)omcSetBoolean((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2SetString(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, const fmi2String value[])
{
  return (fmi2Status)omcSetString((ModelInstance*)c, vr, nvr, value);
}

fmi2Status fmi2FreeFMUstate(fmi2Component c, fmi2FMUstate* FMUstate)
{
  return (fmi2Status)omcFreeFMUstate((ModelInstance*)c, FMUstate);
}

fmi2Status fmi2GetFMUstate(fmi2Component c, fmi2FMUstate* FMUstate)
{
  return (fmi2Status)omcGetFMUstate((ModelInstance*)c, FMUstate);
}

fmi2Status fmi2SetFMUstate(fmi2Component c, fmi2FMUstate FMUstate)
{
  return (fmi2Status)omcSetFMUstate((ModelInstance*)c, FMUstate);
}

fmi2Status fmi2SerializedFMUstateSize(fmi2Component c, fmi2FMUstate FMUstate, size_t *size)
{
  return (fmi2Status)omcSerializedFMUstateSize((ModelInstance*)c, FMUstate, size);
}

fmi2Status fmi2SerializeFMUstate(fmi2Component c, fmi2FMUstate FMUstate, fmi2Byte serializedState[], size_t size)
{
  return (fmi2Status)omcSerializeFMUstate((ModelInstance*)c, FMUstate, serializedState, size);
}

fmi2Status fmi2DeSerializeFMUstate(fmi2Component c, const fmi2Byte serializedState[], size_t size, fmi2FMUstate* FMUstate)
{
  return (fmi2Status)omcDeSerializeFMUstate((ModelInstance*)c, serializedState, size, FMUstate);
}

fmi2Status fmi2GetDirectionalDerivative(fmi2Component c, const fmi2ValueReference vUnknown_ref[], size_t nUnknown, const fmi2ValueReference vKnown_ref[], size_t nKnown, const fmi2Real dvKnown[], fmi2Real dvUnknown[])
{
  return (fmi2Status)omcGetDirectionalDerivative((ModelInstance*)c, vUnknown_ref, nUnknown, vKnown_ref, nKnown, dvKnown, dvUnknown);
}

fmi2Status fmi2EnterEventMode(fmi2Component c)
{
  return (fmi2Status)omcEnterEventMode((ModelInstance*)c);
}

fmi2Status fmi2NewDiscreteStates(fmi2Component c, fmi2EventInfo* eventInfo)
{
  EventInfo info = {0};
  fmi2Status status = (fmi2Status)omcNewDiscreteStates((ModelInstance*)c, &info);
  eventInfo->newDiscreteStatesNeeded = info.newDiscreteStatesNeeded;
  eventInfo->terminateSimulation = info.terminateSimulation;
  eventInfo->nominalsOfContinuousStatesChanged = info.nominalsOfContinuousStatesChanged;
  eventInfo->valuesOfContinuousStatesChanged = info.valuesOfContinuousStatesChanged;
  eventInfo->nextEventTimeDefined = info.nextEventTimeDefined;
  eventInfo->nextEventTime = info.nextEventTime;
  return status;
}

fmi2Status fmi2EnterContinuousTimeMode(fmi2Component c)
{
  return (fmi2Status)omcEnterContinuousTimeMode((ModelInstance*)c);
}

fmi2Status fmi2CompletedIntegratorStep(fmi2Component c, fmi2Boolean noSetFMUStatePriorToCurrentPoint, fmi2Boolean* enterEventMode, fmi2Boolean* terminateSimulation)
{
  return (fmi2Status)omcCompletedIntegratorStep((ModelInstance*)c, noSetFMUStatePriorToCurrentPoint, enterEventMode, terminateSimulation);
}

fmi2Status fmi2SetTime(fmi2Component c, fmi2Real t)
{
  return (fmi2Status)omcSetTime((ModelInstance*)c, t);
}

fmi2Status fmi2SetContinuousStates(fmi2Component c, const fmi2Real x[], size_t nx)
{
  return (fmi2Status)omcSetContinuousStates((ModelInstance*)c, x, nx);
}

fmi2Status fmi2GetDerivatives(fmi2Component c, fmi2Real derivatives[], size_t nx)
{
  return (fmi2Status)omcGetDerivatives((ModelInstance*)c, derivatives, nx);
}

fmi2Status fmi2GetEventIndicators(fmi2Component c, fmi2Real eventIndicators[], size_t nx)
{
  return (fmi2Status)omcGetEventIndicators((ModelInstance*)c, eventIndicators, nx);
}

fmi2Status fmi2GetContinuousStates(fmi2Component c, fmi2Real x[], size_t nx)
{
  return (fmi2Status)omcGetContinuousStates((ModelInstance*)c, x, nx);
}

fmi2Status fmi2GetNominalsOfContinuousStates(fmi2Component c, fmi2Real x_nominal[], size_t nx)
{
  return (fmi2Status)omcGetNominalsOfContinuousStates((ModelInstance*)c, x_nominal, nx);
}

fmi2Status fmi2SetRealInputDerivatives(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, const fmi2Integer order[], const fmi2Real value[])
{
  return (fmi2Status)omcSetRealInputDerivatives((ModelInstance*)c, vr, nvr, order, value);
}

fmi2Status fmi2GetRealOutputDerivatives(fmi2Component c, const fmi2ValueReference vr[], size_t nvr, const fmi2Integer order[], fmi2Real value[])
{
  return (fmi2Status)omcGetRealOutputDerivatives((ModelInstance*)c, vr, nvr, order, value);
}

const char* fmi2GetTypesPlatform()
{
  return fmi2TypesPlatform;
}

const char* fmi2GetVersion()
{
  return fmi2Version;
}

/**
 * @brief FMI 2 doStep function.
 *
 * Compute time step to next communication point with explicit Euler or CVODE.
 *
 * @param c                                   FMU component.
 * @param currentCommunicationPoint           Current communication point of master algorithm.
 * @param communicationStepSize               Communication step size.
 * @param noSetFMUStatePriorToCurrentPoint    Unused.
 * @return fmi2Status                         Returns fmi2OK if communication point was reached successfully.
 *                                            Returns fmi2Error if something went wrong.
 */
fmi2Status fmi2DoStep(fmi2Component c, fmi2Real currentCommunicationPoint, fmi2Real communicationStepSize, fmi2Boolean noSetFMUStatePriorToCurrentPoint)
{
  ModelInstance *comp = (ModelInstance *)c;
  fmi2Boolean terminateSimulation = fmi2False;
  fmi2Status status;

  if (!omc_fmu_model.coSimulation)
    return unsupportedFunction(comp, "fmi2DoStep");
  if (invalidState(comp, "fmi2DoStep", 0, model_state_cs_step_complete))
    return fmi2Error;

  status = omc_fmu_model.coSimulation->doStep(comp, currentCommunicationPoint, communicationStepSize, noSetFMUStatePriorToCurrentPoint,
                          fmi2False, fmi2False, NULL, &terminateSimulation, NULL, NULL);

  comp->lastSuccessfulTime = comp->fmuData->localData[0]->timeValue;
  /* FMI 2.0, 4.2.3: a slave that wants to stop returns fmi2Discard and reports
     the reason through fmi2GetBooleanStatus(fmi2Terminated). */
  if (terminateSimulation && status <= fmi2Warning) {
    comp->terminated = fmi2True;
    comp->state = model_state_cs_step_failed;
    status = fmi2Discard;
    FILTERED_LOG(comp, fmi2Discard, LOG_STATUSDISCARD, "fmi2DoStep: the model terminated the simulation at time %.15g.", comp->lastSuccessfulTime)
  }

  return status;
}

fmi2Status fmi2CancelStep(fmi2Component c)
{
  // TODO Write code here
  return unsupportedFunction((ModelInstance *)c, "fmi2CancelStep");
}

fmi2Status fmi2GetStatus(fmi2Component c, const fmi2StatusKind s, fmi2Status* value)
{
  // TODO Write code here
  return unsupportedFunction((ModelInstance *)c, "fmi2GetStatus");
}

#define CS_STATUS_STATES (model_state_cs_step_complete|model_state_cs_step_in_progress|model_state_cs_step_failed|model_state_terminated)

fmi2Status fmi2GetRealStatus(fmi2Component c, const fmi2StatusKind s, fmi2Real* value)
{
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, "fmi2GetRealStatus", 0, CS_STATUS_STATES) || nullPointer(comp, "fmi2GetRealStatus", "value", value))
    return fmi2Error;
  if (s != fmi2LastSuccessfulTime) {
    FILTERED_LOG(comp, fmi2Discard, LOG_STATUSDISCARD, "fmi2GetRealStatus: status kind %d is not supported.", (int)s)
    return fmi2Discard;
  }
  *value = comp->lastSuccessfulTime;
  return fmi2OK;
}

fmi2Status fmi2GetIntegerStatus(fmi2Component c, const fmi2StatusKind s, fmi2Integer* value)
{
  // TODO Write code here
  return unsupportedFunction((ModelInstance *)c, "fmi2GetIntegerStatus");
}

fmi2Status fmi2GetBooleanStatus(fmi2Component c, const fmi2StatusKind s, fmi2Boolean* value)
{
  ModelInstance *comp = (ModelInstance *)c;
  if (invalidState(comp, "fmi2GetBooleanStatus", 0, CS_STATUS_STATES) || nullPointer(comp, "fmi2GetBooleanStatus", "value", value))
    return fmi2Error;
  if (s != fmi2Terminated) {
    FILTERED_LOG(comp, fmi2Discard, LOG_STATUSDISCARD, "fmi2GetBooleanStatus: status kind %d is not supported.", (int)s)
    return fmi2Discard;
  }
  *value = comp->terminated;
  return fmi2OK;
}

fmi2Status fmi2GetStringStatus(fmi2Component c, const fmi2StatusKind s, fmi2String* value)
{
  // TODO Write code here
  return unsupportedFunction((ModelInstance *)c, "fmi2GetStringStatus");
}

// ---------------------------------------------------------------------------
// FMI functions: set external functions
// ---------------------------------------------------------------------------

fmi2Status fmi2SetExternalFunction(fmi2Component c, fmi2ValueReference vr[], size_t nvr, const void* value[])
{
  unsigned int i=0;
  ModelInstance* comp = (ModelInstance *)c;
  if (invalidState(comp, "fmi2SetExternalFunction", model_state_instantiated, ~0))
    return fmi2Error;
  if (nvr>0 && nullPointer(comp, "fmi2SetExternalFunction", "vr[]", vr))
    return fmi2Error;
  if (nvr>0 && nullPointer(comp, "fmi2SetExternalFunction", "value[]", value))
    return fmi2Error;
  FILTERED_LOG(comp, fmi2OK, LOG_FMIX_CALL, "fmi2SetExternalFunction")
  // no check whether setting the value is allowed in the current state
  for (i=0; i<nvr; i++) {
    if (vrOutOfRange(comp, "fmi2SetExternalFunction", vr[i], NUMBER_OF_EXTERNALFUNCTIONS))
      return fmi2Error;
    if (omc_fmu_model.setExternalFunction(vr[i], value[i]))
      return fmi2Error;
  }
  return fmi2OK;
}
