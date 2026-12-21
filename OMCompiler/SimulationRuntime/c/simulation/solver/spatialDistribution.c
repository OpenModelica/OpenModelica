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

//#if !defined(OMC_NDELAY_EXPRESSIONS) || OMC_NDELAY_EXPRESSIONS>0

/*! \file spatialDistribution.c
 */

#include "spatialDistribution.h"
#include "../../util/omc_error.h"
#include "../../util/ringbuffer.h"
#include "../../openmodelica.h"
#include "../../openmodelica_func.h"
#include "epsilon.h"
#include "dae_mode.h"
#include "external_input.h"
#include "model_help.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>


/**
 * @brief Describing value z(x,t).
 *
 * See Modelica specification 3.7.2.2 spatialDistribution for details
 * on transported quantity z(x,t).
 * https://specification.modelica.org/maint/3.4/Ch3.html#spatialdistribution
 */
typedef struct TRANSPORTED_QUANTITY_DATA {
  double position;    /* position x */
  double value;       /* transported quantity at position x */
} TRANSPORTED_QUANTITY_DATA;

/**
 * @brief Saving an event at given position.
 *
 * The zero crossing function will return 0 on this event,
 * zeroCrossValue until next event position
 * and -1*zeroCrossValue before this event.
 */
typedef struct TRANSPORTED_EVENT_DATA {
  double position;              /* position x */
  double zeroCrossValue;        /* Value of zero crossing at position x
                                 * Either +1 or -1 */
} TRANSPORTED_EVENT_DATA;


/* Private function prototypes */
double interpolateTransportedQuantity(threadData_t *threadData, const TRANSPORTED_QUANTITY_DATA* leftData, const TRANSPORTED_QUANTITY_DATA* rightData, const double interpolationPos);
void addNewNodeSpatialDistribution(threadData_t *threadData, SPATIAL_DISTRIBUTION_DATA* spatialDistribution, modelica_boolean front, double position, double value, modelica_boolean isEvent);
int findOppositeEndSpatialDistribution(threadData_t *threadData, SPATIAL_DISTRIBUTION_DATA* spatialDistribution, double posX, modelica_boolean isPositiveVelocity, double* eventPreValue, double* outValue);
int pruneSpatialDistribution(threadData_t *threadData, SPATIAL_DISTRIBUTION_DATA* spatialDistribution, modelica_boolean isPositiveVelocity);


/* SPATIAL_EPS and SPATIAL_ZERO_DELTA_X are absolute, positions and values are
 * not: scale them, clamped at 1 so nothing gets tighter than unscaled. */
static const double SPATIAL_EPS_ULPS = 8.0;

static double spatialScale(double a, double b) {
  double scaleA = fabs(a);
  double scaleB = fabs(b);
  double scale = (scaleA > scaleB) ? scaleA : scaleB;
  return (scale > 1.0) ? scale : 1.0;
}

static double spatialPosEps(double posA, double posB) {
  return SPATIAL_EPS_ULPS * SPATIAL_EPS * spatialScale(posA, posB);
}

static double spatialValEps(double valA, double valB) {
  return SPATIAL_EPS_ULPS * SPATIAL_EPS * spatialScale(valA, valB);
}

/* Never below the resolution of the position coordinate. */
static double spatialZeroDeltaX(double posA, double posB) {
  double posEps = spatialPosEps(posA, posB);
  return (SPATIAL_ZERO_DELTA_X > posEps) ? SPATIAL_ZERO_DELTA_X : posEps;
}

// ############################################################################
//
// Section for allocating/ deallocating spatial distribution data
//
// ############################################################################


/**
 * @brief Internal commits are safe only when the solver locates the first event.
 * Otherwise the driver must locate it before committing and pruning history.
 */
modelica_boolean spatialDistributionStoresSolverSteps(DATA* data, modelica_boolean solverRootFinding)
{
  return data->modelData->nSpatialDistributions > 0 && solverRootFinding;
}

/** @brief Report missing transport history, optionally clearing the report. */
modelica_boolean spatialDistributionNeedsHistory(DATA* data, modelica_boolean reset)
{
  modelica_boolean needed = FALSE;
  for (unsigned int i = 0; i < data->modelData->nSpatialDistributions; i++) {
    needed |= data->simulationInfo->spatialDistributionData[i].needsHistory;
    if (reset) data->simulationInfo->spatialDistributionData[i].needsHistory = FALSE;
  }
  return needed;
}

/**
 * @brief Refresh inlets and commit after accepting a step and locating its events.
 * @return 0 on success, -1 on model failure.
 */
int storeSpatialDistributionStep(DATA* data, threadData_t* threadData)
{
  if (data->modelData->nSpatialDistributions == 0) return 0;
  if (OMC_ERROR_RAISED()) return -1;
  EVAL_SELECTION* selection = data->simulationInfo->evalSelection;
  data->simulationInfo->evalSelection = NULL;
  spatialDistributionNeedsHistory(data, TRUE);
#ifndef OMC_FMI_RUNTIME
  externalInputUpdate(data);
  data->callback->input_function(data, threadData);
  if (compiledInDAEMode) {
    data->simulationInfo->daeModeData->evaluateDAEResiduals(data, threadData, EVAL_ALGEBRAIC);
  } else
#endif
  {
    data->callback->functionODE(data, threadData);
  }
  data->simulationInfo->evalSelection = selection;
  return data->callback->function_storeSpatialDistribution(data, threadData);
}

/**
 * @brief Keep the transport history after a solver call.
 *
 * With storeSolverSteps the solver finds the events, so each accepted step
 * that ends before tout is stored. Otherwise only check that no read went
 * past the stored history.
 *
 * @param storeSolverSteps  Result of spatialDistributionStoresSolverSteps.
 * @param intermediateStep  The solver accepted a step that ends before tout.
 * @return SPATIAL_DISTRIBUTION_STEP_OK, otherwise the solver must reject the step.
 */
SPATIAL_DISTRIBUTION_STEP_STATUS spatialDistributionAfterSolverCall(DATA* data, threadData_t* threadData, modelica_boolean storeSolverSteps, modelica_boolean intermediateStep)
{
  if (storeSolverSteps) {
    if (intermediateStep && storeSpatialDistributionStep(data, threadData)) {
      return SPATIAL_DISTRIBUTION_STEP_STORE_FAILED;
    }
    return SPATIAL_DISTRIBUTION_STEP_OK;
  }
  if (spatialDistributionNeedsHistory(data, FALSE)) {
    return SPATIAL_DISTRIBUTION_STEP_MISSING_HISTORY;
  }
  return SPATIAL_DISTRIBUTION_STEP_OK;
}

/**
 * @brief Allocates memory for spatial distribution structs.
 *
 * Returns pointer to array with allocated spatial distribution structs.
 * To free memroy call freeSpatialDistribution.
 *
 * @param nSpatialDistributions           Number of spacial distributions to be allocated.
 * @return SPATIAL_DISTRIBUTION_DATA*     Array with allocated spatial distributions.
 */
SPATIAL_DISTRIBUTION_DATA* allocSpatialDistribution(unsigned int nSpatialDistributions) {
  /* Debug info */
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Allocating memory for %i spatial distribution(s).", nSpatialDistributions);

  /* Variables */
  int i;
  SPATIAL_DISTRIBUTION_DATA* spatialDistributionData;

  if (nSpatialDistributions==0) {
    return NULL;
  }

  spatialDistributionData = (SPATIAL_DISTRIBUTION_DATA*) calloc(nSpatialDistributions, sizeof(SPATIAL_DISTRIBUTION_DATA));

  for(i=0; i<nSpatialDistributions; i++) {
    spatialDistributionData[i].index = i;
    spatialDistributionData[i].isInitialized = FALSE;
    spatialDistributionData[i].startPosXSet = FALSE;
    spatialDistributionData[i].startPosX = 0.0;
    spatialDistributionData[i].oldPosX = 0.0;
    spatialDistributionData[i].transportedQuantity = allocDoubleEndedList(sizeof(TRANSPORTED_QUANTITY_DATA)); /* empty double ended list */
    spatialDistributionData[i].storedEvents = allocDoubleEndedList(sizeof(TRANSPORTED_EVENT_DATA));           /* empty double ended list */
    spatialDistributionData[i].lastStoredEventValue = 0;
    spatialDistributionData[i].nWarningsRemovedEvents = 0;
    spatialDistributionData[i].nWarningsOutputEvents = 0;
    spatialDistributionData[i].needsHistory = FALSE;
  }

  return spatialDistributionData;
}


/**
 * @brief Frees array of spatial distributions.
 *
 * @param spatialDistributionData     Array with spatial distribution of length nSpatialDistributions.
 * @param nSpatialDistributions       Length of spatialDistributionData.
 */
void freeSpatialDistribution(SPATIAL_DISTRIBUTION_DATA* spatialDistributionData, unsigned int nSpatialDistributions) {
  /* Debug info */
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Freeing %i spatial distribution(s).", nSpatialDistributions);

  /* Variables */
  int i;

  for(i=0; i<nSpatialDistributions; i++) {
    freeDoubleEndedList(spatialDistributionData[i].transportedQuantity);
    freeDoubleEndedList(spatialDistributionData[i].storedEvents);
  }
}


/**
 * @brief Initializes transportedQuantity of single spacial distribution.
 *
 * Spatial distribution array data->simulationInfo->spatialDistributionData has
 * to be allocated before using allocSpatialDistribution.
 *
 * @param data              Data
 * @param threadData        threadDate for error handling
 * @param index             Index of spatial distribution, has to match position data->simulationInfo->spatialDistributionData[index].
 * @param initialPoints     Array with initial points.
 *                          Is ordered from 0.0 = initialPoints[0] < initialPoints[i] < initialPoints[length] = 1.0
 * @param initialValues     Array with initial values at initial points.
 * @param length            Length of arrays initialPoints and initialValues.
 */
void initSpatialDistribution(DATA* data, threadData_t* threadData, unsigned int index, real_array* initialPoints, real_array* initialValues, unsigned int length) {
  /* Debug info */
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 1, "Initializing spatial distributions (index=%i)", index);

  /* Variables */
  int i;
  SPATIAL_DISTRIBUTION_DATA* spatialDistributionData;
  DOUBLE_ENDED_LIST* transportedQuantityList;
  TRANSPORTED_QUANTITY_DATA tmpData;
  TRANSPORTED_EVENT_DATA eventData;
  int numSamePos = 0;
  double lastZeroCrossValue = -1;
  modelica_real* initPnts = (modelica_real *) initialPoints->data;
  modelica_real* initVals = (modelica_real *) initialValues->data;

  /* Error checking */
  if (fabs(initPnts[0]) > SPATIAL_EPS ) {
    errorStreamPrint(OMC_LOG_STDOUT, 1, "Initialization of spatial distribution with index %i failed.", index);
    errorStreamPrint(OMC_LOG_STDOUT, 0, "initialPoints[0] = %e is not zero.", initPnts[0]);
    messageClose(OMC_LOG_STDOUT);
    goto failed;
  }
  else if (fabs(initPnts[length-1] - 1.0) > SPATIAL_EPS) {
    errorStreamPrint(OMC_LOG_STDOUT, 1, "Initialization of spatial distribution with index %i failed.", index);
    errorStreamPrint(OMC_LOG_STDOUT, 0, "initialPoints[end] = %e is not one.", initPnts[length-1]);
    messageClose(OMC_LOG_STDOUT);
    goto failed;
  }
  for (i=0; i<length-1; i++) {
    if (initPnts[i] > initPnts[i+1]) {
      errorStreamPrint(OMC_LOG_STDOUT, 1, "Initialization of spatial distribution with index %i failed.", index);
      errorStreamPrint(OMC_LOG_STDOUT, 0, "initialPoints[%i] > initialPoints[%i]", i, i+1);
      errorStreamPrint(OMC_LOG_STDOUT, 0, "%f > %f", initPnts[i], initPnts[i+1]);
      messageClose(OMC_LOG_STDOUT);
      goto failed;
    }
  }
  spatialDistributionData = &(data->simulationInfo->spatialDistributionData[index]);
  if (spatialDistributionData->isInitialized) {
    raiseStreamPrint(threadData, "SpatialDistribution was allready allocated!");
    goto failed;
  }

  /* Initialize quantity list */
  transportedQuantityList = spatialDistributionData->transportedQuantity;
  for (i=0; i<length-1; i++) {
    tmpData.position = initPnts[i];
    tmpData.value = initVals[i];
    pushBackDoubleEndedList(transportedQuantityList, (const void*) &tmpData);
    if (initPnts[i] == initPnts[i+1]) {
      numSamePos += 1;
      if (numSamePos > 1) {
        errorStreamPrint(OMC_LOG_STDOUT, 1, "Initialization of spatial distribution with index %i failed.", index);
        errorStreamPrint(OMC_LOG_STDOUT, 0, "initialPoints[%i] = initialPoints[%i] = initialPoints[%i]", i-1, i, i+1);
        errorStreamPrint(OMC_LOG_STDOUT, 0, "Only events with one pre-value and one value are allowed.");
        messageClose(OMC_LOG_STDOUT);
        goto failed;
      }
      eventData.position = initPnts[i];
      lastZeroCrossValue = lastZeroCrossValue*(-1);
      eventData.zeroCrossValue = lastZeroCrossValue;
      pushBackDoubleEndedList(spatialDistributionData->storedEvents, (const void*) &eventData);
    } else {
      numSamePos = 0;
    }
  }
  tmpData.position = initPnts[length-1];
  tmpData.value = initVals[length-1];
  pushBackDoubleEndedList(transportedQuantityList, (const void*) &tmpData);

  spatialDistributionData->isInitialized = TRUE;

  /* Debug info */
  doubleEndedListPrint(transportedQuantityList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "List of events");
  doubleEndedListPrint(spatialDistributionData->storedEvents, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);
  messageClose(OMC_LOG_SPATIALDISTR);
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Finished initializing spatial distribution (index=%i)", index);
  return;

failed:
  messageClose(OMC_LOG_SPATIALDISTR);
  OMC_ERROR_RAISE();
}


// ############################################################################
//
// Section for evaluating spatialDistribution operator
//
// ############################################################################


/**
 * @brief Shift posX so that the operator internally starts at x = 0.
 *
 * The spatialDistribution operator only depends on the change of the spatial
 * coordinate x (the transport distance), not on its absolute value, and its
 * initial profile (initialPoints/initialValues) is stored assuming x(t0) = 0.
 * The initial value of x is captured and subtracted from
 * every subsequent posX, so a model where x has a nonzero start value behaves
 * exactly like one starting at x = 0 (and no longer triggers a spurious
 * "x got reinitialized during an event" error at the initial event).
 *
 * @param spatialDistribution   Spatial distribution to shift for.
 * @param posX                  Value of position x.
 * @return double               posX relative to its initial value.
 */
static double shiftToStartPosX(SPATIAL_DISTRIBUTION_DATA* spatialDistribution, double posX) {
  if (!spatialDistribution->startPosXSet) {
    spatialDistribution->startPosX = posX;
    spatialDistribution->startPosXSet = TRUE;
  }
  return posX - spatialDistribution->startPosX;
}

static void warnStepSizeTooBig(DATA* data, unsigned long* nDisplayed, const char* what, unsigned int index, int nEvents) {
  unsigned long maxWarnDisplays = data->simulationInfo->maxWarnDisplays;

  if (++*nDisplayed > maxWarnDisplays || !OMC_ACTIVE_WARNING_STREAM(OMC_LOG_STDOUT)) {
    return;
  }
  warningStreamPrint(OMC_LOG_STDOUT_OF(OMC_LOG_EVENTS), 1, "%s more then one event from spatialDistribution. Step size to big!", what);
  warningStreamPrint(OMC_LOG_STDOUT_OF(OMC_LOG_EVENTS), 0, "time: %f, spatialDistribution index: %i, number of events: %i", data->localData[0]->timeValue, index, nEvents);
  messageCloseWarning(OMC_LOG_STDOUT);
  if (*nDisplayed == maxWarnDisplays) {
    warningStreamPrintLimitReached(OMC_LOG_STDOUT_OF(OMC_LOG_EVENTS), 0, maxWarnDisplays);
  }
}


/**
 * @brief Set the inflowing boundary value while x stands still.
 *
 * A changed value becomes an event at the boundary. If the boundary already
 * is an event its value is overwritten: the values in between occupy no
 * length of the profile.
 *
 * @param threadData          Thread data for error handling
 * @param spatialDistribution Spatial distribution.
 * @param front               Boolean value if the boundary is the front (true) or the end (false).
 * @param value               New boundary value.
 */
static void storeBoundarySpatialDistribution(threadData_t *threadData, SPATIAL_DISTRIBUTION_DATA* spatialDistribution, modelica_boolean front, double value) {
  DOUBLE_ENDED_LIST* transportedQuantityList = spatialDistribution->transportedQuantity;
  DOUBLE_ENDED_LIST_NODE* edgeNode;
  TRANSPORTED_QUANTITY_DATA* edgeNodeData;
  TRANSPORTED_QUANTITY_DATA* neighborNodeData;

  if (front) {
    edgeNode = getFirstNodeDoubleEndedList(transportedQuantityList);
    neighborNodeData = dataDoubleEndedList(getNextNodeDoubleEndedList(edgeNode));
  } else {
    edgeNode = getLastNodeDoubleEndedList(transportedQuantityList);
    neighborNodeData = dataDoubleEndedList(getPreviousNodeDoubleEndedList(edgeNode));
  }
  edgeNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(edgeNode);

  if (fabs(edgeNodeData->value - value) <= spatialValEps(edgeNodeData->value, value)) {
    return;
  }
  if (fabs(edgeNodeData->position - neighborNodeData->position) < spatialPosEps(edgeNodeData->position, neighborNodeData->position)) {
    infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Overwriting %s event value with %e.", front?"front":"back", value);
    edgeNodeData->value = value;
  } else {
    addNewNodeSpatialDistribution(threadData, spatialDistribution, front, edgeNodeData->position, value, TRUE);
  }
}


/**
 * @brief Store spatial distribution data for an accepted step.
 *
 * @param data                Data
 * @param threadData          Thread data for error handling
 * @param index               Index of spatial distribution.
 * @param in0                 First input to spatial distribution.
 * @param in1                 Second input to spatial distribution
 * @param posX                Value of position x.
 * @param isPositiveVelocity  Boolean describing if velocity v is positive (>=0).
 *                            Velocity v is `v:=der(x)`.
 */
void storeSpatialDistribution(DATA* data, threadData_t *threadData, unsigned int index, double in0, double in1, double posX, modelica_boolean isPositiveVelocity) {
  /* Variables */
  SPATIAL_DISTRIBUTION_DATA* spatialDistribution;
  DOUBLE_ENDED_LIST* transportedQuantityList;
  DOUBLE_ENDED_LIST* storedEventsList;
  int walkedOverEvents = 0;
  int realDirection;
  double deltaX, preValue, outValue;

  /* Access spatialDistribution */
  spatialDistribution = &(data->simulationInfo->spatialDistributionData[index]);
  transportedQuantityList = spatialDistribution->transportedQuantity;
  storedEventsList = spatialDistribution->storedEvents;

  /* Shift x so the operator starts at x = 0 (only the change of x matters) */
  posX = shiftToStartPosX(spatialDistribution, posX);

  /* Debug log */
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 1, "Calling storeSpatialDistribution (index=%i, time=%e)", index, data->localData[0]->timeValue);
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "spatialDistribution(%f, %f, %f, %s)", in0, in1, posX, isPositiveVelocity?"true":"false");
  doubleEndedListPrint(transportedQuantityList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "List of events");
  doubleEndedListPrint(storedEventsList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);

  if (data->simulationInfo->discreteCall) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "Discrete call of storeSpatialDistribution");
    OMC_ERROR_RAISE();
    messageClose(OMC_LOG_SPATIALDISTR);
    return;
  }

  /* Get deltaX */
  deltaX = spatialDistribution->oldPosX - posX;
  if (deltaX > 0) {
    realDirection = 1 /* positive */;
  } else if (deltaX < 0) {
    realDirection = -1 /* negative */;
    deltaX = -deltaX;
  } else {
    realDirection = 0 /* standing still */;
  }

  /* Standing still: x did not move the profile, only the inflowing boundary
   * value changes. oldPosX is kept, so small moves add up until they count. */
  if (deltaX <= spatialZeroDeltaX(spatialDistribution->oldPosX, posX)) {
    storeBoundarySpatialDistribution(threadData, spatialDistribution, isPositiveVelocity, isPositiveVelocity ? in0 : in1);
    if (deltaX > 0 && !data->simulationInfo->initial)
      pruneSpatialDistribution(threadData, spatialDistribution, isPositiveVelocity);
    messageClose(OMC_LOG_SPATIALDISTR);
    return;
  }

  /* deltaX = oldPosX - posX, so realDirection > 0 means x decreased */
  if (realDirection > 0) {
    isPositiveVelocity = FALSE;
  } else if (realDirection < 0) {
    isPositiveVelocity = TRUE;
  }
  if (findOppositeEndSpatialDistribution(threadData, spatialDistribution, posX, isPositiveVelocity, &preValue, &outValue) < 0) {
    messageClose(OMC_LOG_SPATIALDISTR);
    return;
  }
  /* Event nodes go onto the edge position: prune computes edge positions as
   * edge +/- 1, so -posX can be an ulp on the wrong side of the edge. */
  if (isPositiveVelocity) {
    TRANSPORTED_QUANTITY_DATA* front = (TRANSPORTED_QUANTITY_DATA*) firstDataDoubleEndedList(transportedQuantityList);
    if (fabs(-posX - front->position) < spatialPosEps(-posX, front->position)) {
      if (fabs(front->value - in0) > spatialValEps(front->value, in0)) {
        addNewNodeSpatialDistribution(threadData, spatialDistribution, isPositiveVelocity, front->position, in0, TRUE);
      }
    } else {
      addNewNodeSpatialDistribution(threadData, spatialDistribution, isPositiveVelocity, -posX, in0, FALSE);
    }
  } else {
    TRANSPORTED_QUANTITY_DATA* last = (TRANSPORTED_QUANTITY_DATA*) lastDataDoubleEndedList(transportedQuantityList);
    if (fabs(-posX+1 - last->position) < spatialPosEps(-posX+1, last->position)) {
      if (fabs(last->value - in1) > spatialValEps(last->value, in1)) {
        addNewNodeSpatialDistribution(threadData, spatialDistribution, isPositiveVelocity, last->position, in1, TRUE);
      }
    } else {
      addNewNodeSpatialDistribution(threadData, spatialDistribution, isPositiveVelocity, -posX+1, in1, FALSE);
    }
  }

  if (OMC_ERROR_RAISED()) {
    messageClose(OMC_LOG_SPATIALDISTR);
    return;
  }

  /* Remove nodes that droppen of spatial distribution */
  walkedOverEvents = pruneSpatialDistribution(threadData, spatialDistribution, isPositiveVelocity);
  if (walkedOverEvents > 1) {
    warnStepSizeTooBig(data, &spatialDistribution->nWarningsRemovedEvents, "Removed", index, walkedOverEvents);
  }

  /* Update oldPosX */
  spatialDistribution->oldPosX = posX;
  messageClose(OMC_LOG_SPATIALDISTR);
  return;
}


/**
 * @brief Evaluate spatialDistribution operator.
 *
 * (out0, out1) = spatialDistribution (posX, isPositiveVelocity)
 * If an event was outputted integrator needs to iterate.
 * History is stored only after accepting a step.
 * Missing history raises a recoverable error and returns NaN.
 *
 * @param data                Data
 * @param threadData          Thread data for error handling
 * @param index               Index of spatial distribution.
 * @param posX                Value of position x.
 * @param isPositiveVelocity  Boolean describing if velocity v is positive (>=0).
 *                            Velocity v is `v:=der(x)`.
 * @param out1                Second output of spatial distribution.
 * @return double             out0, first output of spatial distribution.
 */
double spatialDistribution(DATA* data, threadData_t *threadData, unsigned int index, double posX, modelica_boolean isPositiveVelocity, double* out1) {
  /* Variables */
  SPATIAL_DISTRIBUTION_DATA* spatialDistribution;
  DOUBLE_ENDED_LIST* transportedQuantityList;
  TRANSPORTED_QUANTITY_DATA* firstNodeData;
  TRANSPORTED_QUANTITY_DATA* lastNodeData;
  int walkedOverEvents;
  double eventPreValue = NAN;   /* only written if an event is walked over */
  double outValue;
  double out0;      /* First output variable */
  double out1Val;   /* Second output variable, only written to *out1 if out1 != NULL */

  /* Access spatialDistribution */
  spatialDistribution = &(data->simulationInfo->spatialDistributionData[index]);
  transportedQuantityList = spatialDistribution->transportedQuantity;

  if (data->simulationInfo->initial) {
    spatialDistribution->startPosX = posX;
    spatialDistribution->startPosXSet = TRUE;
  }
  /* Shift x so the operator starts at x = 0 (only the change of x matters) */
  posX = shiftToStartPosX(spatialDistribution, posX);

  /* Debug log */
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 1, "Calling spatialDistribution (index=%i, time=%e)", index, data->localData[0]->timeValue);
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "(out0,out1) = spatialDistribution(x=%f, isPositiveVelocity=%s)", posX, isPositiveVelocity?"true":"false");
  doubleEndedListPrint(transportedQuantityList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);

  /* Get value of ou0/out1 by walkling over list */
  walkedOverEvents = findOppositeEndSpatialDistribution(threadData, spatialDistribution, posX, isPositiveVelocity, &eventPreValue, &outValue);

  if (walkedOverEvents < 0) {
    messageClose(OMC_LOG_SPATIALDISTR);
    if (out1) *out1 = NAN;
    return NAN;
  }

  /* Handle events that would come out of spatialDistribution */
  if (walkedOverEvents > 1) {
    warnStepSizeTooBig(data, &spatialDistribution->nWarningsOutputEvents, "Need to output", index, walkedOverEvents);
  }
  if (walkedOverEvents>0 && !isnan(eventPreValue) &&
      (!data->simulationInfo->discreteCall || data->simulationInfo->initial || posX == spatialDistribution->oldPosX)) {
    infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Found event in spatial distribution at time %f", data->localData[0]->timeValue);
    outValue = eventPreValue;
  }

  /* MLS 3.7.4.2 uses the stored incoming value to avoid an algebraic loop. */
  firstNodeData = (TRANSPORTED_QUANTITY_DATA*) firstDataDoubleEndedList(transportedQuantityList);
  lastNodeData = (TRANSPORTED_QUANTITY_DATA*) lastDataDoubleEndedList(transportedQuantityList);
  if (isPositiveVelocity) {
    out0 = firstNodeData->value;
    out1Val = outValue;
  } else {
    out0 = outValue;
    out1Val = lastNodeData->value;
  }

  if (out1 != NULL) {
    *out1 = out1Val;
  }

  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "(out0,out1) = (%f, %f)", out0, out1Val);
  messageClose(OMC_LOG_SPATIALDISTR);
  return out0;
}


// ############################################################################
//
// Section for evaluating spatialDistribution zero-crossing function
//
// ############################################################################


/**
 * @brief Event indicator for the next discontinuity leaving the profile.
 *
 * @param data                Data
 * @param threadData          threadDate for error handling
 * @param index               Index of spatial distribution, has to match position data->simulationInfo->spatialDistributionData[index].
 * @param posX                Value of position x.
 * @param isPositiveVelocity  Selects the outgoing boundary.
 * @return double             Value of zeroCrossing at position posX.
 *
 * Event positions are compared with the absolute SPATIAL_EPS: a wider tolerance
 * flips the value before the event is reached, leaving no sign change to find.
 */
double spatialDistributionZeroCrossing(DATA* data, threadData_t *threadData, unsigned int index, unsigned int relationIndex, double posX, modelica_boolean isPositiveVelocity) {
  /* Variables */
  SPATIAL_DISTRIBUTION_DATA* spatialDistribution;
  DOUBLE_ENDED_LIST* storedEventsList;
  DOUBLE_ENDED_LIST_NODE* currentNode;
  TRANSPORTED_EVENT_DATA* currentNodeData;
  double zeroCrossingValue = -1;

  /* Access spatialDistribution */
  spatialDistribution = &(data->simulationInfo->spatialDistributionData[index]);
  storedEventsList = spatialDistribution->storedEvents;

  /* Shift x so the operator starts at x = 0 (only the change of x matters).
   * Do NOT capture the start position here: the zero-crossing function is
   * evaluated unconditionally by the solver, also while the operator is frozen
   * inside an inactive if-branch. Capturing the start position here would mark
   * the operator as started too early and make the guarded storeSpatialDistribution/
   * spatialDistribution calls see a spurious jump in x (#16099). */
  if (spatialDistribution->startPosXSet) {
    posX = posX - spatialDistribution->startPosX;
  } else {
    /* Not started: its zero point will be the x of its first call, so report the
     * value it will have then (x = 0 in the operator's own coordinate). Using the
     * x the inactive branch is not reading would let activating the branch flip
     * the crossing, reporting an event for a discontinuity that has not moved. */
    posX = 0.0;
  }

  if (doubleEndedListLen(storedEventsList) == 0) {
    zeroCrossingValue = spatialDistribution->lastStoredEventValue
      ? (isPositiveVelocity ? 1 : -1) * spatialDistribution->lastStoredEventValue
      : data->simulationInfo->zeroCrossingsPre[relationIndex];
    infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "spatialDistributionZeroCrossing(%e) = %e (no stored events, returning previous value)", posX, zeroCrossingValue);
    return zeroCrossingValue;
  }

  /* Track the next outgoing event so a trial cannot skip an even number of jumps. */
  currentNode = isPositiveVelocity ? getLastNodeDoubleEndedList(storedEventsList) : getFirstNodeDoubleEndedList(storedEventsList);
  currentNodeData = dataDoubleEndedList(currentNode);
  if (isPositiveVelocity) {
    zeroCrossingValue = -posX+1 >= currentNodeData->position - SPATIAL_EPS
      ? -currentNodeData->zeroCrossValue : currentNodeData->zeroCrossValue;
  } else {
    zeroCrossingValue = -posX <= currentNodeData->position + SPATIAL_EPS
      ? currentNodeData->zeroCrossValue : -currentNodeData->zeroCrossValue;
  }


  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "List of events for spatialDistributionZeroCrossing(%e) = %e", posX, zeroCrossingValue);
  doubleEndedListPrint(storedEventsList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);

  return zeroCrossingValue;
}


// ############################################################################
//
// Section for "small" helper functions
//
// ############################################################################


/**
 * @brief Linear interpolation between left and right (position,value) pair at given position.
 *
 * leftData->position < interpolationPos < rightData->position must hold.
 *
 * @param leftData                Left (position,value) pair
 * @param rightData               Right (position,value) pair
 * @param interpolationPos        Position where to interpolate.
 * @return double                 Interpolated value
 */
double interpolateTransportedQuantity(threadData_t *threadData, const TRANSPORTED_QUANTITY_DATA* leftData, const TRANSPORTED_QUANTITY_DATA* rightData, const double interpolationPos) {
  double leftPosition, rightPosition;
  double leftValue, rightValue;
  double distPos;
  double interpolatedValue;

  leftPosition = leftData->position;
  leftValue = leftData->value;
  rightPosition = rightData->position;
  rightValue = rightData->value;
  distPos = rightPosition - leftPosition;

  assertStreamReturn(threadData, distPos > 0, leftValue, "interpolateTransportedQuantity: wrong order or same position!");

  interpolatedValue = leftValue  * ((rightPosition-interpolationPos)/distPos)
                    + rightValue * ((interpolationPos-leftPosition)/distPos);

  return interpolatedValue;
}


/**
 * @brief Remove stored events that lie outside of a new edge position.
 *
 * @param spatialDistribution   Spatial distribution.
 * @param front                 Boolean value if the edge is the front (true) or the end (false).
 * @param position              Position of the new edge node.
 */
static void removeStaleEventsSpatialDistribution(SPATIAL_DISTRIBUTION_DATA* spatialDistribution, modelica_boolean front, double position) {
  DOUBLE_ENDED_LIST* storedEventsList = spatialDistribution->storedEvents;
  TRANSPORTED_EVENT_DATA* eventData;

  while (doubleEndedListLen(storedEventsList) > 0) {
    eventData = front ? firstDataDoubleEndedList(storedEventsList) : lastDataDoubleEndedList(storedEventsList);
    if (front ? eventData->position >= position : eventData->position <= position) {
      break;
    }
    infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Removing stale event (%e,%e).", eventData->position, eventData->zeroCrossValue);
    spatialDistribution->lastStoredEventValue = eventData->zeroCrossValue;
    if (front) {
      removeFirstDoubleEndedList(storedEventsList);
    } else {
      removeLastDoubleEndedList(storedEventsList);
    }
  }
}


/**
 * @brief Adding new pair (position, value) to front or back of spatial distribution.
 *
 * For positive velocity add at frond, else at back.
 * If this node is an event node add an event to stored events list as well.
 *
 * @param transportedQuantityList     Double ended list representing spatial distribution.
 * @param front                       Boolean value if node should be added at the front (true) or the end (false).
 * @param position                    Position of new node.
 * @param value                       Value of new node.
 * @param isEvent                     Boolean value if new node is an event node.
 */
void addNewNodeSpatialDistribution(threadData_t *threadData, SPATIAL_DISTRIBUTION_DATA* spatialDistribution, modelica_boolean front, double position, double value, modelica_boolean isEvent) {
  /* Variables */
  DOUBLE_ENDED_LIST* transportedQuantityList = spatialDistribution->transportedQuantity;
  DOUBLE_ENDED_LIST* storedEventsList = spatialDistribution->storedEvents;
  TRANSPORTED_QUANTITY_DATA newNodeData;
  TRANSPORTED_EVENT_DATA newEventNodeData;

  /* New node */
  newNodeData.position = position;
  newNodeData.value = value;
  newEventNodeData.position = position;

  /* Add node to transported quantity list */
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Adding (%e,%e) at %s.", newNodeData.position, newNodeData.value, front?"front":"back");
  if (front) {
    // Make sure new first node is smaller then previous first node
    TRANSPORTED_QUANTITY_DATA* oldFront = (TRANSPORTED_QUANTITY_DATA*) firstDataDoubleEndedList(transportedQuantityList);
    assertStreamReturn(threadData, position<=oldFront->position, , "New front position is not smaller then previous first node.");
    pushFrontDoubleEndedList(transportedQuantityList, (const void*) &newNodeData);
  } else {
    // Make sure new first node is smaller then previous first node
    TRANSPORTED_QUANTITY_DATA* oldEnd = (TRANSPORTED_QUANTITY_DATA*) lastDataDoubleEndedList(transportedQuantityList);
    assertStreamReturn(threadData, position>=oldEnd->position, , "New end position is not bigger then previous last node.");
    pushBackDoubleEndedList(transportedQuantityList, (const void*) &newNodeData);
  }

  /* Add event to stored event list */
  if (isEvent) {
    removeStaleEventsSpatialDistribution(spatialDistribution, front, position);
    if (front) {
      if (doubleEndedListLen(storedEventsList) == 0) {
        if (spatialDistribution->lastStoredEventValue==0) {
          newEventNodeData.zeroCrossValue = 1;
        } else {
          newEventNodeData.zeroCrossValue = -spatialDistribution->lastStoredEventValue;
        }
      } else {
        // Make sure new first node is smaller then previous first node
        TRANSPORTED_EVENT_DATA* oldEventFront = (TRANSPORTED_EVENT_DATA*) firstDataDoubleEndedList(storedEventsList);
        assertStreamReturn(threadData, position<=oldEventFront->position, , "New front position is not smaller then previous first event node.");
        newEventNodeData.zeroCrossValue = oldEventFront->zeroCrossValue*(-1);
      }
      pushFrontDoubleEndedList(storedEventsList, (const void*) &newEventNodeData);
    } else {
      if (doubleEndedListLen(storedEventsList) == 0) {
        newEventNodeData.zeroCrossValue = spatialDistribution->lastStoredEventValue ? -spatialDistribution->lastStoredEventValue : 1;
      } else {
        // Make sure new first node is smaller then previous first node
        TRANSPORTED_EVENT_DATA* oldEventEnd = (TRANSPORTED_EVENT_DATA*) lastDataDoubleEndedList(storedEventsList);
        assertStreamReturn(threadData, position>=oldEventEnd->position, , "New end position is not bigger then previous last event node.");
        newEventNodeData.zeroCrossValue = oldEventEnd->zeroCrossValue*(-1);
      }
      pushBackDoubleEndedList(storedEventsList, (const void*) &newEventNodeData);
    }
    infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Adding event (%e,%e) at %s.", newEventNodeData.position, newEventNodeData.zeroCrossValue, front?"front":"back");
  }

  /* Debug prints */
  doubleEndedListPrint(transportedQuantityList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "List of events");
  doubleEndedListPrint(storedEventsList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);
}


/**
 * @brief Gets value from opposite end of list.
 *
 * @param transportedQuantityList     Double ended list containing spatial distribution.
 * @param isPositiveVelocity          Boolean describing if velocity v is positive (>=0).
 *                                    Velocity v is `v:=der(x)`.
 * @param eventPreValue               On output containing value of first/last node before event.
 *                                    This value is only written when function returned 1 or greater.
 * @return int                        Return number of events that were encountered, -1 on an error.
 */
int findOppositeEndSpatialDistribution(threadData_t *threadData, SPATIAL_DISTRIBUTION_DATA* spatialDistribution, double posX, modelica_boolean isPositiveVelocity, double* eventPreValue, double* outValue) {
  /* Variables */
  DOUBLE_ENDED_LIST* transportedQuantityList = spatialDistribution->transportedQuantity;
  DOUBLE_ENDED_LIST_NODE* currentNode;
  DOUBLE_ENDED_LIST_NODE* firstNode;
  DOUBLE_ENDED_LIST_NODE* lastNode;
  DOUBLE_ENDED_LIST_NODE* prevVisitedNode;
  TRANSPORTED_QUANTITY_DATA* currentNodeData;
  TRANSPORTED_QUANTITY_DATA* prevVisitedNodeData;
  TRANSPORTED_QUANTITY_DATA* firstNodeData;
  TRANSPORTED_QUANTITY_DATA* lastNodeData;
  double edgeNodePosition;
  double readPosition;
  double currentDistance;
  int walkedOverEvents = 0;

  /* Step 0
   * Check if we are still in spatialDistribution intervall or if deltaX > 1
   */
  firstNode = getFirstNodeDoubleEndedList(transportedQuantityList);
  firstNodeData = firstDataDoubleEndedList(transportedQuantityList);
  lastNode = getLastNodeDoubleEndedList(transportedQuantityList);
  lastNodeData = lastDataDoubleEndedList(transportedQuantityList);
  if ((isPositiveVelocity && -posX+1 < firstNodeData->position - spatialPosEps(-posX+1, firstNodeData->position)) ||
      (!isPositiveVelocity && -posX > lastNodeData->position + spatialPosEps(-posX, lastNodeData->position))) {
    spatialDistribution->needsHistory = TRUE;
    omc_error_raise(threadData);
    return -1;
  }

  /* Step 1
   * Walk from the opposite end to the read position: z(1,t) sits at -posX+1 and
   * z(0,t) at -posX, for the x of this call. Clamped to the stored profile in
   * case x moved backwards since the last stored step.
   */
  if (isPositiveVelocity) {
    edgeNodePosition = firstNodeData->position;
    readPosition = -posX+1;
    if (readPosition > lastNodeData->position) {
      readPosition = lastNodeData->position;
    }
    currentNode = lastNode;
  } else {
    edgeNodePosition = lastNodeData->position;
    readPosition = -posX;
    if (readPosition < firstNodeData->position) {
      readPosition = firstNodeData->position;
    }
    currentNode = firstNode;
  }
  currentNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(currentNode);

  currentDistance = fabs(currentNodeData->position - edgeNodePosition);
  if (currentDistance + spatialPosEps(currentNodeData->position, edgeNodePosition) < 1) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "Error for spatialDistribution in function findOppositeEndSpatialDistribution.\nThis case should not be possible. Please open a bug report about it.");
    OMC_ERROR_RAISE();
    return -1;
  }

  /* Move to neighbor */
  prevVisitedNode = currentNode;
  prevVisitedNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(prevVisitedNode);

  while (currentNode != NULL) {
    if (isPositiveVelocity) {
      currentNode = getPreviousNodeDoubleEndedList(currentNode);
    } else {
      currentNode = getNextNodeDoubleEndedList(currentNode);
    }
    if(currentNode == NULL) {
      break;
    }
    currentNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(currentNode);

    /* Check for event:
     * Current node position equal to previous visited node position
     */
    if (fabs(prevVisitedNodeData->position - currentNodeData->position) < spatialPosEps(prevVisitedNodeData->position, currentNodeData->position)) {
      if (walkedOverEvents == 0) *eventPreValue = prevVisitedNodeData->value;
      walkedOverEvents += 1;
    }

    /* Check if the read position is passed */
    currentDistance = fabs(currentNodeData->position - readPosition);
    if (currentDistance > spatialPosEps(currentNodeData->position, readPosition) &&
        (isPositiveVelocity ? currentNodeData->position < readPosition
                            : currentNodeData->position > readPosition)) {
      break;
    } else {
      prevVisitedNode = currentNode;
      prevVisitedNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(prevVisitedNode);
    }
  }

  /* Step 2
   * Interpolate at the read position.
   */
  if (currentNode == NULL) {
    /* Read position is at or beyond the far end of the stored profile */
    if (isPositiveVelocity) {
      *outValue = firstNodeData->value;
    } else {
      *outValue = lastNodeData->value;
    }
  } else {
    if (isPositiveVelocity) {
      *outValue = interpolateTransportedQuantity(threadData, currentNodeData, prevVisitedNodeData, readPosition);
    } else {
      *outValue = interpolateTransportedQuantity(threadData, prevVisitedNodeData, currentNodeData, readPosition);
    }
  }

  return walkedOverEvents;
}



/**
 * @brief Remove nodes until distance between first and last element is 1.
 *
 * @param transportedQuantityList     Double ended list containing spatial distribution.
 * @param isPositiveVelocity          Boolean describing if velocity v is positive (>=0).
 *                                    Velocity v is `v:=der(x)`.
 * @param eventPreValue               On output containing value of first/last node before event.
 *                                    This value is only written when function returned 1 or greater.
 * @return int                        Return number of events that were encountered.
 */
int pruneSpatialDistribution(threadData_t *threadData, SPATIAL_DISTRIBUTION_DATA* spatialDistribution, modelica_boolean isPositiveVelocity) {
  /* Variables */
  DOUBLE_ENDED_LIST* transportedQuantityList = spatialDistribution->transportedQuantity;
  DOUBLE_ENDED_LIST* storedEventsList = spatialDistribution->storedEvents;
  DOUBLE_ENDED_LIST_NODE* edgeNode;
  DOUBLE_ENDED_LIST_NODE* currentNode;
  DOUBLE_ENDED_LIST_NODE* prevVisitedNode;
  TRANSPORTED_QUANTITY_DATA* edgeNodeData;
  TRANSPORTED_QUANTITY_DATA* currentNodeData;
  TRANSPORTED_QUANTITY_DATA* prevVisitedNodeData;
  TRANSPORTED_EVENT_DATA* eventData;
  int walkedOverEvents = 0;
  int i;
  double currentDistance;

  /* Step 1
   * Walk over list, starting from opposite side of edgeNode,
   * until distance between currentNode and edgeNode < 1.
   */
  if (isPositiveVelocity) {
    edgeNode = getFirstNodeDoubleEndedList(transportedQuantityList);
    currentNode = getLastNodeDoubleEndedList(transportedQuantityList);
  } else {
    edgeNode = getLastNodeDoubleEndedList(transportedQuantityList);
    currentNode = getFirstNodeDoubleEndedList(transportedQuantityList);
  }
  edgeNodeData  = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(edgeNode);
  currentNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(currentNode);

  currentDistance = fabs(currentNodeData->position - edgeNodeData->position);
  if (currentDistance + spatialPosEps(currentNodeData->position, edgeNodeData->position) < 1) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "Error for spatialDistribution in function pruneSpatialDistribution.\nThis case should not be possible. Please open a bug reoprt about it.");
    OMC_ERROR_RAISE();
    return walkedOverEvents;
  }

  /* Move to neighbor */
  prevVisitedNode = currentNode;
  prevVisitedNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(prevVisitedNode);

  while (currentNode != edgeNode) {
    if (isPositiveVelocity) {
      currentNode = getPreviousNodeDoubleEndedList(currentNode);
    } else {
      currentNode = getNextNodeDoubleEndedList(currentNode);
    }
    currentNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(currentNode);

    /* Check for event:
     * Current node position equal to previous visited node position
     */
    if (fabs(prevVisitedNodeData->position - currentNodeData->position) < spatialPosEps(prevVisitedNodeData->position, currentNodeData->position)) {
      walkedOverEvents += 1;
    }

    /* Check if distance between currentNode and edgeNode is < 1 */
    currentDistance = fabs(currentNodeData->position - edgeNodeData->position);
    if (currentDistance + spatialPosEps(currentNodeData->position, edgeNodeData->position) < 1) {
      break;
    } else {
      prevVisitedNode = currentNode;
      prevVisitedNodeData = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(prevVisitedNode);
    }
  }

  /* Step 2
   * Interpolate at edgeNode->position +/- 1.
   */
  if (currentDistance + spatialPosEps(currentNodeData->position, edgeNodeData->position) < 1) {
    if (isPositiveVelocity) {
      prevVisitedNodeData->value = interpolateTransportedQuantity(threadData, currentNodeData, prevVisitedNodeData, edgeNodeData->position + 1);
      prevVisitedNodeData->position = edgeNodeData->position + 1;
    } else {
      prevVisitedNodeData->value = interpolateTransportedQuantity(threadData, prevVisitedNodeData, currentNodeData, edgeNodeData->position - 1);
      prevVisitedNodeData->position = edgeNodeData->position - 1;
    }
    infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Interpolate at %s", isPositiveVelocity?"end":"front");
  }

  /* Step 3
   * Remove all nodes that have a distance to edge > 1.
   */
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "Removing nodes %s node %p", isPositiveVelocity?"after":"before", (void*)prevVisitedNode);
  if (isPositiveVelocity) {
    clearAfterNodeDoubleEndedList(transportedQuantityList, prevVisitedNode);
  } else {
    clearBeforeNodeDoubleEndedList(transportedQuantityList, prevVisitedNode);
  }

  /* Remove the events whose profile jumps were handled above. */
  for (i = 0; i < walkedOverEvents && doubleEndedListLen(storedEventsList) > 0; i++) {
    eventData = isPositiveVelocity ? lastDataDoubleEndedList(storedEventsList) : firstDataDoubleEndedList(storedEventsList);
    spatialDistribution->lastStoredEventValue = eventData->zeroCrossValue;
    if (isPositiveVelocity) removeLastDoubleEndedList(storedEventsList);
    else removeFirstDoubleEndedList(storedEventsList);
  }

  /* Debug prints */
  doubleEndedListPrint(transportedQuantityList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);
  infoStreamPrint(OMC_LOG_SPATIALDISTR, 0, "List of events");
  doubleEndedListPrint(storedEventsList, OMC_LOG_SPATIALDISTR, &printTransportedQuantity);

  return walkedOverEvents;
}


/**
 * @brief Print transported quantity data to stream.
 *
 * Prints tuple (position, value).
 *
 * @param data          Void pointer to transportedQuantityData.
 *                      Will be casted to TRANSPORTED_QUANTITY_DATA*.
 * @param stream        Stream of OMC_LOG_STREAM type.
 * @param nodePointer   Address of node storing this data.
 */
void printTransportedQuantity(void* data, int stream, void* nodePointer) {
  TRANSPORTED_QUANTITY_DATA* transportedQuantityData = (TRANSPORTED_QUANTITY_DATA*) data;
  infoStreamPrint(stream, 0, "%p: (%e,%e)", nodePointer, transportedQuantityData->position, transportedQuantityData->value);
}


//#endif

/**
 * @brief The spatialDistribution operators as flat words, for an FMU state.
 *
 * Per operator its scalar fields, then the transported quantity and the stored
 * events, each led by its length.
 *
 * @param data    Runtime data struct.
 * @param out     Receives the words, or NULL to only count them.
 * @return        Number of words.
 */
size_t spatialDistributionStateWords(DATA* data, double* out)
{
  size_t k = 0;
  unsigned int i;
  DOUBLE_ENDED_LIST_NODE* node;

  if (!data->simulationInfo->spatialDistributionData) {
    return 0;
  }
  for (i = 0; i < data->modelData->nSpatialDistributions; i++) {
    SPATIAL_DISTRIBUTION_DATA* s = &data->simulationInfo->spatialDistributionData[i];
    if (out) {
      out[k] = s->isInitialized;
      out[k+1] = s->oldPosX;
      out[k+2] = s->startPosXSet;
      out[k+3] = s->startPosX;
      out[k+4] = s->lastStoredEventValue;
      out[k+5] = (double) s->nWarningsRemovedEvents;
      out[k+6] = (double) s->nWarningsOutputEvents;
      out[k+7] = doubleEndedListLen(s->transportedQuantity);
    }
    k += 8;
    for (node = getFirstNodeDoubleEndedList(s->transportedQuantity); node; node = getNextNodeDoubleEndedList(node)) {
      TRANSPORTED_QUANTITY_DATA* q = (TRANSPORTED_QUANTITY_DATA*) dataDoubleEndedList(node);
      if (out) {
        out[k] = q->position;
        out[k+1] = q->value;
      }
      k += 2;
    }
    if (out) out[k] = doubleEndedListLen(s->storedEvents);
    k++;
    for (node = getFirstNodeDoubleEndedList(s->storedEvents); node; node = getNextNodeDoubleEndedList(node)) {
      TRANSPORTED_EVENT_DATA* e = (TRANSPORTED_EVENT_DATA*) dataDoubleEndedList(node);
      if (out) {
        out[k] = e->position;
        out[k+1] = e->zeroCrossValue;
      }
      k += 2;
    }
  }
  return k;
}

/**
 * @brief Inverse of spatialDistributionStateWords.
 *
 * @param data    Runtime data struct.
 * @param w       Words spatialDistributionStateWords wrote.
 * @param len     Number of words available.
 * @param apply   0 to only check the words.
 * @return        Number of words read, or -1 if they are not what it wrote.
 */
long setSpatialDistributionStateWords(DATA* data, const double* w, size_t len, int apply)
{
  size_t k = 0;
  unsigned int i;
  int j, n;

  if (!data->simulationInfo->spatialDistributionData) {
    return 0;
  }
  for (i = 0; i < data->modelData->nSpatialDistributions; i++) {
    SPATIAL_DISTRIBUTION_DATA* s = &data->simulationInfo->spatialDistributionData[i];
    if (k + 9 > len || !(w[k+7] >= 0 && w[k+7] <= (len - k - 9) / 2)) return -1;
    n = (int) w[k+7];
    if (apply) {
      s->needsHistory = FALSE;
      s->isInitialized = w[k] != 0;
      s->oldPosX = w[k+1];
      s->startPosXSet = w[k+2] != 0;
      s->startPosX = w[k+3];
      s->lastStoredEventValue = (int) w[k+4];
      s->nWarningsRemovedEvents = (unsigned long) w[k+5];
      s->nWarningsOutputEvents = (unsigned long) w[k+6];
      clearDoubleEndedList(s->transportedQuantity);
      for (j = 0; j < n; j++) {
        TRANSPORTED_QUANTITY_DATA q;
        q.position = w[k + 8 + 2 * j];
        q.value = w[k + 9 + 2 * j];
        pushBackDoubleEndedList(s->transportedQuantity, &q);
      }
    }
    k += 8 + 2 * (size_t) n;
    if (!(w[k] >= 0 && w[k] <= (len - k - 1) / 2)) return -1;
    n = (int) w[k++];
    if (apply) {
      clearDoubleEndedList(s->storedEvents);
      for (j = 0; j < n; j++) {
        TRANSPORTED_EVENT_DATA e;
        e.position = w[k + 2 * j];
        e.zeroCrossValue = w[k + 2 * j + 1];
        pushBackDoubleEndedList(s->storedEvents, &e);
      }
    }
    k += 2 * (size_t) n;
  }
  return (long) k;
}
