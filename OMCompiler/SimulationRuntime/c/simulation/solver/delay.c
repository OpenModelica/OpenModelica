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

#if !defined(OMC_NDELAY_EXPRESSIONS) || OMC_NDELAY_EXPRESSIONS>0

/*! \file delay.c
 */

#include "delay.h"
#include "epsilon.h"
#include "../../util/omc_error.h"
#include "../../util/ringbuffer.h"
#include "../../openmodelica.h"

#include <stdio.h>
#include <stdlib.h>

/* Private prototypes */
void printDelayBuffer(void* data, int stream, void* elemPointer);


/**
 * @brief Find row with greatest time that is smaller than or equal to 'time'.
 *
 * @param[in] time          Time value to search for.
 * @param[in] delayStruct   Ringbuffer with stored delay values.
 *                          Looks like a matrix with columns of type TIME_AND_VALUE.
 * @return int              Row with maximum time value smaller equal to time, -1 on an error.
 */
static int findTime(double time, RINGBUFFER *delayStruct)
{
  int end = ringBufferLength(delayStruct);
  int pos = 0;
  double curTime;
  TIME_AND_VALUE* bufferElem;

  /* Check if ring buffer is valid */
  assertStreamReturn(NULL, ringBufferLength(delayStruct) > 0, -1, "delay: In function findTime\nEmpty ring buffer.");
  bufferElem = getRingData(delayStruct, pos);
  curTime = bufferElem->t;

  /* If searched time is smaller then first element return first position */
  if (time < curTime) {
    return pos;
  }

  /* Search for time starting at begin of ring buffer */
  while (pos < end-1) {
    pos++;
    bufferElem = getRingData(delayStruct, pos);
    curTime = bufferElem->t;

    if (curTime > time) {
      pos--;
      // Found time in previous step
      break;
    }
  }
  assertStreamReturn(NULL, pos < end, -1, "delay: In function findTime\nCould not find time");

  return pos;
}


/**
 * @brief Two stored values at the same time are the value before and after an event.
 */
static modelica_boolean isEvent(double prevTime, double curTime, double scale)
{
  return fabs(prevTime-curTime) < fmax(MINIMAL_STEP_SIZE*scale, 4*DBL_EPSILON*fabs(curTime));
}


/**
 * @brief Tolerance to compare `time - delayTime`, which is rounded, with a stored time.
 */
double delayRounding(DATA* data, double time)
{
  const double scale = timeScale(data->simulationInfo->startTime, data->simulationInfo->stopTime);
  return DBL_EPSILON*fmax(scale, 4*fabs(time));
}


/**
 * @brief Look for events between `oldTime` and `newTime`
 *
 * @param[in] time          Time value to search for.
 * @param[in] delayStruct   Ringbuffer with stored delay values.
 *                          Looks like a matrix with columns of type TIME_AND_VALUE.
 * @param[in] scale         See timeScale.
 * @return modelica_boolean Boolean indicating if an event was found.
 */
static modelica_boolean searchEvent(double time, RINGBUFFER *delayStruct, double scale)
{
  int end = ringBufferLength(delayStruct);
  int pos = 0;
  double curTime, prevTime;
  TIME_AND_VALUE* bufferElem;
  modelica_boolean foundEvent = FALSE;

  bufferElem = getRingData(delayStruct, pos);
  curTime = bufferElem->t;

  /* If searched time is smaller then first element we have no event */
  if (time < curTime) {
    return FALSE;
  }

  /* Search for time starting at begin of ring buffer */
  while (pos < end-1) {
    pos++;
    bufferElem = getRingData(delayStruct, pos);
    prevTime = curTime;
    curTime = bufferElem->t;

    if (curTime > time) {
      break;
    }
    /* Check for an event */
    if (isEvent(prevTime, curTime, scale)) {
      foundEvent = TRUE;
      break;
    }
  }

  if (foundEvent) {
    printRingBuffer(delayStruct, OMC_LOG_DEBUG, printDelayBuffer);
  }

  return foundEvent;
}


/**
 * @brief Update the first event that is not due yet after a value was stored.
 *
 * @param data          Storing all simulation/model data.
 * @param exprNumber    Index of delay.
 * @param delayTime     Time to delay the expression.
 * @param due           Stored events up to this time are due.
 * @param scale         See timeScale.
 */
static void updateDelayEvent(DATA* data, int exprNumber, double delayTime, double due, double scale)
{
  RINGBUFFER* delayStruct = data->simulationInfo->delayStructure[exprNumber];
  DELAY_EVENT* event = &data->simulationInfo->delayEvents[exprNumber];
  const int length = ringBufferLength(delayStruct);
  const double lastTime = ((TIME_AND_VALUE*)getRingData(delayStruct, length-1))->t;
  int pos;

  if (event->delayTime < 0) {
    event->delayTime = delayTime;
  } else if (event->delayTime != delayTime) {
    event->delayTime = DBL_MAX;
  }

  if (event->time > due && event->time <= lastTime) {
    return;
  }
  /* Without an event so far, only the last value can be one */
  pos = event->time == DBL_MAX ? length-1 : 1;
  event->time = DBL_MAX;
  for (pos = pos > 1 ? pos : 1; pos < length; pos++) {
    const double curTime = ((TIME_AND_VALUE*)getRingData(delayStruct, pos))->t;
    if (curTime > due && isEvent(((TIME_AND_VALUE*)getRingData(delayStruct, pos-1))->t, curTime, scale)) {
      event->time = curTime;
      break;
    }
  }
}


/**
 * @brief Time of the next delayed event.
 *
 * Only for delays with a constant delay time.
 *
 * @param data          Storing all simulation/model data.
 * @param time          Current time.
 * @return double       Time of the first delayed event after `time`, DBL_MAX for none.
 */
double nextDelayEvent(DATA* data, double time)
{
  double next = DBL_MAX;
  const double rounding = delayRounding(data, time);

  for (long i = 0; i < data->modelData->nDelayExpressions; i++) {
    const DELAY_EVENT* event = &data->simulationInfo->delayEvents[i];
    if (event->time < DBL_MAX && event->time + event->delayTime > time + rounding) {
      next = fmin(next, event->time + event->delayTime);
    }
  }
  return next;
}


/**
 * @brief Store expression value in delay.
 *
 * @param data          Storing all simulation/model data.
 * @param threadData    Used for error handling.
 * @param exprNumber    Index of delay.
 * @param exprValue     Value to store in delay ringbuffer.
 * @param delayTime     Time to delay expValue.
 * @param delayMax      Maximum allowed delay time, defaults to delayTime.
 */
void storeDelayedExpression(DATA* data, threadData_t *threadData, int exprNumber, double exprValue, double delayTime, double delayMax)
{
  RINGBUFFER* delayStruct = data->simulationInfo->delayStructure[exprNumber];
  int row;
  int length = ringBufferLength(delayStruct);
  double time = data->localData[0]->timeValue;
  const double scale = timeScale(data->simulationInfo->startTime, data->simulationInfo->stopTime);
  const double eps = 1e-10*scale;
  const double due = time - delayTime + delayRounding(data, time);
  const DELAY_PHASE phase = data->simulationInfo->delayPhase;
  TIME_AND_VALUE tpl;
  TIME_AND_VALUE* lastElem;

  assertStreamReturn(threadData, exprNumber < data->modelData->nDelayExpressions, , "storeDelayedExpression: invalid expression number %d", exprNumber);
  assertStreamReturn(threadData, 0 <= exprNumber, , "storeDelayedExpression: invalid expression number %d", exprNumber);

  /* Check if time is greater equal then last stored time in delay structure */
  /* ph: Is this needed because of event search? */
  if (length > 0) {
    lastElem = getRingData(delayStruct, length-1);
    while (time < lastElem->t && length > 0) {
      removeLastRingData(delayStruct,1);
      length = ringBufferLength(delayStruct);
      if (length > 0) {
        lastElem = getRingData(delayStruct, length-1);
      }
    }
  }

  /* Check if (time,value) pair is already saved
   * This should happen after an event was found and the event iteration finished */
  if (length > 0) {
    if (fabs(lastElem->t-time) < eps && fabs(lastElem->value-exprValue) < 1e-10) {
      /* Dequeue no longer needed values from ring buffer */
      row = findTime(time-delayTime+eps, delayStruct);
      if (row > 0 && phase != DELAY_BEFORE_EVENT) {
        dequeueNFirstRingDatas(delayStruct, row);
      }
      updateDelayEvent(data, exprNumber, delayTime, due, scale);
      return;
    }
  }

  /* Append expression value to delay ring buffer */
  tpl.t = time;
  tpl.value = exprValue;
  appendRingData(delayStruct, &tpl);

  /* Dequeue no longer needed values from ring buffer */
  row = findTime(due, delayStruct);
  if (row > 0 && (phase == DELAY_AFTER_EVENT || !searchEvent(due, delayStruct, scale))) {
    dequeueNFirstRingDatas(delayStruct, row);
  }
  updateDelayEvent(data, exprNumber, delayTime, due, scale);

  /* Debug print */
  infoStreamPrint(OMC_LOG_DELAY, 0, "storeDelayed[%d] (%g,%g) position=%d", exprNumber, time, exprValue, ringBufferLength(delayStruct));
  printRingBuffer(delayStruct, OMC_LOG_DELAY, printDelayBuffer);
}


/**
 * @brief Evaluate delay expression.
 *
 * @param data          Pointer to data.
 * @param threadData    Pointer to thread data.
 * @param exprNumber    Index of delay expression.
 * @param exprValue     Value of delay expression.
 * @param delayTime     Amount of time exprValue should be delayed.
 * @param delayMax      Maximum time to delay exprValue.
 * @return double       Return delayed value.
 */
double delayImpl(DATA* data, threadData_t *threadData, int exprNumber, double exprValue, double delayTime, double delayMax)
{
  RINGBUFFER* delayStruct = data->simulationInfo->delayStructure[exprNumber];
  double timeStamp;
  double time0, time1, value0, value1;
  double timedif;
  double dt1;
  double retVal;
  int i;
  int length = ringBufferLength(delayStruct);
  double time = data->localData[0]->timeValue;

  infoStreamPrint(OMC_LOG_DELAY, 0, "delayImpl: exprNumber = %d, exprValue = %g, time = %g, delayTime = %g", exprNumber, exprValue, time, delayTime);

  /* Check for errors */
  assertStreamReturn(threadData, 0 <= exprNumber, exprValue, "invalid exprNumber = %d", exprNumber);
  assertStreamReturn(threadData, exprNumber < data->modelData->nDelayExpressions, exprValue, "invalid exprNumber = %d", exprNumber);
  assertStreamReturn(threadData, delayTime >= 0, exprValue, "Negative delay requested: delayTime = %g", delayTime);
  assertStreamReturn(threadData, delayTime >= DASSL_STEP_EPS*timeScale(data->simulationInfo->startTime, data->simulationInfo->stopTime), exprValue, "delayImpl: delayTime is zero or too small.\n" \
    "OpenModelica doesn't support delay operator with zero delay time.");
  assertStreamReturn(threadData, delayTime <= delayMax, exprValue, "Too large delay requested: delayTime = %g, delayMax = %g", delayTime, delayMax);

  /* Return expression value before simulation start */
  if (time <= data->simulationInfo->startTime) {
    return exprValue;
  }

  /*  Empty delay buffer at initialization phase */
  if (length == 0) {
    infoStreamPrint(OMC_LOG_EVENTS, 0, "delayImpl: Missing initial value, using argument value %g instead.", exprValue);
    return exprValue;
  }

  /* Return oldest element in ring buffer */
  if (time <= data->simulationInfo->startTime + delayTime) {
    return ((TIME_AND_VALUE*)getRingData(delayStruct, 0))->value;
  }
  /* return expr(time-delayTime) */
  else {
    timeStamp = time - delayTime;
    const double rounding = delayRounding(data, time);
    const double scale = timeScale(data->simulationInfo->startTime, data->simulationInfo->stopTime);

    /* find the row for the lower limit */
    if (timeStamp > ((TIME_AND_VALUE*)getRingData(delayStruct, length - 1))->t) {
      /* delay between the last accepted time step and the current time */
      time0 = ((TIME_AND_VALUE*)getRingData(delayStruct, length - 1))->t;
      value0 = ((TIME_AND_VALUE*)getRingData(delayStruct, length - 1))->value;
      time1 = time;
      value1 = exprValue;
    } else {
      i = findTime(timeStamp + rounding, delayStruct);
      if (i < 0) {
        return exprValue;
      }
      assertStreamReturn(threadData, i < length, exprValue, "%d = i < length = %d", i, length);
      time0 = ((TIME_AND_VALUE*)getRingData(delayStruct, i))->t;
      value0 = ((TIME_AND_VALUE*)getRingData(delayStruct, i))->value;

      /* was it the last value? */
      if (i+1 == length) {
        return value0;
      }
      time1 = ((TIME_AND_VALUE*)getRingData(delayStruct, i+1))->t;
      value1 = ((TIME_AND_VALUE*)getRingData(delayStruct, i+1))->value;
      /* No interpolation inside an event that is not due yet */
      if (isEvent(time0, time1, scale)) {
        return value0;
      }
    }
    /* Return left value */
    if (timeStamp <= time0 && time0 <= timeStamp + rounding) {
      return value0;
    }
    /* Return right value */
    else if (time1 == timeStamp) {
      return value1;
    }
    /* linear interpolation */
    /* FIXME instead of linear, do the same interpolation order as the integrator */
    else {
      timedif = time1 - time0;
      dt1 = timeStamp - time0;
      /* Exact when value0 == value1, unlike (value0*dt0 + value1*dt1)/timedif */
      retVal = value0 + (value1 - value0) * (dt1 / timedif);
      return retVal;
    }
  }
}


/**
 * @brief Returns value of zero crossing at current simulation time.
 *
 * @param data            Storing all simulation/model data.
 * @param threadData      Used for error handling.
 * @param exprNumber      Index of delay.
 * @param relationIndex   Index of relation used for zero crossing.
 * @param delayTime       Time to delay expValue.
 * @return double         Value of zeroCrossing at current simulation time.
 */
double delayZeroCrossing(DATA* data, threadData_t *threadData, unsigned int exprNumber, unsigned int relationIndex, double delayTime)
{
  RINGBUFFER* delayStruct = data->simulationInfo->delayStructure[exprNumber];
  double zeroCrossingValue = data->simulationInfo->zeroCrossingsPre[relationIndex];
  double time = data->localData[0]->timeValue;

  if (ringBufferLength(delayStruct) == 0) {
    return zeroCrossingValue;
  }

  /* Flip sign of ZC if an event was found */
  if (searchEvent(time - delayTime + delayRounding(data, time), delayStruct, timeScale(data->simulationInfo->startTime, data->simulationInfo->stopTime))) {
    return -zeroCrossingValue;
  } else {
    return zeroCrossingValue;
  }
}


/**
 * @brief Print transported quantity data to stream.
 *
 * Prints tuple (time, value).
 *
 * @param data          Void pointer to bufferElemData.
 *                      Will be casted to TIME_AND_VALUE*.
 * @param stream        Stream of OMC_LOG_STREAM type.
 * @param elemPointer   Address of element storing this data.
 */
void printDelayBuffer(void* data, int stream, void* elemPointer)
{
  TIME_AND_VALUE* bufferElemData = (TIME_AND_VALUE*) data;
  infoStreamPrint(stream, 0, "%p: (%e,%e)", elemPointer, bufferElemData->t, bufferElemData->value);
}

#endif

/**
 * @brief The delay buffers as flat words, for an FMU state.
 *
 * Per delay expression its length n, then n (time, value) pairs.
 *
 * @param data    Runtime data struct.
 * @param out     Receives the words, or NULL to only count them.
 * @return        Number of words.
 */
size_t delayStateWords(DATA* data, double* out)
{
  size_t k = 0;
  long i;
  int j, n;

  if (!data->simulationInfo->delayStructure) {
    return 0;
  }
  for (i = 0; i < data->modelData->nDelayExpressions; i++) {
    RINGBUFFER* rb = data->simulationInfo->delayStructure[i];
    n = ringBufferLength(rb);
    if (out) out[k] = n;
    k++;
    for (j = 0; j < n; j++) {
      TIME_AND_VALUE* e = (TIME_AND_VALUE*) getRingData(rb, j);
      if (out) {
        out[k] = e->t;
        out[k+1] = e->value;
      }
      k += 2;
    }
  }
  return k;
}

/**
 * @brief Inverse of delayStateWords.
 *
 * @param data    Runtime data struct.
 * @param w       Words delayStateWords wrote.
 * @param len     Number of words available.
 * @param apply   0 to only check the words.
 * @return        Number of words read, or -1 if they are not what delayStateWords wrote.
 */
long setDelayStateWords(DATA* data, const double* w, size_t len, int apply)
{
  size_t k = 0;
  long i;
  int j, n;

  if (!data->simulationInfo->delayStructure) {
    return 0;
  }
  for (i = 0; i < data->modelData->nDelayExpressions; i++) {
    RINGBUFFER* rb = data->simulationInfo->delayStructure[i];
    if (k >= len || !(w[k] >= 0 && w[k] <= (len - k - 1) / 2)) return -1;
    n = (int) w[k++];
    if (apply) {
      removeLastRingData(rb, ringBufferLength(rb));
      for (j = 0; j < n; j++) {
        TIME_AND_VALUE e;
        e.t = w[k + 2 * j];
        e.value = w[k + 2 * j + 1];
        appendRingData(rb, &e);
      }
      /* The next value that is stored searches the buffer */
      data->simulationInfo->delayEvents[i].time = -DBL_MAX;
    }
    k += 2 * (size_t) n;
  }
  return (long) k;
}
