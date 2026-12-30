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

#include "events.h"
#include "../../util/omc_error.h"
#include "../options.h"
#include "../../simulation_data.h"
#include "../../openmodelica.h"         /* for modelica types */
#include "../../openmodelica_func.h"    /* for modelica functions */
#include "solver_main.h"
#include "model_help.h"
#include "external_input.h"
#include "epsilon.h"
#include "spatialDistribution.h"
#include "stateset.h"
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
#include "nonlinearSystem.h"
#endif
#include "../results/simulation_result.h"
#include "../../util/rtclock.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int maxBisectionIterations = 0;
void bisection(DATA* data, threadData_t *threadData, double*, double*, double*, double*, LIST*, LIST*);

/*! \fn checkForSampleEvent
 *
 *  \param [ref] [data]
 *  \param [ref] [solverInfo]
 *  \return indicates if a time event is occurred or not.
 *
 *  Function check if a sample expression should be activated
 *  before next step and sets then the next step size to the
 *  time event.
 *
 */
void checkForSampleEvent(DATA *data, SOLVER_INFO* solverInfo)
{
  double nextTimeStep = solverInfo->currentTime + solverInfo->currentStepSize;
  /* A short run would otherwise lose output points to the pulled-in step. */
  double eps = fmin(SAMPLE_EPS, 1e-9 * fabs(data->simulationInfo->stopTime - data->simulationInfo->startTime));

  if ((data->simulationInfo->nextSampleEvent <= nextTimeStep + eps) && (data->simulationInfo->nextSampleEvent >= solverInfo->currentTime))
  {
    const double t = solverInfo->currentTime, te = data->simulationInfo->nextSampleEvent;
    double h = te - t;
    int i;
    /* A relation `time >= te` only switches if the step lands on te exactly. */
    for (i = 0; i < 4 && t + h < te; i++) h = nextafter(h, INFINITY);
    for (i = 0; i < 4 && t + h > te; i++) h = nextafter(h, 0.0);
    solverInfo->currentStepSize = h;
    data->simulationInfo->sampleActivated = 1;
    infoStreamPrint(OMC_LOG_EVENTS_V, 0, "Adjust step-size to %.15g at time %.15g to get next sample event at %.15g", solverInfo->currentStepSize, solverInfo->currentTime, data->simulationInfo->nextSampleEvent );
  }
}

/*! \fn checkForStateEvent
 *
 *  \param [ref] [data]
 *  \param [ref] [eventList]
 *
 *  This function checks for events in interval=[oldTime, timeValue]
 *  If a zero crossing function cause a sign change, root finding
 *  process will start
 */
int checkForStateEvent(DATA* data, LIST *eventList)
{
  for(long i=0; i<data->modelData->nZeroCrossings; i++)
  {
    // Check if sign of zero crossing changed
    if(sign(data->simulationInfo->zeroCrossings[i]) != sign(data->simulationInfo->zeroCrossingsPre[i]))
    {
      listPushFront(eventList, &(data->simulationInfo->zeroCrossingIndex[i]));
    }
  }

  if(listLen(eventList) > 0)
  {
    return 1;
  }

  return 0;
}

/*! \fn checkEvents
 *
 *  This function check if a time event or a state event should
 *  processed. If sample and state event have the same event-time
 *  then time events are prioritize, since they handle also
 *  state event. It returns 1 if state event is before time event
 *  then it de-activate the time events.
 *
 *  \param [ref] [data]
 *  \param [ref] [threadData]
 *  \param [ref] [eventLst]
 *  \param [in]  [useRootFinding]
 *  \param [out] [eventTime]
 *  \return 0: no event; 1: time event; 2: state event
 */
int checkEvents(DATA* data, threadData_t *threadData, LIST* eventLst, modelica_boolean useRootFinding, double *eventTime)
{
  int found = checkForStateEvent(data, eventLst);
  if(found && useRootFinding)
  {
    *eventTime = findRoot(data, threadData, eventLst, data->simulationInfo->timeValueOld, data->simulationInfo->realVarsOld, data->localData[0]->timeValue, data->localData[0]->realVars);
    if (*eventTime < data->simulationInfo->nextSampleEvent)
    {
      data->simulationInfo->sampleActivated = 0;
    }
  }

  if(data->simulationInfo->sampleActivated == 1)
  {
    return 1;
  }

  if(listLen(eventLst) > 0)
  {
    return 2;
  }

  return 0;
}

/* Chattering: numEvents state events in a row within less than the step size
 * and intervalFraction*(stopTime-startTime). numEventLimit is the largest
 * numEvents. */
static const struct { int numEvents; double intervalFraction; } chatteringLimits[] = {
  {1000, 1e-6},
  {100, 1e-9}
};

static double chatteringTimeLimit(SIMULATION_INFO *simulationInfo, double intervalFraction)
{
  double interval = simulationInfo->stopTime - simulationInfo->startTime;
  if (interval > 0 && isfinite(interval)) {
    return fmin(simulationInfo->stepSize, intervalFraction * interval);
  }
  return simulationInfo->stepSize;
}

/* A fast transient can also need thousands of very small steps, but not so many. */
#define SLOW_SOLVER_STEPS 100000
#define SLOW_SOLVER_INTERVAL_FRACTION 1e-3

/**
 * @brief With -abortSlowSimulation, check if the solver hardly advances the time.
 *
 * This is chattering without events, e.g. of noEvent(x > 0).
 *
 * @param numSteps  Steps of the solver since its last restart.
 */
modelica_boolean solverTooSlow(DATA *data, SOLVER_INFO *solverInfo, long numSteps)
{
  SOLVER_PACE *pace = &solverInfo->pace;
  double limit;

  if (!omc_flag[FLAG_ABORT_SLOW]) {
    return FALSE;
  }
  pace->steps += numSteps < pace->numSteps ? numSteps : numSteps - pace->numSteps;
  pace->numSteps = numSteps;
  if (pace->steps < SLOW_SOLVER_STEPS) {
    return FALSE;
  }
  limit = chatteringTimeLimit(data->simulationInfo, SLOW_SOLVER_INTERVAL_FRACTION);
  if (solverInfo->currentTime - pace->time < limit) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "Aborting the slow simulation: %ld solver steps from time %.12g to %.12g are less than %.12g, the smaller of the step size and %g times the simulation interval.",
                     pace->steps, pace->time, solverInfo->currentTime, limit, SLOW_SOLVER_INTERVAL_FRACTION);
    return TRUE;
  }
  pace->steps = 0;
  pace->time = solverInfo->currentTime;
  return FALSE;
}

/*! \fn handleEvents
 *
 *  \param [ref] [data]
 *  \param [ref] [eventList]
 *  \param [in]  [eventTime]
 *
 *  This handles all zero crossing events from event list at event time
 */
void handleEvents(DATA* data, threadData_t *threadData, LIST* eventLst, double *eventTime, SOLVER_INFO* solverInfo)
{
  double time = data->localData[0]->timeValue;
  long i;
  LIST_NODE* it;

  /* time event */
  if(data->simulationInfo->sampleActivated)
  {
    storePreValues(data);

    /* activate time event */
    for(i=0; i<data->modelData->nSamples; ++i) {
      if(data->simulationInfo->nextSampleTimes[i] <= time + SAMPLE_EPS)
      {
        data->simulationInfo->samples[i] = 1;
        infoStreamPrint(OMC_LOG_EVENTS, 0, "[%ld] sample(%g, %g)", data->modelData->samplesInfo[i].index, data->modelData->samplesInfo[i].start, data->modelData->samplesInfo[i].interval);
      }
    }

#ifndef OMC_FMI_RUNTIME
    if (0 == externalInputEvent(data)) {
      data->callback->input_function(data, threadData);
    }
#endif

    solverInfo->sampleEvents++;
  }
  /* state event */
  if(listLen(eventLst)>0)
  {
    CHATTERING_INFO *chattering = &data->simulationInfo->chatteringInfo;
    data->localData[0]->timeValue = *eventTime;
    /* time = data->localData[0]->timeValue; */

    if (OMC_ACTIVE_STREAM(OMC_LOG_EVENTS))
    {
      for(it = listFirstNode(eventLst); it; it = listNextNode(it))
      {
        long ix = *((long*) listNodeData(it));
        int *eq_indexes;
        const char *exp_str = zeroCrossingDescription(data, ix, &eq_indexes);
        infoStreamPrintWithEquationIndexes(OMC_LOG_EVENTS, omc_dummyFileInfo, 0, eq_indexes, "[%ld] %s", ix+1, exp_str);
      }
    }

    solverInfo->stateEvents++;
    if (chattering->stateEventsInARow < chattering->numEventLimit) {
      chattering->stateEventsInARow++;
    }
    chattering->lastTimes[chattering->currentIndex]=time;

    for (i = 0; !chattering->messageEmitted && i < (long) (sizeof(chatteringLimits)/sizeof(chatteringLimits[0])); i++)
    {
      int numEvents = chatteringLimits[i].numEvents;
      double t0, limit;
      if (chattering->stateEventsInARow < numEvents) {
        continue;
      }
      t0 = chattering->lastTimes[(chattering->currentIndex + chattering->numEventLimit - (numEvents-1)) % chattering->numEventLimit];
      limit = chatteringTimeLimit(data->simulationInfo, chatteringLimits[i].intervalFraction);
      if (time - t0 < limit)
      {
        long ix = *((long*) listNodeData(listFirstNode(eventLst)));
        int *eq_indexes;
        const char *exp_str = zeroCrossingDescription(data, ix, &eq_indexes);
        infoStreamPrintWithEquationIndexes(OMC_LOG_STDOUT, omc_dummyFileInfo, 0, eq_indexes, "Chattering detected around time %.12g..%.12g (%d state events in a row with a total time delta less than %.12g, the smaller of the step size and %g times the simulation interval). This can be a performance bottleneck. Use -lv LOG_EVENTS for more information. The zero-crossing was: %s", t0, time, numEvents, limit, chatteringLimits[i].intervalFraction, exp_str);
        chattering->messageEmitted = 1;
        if (omc_flag[FLAG_ABORT_SLOW])
        {
          raiseStreamPrintWithEquationIndexes(threadData, omc_dummyFileInfo, eq_indexes, "Aborting simulation due to chattering being detected and the simulation flags requesting we do not continue further.");
          return;
        }
      }
    }
    chattering->currentIndex = (chattering->currentIndex+1) % chattering->numEventLimit;

    listClear(eventLst);
  } else {
    data->simulationInfo->chatteringInfo.stateEventsInARow = 0;
  }

  /* update the whole system */
  updateDiscreteSystem(data, threadData);
  if (OMC_ERROR_RAISED()) {
    return;
  }
  saveZeroCrossingsAfterEvent(data, threadData);
  /*sim_result_emit(data);*/

  updateNextSampleEvent(data, threadData);
  data->simulationInfo->sampleActivated = 0;
}

/*! \fn findRoot
 *
 *  \param [ref] [data]
 *  \param [ref] [threadData]
 *  \param [ref] [eventList]
 *  \param [in]  [time_left]
 *  \param [in]  [values_left]
 *  \param [in]  [time_right]
 *  \param [in]  [values_right]
 *  \return: first event of interval [time_left, time_right]
 */
double findRoot(DATA* data, threadData_t* threadData, LIST* eventList, double time_left, double* values_left, double time_right, double* values_right)
{
  LIST_NODE* it;
  fortran_integer i=0;
  LIST *tmpEventList = allocList(eventListAlloc, eventListFree, eventListCopy);

  /* static work arrays */
  double *states_left = data->simulationInfo->states_left;
  double *states_right = data->simulationInfo->states_right;


  /* write states to work arrays */
  memcpy(states_left,  values_left,  data->modelData->nStates * sizeof(double));
  memcpy(states_right, values_right, data->modelData->nStates * sizeof(double));

  for(it=listFirstNode(eventList); it; it=listNextNode(it))
  {
    infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "search for current event. Events in list: %ld", *((long*)listNodeData(it)));
  }

  /* Search for event time and event_id with bisection method */
  bisection(data, threadData, &time_left, &time_right, states_left, states_right, tmpEventList, eventList);

  /* what happens here? */
  if(listLen(tmpEventList) == 0)
  {
    double value = fabs(data->simulationInfo->zeroCrossings[*((long*) listFirstData(eventList))]);
    for(it = listFirstNode(eventList); it; it = listNextNode(it))
    {
      double fvalue = fabs(data->simulationInfo->zeroCrossings[*((long*) listNodeData(it))]);
      if(value > fvalue)
      {
        value = fvalue;
      }
    }
    infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "Minimum value: %e", value);
    for(it = listFirstNode(eventList); it; it = listNextNode(it))
    {
      if(value == fabs(data->simulationInfo->zeroCrossings[*((long*) listNodeData(it))]))
      {
        listPushBack(tmpEventList, listNodeData(it));
        infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "added tmp event : %ld", *((long*) listNodeData(it)));
      }
    }
  }

  listClear(eventList);

  while(listLen(tmpEventList) > 0)
  {
    long event_id = *((long*)listFirstData(tmpEventList));
    listPushFrontNodeNoCopy(eventList, listPopFrontNode(tmpEventList));
    infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "Event id: %ld", event_id);
  }

  data->localData[0]->timeValue = time_left;
  memcpy(data->localData[0]->realVars, states_left, data->modelData->nStates * sizeof(double));

  /* determined continuous system */
  data->callback->updateContinuousSystem(data, threadData);
  updateRelationsPre(data);
  /*sim_result_emit(data);*/

  data->localData[0]->timeValue = time_right;
  memcpy(data->localData[0]->realVars, states_right, data->modelData->nStates * sizeof(double));

  freeList(tmpEventList);

  return time_right;
}

/*! \fn bisection
 *
 *  \param [ref] [data]
 *  \param [ref] [a]
 *  \param [ref] [b]
 *  \param [ref] [states_a]
 *  \param [ref] [states_b]
 *  \param [ref] [eventListTmp]
 *  \param [in]  [eventList]
 *
 *  Method to find root in interval [oldTime, timeValue]
 */
void bisection(DATA* data, threadData_t *threadData, double* a, double* b, double* states_a, double* states_b, LIST *tmpEventList, LIST *eventList)
{
  const double minStep = MINIMAL_STEP_SIZE*timeScale(data->simulationInfo->startTime, data->simulationInfo->stopTime);
  double TTOL = minStep + MINIMAL_STEP_SIZE*fabs(*b-*a); /* absTol + relTol*abs(b-a) */
  double c;
  long i=0;
  /* n >= log(2)/log(2) + log(|b-a|/TOL)/log(2)*/
  unsigned int n = maxBisectionIterations > 0 ? maxBisectionIterations : 1 + ceil(log(fabs(*b - *a)/TTOL)/log(2));

  memcpy(data->simulationInfo->zeroCrossingsBackup, data->simulationInfo->zeroCrossings, data->modelData->nZeroCrossings * sizeof(modelica_real));

  infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "bisection method starts in interval [%e, %e]", *a, *b);
  infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "TTOL is set to %e and maximum number of intersections %d.", TTOL, n);

  while(fabs(*b - *a) > minStep && n-- > 0)
  {
    c = 0.5 * (*a + *b);
    data->localData[0]->timeValue = c;

    /*calculates states at time c */
    for(i=0; i < data->modelData->nStates; i++)
    {
      data->localData[0]->realVars[i] = 0.5*(states_a[i] + states_b[i]);
    }

    /*calculates Values dependents on new states*/
    /* read input vars */
#ifndef OMC_FMI_RUNTIME
    externalInputUpdate(data);
    data->callback->input_function(data, threadData);
#endif
    /* eval needed equations*/
    data->callback->function_ZeroCrossingsEquations(data, threadData);

    data->callback->function_ZeroCrossings(data, threadData, data->simulationInfo->zeroCrossings);

    if(checkZeroCrossings(data, tmpEventList, eventList))  /* If Zerocrossing in left Section */
    {
      memcpy(states_b, data->localData[0]->realVars, data->modelData->nStates * sizeof(modelica_real));
      *b = c;
      memcpy(data->simulationInfo->zeroCrossingsBackup, data->simulationInfo->zeroCrossings, data->modelData->nZeroCrossings * sizeof(modelica_real));
    }
    else  /*else Zerocrossing in right Section */
    {
      memcpy(states_a, data->localData[0]->realVars, data->modelData->nStates * sizeof(modelica_real));
      *a = c;
      memcpy(data->simulationInfo->zeroCrossingsPre, data->simulationInfo->zeroCrossings, data->modelData->nZeroCrossings * sizeof(modelica_real));
      memcpy(data->simulationInfo->zeroCrossings, data->simulationInfo->zeroCrossingsBackup, data->modelData->nZeroCrossings * sizeof(modelica_real));
    }
  }
}

/*! \fn checkZeroCrossings
 *
 *  Function checks for an event list on events
 *
 *  \param [ref] [data]
 *  \param [ref] [eventListTmp]
 *  \param [in]  [eventList]
 *  \return boolean value
 */
int checkZeroCrossings(DATA *data, LIST *tmpEventList, LIST *eventList)
{
  LIST_NODE *it;

  listClear(tmpEventList);
  infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "bisection checks for condition changes");

  for(it=listFirstNode(eventList); it; it=listNextNode(it))
  {
    long i = *((long*) listNodeData(it));

    /* found event in left section */
    if(sign(data->simulationInfo->zeroCrossings[i]) != sign(data->simulationInfo->zeroCrossingsPre[i]))
    {
      infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "%ld changed from %g to current %g",
            i,
            data->simulationInfo->zeroCrossingsPre[i],
            data->simulationInfo->zeroCrossings[i]);
      listPushFront(tmpEventList, listNodeData(it));
    }
  }

  if(listLen(tmpEventList) > 0)
  {
    return 1;   /* event in left section */
  }

  return 0;     /* event in right section */
}

/*! \fn saveZeroCrossingsAfterEvent
 *
 *  Function saves all zero-crossing values as pre(zero-crossing)
 *
 *  \param [ref] [data]
 */
void saveZeroCrossingsAfterEvent(DATA *data, threadData_t *threadData)
{
  long i=0;

  infoStreamPrint(OMC_LOG_ZEROCROSSINGS, 0, "save all zerocrossings after an event at time=%g", data->localData[0]->timeValue); /* ??? */

  functionZeroCrossingsMarked(data, threadData);
  updateRelationsSettled(data);
  for(i=0; i<data->modelData->nZeroCrossings; i++) {
    data->simulationInfo->zeroCrossingsPre[i] = data->simulationInfo->zeroCrossings[i];
  }
}

/**
 * @brief Allocate memory for eventList elements.
 *
 * @param data      Unused.
 * @return void*    Allocated memory for LIST_NODE data.
 */
void* eventListAlloc(const void* data) {
  void* newElem = malloc(sizeof(long));
  assertStreamReturn(NULL, newElem != NULL, NULL, "eventListAlloc: Out of memory");
  return newElem;
}

/**
 * @brief Free memory allocated with eventListAlloc.
 *
 * @param data      Void pointer, representing index for new list element.
 */
void eventListFree(void* data) {
  free(data);
}

/**
 * @brief Copy data of eventList elements.
 *
 * @param dest    Void pointer of destination data, representing long index.
 * @param src     Void pointer of source data, representing long index.
 */
void eventListCopy(void* dest, const void* src) {
  long* dest_event = (long*) dest;
  *dest_event = *((long*) src);
}

static fire_timer_t simulationUpdateFailed(DATA* data, threadData_t *threadData, int foundEvent, int timerWasActivated)
{
  data->simulationInfo->noThrowAsserts = 0;
  if (threadData->currentErrorStage == ERROR_EVENTHANDLING) messageClose(OMC_LOG_EVENTS);
  threadData->currentErrorStage = ERROR_SIMULATION;
  if (foundEvent || timerWasActivated) {
    if (spatialDistributionNeedsHistory(data, FALSE))
      errorStreamPrint(OMC_LOG_STDOUT, 0, "spatialDistribution transport history exhausted during an event at time %.15g", data->localData[0]->timeValue);
    OMC_ERROR_RAISE_FATAL();
  }
  return NO_TIMER_FIRED;
}

/**
 * @brief First part of simulationUpdate: evaluate the system after a solver
 * step, find the event (checkEvents) and fire the timers.
 *
 * If OMC_ERROR_RAISED() afterwards, do not call simulationUpdateEvents.
 */
fire_timer_t simulationUpdateStart(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo, int *eventType)
{
  fire_timer_t syncRet;
  int timerWasActivated;
  data->simulationInfo->noThrowAsserts = 1 /* true */;
  data->simulationInfo->needToReThrow = 0 /* false */;
  *eventType = 0;

  data->callback->updateContinuousSystem(data, threadData);
  /* Everything below would evaluate the model again, on the point that just
     failed. */
  if (OMC_ERROR_RAISED()) return simulationUpdateFailed(data, threadData, 0, 0);

  saveZeroCrossings(data, threadData);
  if (OMC_ERROR_RAISED()) return simulationUpdateFailed(data, threadData, 0, 0);

  /***** Event handling *****/
  if (measure_time_flag) rt_tick(SIM_TIMER_EVENT);

  /* findRoot can move currentTime back, and it resets the clocked variables to
     their pre values: the clocks must fire after it. */
  *eventType = checkEvents(data, threadData, solverInfo->eventLst, !solverInfo->solverRootFinding, /*out*/ &solverInfo->currentTime);
  if (OMC_ERROR_RAISED()) return simulationUpdateFailed(data, threadData, 0, 0);
  syncRet = handleTimers(data, threadData, solverInfo);
  timerWasActivated = syncRet == TIMER_FIRED || syncRet == TIMER_FIRED_EVENT;
  if (OMC_ERROR_RAISED()) return simulationUpdateFailed(data, threadData, 0, timerWasActivated);
  return syncRet;
}

/**
 * @brief Second part of simulationUpdate: handle the event that
 * simulationUpdateStart found, the state selection, the asserts and the
 * timers.
 */
fire_timer_t simulationUpdateEvents(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo, fire_timer_t syncRet, int eventType)
{
  int foundEvent = 0 /* false */;
  int timerWasActivated = syncRet == TIMER_FIRED || syncRet == TIMER_FIRED_EVENT;
  fire_timer_t syncRet1;

  for (;;)
  {
    if(eventType > 0 || syncRet == TIMER_FIRED_EVENT) /* event */
    {
      if (storeSpatialDistributionStep(data, threadData)) goto update_failed;
      foundEvent = 1;
      threadData->currentErrorStage = ERROR_EVENTHANDLING;
      infoStreamPrint(OMC_LOG_EVENTS, 1, "%s event at time=%.12g", eventType == 1 ? "time" : "state", solverInfo->currentTime);
      /* prevent emit if noEventEmit flag is used */
      if (!(omc_flag[FLAG_NOEVENTEMIT])) /* output left limit */ {
        rt_accumulate(SIM_TIMER_EVENT);
        sim_result.emit(&sim_result, data, threadData);
        rt_tick(SIM_TIMER_EVENT);
      }
      handleEvents(data, threadData, solverInfo->eventLst, &(solverInfo->currentTime), solverInfo);
      /* Nothing is left to retry from: an error raised here ends the run. */
      if (OMC_ERROR_RAISED()) goto update_failed;
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
      cleanUpOldValueListAfterEvent(data, solverInfo->currentTime);
#endif
      messageClose(OMC_LOG_EVENTS);
      threadData->currentErrorStage = ERROR_SIMULATION;
      solverInfo->didEventStep = 1;
      overwriteOldSimulationData(data);
    }
    else /* no event */
    {
      if (data->callback->function_storeSpatialDistribution(data, threadData)) goto update_failed;
      solverInfo->laststep = solverInfo->currentTime;
      solverInfo->didEventStep = 0;
    }

    if (measure_time_flag) { rt_accumulate(SIM_TIMER_EVENT); rt_tick(SIM_TIMER_EVENT); }
    /***** End event handling *****/


    /***** check state selection *****/
    int newStates = stateSelection(data, threadData, 1, 1);
    /* The step is retried. */
    if (OMC_ERROR_RAISED()) return NO_TIMER_FIRED;
    if (newStates)
    {
      /* if new set is calculated reinit the solver */
      solverInfo->didEventStep = 1;
      overwriteOldSimulationData(data);
    }

    /* Check for warning of variables out of range assert(min<x || x>xmax, ...)*/
    data->callback->checkForAsserts(data, threadData);

    storePreValues(data);
    storeOldValues(data);

    syncRet1 = handleTimers(data, threadData, solverInfo);
    syncRet = syncRet1 == NO_TIMER_FIRED ? syncRet : syncRet1;
    if (syncRet1 == NO_TIMER_FIRED) break;

    if (OMC_ERROR_RAISED()) goto update_failed;
    eventType = checkEvents(data, threadData, solverInfo->eventLst, !solverInfo->solverRootFinding, /*out*/ &solverInfo->currentTime);
    if (OMC_ERROR_RAISED()) goto update_failed;
  }

  /* Update continous system because hold() needs to be re-evaluated */
  if (timerWasActivated == 1)
    data->callback->updateContinuousSystem(data, threadData);

  /* Store event histories after the timer updates. */
  if (foundEvent==1)
  {
    if (data->simulationInfo->delayPhase == DELAY_BEFORE_EVENT)
      data->simulationInfo->delayPhase = DELAY_AFTER_EVENT;
    data->callback->function_storeDelayed(data, threadData);
    data->simulationInfo->delayPhase = DELAY_CONTINUOUS;
  }
  if ((foundEvent || timerWasActivated) && data->callback->function_storeSpatialDistribution(data, threadData)) goto update_failed;

  /* Check if ignored assert throw was actually a valid throw */
  data->simulationInfo->noThrowAsserts = 0 /* false */;
  if (data->simulationInfo->needToReThrow && !foundEvent) {
    errorStreamPrint(OMC_LOG_ASSERT, 0, "No event found, but assert was triggered. Throwing now!");
    OMC_ERROR_RAISE_FATAL();
  } else if (data->simulationInfo->needToReThrow) {
    infoStreamPrint(OMC_LOG_ASSERT, 0, "Found event, previous asserts are ignored.");
  }

  return syncRet;

update_failed:
  return simulationUpdateFailed(data, threadData, foundEvent, timerWasActivated);
}

/**
 * @brief Update the system after a solver step and handle the events.
 */
fire_timer_t simulationUpdate(DATA* data, threadData_t *threadData, SOLVER_INFO* solverInfo)
{
  int eventType;
  fire_timer_t syncRet;
  /* A warning assert of the end of the step waits: an event can reject the point. */
  data->simulationInfo->holdWarnings = 1;
  syncRet = simulationUpdateStart(data, threadData, solverInfo, &eventType);
  if (OMC_ERROR_RAISED()) {
    data->simulationInfo->holdWarnings = 0;
    return NO_TIMER_FIRED;
  }
  /* Without an event the point is accepted: evaluate it again to write the
     warnings that waited. A held error ends the simulation later. */
  if (data->simulationInfo->holdWarnings == 2 && eventType == 0 && syncRet != TIMER_FIRED_EVENT && !data->simulationInfo->needToReThrow) {
    data->simulationInfo->holdWarnings = 0;
    if (compiledInDAEMode) {
      /* 2 is EVAL_ALGEBRAIC (dae_mode.h); dae_mode.c is not in a source-code FMU. */
      data->simulationInfo->daeModeData->evaluateDAEResiduals(data, threadData, 2);
    } else {
      data->callback->functionODE(data, threadData);
      data->callback->functionAlgebraics(data, threadData);
    }
  }
  data->simulationInfo->holdWarnings = 0;
  return simulationUpdateEvents(data, threadData, solverInfo, syncRet, eventType);
}
