/*
 * This file belongs to the OpenModelica Run-Time System
 *
 * Copyright (c) 1998-2027, Open Source Modelica Consortium (OSMC), c/o Linköpings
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


#include <stdlib.h>
#include <string.h>
#include <float.h>
#include <math.h>

#include "../../openmodelica.h"
#include "../../simulation_data.h"
#include "../../openmodelica_func.h"
#include "../../util/omc_error.h"
#include "../../util/varinfo.h"
#include "model_help.h"
#include "../arrayIndex.h"
#include "../options.h"
#include "../simulation_info_json.h"
#include "../../util/omc_msvc.h" /* for freaking round! */
#include "nonlinearSystem.h"
#include "linearSystem.h"
#include "mixedSystem.h"
#include "delay.h"
#include "epsilon.h"
#include "discrete_changes.h"
#include "stateset.h"
#include "spatialDistribution.h"
#include "../eval_dep.h"
#include "../jacobian_util.h"
#include "../simulation_input.h"

/* Private function prototypes */
void* syncTimerListAlloc(const void* data);
void syncTimerListFree(void* data);
void syncTimerListCopy(void* dest, const void* src);

int maxEventIterations = 20;
double linearSparseSolverMaxDensity = DEFAULT_FLAG_LSS_MAX_DENSITY;
int linearSparseSolverMinSize = DEFAULT_FLAG_LSS_MIN_SIZE;
double nonlinearSparseSolverMaxDensity = DEFAULT_FLAG_NLSS_MAX_DENSITY;
int nonlinearSparseSolverMinSize = DEFAULT_FLAG_NLSS_MIN_SIZE;
double maxStepFactor = 1e12;
double newtonXTol = 1e-12;
double newtonFTol = 1e-12;
int newtonMaxSteps = DEFAULT_FLAG_NEWTON_MAX_STEPS;
int maxJacUpdate[4] = {10,3,1,1};
double steadyStateTol = 1e-3;
const size_t SIZERINGBUFFER = 3;
int compiledInDAEMode = 0;
double numericalDifferentiationDeltaXlinearize = 1e-8;
double numericalDifferentiationDeltaXsolver = 1e-8;
double homAdaptBend = 0.5;
double homHEps = 1e-5;
int homMaxLambdaSteps = 0;
int homMaxNewtonSteps = 20;
int homMaxTries = 10;
double homTauDecreasingFactor = 10.0;
double homTauDecreasingFactorPredictor = 2.0;
double homTauIncreasingFactor = 2.0;
double homTauIncreasingThreshold = 10.0;
double homTauMax = 10.0;
double homTauMin = 1e-4;
double homTauStart = 0.2;
int homBacktraceStrategy = 1;

static OMC_THREAD_LOCAL double tolZC;

static void deactivateSamples(DATA *data)
{
  if (!data->simulationInfo->sampleActivated) {
    return;
  }
  for (int i = 0; i < data->modelData->nSamples; i++) {
    if (data->simulationInfo->samples[i]) {
      data->simulationInfo->samples[i] = 0;
      advanceSample(data, i);
    }
  }
}

static void reportUnsolvedEvent(DATA *data)
{
  int indexes[2] = {1, data->simulationInfo->heldSolution};
  int stream = data->simulationInfo->unsolvedEventReported ? OMC_LOG_EVENTS : OMC_LOG_STDOUT;

  data->simulationInfo->unsolvedEventReported = TRUE;
  warningStreamPrintWithEquationIndexes(stream, omc_dummyFileInfo, 0, indexes,
    "Found no solution of nonlinear system %d at the event at time %g: its relations contradict its solution. "
    "The simulation continues with the relations that caused the event. "
    "Possibly the model needs pre() in this loop.", indexes[1], data->localData[0]->timeValue);
}

/**
 * @brief Evaluate `functionDAE` until no discrete changes occur.
 *
 * `pre` stays fixed until the equations and their relations are solved (MLS 3.7, appendix B).
 * If the relations come back to an earlier combination, there is no such solution.
 *
 * @param data          Data object.
 * @param threadData    thread data for error handling.
 * @param states        Memory for the states at the start of a round.
 * @param earlier       Memory for the relations of an earlier round.
 */
static void iterateDiscreteSystem(DATA *data, threadData_t *threadData, modelica_real *states, modelica_boolean *earlier)
{
  const size_t sizeStates = data->modelData->nStates*sizeof(modelica_real);
  const size_t sizeRelations = data->modelData->nRelations*sizeof(modelica_boolean);
  int numEventIterations = 0;
  int numHeld = 0;
  modelica_boolean repeated = FALSE;
  modelica_boolean discreteChanged;
  modelica_boolean relationChanged;

  for (;;)
  {
    memcpy(states, data->localData[0]->realVars, sizeStates);
    data->simulationInfo->heldSolution = 0;
    data->callback->functionDAE(data, threadData);
    if (OMC_ERROR_RAISED()) {
      return;
    }
    if (numEventIterations++ > maxEventIterations) {
      raiseStreamPrint(threadData, "Simulation terminated due to too many, i.e. %d, event iterations.\nThis could either indicate an inconsistent system or an undersized limit of event iterations.\nThe limit of event iterations can be specified using the runtime flag '–%s=<value>'.", maxEventIterations, FLAG_NAME[FLAG_MAX_EVENT_ITERATIONS]);
      return;
    }

    relationChanged = checkRelations(data);
    discreteChanged = checkForDiscreteChanges(data, threadData);
    if (!discreteChanged && !data->simulationInfo->needToIterate && !relationChanged) {
      break;
    }
    data->simulationInfo->discreteStateChanged = TRUE;

    if (data->simulationInfo->heldSolution && !(repeated && discreteChanged)) {
      repeated = repeated || (numHeld > 0 && memcmp(earlier, data->simulationInfo->relations, sizeRelations) == 0);
      numHeld++;
      if (!repeated && (numHeld & (numHeld - 1)) == 0) {
        memcpy(earlier, data->simulationInfo->relationsPre, sizeRelations);
      }
      /* undo a reinit */
      memcpy(data->localData[0]->realVars, states, sizeStates);
    } else {
      if (data->simulationInfo->heldSolution) {
        reportUnsolvedEvent(data);
      }
      numHeld = 0;
      repeated = FALSE;
      deactivateSamples(data);
      storePreValues(data);
    }
    updateRelationsPre(data);

    printRelations(data, OMC_LOG_EVENTS_V);
    printZeroCrossings(data, OMC_LOG_EVENTS_V);
  }
  deactivateSamples(data);
  storeRelations(data);
}

/*!
 * @brief Update discrete system with event iteration.
 *
 * If `data->simulationInfo->sampleActivated` is active deactivate samples when
 * `pre` changes and update next sample time for that sample event.
 *
 * @param data          Data object.
 * @param threadData    thread data for error handling.
 */
void updateDiscreteSystem(DATA *data, threadData_t *threadData)
{
  modelica_real *states = (modelica_real*) malloc(data->modelData->nStates*sizeof(modelica_real));
  modelica_boolean *earlier = (modelica_boolean*) malloc(data->modelData->nRelations*sizeof(modelica_boolean));

  data->simulationInfo->needToIterate = FALSE;
  data->simulationInfo->discreteStateChanged = FALSE;

  data->simulationInfo->callStatistics.updateDiscreteSystem++;

  data->callback->function_updateRelations(data, threadData, 0);
  updateRelationsPre(data);
  storeRelations(data);
  iterateDiscreteSystem(data, threadData, states, earlier);

  free(states);
  free(earlier);
}

/*! \fn saveZeroCrossings
 *
 * Function saves all zero-crossing values
 *
 *  \param [ref] [data]
 */
void saveZeroCrossings(DATA* data, threadData_t *threadData)
{
  long i = 0;

  /* the previous marked evaluation was at the point the solver accepted */
  updateRelationsSettled(data);

  for(i=0;i<data->modelData->nZeroCrossings;i++)
    data->simulationInfo->zeroCrossingsPre[i] = data->simulationInfo->zeroCrossings[i];

  functionZeroCrossingsMarked(data, threadData);
}

/**
 * @brief Evaluate the zero crossings at a point that may be accepted and mark
 * on which side the operands of each relation left the hysteresis band.
 */
void functionZeroCrossingsMarked(DATA* data, threadData_t *threadData)
{
  discardRelationsOutside(data);
  data->simulationInfo->markRelationsOutside = 1;
  data->callback->function_ZeroCrossings(data, threadData, data->simulationInfo->zeroCrossings);
  data->simulationInfo->markRelationsOutside = 0;
}

/**
 * @brief A relation is settled once its operands left the hysteresis band
 * after its last switch, and stays settled until it switches again.
 */
void updateRelationsSettled(DATA* data)
{
  long i;
  /* an unfinished marked evaluation may have left marks from rejected points */
  modelica_boolean finished = !data->simulationInfo->markRelationsOutside;

  data->simulationInfo->markRelationsOutside = 0;
  for(i=0; i<data->modelData->nRelations; i++)
  {
    modelica_boolean value = data->simulationInfo->storedRelations[i];
    if(data->simulationInfo->relationsSettled[i] != value)
      data->simulationInfo->relationsSettled[i] = finished && data->simulationInfo->relationsOutside[i] == value ? value : RELATION_NONE;
  }
}

/**
 * @brief Forget the marks of the last marked evaluation.
 */
void discardRelationsOutside(DATA* data)
{
  long i;

  for(i=0; i<data->modelData->nRelations; i++)
    data->simulationInfo->relationsOutside[i] = RELATION_NONE;
  data->simulationInfo->markRelationsOutside = 0;
}

/**
 * @brief Forget the settled state, e.g. when initialization starts again.
 */
void resetRelationsSettled(DATA* data)
{
  long i;

  for(i=0; i<data->modelData->nRelations; i++)
    data->simulationInfo->relationsSettled[i] = RELATION_NONE;
  discardRelationsOutside(data);
}

/*! \fn copyStartValuestoInitValues
 *
 *  Function to copy all start values to initial values
 *
 *  \param [ref] [data]
 */
void copyStartValuestoInitValues(DATA *data)
{
  /* just copy all start values to initial */
  setAllParamsToStart(data->simulationInfo, data->modelData);
  setAllVarsToStart(data->localData[0], data->simulationInfo, data->modelData);
  storePreValues(data);
  overwriteOldSimulationData(data);
}

/**
 * @brief Print real variables `first` to `last`-1, one line per scalar element.
 */
static void printRealVars(DATA *data, int ringSegment, int stream, long first, long last)
{
  long i;
  size_t k, idx;
  SIMULATION_INFO *sInfo = data->simulationInfo;
  SIMULATION_DATA *sData = data->localData[ringSegment];
  char name[2048];

  for(i=first; i<last; ++i) {
    STATIC_REAL_DATA *var = &data->modelData->realVarsData[i];
    for (k = 0; k < var->dimension.scalar_length; ++k) {
      idx = sInfo->realVarsIndex[i] + k;
      printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
      infoStreamPrint(stream, 0, "%zu: %s = %g (pre: %g)", idx+1, name, sData->realVars[idx], sInfo->realVarsPre[idx]);
    }
  }
}

/*! \fn printAllVars
 *
 *  prints all variable values
 *
 *  \param [in]  [data]
 *  \param [in]  [ringSegment]
 *  \param [in]  [stream]
 *
 *  \author wbraun
 */
void printAllVars(DATA *data, int ringSegment, int stream)
{
  long i;
  size_t k, idx;
  MODEL_DATA      *mData = data->modelData;
  SIMULATION_INFO *sInfo = data->simulationInfo;
  SIMULATION_DATA *sData = data->localData[ringSegment];
  char name[2048];

  if (!OMC_ACTIVE_STREAM(stream)) return;

  infoStreamPrint(stream, 1, "Print values for buffer segment %d regarding point in time : %g", ringSegment, sData->timeValue);

  infoStreamPrint(stream, 1, "states variables");
  printRealVars(data, ringSegment, stream, 0, mData->nStatesArray);
  messageClose(stream);

  infoStreamPrint(stream, 1, "derivatives variables");
  printRealVars(data, ringSegment, stream, mData->nStatesArray, 2*mData->nStatesArray);
  messageClose(stream);

  infoStreamPrint(stream, 1, "other real values");
  printRealVars(data, ringSegment, stream, 2*mData->nStatesArray, mData->nVariablesRealArray);
  messageClose(stream);

  infoStreamPrint(stream, 1, "integer variables");
  for(i=0; i<mData->nVariablesIntegerArray; ++i) {
    STATIC_INTEGER_DATA *var = &mData->integerVarsData[i];
    for (k = 0; k < var->dimension.scalar_length; ++k) {
      idx = sInfo->integerVarsIndex[i] + k;
      printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
      infoStreamPrint(stream, 0, "%zu: %s = " OMC_INT_FORMAT " (pre: " OMC_INT_FORMAT ")", idx+1, name, sData->integerVars[idx], sInfo->integerVarsPre[idx]);
    }
  }
  messageClose(stream);

  infoStreamPrint(stream, 1, "boolean variables");
  for(i=0; i<mData->nVariablesBooleanArray; ++i) {
    STATIC_BOOLEAN_DATA *var = &mData->booleanVarsData[i];
    for (k = 0; k < var->dimension.scalar_length; ++k) {
      idx = sInfo->booleanVarsIndex[i] + k;
      printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
      infoStreamPrint(stream, 0, "%zu: %s = %s (pre: %s)", idx+1, name, sData->booleanVars[idx] ? "true" : "false", sInfo->booleanVarsPre[idx] ? "true" : "false");
    }
  }
  messageClose(stream);

#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  infoStreamPrint(stream, 1, "string variables");
  for(i=0; i<mData->nVariablesStringArray; ++i) {
    STATIC_STRING_DATA *var = &mData->stringVarsData[i];
    for (k = 0; k < var->dimension.scalar_length; ++k) {
      idx = sInfo->stringVarsIndex[i] + k;
      printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
      infoStreamPrint(stream, 0, "%zu: %s = %s (pre: %s)", idx+1, name,
          omc_string_data(sData->stringVars[idx]),
          omc_string_data(sInfo->stringVarsPre[idx]));
    }
  }
  messageClose(stream);
#endif
  messageClose(stream);
}

/*! \fn printParameters
 *
 *  prints all parameter values
 *
 *  \param [in]  [data]
 *  \param [in]  [stream]
 *
 *  \author wbraun
 */
void printParameters(DATA *data, int stream)
{
  long i;
  size_t k, idx;
  MODEL_DATA *mData = data->modelData;
  SIMULATION_INFO *sInfo = data->simulationInfo;

  char name[2048];

  if (!OMC_ACTIVE_STREAM(stream)) {
    return;
  }

  infoStreamPrint(stream, 1, "parameter values");

  if (0 < mData->nParametersRealArray)
  {
    infoStreamPrint(stream, 1, "real parameters");
    for(i=0; i<mData->nParametersRealArray; ++i) {
      STATIC_REAL_DATA *var = &mData->realParameterData[i];
      for (k = 0; k < var->dimension.scalar_length; ++k) {
        idx = sInfo->realParamsIndex[i] + k;
        printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
        infoStreamPrint(stream, 0, "[%zu] parameter Real %s(start=%g, fixed=%s) = %g", idx+1, name,
                        real_get(var->attribute.start, attributeElementIndex(&var->attribute.start, k)),
                        var->attribute.fixed ? "true" : "false",
                        sInfo->realParameter[idx]);
      }
    }
    messageClose(stream);
  }

  if (0 < mData->nParametersIntegerArray)
  {
    infoStreamPrint(stream, 1, "integer parameters");
    for(i=0; i<mData->nParametersIntegerArray; ++i) {
      STATIC_INTEGER_DATA *var = &mData->integerParameterData[i];
      for (k = 0; k < var->dimension.scalar_length; ++k) {
        idx = sInfo->integerParamsIndex[i] + k;
        printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
        infoStreamPrint(stream, 0, "[%zu] parameter Integer %s(start=" OMC_INT_FORMAT ", fixed=%s) = " OMC_INT_FORMAT, idx+1, name,
                        integer_get(var->attribute.start, attributeElementIndex(&var->attribute.start, k)),
                        var->attribute.fixed ? "true" : "false",
                        sInfo->integerParameter[idx]);
      }
    }
    messageClose(stream);
  }

  if (0 < mData->nParametersBooleanArray)
  {
    infoStreamPrint(stream, 1, "boolean parameters");
    for(i=0; i<mData->nParametersBooleanArray; ++i) {
      STATIC_BOOLEAN_DATA *var = &mData->booleanParameterData[i];
      for (k = 0; k < var->dimension.scalar_length; ++k) {
        idx = sInfo->booleanParamsIndex[i] + k;
        printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
        infoStreamPrint(stream, 0, "[%zu] parameter Boolean %s(start=%s, fixed=%s) = %s", idx+1, name,
                        boolean_get(var->attribute.start, attributeElementIndex(&var->attribute.start, k)) ? "true" : "false",
                        var->attribute.fixed ? "true" : "false",
                        sInfo->booleanParameter[idx] ? "true" : "false");
      }
    }
    messageClose(stream);
  }

  if (0 < mData->nParametersStringArray)
  {
    infoStreamPrint(stream, 1, "string parameters");
    for(i=0; i<mData->nParametersStringArray; ++i) {
      STATIC_STRING_DATA *var = &mData->stringParameterData[i];
      for (k = 0; k < var->dimension.scalar_length; ++k) {
        modelica_string start = string_get(var->attribute.start, attributeElementIndex(&var->attribute.start, k));
        idx = sInfo->stringParamsIndex[i] + k;
        printArrayElementName(name, sizeof(name), var->info.name, &var->dimension, k, FALSE);
        infoStreamPrint(stream, 0, "[%zu] parameter String %s(start=\"%s\") = \"%s\"", idx+1, name,
                        start ? omc_string_data(start) : "",
                        omc_string_data(sInfo->stringParameter[idx]));
      }
    }
    messageClose(stream);
  }

  messageClose(stream);
}

/**
 * @brief Prints sparse structure.
 *
 * Use to print e.g. sparse Jacobian matrix.
 * Only prints if stream is active and sparse pattern is non NULL and of size > 0.
 *
 * @param sparsePattern   Matrix to print.
 * @param sizeRows        Number of rows of matrix.
 * @param sizeCols        Number of columns of matrix.
 * @param stream          Steam to print to.
 * @param name            Name of matrix.
 */
void printSparseStructure(SPARSE_PATTERN *sparsePattern, int sizeRows, int sizeCols, int stream, const char* name)
{
  /* Variables */
  unsigned int row, col, i, j;
  char *buffer;

  if (!OMC_ACTIVE_STREAM(stream))
  {
    return;
  }

  /* Catch empty sparsePattern */
  if (sparsePattern == NULL || sizeRows <= 0 || sizeCols <= 0)
  {
    infoStreamPrint(stream, 0, "No sparse structure available for \"%s\".", name);
    return;
  }

  buffer = (char*)omc_alloc_interface.malloc(sizeof(char)* 2*sizeCols + 4);

  infoStreamPrint(stream, 1, "Sparse structure of %s [size: %ux%u]", name, sizeRows, sizeCols);
  infoStreamPrint(stream, 0, "%u non-zero elements", sparsePattern->nnz);

  infoStreamPrint(stream, 1, "Transposed sparse structure (rows: states)");
  i=0;
  for(row=0; row < sizeRows; row++)
  {
    j=0;
    for(col=0; i < sparsePattern->leadindex[row+1]; col++)
    {
      if(sparsePattern->index[i] == col)
      {
        buffer[j++] = '*';
        ++i;
      }
      else
      {
        buffer[j++] = ' ';
      }
      buffer[j++] = ' ';
    }
    buffer[j] = '\0';
    infoStreamPrint(stream, 0, "%s", buffer);
  }
  messageClose(stream);
  messageClose(stream);
}

/**
 * @brief Check if sparsity pattern can describe regular matrix.
 *
 * @param sparsePattern       Sparsity pattern.
 * @param nlsSize             size of non-linear loop / size of square matrix.
 * @param stream              Stream for logging.
 * @return modelica_boolean   False if sparsity pattern can't describe regular matrix, true otherwise.
 */
modelica_boolean sparsitySanityCheck(SPARSE_PATTERN *sparsePattern, int nlsSize, int stream)
{
  int i;
  char *colCheck;

  if (sparsePattern == NULL || nlsSize <= 0)
  {
    warningStreamPrint(stream, 0, "No sparse structure available.");
    return FALSE;
  }

  if (sparsePattern->nnz < nlsSize) {
    warningStreamPrint(stream, 0, "Sparsity pattern of %dx%d has ony %d non-zero elements.", nlsSize,nlsSize, sparsePattern->nnz);
    return FALSE;
  }

  /* Use sizeCols (actual allocated columns) for leadindex bounds to avoid OOB when
   * the Jacobian has fewer seed directions than NLS unknowns (nSeeds < nlsSize). */
  {
    unsigned int nCheckCols = sparsePattern->sizeCols < (unsigned int)nlsSize
                              ? sparsePattern->sizeCols : (unsigned int)nlsSize;
    for(i=1; i < (int)nCheckCols; i++)
    {
      if(sparsePattern->leadindex[i] == sparsePattern->leadindex[i-1]) {
        warningStreamPrint(stream, 0, "Sparsity pattern row %d has no non-zero elements.", i);
        return FALSE;
      }
    }
  }

  /* check cols (or rows?) */
  colCheck = (char*) calloc(nlsSize, sizeof(char));

  for(i=0; i < (int)sparsePattern->leadindex[sparsePattern->sizeCols]; i++)
  {
    /* Row index may exceed nlsSize when the Jacobian has auxiliary equations
     * beyond the NLS residuals (sizeRows > nCols). Skip those rows to avoid
     * out-of-bounds writes into colCheck[nlsSize]. */
    if (sparsePattern->index[i] >= (unsigned int)nlsSize) continue;
    colCheck[sparsePattern->index[i]] = TRUE;
  }

  for(i=0; i < nlsSize; i++)
  {
    if(!colCheck[i]) {
      warningStreamPrint(stream, 0, "Sparsity pattern column %d has no non-zero elements.", i);
      free(colCheck);
      return FALSE;
    }
  }

  free(colCheck);
  return TRUE;
}

/*! \fn printRelations
 *
 *  print all relations
 *
 *  \param [in]  [data]
 *  \param [in]  [stream]
 */
/**
 * @brief The description of zero crossing i from the init file, and the
 * equations it occurs in: their number, then the equations.
 */
const char* zeroCrossingDescription(DATA *data, int i, int **out_EquationIndexes)
{
  const STATIC_MODEL_DATA *s = data->modelData->staticData;
  if (!s || i < 0 || (size_t) i >= s->nZeroCrossings) {
    *out_EquationIndexes = NULL;
    return "empty";
  }
  *out_EquationIndexes = s->zeroCrossingEquations[i];
  return s->zeroCrossingDescriptions[i];
}

const char* relationDescription(DATA *data, int i)
{
  const STATIC_MODEL_DATA *s = data->modelData->staticData;
  if (!s || i < 0 || (size_t) i >= s->nRelations) {
    return "empty";
  }
  return s->relationDescriptions[i];
}

void printRelations(DATA *data, int stream)
{
  long i;

  if (!OMC_ACTIVE_STREAM(stream) || data->modelData->nRelations == 0)
  {
    return;
  }

  infoStreamPrint(stream, 1, "status of relations at time=%.12g", data->localData[0]->timeValue);
  for(i=0; i<data->modelData->nRelations; i++)
  {
    infoStreamPrint(stream, 0, "[%ld] (pre: %s) %s = %s", i+1, data->simulationInfo->relationsPre[i] ? " true" : "false", data->simulationInfo->relations[i] ? " true" : "false", relationDescription(data, i));
  }
  messageClose(stream);
}

/*! \fn printZeroCrossings
 *
 *  print all zero crossings
 *
 *  \param [in]  [data]
 *  \param [in]  [stream]
 */
void printZeroCrossings(DATA *data, int stream)
{
  long i;

  if (!OMC_ACTIVE_STREAM(stream) || data->modelData->nRelations == 0)
  {
    return;
  }

  infoStreamPrint(stream, 1, "status of zero crossings at time=%.12g", data->localData[0]->timeValue);
  for(i=0; i<data->modelData->nZeroCrossings; i++)
  {
    int *eq_indexes;
    const char *exp_str = zeroCrossingDescription(data, i, &eq_indexes);
    infoStreamPrintWithEquationIndexes(stream, omc_dummyFileInfo, 0, eq_indexes, "[%ld] (pre: %s) %s = %s", i+1, (data->simulationInfo->zeroCrossingsPre[i] > 0.0) ? " true" : "false", (data->simulationInfo->zeroCrossings[i] > 0.0) ? " true" : "false", exp_str);
  }
  messageClose(stream);
}

/* \fn printCurrentStatesVector(int logLevel, double* y, DATA* data, double time)
 *
 * \param [in] [logLevel]
 * \param [in] [states]
 * \param [in] [data]
 * \param [in] [time]
 *
 * This function outputs states vector.
 *
 */
int printCurrentStatesVector(int logLevel, double* states, DATA* data, double time)
{
  int i;

  if (!OMC_ACTIVE_STREAM(logLevel)) return 0;

  infoStreamPrint(logLevel, 1, "states at time=%g", time);
  for(i=0;i<data->modelData->nStates;++i)
  {
    infoStreamPrint(logLevel, 0, "%d. %s = %g", i+1, data->modelData->realVarsData[i].info.name, states[i]);
  }
  messageClose(logLevel);

  return 0;
}

/* \fn printVector(int logLevel, double* y, DATA* data, double time)
 *
 * \param [in] [logLevel]
 * \param [in] [name]
 * \param [in] [vec]
 * \param [in] [size]
 * \param [in] [time]
 *
 * This function outputs a vector of size
 *
 */
int printVector(int logLevel, const char* name,  double* vec, int n, double time)
{
  int i;

  if (!OMC_ACTIVE_STREAM(logLevel)) return 0;

  infoStreamPrint(logLevel, 1, "%s at time=%g", name, time);
  for(i=0; i<n; ++i)
  {
    infoStreamPrint(logLevel, 0, "%d. %g", i+1, vec[i]);
  }
  messageClose(logLevel);

  return 0;
}

/*! \fn overwriteOldSimulationData
 *
 *  Stores variables (states, derivatives and algebraic) to be used
 *  by e.g. numerical solvers to extrapolate values as start values.
 *
 *  This function overwrites all old value with the current.
 *  This function is called after events.
 *
 *  \param [ref] [data]
 *
 *  \author lochel
 */
void overwriteOldSimulationData(DATA *data)
{
  long i;

  for(i=1; i<ringBufferLength(data->simulationData); ++i)
  {
    data->localData[i]->timeValue = data->localData[i-1]->timeValue;
    memcpy(data->localData[i]->realVars, data->localData[i-1]->realVars, sizeof(modelica_real)*data->modelData->nVariablesReal);
    memcpy(data->localData[i]->integerVars, data->localData[i-1]->integerVars, sizeof(modelica_integer)*data->modelData->nVariablesInteger);
    memcpy(data->localData[i]->booleanVars, data->localData[i-1]->booleanVars, sizeof(modelica_boolean)*data->modelData->nVariablesBoolean);
    omc_string_slots_store(data->localData[i]->stringVars, data->localData[i-1]->stringVars, data->modelData->nVariablesString);
  }
}

/*! \fn continueSimulationData
 *
 *  Makes the current slot of the ring buffer continue from the previous step.
 *
 *  `rotateRingBuffer` moves `localData[0]` onto the slot that held the values of
 *  `SIZERINGBUFFER` steps ago, and the equations only overwrite what they compute,
 *  so a variable read before the equation that computes it - a dynamic-tearing
 *  constraint check, a nonlinear system's old value - would see that stale slot.
 *
 *  Call directly after `rotateRingBuffer` + `lookupRingBuffer`.
 *
 *  \param [ref] [data]
 */
void continueSimulationData(DATA *data)
{
  if(ringBufferLength(data->simulationData) < 2)
    return;

  data->localData[0]->timeValue = data->localData[1]->timeValue;
  memcpy(data->localData[0]->realVars, data->localData[1]->realVars, sizeof(modelica_real)*data->modelData->nVariablesReal);
  memcpy(data->localData[0]->integerVars, data->localData[1]->integerVars, sizeof(modelica_integer)*data->modelData->nVariablesInteger);
  memcpy(data->localData[0]->booleanVars, data->localData[1]->booleanVars, sizeof(modelica_boolean)*data->modelData->nVariablesBoolean);
  omc_string_slots_store(data->localData[0]->stringVars, data->localData[1]->stringVars, data->modelData->nVariablesString);
}

/*! \fn copyRingBufferSimulationData
 *
 *  Copy RingBuffer simulation data from DATA to a new ring buffer.
 *
 *  This function is used to initialize the ring buffer of dassl after events.
 *
 *  \param [in] [data]
 *  \param [out] [destData]
 *  \param [out] [destRing]
 *
 *
 *  \author wbraun
 */
void copyRingBufferSimulationData(DATA *data, threadData_t *threadData, SIMULATION_DATA **destData, RINGBUFFER* destRing)
{
  long i;

  assertStreamReturn(threadData, ringBufferLength(data->simulationData) == ringBufferLength(destRing), , "copy ring buffer failed, because of different sizes.");

  for(i=0; i<ringBufferLength(data->simulationData); ++i)
  {
    destData[i]->timeValue = data->localData[i]->timeValue;
    memcpy(destData[i]->realVars, data->localData[i]->realVars, sizeof(modelica_real)*data->modelData->nVariablesReal);
    memcpy(destData[i]->integerVars, data->localData[i]->integerVars, sizeof(modelica_integer)*data->modelData->nVariablesInteger);
    memcpy(destData[i]->booleanVars, data->localData[i]->booleanVars, sizeof(modelica_boolean)*data->modelData->nVariablesBoolean);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
    omc_string_slots_store(destData[i]->stringVars, data->localData[i]->stringVars, data->modelData->nVariablesString);
#endif
  }
}

/*
* print information about ring buffer simulation data
*/
void printRingBufferSimulationData(RINGBUFFER *rb, DATA* data)
{
  for (int i = 0; i < ringBufferLength(rb); i++)
  {
    messageClose(OMC_LOG_STDOUT); // FIXME what does this belong to?
    SIMULATION_DATA *sdata = (SIMULATION_DATA *)getRingData(rb, i);
    infoStreamPrint(OMC_LOG_STDOUT, 1, "Time: %g ", sdata->timeValue);

    infoStreamPrint(OMC_LOG_STDOUT, 1, "RingBuffer Real Variable");
    for (int j = 0; j < data->modelData->nVariablesReal; ++j)
    {
      infoStreamPrint(OMC_LOG_STDOUT, 0, "%d: %s = %g ", j+1, data->modelData->realVarsData[j].info.name, sdata->realVars[j]);
    }
    messageClose(OMC_LOG_STDOUT);

    infoStreamPrint(OMC_LOG_STDOUT, 1, "RingBuffer Integer Variable");
    for (int j = 0; j < data->modelData->nVariablesInteger; ++j)
    {
      infoStreamPrint(OMC_LOG_STDOUT, 0, "%d: %s = " OMC_INT_FORMAT " ", j+1, data->modelData->integerVarsData[j].info.name, sdata->integerVars[j]);
    }
    messageClose(OMC_LOG_STDOUT);

    infoStreamPrint(OMC_LOG_STDOUT, 1, "RingBuffer Boolean Variable");
    for(int j = 0; j < data->modelData->nVariablesBoolean; ++j)
    {
      infoStreamPrint(OMC_LOG_STDOUT, 0, "%d: %s = %s ", j+1, data->modelData->booleanVarsData[j].info.name, sdata->booleanVars[j] ? "true" : "false");
    }
    messageClose(OMC_LOG_STDOUT);
  }
}

/* \fn restoreExtrapolationDataOld
 *
 *  Restores variables (states, derivatives and algebraic).
 *
 *  This function overwrites all variable with old values.
 *  This function is called while the initialization to be ab lvalue required as left operand of assignmentle
 *  initialize all ZeroCrossing relations.
 *
 *  \param [ref] [data]
 *
 *  \author wbraun
 */
void restoreExtrapolationDataOld(DATA *data)
{
  long i;

  for(i=1; i<ringBufferLength(data->simulationData); ++i)
  {
    data->localData[i-1]->timeValue = data->localData[i]->timeValue;
    memcpy(data->localData[i-1]->realVars, data->localData[i]->realVars, sizeof(modelica_real)*data->modelData->nVariablesReal);
    memcpy(data->localData[i-1]->integerVars, data->localData[i]->integerVars, sizeof(modelica_integer)*data->modelData->nVariablesInteger);
    memcpy(data->localData[i-1]->booleanVars, data->localData[i]->booleanVars, sizeof(modelica_boolean)*data->modelData->nVariablesBoolean);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
    omc_string_slots_store(data->localData[i-1]->stringVars, data->localData[i]->stringVars, data->modelData->nVariablesString);
#endif
  }
}

/* A start attribute with a single element (`each` start value) holds the
   start value of every element of the array variable. */
static void copyRealStart(const real_array start, modelica_real *dest, size_t scalar_length)
{
  size_t k;
  if (base_array_nr_of_elements(start) == 1) {
    for (k = 0; k < scalar_length; k++) dest[k] = real_get(start, 0);
  } else {
    copy_real_array_data_mem(start, dest);
  }
}

static void copyIntegerStart(const integer_array start, modelica_integer *dest, size_t scalar_length)
{
  size_t k;
  if (base_array_nr_of_elements(start) == 1) {
    for (k = 0; k < scalar_length; k++) dest[k] = integer_get(start, 0);
  } else {
    copy_integer_array_data_mem(start, dest);
  }
}

static void copyBooleanStart(const boolean_array start, modelica_boolean *dest, size_t scalar_length)
{
  size_t k;
  if (base_array_nr_of_elements(start) == 1) {
    for (k = 0; k < scalar_length; k++) dest[k] = boolean_get(start, 0);
  } else {
    copy_boolean_array_data_mem(start, dest);
  }
}

static void copyStringStart(const string_array start, modelica_string *dest, size_t scalar_length)
{
  size_t k;
  if (base_array_nr_of_elements(start) == 1) {
    for (k = 0; k < scalar_length; k++) omc_string_store(dest + k, string_get(start, 0));
  } else {
    copy_string_array_data_mem(start, dest);
  }
}

 /**
  * @brief Set all variables to their start attribute.
  *
  * @param simulationData Simulation data with variable start values to update.
  * @param simulationInfo Simulation info with array variable mapping to scalar
  *                       simulation data.
  * @param modelData      Model data with start attributes.
  */
void setAllVarsToStart(SIMULATION_DATA *simulationData, const SIMULATION_INFO *simulationInfo, const MODEL_DATA *modelData)
{
  long array_idx;

  for (array_idx = 0; array_idx < modelData->nVariablesRealArray; ++array_idx)
  {
    copyRealStart(
      modelData->realVarsData[array_idx].attribute.start,
      &simulationData->realVars[simulationInfo->realVarsIndex[array_idx]],
      modelData->realVarsData[array_idx].dimension.scalar_length);
  }

  for (array_idx = 0; array_idx < modelData->nVariablesIntegerArray; ++array_idx)
  {
    copyIntegerStart(
      modelData->integerVarsData[array_idx].attribute.start,
      &simulationData->integerVars[simulationInfo->integerVarsIndex[array_idx]],
      modelData->integerVarsData[array_idx].dimension.scalar_length);
  }

  for (array_idx = 0; array_idx < modelData->nVariablesBooleanArray; ++array_idx)
  {
    copyBooleanStart(
      modelData->booleanVarsData[array_idx].attribute.start,
      &simulationData->booleanVars[simulationInfo->booleanVarsIndex[array_idx]],
      modelData->booleanVarsData[array_idx].dimension.scalar_length);
  }

#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING > 0
  for (array_idx = 0; array_idx < modelData->nVariablesStringArray; ++array_idx)
  {
    copyStringStart(
      modelData->stringVarsData[array_idx].attribute.start,
      &simulationData->stringVars[simulationInfo->stringVarsIndex[array_idx]],
      modelData->stringVarsData[array_idx].dimension.scalar_length);
  }
#endif
}

/**
  * @brief Set all parameters to their start attribute.
  *
  * @param simulationInfo Simulation info with parameter start values to update
  *                       and array variable mapping to scalar representation.
  * @param modelData      Model data with start attributes.
  */
void setAllParamsToStart(SIMULATION_INFO *simulationInfo, const MODEL_DATA *modelData)
{
  long array_idx;

  for (array_idx = 0; array_idx < modelData->nParametersRealArray; ++array_idx)
  {
    copyRealStart(
      modelData->realParameterData[array_idx].attribute.start,
      &simulationInfo->realParameter[simulationInfo->realParamsIndex[array_idx]],
      modelData->realParameterData[array_idx].dimension.scalar_length);
  }

  for (array_idx = 0; array_idx < modelData->nParametersIntegerArray; ++array_idx)
  {
    copyIntegerStart(
      modelData->integerParameterData[array_idx].attribute.start,
      &simulationInfo->integerParameter[simulationInfo->integerParamsIndex[array_idx]],
      modelData->integerParameterData[array_idx].dimension.scalar_length);
  }

  for (array_idx = 0; array_idx < modelData->nParametersBooleanArray; ++array_idx)
  {
    copyBooleanStart(
      modelData->booleanParameterData[array_idx].attribute.start,
      &simulationInfo->booleanParameter[simulationInfo->booleanParamsIndex[array_idx]],
      modelData->booleanParameterData[array_idx].dimension.scalar_length);
  }

  for (array_idx = 0; array_idx < modelData->nParametersStringArray; ++array_idx)
  {
    copyStringStart(
      modelData->stringParameterData[array_idx].attribute.start,
      &simulationInfo->stringParameter[simulationInfo->stringParamsIndex[array_idx]],
      modelData->stringParameterData[array_idx].dimension.scalar_length);
  }
}

/**
 * @brief Set the start attribute of all variables and parameters to their
 * current value. For an array only the first element.
 *
 * @param data  Runtime data struct.
 */
void setStartToCurrentValues(DATA *data)
{
  MODEL_DATA *modelData = data->modelData;
  SIMULATION_INFO *simulationInfo = data->simulationInfo;
  SIMULATION_DATA *simulationData = data->localData[0];
  long i;

  for (i = 0; i < modelData->nVariablesRealArray; ++i) {
    const char *name = modelData->realVarsData[i].info.name;
    if (name && (0 == strcmp(name, "$dummy") || 0 == strcmp(name, "der($dummy)"))) {
      continue;
    }
    put_real_element(simulationData->realVars[simulationInfo->realVarsIndex[i]], 0, &modelData->realVarsData[i].attribute.start);
  }
  for (i = 0; i < modelData->nVariablesIntegerArray; ++i) {
    put_integer_element(simulationData->integerVars[simulationInfo->integerVarsIndex[i]], 0, &modelData->integerVarsData[i].attribute.start);
  }
  for (i = 0; i < modelData->nVariablesBooleanArray; ++i) {
    put_boolean_element(simulationData->booleanVars[simulationInfo->booleanVarsIndex[i]], 0, &modelData->booleanVarsData[i].attribute.start);
  }
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING > 0
  for (i = 0; i < modelData->nVariablesStringArray; ++i) {
    put_string_element(simulationData->stringVars[simulationInfo->stringVarsIndex[i]], 0, &modelData->stringVarsData[i].attribute.start);
  }
#endif
  for (i = 0; i < modelData->nParametersRealArray; ++i) {
    put_real_element(simulationInfo->realParameter[simulationInfo->realParamsIndex[i]], 0, &modelData->realParameterData[i].attribute.start);
  }
  for (i = 0; i < modelData->nParametersIntegerArray; ++i) {
    put_integer_element(simulationInfo->integerParameter[simulationInfo->integerParamsIndex[i]], 0, &modelData->integerParameterData[i].attribute.start);
  }
  for (i = 0; i < modelData->nParametersBooleanArray; ++i) {
    put_boolean_element(simulationInfo->booleanParameter[simulationInfo->booleanParamsIndex[i]], 0, &modelData->booleanParameterData[i].attribute.start);
  }
  for (i = 0; i < modelData->nParametersStringArray; ++i) {
    put_string_element(simulationInfo->stringParameter[simulationInfo->stringParamsIndex[i]], 0, &modelData->stringParameterData[i].attribute.start);
  }
}

/*! \fn storeOldValues
 *
 *  This function copies states and time into their old-values for event handling.
 *
 *  \param [ref] [data]
 *
 *  \author wbraun
 */
void storeOldValues(DATA *data)
{
  SIMULATION_DATA *sData = data->localData[0];
  MODEL_DATA      *mData = data->modelData;
  SIMULATION_INFO *sInfo = data->simulationInfo;

  sInfo->timeValueOld = sData->timeValue;
  memcpy(sInfo->realVarsOld, sData->realVars, sizeof(modelica_real)*mData->nVariablesReal);
  memcpy(sInfo->integerVarsOld, sData->integerVars, sizeof(modelica_integer)*mData->nVariablesInteger);
  memcpy(sInfo->booleanVarsOld, sData->booleanVars, sizeof(modelica_boolean)*mData->nVariablesBoolean);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  omc_string_slots_store(sInfo->stringVarsOld, sData->stringVars, mData->nVariablesString);
#endif
}

/*! \fn restoreOldValues
 *
 *  This function copies old-values to current localData
 *
 *  \param [ref] [data]
 *
 *  \author wbraun
 */
void restoreOldValues(DATA *data)
{
  SIMULATION_DATA *sData = data->localData[0];
  MODEL_DATA      *mData = data->modelData;
  SIMULATION_INFO *sInfo = data->simulationInfo;

  sData->timeValue = sInfo->timeValueOld;
  memcpy(sData->realVars, sInfo->realVarsOld, sizeof(modelica_real)*mData->nVariablesReal);
  memcpy(sData->integerVars, sInfo->integerVarsOld, sizeof(modelica_integer)*mData->nVariablesInteger);
  memcpy(sData->booleanVars, sInfo->booleanVarsOld,  sizeof(modelica_boolean)*mData->nVariablesBoolean);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  omc_string_slots_store(sData->stringVars, sInfo->stringVarsOld, mData->nVariablesString);
#endif
}

/* Copies between the words of an FMU state and the data of the simulation. */
typedef struct {
  double *out;
  const double *in;
  size_t k;
} STATE_WORDS;

static void copyWord(STATE_WORDS *s, void *value, size_t size)
{
  if (s->out) {
    s->out[s->k] = 0;
    memcpy(&s->out[s->k], value, size);
  } else if (s->in) {
    memcpy(value, &s->in[s->k], size);
  }
  s->k++;
}

#define COPY_WORD(s, x) copyWord(s, &(x), sizeof(x))

static void copyClockStats(STATE_WORDS *s, CLOCK_STATS *stats)
{
  COPY_WORD(s, stats->previousInterval);
  COPY_WORD(s, stats->count);
  COPY_WORD(s, stats->lastActivationTime);
}

static void copyEventState(DATA *data, STATE_WORDS *s)
{
  MODEL_DATA *mData = data->modelData;
  SIMULATION_INFO *sInfo = data->simulationInfo;
  long i, j;

  for (i = 0; i < mData->nVariablesReal; i++) COPY_WORD(s, sInfo->realVarsPre[i]);
  for (i = 0; i < mData->nVariablesInteger; i++) COPY_WORD(s, sInfo->integerVarsPre[i]);
  for (i = 0; i < mData->nVariablesBoolean; i++) COPY_WORD(s, sInfo->booleanVarsPre[i]);
  for (i = 0; i < mData->nRelations; i++) {
    COPY_WORD(s, sInfo->relations[i]);
    COPY_WORD(s, sInfo->relationsPre[i]);
    COPY_WORD(s, sInfo->storedRelations[i]);
  }
  for (i = 0; i < mData->nZeroCrossings; i++) {
    COPY_WORD(s, sInfo->zeroCrossings[i]);
    COPY_WORD(s, sInfo->zeroCrossingsPre[i]);
  }
  for (i = 0; i < mData->nMathEvents; i++) COPY_WORD(s, sInfo->mathEventsValuePre[i]);

  COPY_WORD(s, sInfo->nextSampleEvent);
  for (i = 0; i < mData->nSamples; i++) {
    COPY_WORD(s, mData->samplesInfo[i].start);
    COPY_WORD(s, mData->samplesInfo[i].interval);
    COPY_WORD(s, sInfo->nextSampleTimes[i]);
    COPY_WORD(s, sInfo->samples[i]);
  }
  for (i = 0; i < mData->nBaseClocks; i++) {
    BASECLOCK_DATA *clock = &sInfo->baseClocks[i];
    COPY_WORD(s, clock->intervalCounter);
    COPY_WORD(s, clock->interval);
    copyClockStats(s, &clock->stats);
    for (j = 0; j < clock->nSubClocks; j++) {
      copyClockStats(s, &clock->subClocks[j].stats);
    }
  }
}

/**
 * @brief Write the state of the events: pre values, relations, zero crossings, sample times and clocks.
 *
 * @param data    Runtime data struct.
 * @param out     Array for the words, NULL to only count them.
 * @return        Number of words.
 */
size_t eventStateWords(DATA *data, double *out)
{
  LIST *timers = data->simulationInfo->intvlTimers;
  STATE_WORDS s = {out, NULL, 0};
  LIST_NODE *it;

  copyEventState(data, &s);
  if (out) out[s.k] = timers ? listLen(timers) : 0;
  s.k++;
  for (it = timers ? listFirstNode(timers) : NULL; it; it = listNextNode(it)) {
    SYNC_TIMER timer = *(SYNC_TIMER*) listNodeData(it);
    COPY_WORD(&s, timer.base_idx);
    COPY_WORD(&s, timer.sub_idx);
    COPY_WORD(&s, timer.type);
    COPY_WORD(&s, timer.activationTime);
  }
  return s.k;
}

/**
 * @brief Inverse of eventStateWords. The variables have to be restored before.
 *
 * @param data    Runtime data struct.
 * @param w       Words eventStateWords wrote.
 * @param len     Number of words available.
 * @param apply   0 to only check the words.
 * @return        Number of words read, or -1 if they are not what eventStateWords wrote.
 */
long setEventStateWords(DATA *data, const double *w, size_t len, int apply)
{
  LIST *timers = data->simulationInfo->intvlTimers;
  STATE_WORDS s = {NULL, NULL, 0};
  size_t i, nTimers;

  copyEventState(data, &s);
  if (s.k >= len || !(w[s.k] >= 0 && w[s.k] <= (len - s.k - 1) / 4)) return -1;
  nTimers = (size_t) w[s.k];
  if (nTimers > 0 && !timers) return -1;
  if (!apply) return (long) (s.k + 1 + 4*nTimers);

  s.in = w;
  s.k = 0;
  copyEventState(data, &s);
  s.k++;
  if (timers) listClear(timers);
  for (i = 0; i < nTimers; i++) {
    SYNC_TIMER timer;
    COPY_WORD(&s, timer.base_idx);
    COPY_WORD(&s, timer.sub_idx);
    COPY_WORD(&s, timer.type);
    COPY_WORD(&s, timer.activationTime);
    listPushBack(timers, &timer);
  }
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  omc_string_slots_store(data->simulationInfo->stringVarsPre, data->localData[0]->stringVars, data->modelData->nVariablesString);
#endif
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
  cleanUpOldValueListAfterEvent(data, data->localData[0]->timeValue);
#endif
  return (long) s.k;
}

/*! \fn storePreValues
 *
 *  This function copies all the values into their pre-values.
 *
 *  \param [ref] [data]
 *
 *  \author lochel
 */
void storePreValues(DATA *data)
{
  SIMULATION_DATA *sData = data->localData[0];
  MODEL_DATA      *mData = data->modelData;
  SIMULATION_INFO *sInfo = data->simulationInfo;

  memcpy(sInfo->realVarsPre, sData->realVars, sizeof(modelica_real)*mData->nVariablesReal);
  memcpy(sInfo->integerVarsPre, sData->integerVars, sizeof(modelica_integer)*mData->nVariablesInteger);
  memcpy(sInfo->booleanVarsPre, sData->booleanVars, sizeof(modelica_boolean)*mData->nVariablesBoolean);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  omc_string_slots_store(sInfo->stringVarsPre, sData->stringVars, mData->nVariablesString);
#endif
}

/*! \fn checkRelations
 *
 *  This function check if at least one backupRelation has changed
 *
 *  \param [ref] [data]
 *
 *  \author wbraun
 */
modelica_boolean checkRelations(DATA *data)
{
  int i;

  for(i=0; i<data->modelData->nRelations; ++i)
    if(data->simulationInfo->relationsPre[i] != data->simulationInfo->relations[i])
      return 1;

  return 0;
}

/*! \fn updateRelationsPre
 *
 *  This function stores a copy of relations into relationsPre.
 *
 *  \param [ref] [data]
 *
 *  \author lochel
 */
void updateRelationsPre(DATA *data)
{
  memcpy(data->simulationInfo->relationsPre, data->simulationInfo->relations, sizeof(modelica_boolean)*data->modelData->nRelations);
}

/*! \fn storeRelations
 *
 *  This function stores a copy of relationPre. This is needed for the event
 *  iteration.
 *
 *  \param [out] [data]
 *
 *  \author lochel
 */
void storeRelations(DATA* data)
{
  memcpy(data->simulationInfo->storedRelations, data->simulationInfo->relations, sizeof(modelica_boolean)*data->modelData->nRelations);
}

/**
 * @brief Get time of next sample event if one is defined.
 *
 * Function returns 0 if a time is defined and -1 otherwise.
 *
 * @param data                  Data
 * @param nextSampleEvent       On output time of next sample event.
 * @return int                  1 if a sample event is defined, 0 otherwise
 */
int getNextSampleTimeFMU(DATA *data, double *nextSampleEvent)
{
  if(0 < data->modelData->nSamples || data->simulationInfo->nextSampleEvent < DBL_MAX)
  {
    infoStreamPrint(OMC_LOG_EVENTS, 0, "Next event time = %f", data->simulationInfo->nextSampleEvent);
    *nextSampleEvent = data->simulationInfo->nextSampleEvent;
    return 1 /* TRUE */;
  }

  return 0 /* FALSE */;
}

/*! \fn updateNextSampleEvent
 *
 *  Sets nextSampleEvent to the earliest of the next sample times, the next
 *  time a relation on time switches and the next change of an external input.
 *  Times that are equal except for rounding (10*0.001 and 1/100) are one event,
 *  at the latest of them.
 */
void updateNextSampleEvent(DATA *data, threadData_t *threadData)
{
  long i;
  double next = DBL_MAX, last, t = DBL_MAX;
  const EXTERNAL_INPUT *input = &data->simulationInfo->external_input;
  const double inputEvent = input->active ? input->nextEventTime : DBL_MAX;

  for(i=0; i<data->modelData->nSamples; ++i) {
    next = fmin(next, data->simulationInfo->nextSampleTimes[i]);
  }
  if (data->callback->function_nextTimeEvent) {
    t = data->callback->function_nextTimeEvent(data, threadData);
    /* As in the Rust driver, a simulation schedules no relation event at or
       after stopTime: `time > stopTime` switches after the run. */
    if (data->simulationInfo->useStopTime && t >= data->simulationInfo->stopTime) {
      t = DBL_MAX;
    }
  }
  next = fmin(next, fmin(t, inputEvent));
  last = next + fmax(SAMPLE_EPS, 4 * DBL_EPSILON * fabs(next));
  for(i=0; i<data->modelData->nSamples; ++i) {
    if (data->simulationInfo->nextSampleTimes[i] <= last) {
      next = fmax(next, data->simulationInfo->nextSampleTimes[i]);
    }
  }
  if (t <= last) {
    next = fmax(next, t);
  }
  if (inputEvent <= last) {
    next = fmax(next, inputEvent);
  }
  data->simulationInfo->nextSampleEvent = next;
}

/**
 * @brief Allocates static model data.
 *
 * Allocate memory for model data of variables, parameters, sensitivity
 * parameters and alias variables.
 * Won't allocate memory for dynamic memory inside struct.
 *
 * Free with `freeModelDataVars`.
 *
 * @param modelData   Pointer to model data.
 * @param allocAlias  If true allocate memory for `modelData->realAlias`, ... , `modelData->stringAlias`.
 *                    Alias variables aren't used in FMI C runtime.
 * @param threadData  Thread data for error handling, can be `NULL`.
 *
 */
void allocModelDataVars(MODEL_DATA* modelData, modelica_boolean allocAlias, threadData_t* threadData)
{
  // Variables
  modelData->realVarsData = (STATIC_REAL_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nVariablesRealArray * sizeof(STATIC_REAL_DATA));
  assertStreamReturn(threadData, modelData->nVariablesRealArray == 0 || modelData->realVarsData != NULL, , "Out of memory");

  modelData->integerVarsData = (STATIC_INTEGER_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nVariablesIntegerArray * sizeof(STATIC_INTEGER_DATA));
  assertStreamReturn(threadData, modelData->nVariablesIntegerArray == 0 || modelData->integerVarsData != NULL, , "Out of memory");

  modelData->booleanVarsData = (STATIC_BOOLEAN_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nVariablesBooleanArray * sizeof(STATIC_BOOLEAN_DATA));
  assertStreamReturn(threadData, modelData->nVariablesBooleanArray == 0 || modelData->booleanVarsData != NULL, , "Out of memory");

#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  modelData->stringVarsData = (STATIC_STRING_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nVariablesStringArray * sizeof(STATIC_STRING_DATA));
  assertStreamReturn(threadData, modelData->nVariablesStringArray == 0 || modelData->stringVarsData != NULL, , "Out of memory");
#endif

  // Parameter
  modelData->realParameterData = (STATIC_REAL_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nParametersRealArray * sizeof(STATIC_REAL_DATA));
  assertStreamReturn(threadData, modelData->nParametersRealArray == 0 || modelData->realParameterData != NULL, , "Out of memory");

  modelData->integerParameterData = (STATIC_INTEGER_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nParametersIntegerArray * sizeof(STATIC_INTEGER_DATA));
  assertStreamReturn(threadData, modelData->nParametersIntegerArray == 0 || modelData->integerParameterData != NULL, , "Out of memory");

  modelData->booleanParameterData = (STATIC_BOOLEAN_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nParametersBooleanArray * sizeof(STATIC_BOOLEAN_DATA));
  assertStreamReturn(threadData, modelData->nParametersBooleanArray == 0 || modelData->booleanParameterData != NULL, , "Out of memory");

  modelData->stringParameterData = (STATIC_STRING_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nParametersStringArray * sizeof(STATIC_STRING_DATA));
  assertStreamReturn(threadData, modelData->nParametersStringArray == 0 || modelData->stringParameterData != NULL, , "Out of memory");

  // Enumeration types, which read_input fills
  for (long i = 0; i < modelData->nVariablesIntegerArray; i++) {
    modelData->integerVarsData[i].enumeration = NULL;
  }
  for (long i = 0; i < modelData->nParametersIntegerArray; i++) {
    modelData->integerParameterData[i].enumeration = NULL;
  }
  modelData->nEnumerationTypes = 0;
  modelData->enumerationTypes = NULL;
  modelData->staticData = NULL;

  // Sensitivity
  modelData->realSensitivityData = (STATIC_REAL_DATA*) omc_alloc_interface.malloc_uncollectable(modelData->nSensitivityVars * sizeof(STATIC_REAL_DATA));
  assertStreamReturn(threadData, modelData->nSensitivityVars == 0 || modelData->realSensitivityData != NULL, , "Out of memory");

  // Alias Variables
  // TODO: alias variables aren't used at all for FMUs.
  if (allocAlias) {
    modelData->realAlias = (DATA_REAL_ALIAS*) omc_alloc_interface.malloc_uncollectable(modelData->nAliasRealArray * sizeof(DATA_REAL_ALIAS));
    assertStreamReturn(threadData, modelData->nAliasRealArray == 0 || modelData->realAlias != NULL, , "Out of memory");

    modelData->integerAlias = (DATA_INTEGER_ALIAS*) omc_alloc_interface.malloc_uncollectable(modelData->nAliasIntegerArray * sizeof(DATA_INTEGER_ALIAS));
    assertStreamReturn(threadData, modelData->nAliasIntegerArray == 0 || modelData->integerAlias != NULL, , "Out of memory");

    modelData->booleanAlias = (DATA_BOOLEAN_ALIAS*) omc_alloc_interface.malloc_uncollectable(modelData->nAliasBooleanArray * sizeof(DATA_BOOLEAN_ALIAS));
    assertStreamReturn(threadData, modelData->nAliasBooleanArray == 0 || modelData->booleanAlias != NULL, , "Out of memory");

    modelData->stringAlias = (DATA_STRING_ALIAS*) omc_alloc_interface.malloc_uncollectable(modelData->nAliasStringArray * sizeof(DATA_STRING_ALIAS));
    assertStreamReturn(threadData, modelData->nAliasStringArray == 0 || modelData->stringAlias != NULL, , "Out of memory");
  }
  else {
    modelData->realAlias = NULL;
    modelData->integerAlias = NULL;
    modelData->booleanAlias = NULL;
    modelData->stringAlias = NULL;
  }
}

/**
 * @brief Free var info and var data.
 *
 * VAR_INFO strings get allocated in `read_var_info`.
 *
 * @param modelData   Pointer to model data.
 */
void freeModelDataVars(MODEL_DATA* modelData)
{
  unsigned int i;

  // Variables
  for(i=0; i < modelData->nVariablesRealArray; i++) {
    freeVarInfo(&modelData->realVarsData[i].info);
  }

  for(i=0; i < modelData->nVariablesIntegerArray; i++) {
    freeVarInfo(&modelData->integerVarsData[i].info);
  }

  for(i=0; i < modelData->nVariablesBooleanArray; i++) {
    freeVarInfo(&modelData->booleanVarsData[i].info);
  }

#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  for(i=0; i < modelData->nVariablesStringArray; i++) {
    freeVarInfo(&modelData->stringVarsData[i].info);
  }
#endif

  // Parameters
  for(i=0; i < modelData->nParametersRealArray; i++) {
    freeVarInfo(&modelData->realParameterData[i].info);
  }

  for(i=0; i < modelData->nParametersIntegerArray; i++) {
    freeVarInfo(&modelData->integerParameterData[i].info);
  }

  for(i=0; i < modelData->nParametersBooleanArray; i++) {
    freeVarInfo(&modelData->booleanParameterData[i].info);
  }

  for(i=0; i < modelData->nParametersStringArray; i++) {
    freeVarInfo(&modelData->stringParameterData[i].info);
  }

  // Sensitivity
  for(i=0; i < modelData->nSensitivityVars; i++) {
    freeVarInfo(&modelData->realSensitivityData[i].info);
  }

  // Alias Variables
  if (modelData->realAlias != NULL) {
    for(i=0; i < modelData->nAliasRealArray; i++) {
      freeVarInfo(&modelData->realAlias[i].info);
    }
  }

  if (modelData->integerAlias != NULL) {
    for(i=0; i < modelData->nAliasIntegerArray; i++) {
      freeVarInfo(&modelData->integerAlias[i].info);
    }
  }

  if (modelData->booleanAlias != NULL) {
    for(i=0; i < modelData->nAliasBooleanArray; i++) {
      freeVarInfo(&modelData->booleanAlias[i].info);
    }
  }

  if (modelData->stringAlias != NULL) {
    for(i=0; i < modelData->nAliasStringArray; i++) {
      freeVarInfo(&modelData->stringAlias[i].info);
    }
  }

  // Enumeration types
  for(i=0; i < modelData->nEnumerationTypes; i++) {
    ENUMERATION_TYPE *t = &modelData->enumerationTypes[i];
    for(size_t k = 0; k < t->nLiterals; k++) {
      free(t->literals[k]);
    }
    free(t->literals);
    free(t->name);
  }
  free(modelData->enumerationTypes);
  modelData->enumerationTypes = NULL;
  modelData->nEnumerationTypes = 0;
  freeStaticModelData(modelData);

  freeModelDataVarArrays(modelData);
}

/**
 * @brief Free the var data arrays allocated by `allocModelDataVars`.
 *
 * Leaves the VAR_INFO strings alone; `freeModelDataVars` frees both.
 *
 * @param modelData   Pointer to model data.
 */
/* The per-variable start/min/max/nominal arrays and unit strings hang off the
   var-data blocks, so they have to go before the blocks themselves. */
static void freeRealVarAttributes(STATIC_REAL_DATA *vars, long n)
{
  long i;

  if (!vars) {
    return;
  }
  for (i = 0; i < n; i++) {
    omc_array_release(&vars[i].attribute.start);
    omc_array_release(&vars[i].attribute.min);
    omc_array_release(&vars[i].attribute.max);
    omc_array_release(&vars[i].attribute.positiveNominal);
    omc_array_release(&vars[i].attribute.nominalSign);
    omc_string_move(&vars[i].attribute.unit, NULL);
    omc_string_move(&vars[i].attribute.displayUnit, NULL);
  }
}

static void freeIntegerVarAttributes(STATIC_INTEGER_DATA *vars, long n)
{
  long i;

  if (!vars) {
    return;
  }
  for (i = 0; i < n; i++) {
    omc_array_release(&vars[i].attribute.start);
    omc_array_release(&vars[i].attribute.min);
    omc_array_release(&vars[i].attribute.max);
  }
}

static void freeBooleanVarAttributes(STATIC_BOOLEAN_DATA *vars, long n)
{
  long i;

  if (!vars) {
    return;
  }
  for (i = 0; i < n; i++) {
    omc_array_release(&vars[i].attribute.start);
  }
}

static void freeStringVarAttributes(STATIC_STRING_DATA *vars, long n)
{
  long i;

  if (!vars) {
    return;
  }
  for (i = 0; i < n; i++) {
    omc_string_array_release(&vars[i].attribute.start);
  }
}

/* An alias carries a unit of its own. */
static void freeAliasAttributes(DATA_ALIAS *alias, long n)
{
  long i;

  if (!alias) {
    return;
  }
  for (i = 0; i < n; i++) {
    omc_string_move(&alias[i].unit, NULL);
    omc_string_move(&alias[i].displayUnit, NULL);
  }
}

void freeModelDataVarArrays(MODEL_DATA* modelData)
{
  freeRealVarAttributes(modelData->realVarsData, modelData->nVariablesRealArray);
  freeRealVarAttributes(modelData->realParameterData, modelData->nParametersRealArray);
  freeRealVarAttributes(modelData->realSensitivityData, modelData->nSensitivityVars);
  freeIntegerVarAttributes(modelData->integerVarsData, modelData->nVariablesIntegerArray);
  freeIntegerVarAttributes(modelData->integerParameterData, modelData->nParametersIntegerArray);
  freeBooleanVarAttributes(modelData->booleanVarsData, modelData->nVariablesBooleanArray);
  freeBooleanVarAttributes(modelData->booleanParameterData, modelData->nParametersBooleanArray);
  freeStringVarAttributes(modelData->stringVarsData, modelData->nVariablesStringArray);
  freeStringVarAttributes(modelData->stringParameterData, modelData->nParametersStringArray);
  freeAliasAttributes(modelData->realAlias, modelData->nAliasRealArray);
  freeAliasAttributes(modelData->integerAlias, modelData->nAliasIntegerArray);
  freeAliasAttributes(modelData->booleanAlias, modelData->nAliasBooleanArray);
  freeAliasAttributes(modelData->stringAlias, modelData->nAliasStringArray);

  // Variables
  omc_alloc_interface.free_uncollectable(modelData->realVarsData);
  omc_alloc_interface.free_uncollectable(modelData->integerVarsData);
  omc_alloc_interface.free_uncollectable(modelData->booleanVarsData);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  omc_alloc_interface.free_uncollectable(modelData->stringVarsData);
#endif

  // Parameters
  omc_alloc_interface.free_uncollectable(modelData->realParameterData);
  omc_alloc_interface.free_uncollectable(modelData->integerParameterData);
  omc_alloc_interface.free_uncollectable(modelData->booleanParameterData);
  omc_alloc_interface.free_uncollectable(modelData->stringParameterData);

  // Sensitivity
  omc_alloc_interface.free_uncollectable(modelData->realSensitivityData);

  // Alias Variables (not allocated for FMUs, see `allocModelDataVars`)
  omc_alloc_interface.free_uncollectable(modelData->realAlias);
  omc_alloc_interface.free_uncollectable(modelData->integerAlias);
  omc_alloc_interface.free_uncollectable(modelData->booleanAlias);
  omc_alloc_interface.free_uncollectable(modelData->stringAlias);
}

/**
 * @brief Allocate memory for scalar attributes.
 *
 * Only allocate arrays of length 1 for the scalar case.
 * Used for scalar only FMI case.
 *
 * Memory is freed with `freeModelDataVars`.
 *
 * @param modelData   Pointer to model data.
 */
void scalarAllocArrayAttributes(MODEL_DATA* modelData) {
  size_t i;

  // Variables
  for(i = 0; i < modelData->nVariablesRealArray; i++) {
    simple_alloc_1d_real_array(&modelData->realVarsData[i].attribute.start, 1);
    simple_alloc_1d_real_array(&modelData->realVarsData[i].attribute.positiveNominal, 1);
    simple_alloc_1d_real_array(&modelData->realVarsData[i].attribute.nominalSign, 1);
    simple_alloc_1d_real_array(&modelData->realVarsData[i].attribute.min, 1);
    simple_alloc_1d_real_array(&modelData->realVarsData[i].attribute.max, 1);
  }

  for(i = 0; i < modelData->nVariablesIntegerArray; i++) {
    simple_alloc_1d_integer_array(&modelData->integerVarsData[i].attribute.start, 1);
    simple_alloc_1d_integer_array(&modelData->integerVarsData[i].attribute.min, 1);
    simple_alloc_1d_integer_array(&modelData->integerVarsData[i].attribute.max, 1);
  }
  for(i = 0; i < modelData->nVariablesBooleanArray; i++) {
    simple_alloc_1d_boolean_array(&modelData->booleanVarsData[i].attribute.start, 1);
  }
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  for(i = 0; i < modelData->nVariablesStringArray; i++) {
    simple_alloc_1d_string_array(&modelData->stringVarsData[i].attribute.start, 1);
  }
#endif

  // Parameter
  for(i = 0; i < modelData->nParametersRealArray; i++) {
    simple_alloc_1d_real_array(&modelData->realParameterData[i].attribute.start, 1);
    simple_alloc_1d_real_array(&modelData->realParameterData[i].attribute.positiveNominal, 1);
    simple_alloc_1d_real_array(&modelData->realParameterData[i].attribute.nominalSign, 1);
    simple_alloc_1d_real_array(&modelData->realParameterData[i].attribute.min, 1);
    simple_alloc_1d_real_array(&modelData->realParameterData[i].attribute.max, 1);
  }
  for(i = 0; i < modelData->nParametersIntegerArray; i++) {
    simple_alloc_1d_integer_array(&modelData->integerParameterData[i].attribute.start, 1);
    simple_alloc_1d_integer_array(&modelData->integerParameterData[i].attribute.min, 1);
    simple_alloc_1d_integer_array(&modelData->integerParameterData[i].attribute.max, 1);
  }
  for(i = 0; i < modelData->nParametersBooleanArray; i++) {
    simple_alloc_1d_boolean_array(&modelData->booleanParameterData[i].attribute.start, 1);
  }
  for(i = 0; i < modelData->nParametersStringArray; i++) {
    simple_alloc_1d_string_array(&modelData->stringParameterData[i].attribute.start, 1);
  }
}

 /*!
  * @brief Initialize `data` struct.
  *
  * Simulation data:
  *
  *   - Allocate ring buffer.
  *
  * Model data:
  *
  *   - Allocate variable and parameter arrays.
  *
  * Simulation info:
  *
  *   - Allocate clocks.
  *   - Allocate zero crossings.
  *   - Buffer for pre variables.
  *   - Buffer for linear and non-linear solvers.
  *
  * @param data         Partially initialized struct `DATA` to initialize.
  *                     Uses information about number of variables from `data->modelData`.
  * @param threadData   Used for error handling.
  */
void initializeDataStruc(DATA *data, threadData_t *threadData)
{
  SIMULATION_DATA tmpSimData = {0};
  size_t i = 0;

  /* RingBuffer */
  data->simulationData = 0;
  data->simulationData = allocRingBuffer(SIZERINGBUFFER, sizeof(SIMULATION_DATA));
  if (!data->simulationData) {
    raiseStreamPrint(threadData, "Your memory is not strong enough for our ringbuffer!");
    return;
  }

  data->simulationInfo->workerSolveFlags = NULL;

  /* Index map for array variables */
  allocateArrayIndexMaps(data->modelData, data->simulationInfo, threadData);
  computeVarIndices(data->simulationInfo, data->modelData);

  data->modelData->nStates           = data->simulationInfo->realVarsIndex[data->modelData->nStatesArray];
  data->modelData->nVariablesReal    = data->simulationInfo->realVarsIndex[data->modelData->nVariablesRealArray];
  data->modelData->nVariablesInteger = data->simulationInfo->integerVarsIndex[data->modelData->nVariablesIntegerArray];
  data->modelData->nVariablesBoolean = data->simulationInfo->booleanVarsIndex[data->modelData->nVariablesBooleanArray];
  data->modelData->nVariablesString  = data->simulationInfo->stringVarsIndex[data->modelData->nVariablesStringArray];

  data->modelData->nParametersReal    = data->simulationInfo->realParamsIndex[data->modelData->nParametersRealArray];
  data->modelData->nParametersInteger = data->simulationInfo->integerParamsIndex[data->modelData->nParametersIntegerArray];
  data->modelData->nParametersBoolean = data->simulationInfo->booleanParamsIndex[data->modelData->nParametersBooleanArray];
  data->modelData->nParametersString  = data->simulationInfo->stringParamsIndex[data->modelData->nParametersStringArray];

  data->modelData->nAliasReal    = data->simulationInfo->realAliasIndex[data->modelData->nAliasRealArray];
  data->modelData->nAliasInteger = data->simulationInfo->integerAliasIndex[data->modelData->nAliasIntegerArray];
  data->modelData->nAliasBoolean = data->simulationInfo->booleanAliasIndex[data->modelData->nAliasBooleanArray];
  data->modelData->nAliasString  = data->simulationInfo->stringAliasIndex[data->modelData->nAliasStringArray];

  /* Reverse map for scalarized variables */
  allocateArrayReverseIndexMaps(data->modelData, data->simulationInfo, threadData);
  computeVarReverseIndices(data->simulationInfo, data->modelData);

  /* init DAG and eval selection for functionODE */
  data->modelData->dag = NULL;
  data->simulationInfo->evalSelection = NULL;

  /* prepare RingBuffer */
  for (i = 0; i < SIZERINGBUFFER; i++) {
    /* set time value */
    /*
    * fix issue #11855, always take the startTime provided in modeldescription.xml
    * to handle models that have startTime > 0 (e.g) startTime = 0.2
    */
    tmpSimData.timeValue = data->simulationInfo->startTime;
    /* buffer for all variable values */
    tmpSimData.realVars = (modelica_real*) calloc(data->modelData->nVariablesReal, sizeof(modelica_real));
    assertStreamReturn(threadData, 0 == data->modelData->nVariablesReal || 0 != tmpSimData.realVars, , "out of memory");
    tmpSimData.integerVars = (modelica_integer*) calloc(data->modelData->nVariablesInteger, sizeof(modelica_integer));
    assertStreamReturn(threadData, 0 == data->modelData->nVariablesInteger || 0 != tmpSimData.integerVars, , "out of memory");
    tmpSimData.booleanVars = (modelica_boolean*) calloc(data->modelData->nVariablesBoolean, sizeof(modelica_boolean));
    assertStreamReturn(threadData, 0 == data->modelData->nVariablesBoolean || 0 != tmpSimData.booleanVars, , "out of memory");
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
    tmpSimData.stringVars = (modelica_string*) omc_alloc_interface.malloc_uncollectable(data->modelData->nVariablesString * sizeof(modelica_string));
    assertStreamReturn(threadData, 0 == data->modelData->nVariablesString || 0 != tmpSimData.stringVars, , "out of memory");
#endif
    appendRingData(data->simulationData, &tmpSimData);
  }
  data->localData = (SIMULATION_DATA**) omc_alloc_interface.malloc_uncollectable(SIZERINGBUFFER * sizeof(SIMULATION_DATA));
  memset(data->localData, 0, SIZERINGBUFFER * sizeof(SIMULATION_DATA));
  lookupRingBuffer(data->simulationData, (void**) data->localData);

  /* modelData vars, parameter and alias arrays are already allocated in read_input */

  data->modelData->samplesInfo = (SAMPLE_INFO*) omc_alloc_interface.malloc_uncollectable(data->modelData->nSamples * sizeof(SAMPLE_INFO));
  data->simulationInfo->nextSampleEvent = data->simulationInfo->startTime;
  data->simulationInfo->nextSampleTimes = (double*) calloc(data->modelData->nSamples, sizeof(double));
  data->simulationInfo->samples = (modelica_boolean*) calloc(data->modelData->nSamples, sizeof(modelica_boolean));

  if (data->modelData->nBaseClocks > 0) {
    data->simulationInfo->baseClocks = (BASECLOCK_DATA*) calloc(data->modelData->nBaseClocks, sizeof(BASECLOCK_DATA));
    data->simulationInfo->intvlTimers = allocList(syncTimerListAlloc, syncTimerListFree, syncTimerListCopy);
  } else {
    data->simulationInfo->baseClocks = NULL;
    data->simulationInfo->intvlTimers = NULL;
  }

  data->simulationInfo->spatialDistributionData = allocSpatialDistribution(data->modelData->nSpatialDistributions);

  /* set default solvers for algebraic loops */
  data->simulationInfo->nlsMethod = NLS_MIXED;
  data->simulationInfo->nlsLinearSolver = NLS_LS_DEFAULT;
  data->simulationInfo->lsMethod = LS_DEFAULT;
  data->simulationInfo->lssMethod = LSS_DEFAULT;
  data->simulationInfo->mixedMethod = MIXED_SEARCH;
  data->simulationInfo->newtonStrategy = NEWTON_DAMPED2;
  data->simulationInfo->nlsCsvInfomation = 0;
  data->simulationInfo->currentContext = CONTEXT_ALGEBRAIC;
  data->simulationInfo->jacobianEvals = data->modelData->nStates;

  data->simulationInfo->zeroCrossings = (modelica_real*) calloc(data->modelData->nZeroCrossings, sizeof(modelica_real));
  data->simulationInfo->zeroCrossingsPre = (modelica_real*) calloc(data->modelData->nZeroCrossings, sizeof(modelica_real));
  data->simulationInfo->zeroCrossingsBackup = (modelica_real*) calloc(data->modelData->nZeroCrossings, sizeof(modelica_real));
  data->simulationInfo->relations = (modelica_boolean*) calloc(data->modelData->nRelations, sizeof(modelica_boolean));
  data->simulationInfo->relationsPre = (modelica_boolean*) calloc(data->modelData->nRelations, sizeof(modelica_boolean));
  data->simulationInfo->storedRelations = (modelica_boolean*) calloc(data->modelData->nRelations, sizeof(modelica_boolean));
  data->simulationInfo->relationsSettled = (modelica_boolean*) malloc(data->modelData->nRelations*sizeof(modelica_boolean));
  data->simulationInfo->relationsOutside = (modelica_boolean*) malloc(data->modelData->nRelations*sizeof(modelica_boolean));
  resetRelationsSettled(data);
  data->simulationInfo->mathEventsValuePre = (modelica_real*) malloc(data->modelData->nMathEvents*sizeof(modelica_real));
  data->simulationInfo->zeroCrossingIndex = (long*) malloc(data->modelData->nZeroCrossings*sizeof(long));
  /* initialize zeroCrossingsIndex with corresponding index is used by events lists */
  for(i=0; i<data->modelData->nZeroCrossings; i++)
    data->simulationInfo->zeroCrossingIndex[i] = (long)i;
  data->simulationInfo->states_left = (modelica_real*) malloc(data->modelData->nStates * sizeof(modelica_real));
  data->simulationInfo->states_right = (modelica_real*) malloc(data->modelData->nStates * sizeof(modelica_real));

  /* buffer for old values */
  data->simulationInfo->realVarsOld = (modelica_real*) calloc(data->modelData->nVariablesReal, sizeof(modelica_real));
  data->simulationInfo->integerVarsOld = (modelica_integer*) calloc(data->modelData->nVariablesInteger, sizeof(modelica_integer));
  data->simulationInfo->booleanVarsOld = (modelica_boolean*) calloc(data->modelData->nVariablesBoolean, sizeof(modelica_boolean));
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  data->simulationInfo->stringVarsOld = (modelica_string*) omc_alloc_interface.malloc_uncollectable(data->modelData->nVariablesString * sizeof(modelica_string));
#endif
  /* buffer for all variable pre values */
  data->simulationInfo->realVarsPre = (modelica_real*) calloc(data->modelData->nVariablesReal, sizeof(modelica_real));
  data->simulationInfo->integerVarsPre = (modelica_integer*) calloc(data->modelData->nVariablesInteger, sizeof(modelica_integer));
  data->simulationInfo->booleanVarsPre = (modelica_boolean*) calloc(data->modelData->nVariablesBoolean, sizeof(modelica_boolean));
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  data->simulationInfo->stringVarsPre = (modelica_string*) omc_alloc_interface.malloc_uncollectable(data->modelData->nVariablesString * sizeof(modelica_string));
#endif
  /* buffer for all parameters values */
  data->simulationInfo->realParameter = (modelica_real*) calloc(data->modelData->nParametersReal, sizeof(modelica_real));
  data->simulationInfo->integerParameter = (modelica_integer*) calloc(data->modelData->nParametersInteger, sizeof(modelica_integer));
  data->simulationInfo->booleanParameter = (modelica_boolean*) calloc(data->modelData->nParametersBoolean, sizeof(modelica_boolean));
  data->simulationInfo->stringParameter = (modelica_string*) omc_alloc_interface.malloc_uncollectable(data->modelData->nParametersString * sizeof(modelica_string));
  /* buffer for inputs and outputs values */
  data->simulationInfo->inputVars = (modelica_real*) calloc(data->modelData->nInputVars, sizeof(modelica_real));
  data->simulationInfo->outputVars = (modelica_real*) calloc(data->modelData->nOutputVars, sizeof(modelica_real));
  data->simulationInfo->setcVars = (modelica_real*) calloc(data->modelData->nSetcVars, sizeof(modelica_real));
  data->simulationInfo->datainputVars = (modelica_real*) calloc(data->modelData->ndataReconVars, sizeof(modelica_real));
  data->simulationInfo->setbVars = (modelica_real*) calloc(data->modelData->nSetbVars, sizeof(modelica_real));

#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
  /* buffer for mixed systems */
#if !defined(OMC_NUM_MIXED_SYSTEMS)
  if (data->modelData->nMixedSystems)
#endif
  {
    data->simulationInfo->mixedSystemData = (MIXED_SYSTEM_DATA*) omc_alloc_interface.malloc_uncollectable(data->modelData->nMixedSystems*sizeof(MIXED_SYSTEM_DATA));
    data->callback->initialMixedSystem(data->modelData->nMixedSystems, data->simulationInfo->mixedSystemData);
  }
#endif

#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
  /* buffer for linear systems */
#if !defined(OMC_NUM_LINEAR_SYSTEMS)
  if (data->modelData->nLinearSystems)
#endif
  {
    data->simulationInfo->linearSystemData = (LINEAR_SYSTEM_DATA*) omc_alloc_interface.malloc_uncollectable(data->modelData->nLinearSystems*sizeof(LINEAR_SYSTEM_DATA));
    linearSystemsFromInitFile(data, threadData);
  }
#endif

#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0
  /* buffer for non-linear systems */
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS)
  if (data->modelData->nNonLinearSystems)
#endif
  {
    data->simulationInfo->nonlinearSystemData = (NONLINEAR_SYSTEM_DATA*) omc_alloc_interface.malloc_uncollectable(data->modelData->nNonLinearSystems*sizeof(NONLINEAR_SYSTEM_DATA));
    nonlinearSystemsFromInitFile(data, threadData);
  }
#endif

#if !defined(OMC_NO_STATESELECTION)
  /* buffer for state sets */
  if (data->modelData->nStateSets) {
    data->simulationInfo->stateSetData = (STATE_SET_DATA*) omc_alloc_interface.malloc_uncollectable(data->modelData->nStateSets*sizeof(STATE_SET_DATA));
    data->callback->initializeStateSets(data->modelData->nStateSets, data->simulationInfo->stateSetData, data);
  }
#endif

  /* buffer for daeMode */
  data->simulationInfo->daeModeData = (DAEMODE_DATA*) omc_alloc_interface.malloc_uncollectable(sizeof(DAEMODE_DATA));
  data->callback->initializeDAEmodeData(data, data->simulationInfo->daeModeData);

  /* buffer for analytical jacobians */
  data->simulationInfo->analyticJacobians = (JACOBIAN*) omc_alloc_interface.malloc_uncollectable(data->modelData->nJacobians*sizeof(JACOBIAN));
  /* zero out, so that `availability == JACOBIAN_UNKNOWN` marks an uninitialized Jacobian */
  memset(data->simulationInfo->analyticJacobians, 0, data->modelData->nJacobians*sizeof(JACOBIAN));
  data->simulationInfo->odeJacobian = NULL;

  /* buffer for external objects */
  data->simulationInfo->extObjs = NULL;
  data->simulationInfo->extObjs = (void**) calloc(data->modelData->nExtObjs, sizeof(void*));

  assertStreamReturn(threadData, 0 == data->modelData->nExtObjs || 0 != data->simulationInfo->extObjs, , "error allocating external objects");

#if !defined(OMC_MINIMAL_LOGGING)
  /* initial chattering info */
  data->simulationInfo->chatteringInfo.numEventLimit = 1000;
  data->simulationInfo->chatteringInfo.lastTimes = (modelica_real*) calloc(data->simulationInfo->chatteringInfo.numEventLimit, sizeof(double));
  data->simulationInfo->chatteringInfo.currentIndex = 0;
  data->simulationInfo->chatteringInfo.stateEventsInARow = 0;
  data->simulationInfo->chatteringInfo.messageEmitted = 0;
#endif

  /* initial call statistics */
  data->simulationInfo->callStatistics.functionODE = 0;
  data->simulationInfo->callStatistics.functionEvalDAE = 0;
  data->simulationInfo->callStatistics.updateDiscreteSystem = 0;
  data->simulationInfo->callStatistics.functionZeroCrossingsEquations = 0;
  data->simulationInfo->callStatistics.functionZeroCrossings = 0;
  data->simulationInfo->callStatistics.functionAlgebraics = 0;

  data->simulationInfo->lambda = 1.0;
  data->simulationInfo->heldSolution = 0;
  data->simulationInfo->unsolvedEventReported = FALSE;
  data->simulationInfo->skipStartEquations = FALSE;

  /* initial build calls terminal, initial */
  data->simulationInfo->terminal = 0;
  data->simulationInfo->initial = 0;
  data->simulationInfo->sampleActivated = 0;

  /*  switches used to evaluate the system */
  data->simulationInfo->solveContinuous = 0;
  data->simulationInfo->noThrowDivZero = 0;
  data->simulationInfo->noThrowAsserts = 0;
  data->simulationInfo->needToReThrow = 0;
  data->simulationInfo->discreteStateChanged = 0;
  data->simulationInfo->discreteCall = 0;

  /* initialize model error code */
  data->simulationInfo->simulationSuccess = 0;

  /* initial delay */
#if !defined(OMC_NDELAY_EXPRESSIONS) || OMC_NDELAY_EXPRESSIONS>0
  data->simulationInfo->delayStructure = (RINGBUFFER**)malloc(data->modelData->nDelayExpressions * sizeof(RINGBUFFER*));
  assertStreamReturn(threadData, 0 == data->modelData->nDelayExpressions || 0 != data->simulationInfo->delayStructure, , "out of memory");

  for(i=0; i<data->modelData->nDelayExpressions; i++)
  {
    // TODO: Calculate how big ringbuffer should be for each delay expression
    // can be estimated by lower bound delayMax/stepSize
    data->simulationInfo->delayStructure[i] = allocRingBuffer(1024, sizeof(TIME_AND_VALUE));
  }
  data->simulationInfo->delayPhase = DELAY_CONTINUOUS;
  data->simulationInfo->delayEvents = (DELAY_EVENT*)malloc(data->modelData->nDelayExpressions * sizeof(DELAY_EVENT));
  assertStreamReturn(threadData, 0 == data->modelData->nDelayExpressions || 0 != data->simulationInfo->delayEvents, , "out of memory");
  for(i=0; i<data->modelData->nDelayExpressions; i++)
  {
    data->simulationInfo->delayEvents[i].time = DBL_MAX;
    data->simulationInfo->delayEvents[i].delayTime = -1;
  }
#endif

#if !defined(OMC_NO_STATESELECTION)
  /* allocate memory for state selection */
  initializeStateSetJacobians(data, threadData);
#endif
}

/*! \fn deInitializeDataStruc
 *
 *  function de-initialize DATA structure
 *
 *  \param [ref] [data]
 *
 */
void deInitializeDataStruc(DATA *data)
{
  size_t i = 0;

  free(data->simulationInfo->workerSolveFlags);
  data->simulationInfo->workerSolveFlags = NULL;

  /* prepare RingBuffer */
  for(i=0; i<SIZERINGBUFFER; i++)
  {
    SIMULATION_DATA* tmpSimData = (SIMULATION_DATA*) data->localData[i];
    /* free buffer for all variable values */
    free(tmpSimData->realVars);
    free(tmpSimData->integerVars);
    free(tmpSimData->booleanVars);
    omc_string_slots_release(tmpSimData->stringVars, data->modelData->nVariablesString);
    omc_alloc_interface.free_uncollectable(tmpSimData->stringVars);
  }
  omc_alloc_interface.free_uncollectable(data->localData);
  freeRingBuffer(data->simulationData);

  freeModelDataVars(data->modelData);

  omc_alloc_interface.free_uncollectable(data->modelData->samplesInfo);
  free(data->simulationInfo->nextSampleTimes);
  free(data->simulationInfo->samples);

  free(data->simulationInfo->baseClocks);
  freeList(data->simulationInfo->intvlTimers);
  data->simulationInfo->intvlTimers = NULL;

  freeSpatialDistribution(data->simulationInfo->spatialDistributionData, data->modelData->nSpatialDistributions);
  free(data->simulationInfo->spatialDistributionData);

  /* free simulationInfo arrays */
  free(data->simulationInfo->zeroCrossings);
  free(data->simulationInfo->zeroCrossingsPre);
  free(data->simulationInfo->zeroCrossingsBackup);
  free(data->simulationInfo->relations);
  free(data->simulationInfo->relationsPre);
  free(data->simulationInfo->storedRelations);
  free(data->simulationInfo->relationsSettled);
  free(data->simulationInfo->relationsOutside);
  free(data->simulationInfo->mathEventsValuePre);
  free(data->simulationInfo->zeroCrossingIndex);
  free(data->simulationInfo->states_left);
  free(data->simulationInfo->states_right);

  freeArrayIndexMaps(data->simulationInfo);
  freeArrayReverseIndexMaps(data->simulationInfo);

  /* free buffer for adaptive eval */
  freeEvalDAG(data->modelData->dag);

  /* free buffer for old state variables */
  free(data->simulationInfo->realVarsOld);
  free(data->simulationInfo->integerVarsOld);
  free(data->simulationInfo->booleanVarsOld);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  omc_string_slots_release(data->simulationInfo->stringVarsOld, data->modelData->nVariablesString);
  omc_alloc_interface.free_uncollectable(data->simulationInfo->stringVarsOld);
#endif

  /* free buffer for all variable pre values */
  free(data->simulationInfo->realVarsPre);
  free(data->simulationInfo->integerVarsPre);
  free(data->simulationInfo->booleanVarsPre);
#if !defined(OMC_NVAR_STRING) || OMC_NVAR_STRING>0
  omc_string_slots_release(data->simulationInfo->stringVarsPre, data->modelData->nVariablesString);
  omc_alloc_interface.free_uncollectable(data->simulationInfo->stringVarsPre);
#endif

  /* free buffer for all parameters values */
  free(data->simulationInfo->realParameter);
  free(data->simulationInfo->integerParameter);
  free(data->simulationInfo->booleanParameter);
  omc_string_slots_release(data->simulationInfo->stringParameter, data->modelData->nParametersString);
  omc_alloc_interface.free_uncollectable(data->simulationInfo->stringParameter);

  if (data->modelData->nMixedSystems) {
    /* free buffer of mixed systems */
    omc_alloc_interface.free_uncollectable(data->simulationInfo->mixedSystemData);
  }

  if (data->modelData->nLinearSystems) {
    /* free buffer of linear systems */
    omc_alloc_interface.free_uncollectable(data->simulationInfo->linearSystemData);
  }

  if (data->modelData->nNonLinearSystems)
  {
    /* free buffer of non-linear systems */
    omc_alloc_interface.free_uncollectable(data->simulationInfo->nonlinearSystemData);
  }

  /* free buffer jacobians */
  for (i = 0; i < data->modelData->nJacobians; i++) {
    freeJacobian(&data->simulationInfo->analyticJacobians[i]);
  }
  omc_alloc_interface.free_uncollectable(data->simulationInfo->analyticJacobians);

  /* free buffer for state sets */
  omc_alloc_interface.free_uncollectable(data->simulationInfo->daeModeData);

  /* free inputs and output */
  free(data->simulationInfo->inputVars);
  free(data->simulationInfo->outputVars);
  free(data->simulationInfo->setcVars);
  free(data->simulationInfo->datainputVars);
  free(data->simulationInfo->setbVars);

  /* free external objects buffer */
  free(data->simulationInfo->extObjs);

  /* free chattering info */
  free(data->simulationInfo->chatteringInfo.lastTimes);

  /* free delay structure */
  for(i=0; i<data->modelData->nDelayExpressions; i++)
    freeRingBuffer(data->simulationInfo->delayStructure[i]);

#if !defined(OMC_NDELAY_EXPRESSIONS) || OMC_NDELAY_EXPRESSIONS>0
  free(data->simulationInfo->delayStructure);
  free(data->simulationInfo->delayEvents);
#endif

#if !defined(OMC_NO_STATESELECTION)
  /* free stateset data */
  freeStateSetData(data);
#endif
  if (data->modelData->nStateSets) {
    /* free buffer for state sets */
    omc_alloc_interface.free_uncollectable(data->simulationInfo->stateSetData);
  }

  /* free parameter sensitivities */
  if (omc_flag[FLAG_IDAS])
  {
    free(data->simulationInfo->sensitivityParList);
    free(data->simulationInfo->sensitivityMatrix);
  }

  /* Free model info xml data */
  modelInfoDeinit(&(data->modelData->modelDataXml));

  /* GC_strdup'd from the init file and the command line. */
  omc_rc_release((void*) data->simulationInfo->solverMethod);
  omc_rc_release((void*) data->simulationInfo->outputFormat);
  omc_rc_release((void*) data->simulationInfo->variableFilter);
  omc_rc_release((void*) data->simulationInfo->OPENMODELICAHOME);
  free(data->modelData->resultFileName);
  data->simulationInfo->solverMethod = NULL;
  data->simulationInfo->outputFormat = NULL;
  data->simulationInfo->variableFilter = NULL;
  data->simulationInfo->OPENMODELICAHOME = NULL;
  data->modelData->resultFileName = NULL;
}

/* relation functions used in zero crossing detection
 * Less is for case LESS and GREATEREQ
 * Greater is for case LESSEQ and GREATER
 * On the band edge the direction decides, so a band of width zero keeps the
 * current value.
 */

void setZCtol(double relativeTol)
{
  /* lochel: force tolZC > 0 */
  double tol = TOL_HYSTERESIS_ZEROCROSSINGS * fmax(relativeTol, MINIMAL_STEP_SIZE);
  if (tol != tolZC) {
    tolZC = tol;
    infoStreamPrint(OMC_LOG_EVENTS_V, 0, "Set tolerance for zero-crossing hysteresis to: %e", tolZC);
  }
}

/* TODO: fix this */
modelica_boolean LessZC(double a, double b, double a_nominal, double b_nominal, modelica_boolean direction)
{
  double eps = tolZC * (fmax(fabs(a), fabs(b)) + fmax(fabs(a_nominal), fabs(b_nominal)));
  return direction ? (a - b <= eps) : (a - b < -eps);
}

modelica_boolean LessEqZC(double a, double b, double a_nominal, double b_nominal, modelica_boolean direction)
{
  return !GreaterZC(a, b, a_nominal, b_nominal, !direction);
}

/* TODO: fix this */
modelica_boolean GreaterZC(double a, double b, double a_nominal, double b_nominal, modelica_boolean direction)
{
  double eps = tolZC * (fmax(fabs(a), fabs(b)) + fmax(fabs(a_nominal), fabs(b_nominal)));
  return direction ? (a - b >= -eps) : (a - b > eps);
}

modelica_boolean GreaterEqZC(double a, double b, double a_nominal, double b_nominal, modelica_boolean direction)
{
  return !LessZC(a, b, a_nominal, b_nominal, !direction);
}


/*! \fn _event_integer
 *
 *  \param [in]  [x]
 *  \param [in]  [index]
 *  \param [ref] [data]
 *
 * Returns the largest integer not greater than x.
 */
modelica_integer _event_integer(modelica_real x, modelica_integer index, DATA *data)
{
  modelica_real value;
  if(data->simulationInfo->discreteCall && !omc_solveContinuousOfThread(data))
  {
    data->simulationInfo->mathEventsValuePre[index] = floor(x);
  }

  value = data->simulationInfo->mathEventsValuePre[index];

  return modelica_integer_from_real(value);
}

/*! \fn _event_floor
 *
 *  \param [in]  [x]
 *  \param [in]  [index]
 *  \param [ref] [data]
 *
 * Returns the largest integer not greater than x.
 * Result and argument shall have type Real.
 */
modelica_real _event_floor(modelica_real x, modelica_integer index, DATA *data)
{
  modelica_real value;
  if(data->simulationInfo->discreteCall && !omc_solveContinuousOfThread(data))
  {
    data->simulationInfo->mathEventsValuePre[index] = x;
  }

  value = data->simulationInfo->mathEventsValuePre[index];

  return (modelica_real)floor(value);
}

/*! \fn _event_ceil
 *
 *  \param [in]  [x]
 *  \param [in]  [index]
 *  \param [ref] [data]
 *
 * Returns the smallest integer not less than x.
 * Result and argument shall have type Real.
 */
modelica_real _event_ceil(modelica_real x, modelica_integer index, DATA *data)
{
  modelica_real value;
  if(data->simulationInfo->discreteCall && !omc_solveContinuousOfThread(data))
  {
    data->simulationInfo->mathEventsValuePre[index] = x;
  }

  value = data->simulationInfo->mathEventsValuePre[index];

  return (modelica_real)ceil(value);
}

/*! \fn _event_mod_integer
 *
 *  \param [in]  [x1]
 *  \param [in]  [x2]
 *  \param [in]  [index]
 *  \param [ref] [data]
 */
modelica_integer _event_mod_integer(modelica_integer x1, modelica_integer x2, modelica_integer index, DATA *data, threadData_t *threadData)
{
  if(data->simulationInfo->discreteCall && !omc_solveContinuousOfThread(data))
  {
    data->simulationInfo->mathEventsValuePre[index] = (modelica_real)x1;
    data->simulationInfo->mathEventsValuePre[index+1] = (modelica_real)x2;
  }
  modelica_integer tmp = x1 % x2;
  return ((x2 > 0 && tmp < 0) || (x2 < 0 && tmp > 0)) ? (tmp + x2) : tmp;
}

/*! \fn _event_mod_real
 *
 *  \param [in]  [x1]
 *  \param [in]  [x2]
 *  \param [in]  [index]
 *  \param [ref] [data]
 */
modelica_real _event_mod_real(modelica_real x1, modelica_real x2, modelica_integer index, DATA *data, threadData_t *threadData)
{
  modelica_real value;

  if(data->simulationInfo->discreteCall && !omc_solveContinuousOfThread(data))
  {
    data->simulationInfo->mathEventsValuePre[index] = x1;
    data->simulationInfo->mathEventsValuePre[index+1] = x2;
  }

  value = _event_floor(x1 / x2, index+2, data);

  return x1 - value * x2;
}

/*! \fn _event_div_integer
 *
 *  \param [in]  [x1]
 *  \param [in]  [x2]
 *  \param [in]  [index]
 *  \param [ref] [data]
 *
 * Returns the algebraic quotient x/y with any fractional part discarded.
 */
modelica_integer _event_div_integer(modelica_integer x1, modelica_integer x2, modelica_integer index, DATA *data, threadData_t *threadData)
{
  modelica_integer value1, value2;
  if(data->simulationInfo->discreteCall && !omc_solveContinuousOfThread(data))
  {
    data->simulationInfo->mathEventsValuePre[index] = (modelica_real)x1;
    data->simulationInfo->mathEventsValuePre[index+1] = (modelica_real)x2;
  }

  value1 = (modelica_integer)data->simulationInfo->mathEventsValuePre[index];
  value2 = (modelica_integer)data->simulationInfo->mathEventsValuePre[index+1];

  assertStreamReturn(threadData, value2 != 0, 0, "event_div_integer failed at time %f because x2 is zero!", data->localData[0]->timeValue);
  return modelica_div_integer(value1, value2).quot;
}

/*! \fn _event_div_real
 *
 *  \param [in]  [x1]
 *  \param [in]  [x2]
 *  \param [in]  [index]
 *  \param [ref] [data]
 *
 * Returns the algebraic quotient x/y with any fractional part discarded.
 */
modelica_real _event_div_real(modelica_real x1, modelica_real x2, modelica_integer index, DATA *data, threadData_t *threadData)
{
  modelica_real value1, value2;
  if(data->simulationInfo->discreteCall && !omc_solveContinuousOfThread(data))
  {
    data->simulationInfo->mathEventsValuePre[index] = x1;
    data->simulationInfo->mathEventsValuePre[index+1] = x2;
  }

  value1 = data->simulationInfo->mathEventsValuePre[index];
  value2 = data->simulationInfo->mathEventsValuePre[index+1];

#if defined(_MSC_VER)
  {
    modelica_real rtmp = value1/value2;
    modelica_integer tmp = (modelica_integer)(rtmp);
    return (modelica_real)tmp;
  }
#else
  return trunc(value1/value2);
#endif
}


/**
 * @brief Allocate memory for syncTimerList elements.
 *
 * @param data      Unused.
 * @return void*    Allocated memory for LIST_NODE data.
 */
void* syncTimerListAlloc(const void* data) {
  void* newElem = malloc(sizeof(SYNC_TIMER));
  assertStreamReturn(NULL, newElem != NULL, NULL, "syncTimerListAlloc: Out of memory");
  return newElem;
}

/**
 * @brief Free memory allocated with syncTimerListAlloc.
 *
 * @param data      Void pointer, representing SYNC_TIMER.
 */
void syncTimerListFree(void* data) {
  free(data);
}

/**
 * @brief Copy data of syncTimerList elements.
 *
 * @param dest    Void pointer of destination data, representing SYNC_TIMER.
 * @param src     Void pointer of source data, representing SYNC_TIMER.
 */
void syncTimerListCopy(void* dest, const void* src) {
  memcpy(dest, src, sizeof(SYNC_TIMER));
}


int measure_time_flag=0;

static modelica_boolean solverTimerRuns = FALSE;

/**
 * @brief Start the timer of the integrator without its callbacks.
 */
void startSolverTimer(void)
{
  if (measure_time_flag)
  {
    rt_tick(SIM_TIMER_SOLVER);
    solverTimerRuns = TRUE;
  }
}

/**
 * @brief Stop the timer of the integrator.
 *
 * @return modelica_boolean   Whether it was running. A callback that runs inside
 *                            another one or in the event handling must not start it.
 */
modelica_boolean stopSolverTimer(void)
{
  const modelica_boolean running = solverTimerRuns;
  if (running)
  {
    rt_accumulate(SIM_TIMER_SOLVER);
    solverTimerRuns = FALSE;
  }
  return running;
}

int measure_system_time=0;
