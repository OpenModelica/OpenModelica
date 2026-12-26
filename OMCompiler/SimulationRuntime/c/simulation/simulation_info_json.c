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

#include "simulation_info_json.h"
#include "options.h"
#include "solver/model_help.h"
#include "../util/omc_init_bin.h"

static EQUATION_SECTION equationSection(const omc_init_bin_equation *eq)
{
  switch (eq->section) {
    case OMC_INIT_BIN_SECTION_INITIAL_LAMBDA0: return EQUATION_SECTION_INIT_LAMBDA0;
    case OMC_INIT_BIN_SECTION_INITIAL: return EQUATION_SECTION_INITIAL;
    case OMC_INIT_BIN_SECTION_REGULAR: return EQUATION_SECTION_REGULAR;
    default: return EQUATION_SECTION_UNKNOWN;
  }
}

static int isSystem(const omc_init_bin_equation *eq)
{
  return eq->tag == OMC_INIT_BIN_TAG_SYSTEM || eq->tag == OMC_INIT_BIN_TAG_TORN_SYSTEM;
}

/**
 * @brief Read the equations and functions of the init file.
 *
 * Does nothing if they are read already. Without them, xml->fileName is NULL
 * afterwards and every lookup gives the dummy info: the --fmiFilter of an FMU
 * can leave them out.
 *
 * @param xml     Model info struct to initialize.
 */
void modelInfoInit(MODEL_DATA_XML* xml)
{
  omc_init_bin *bin;
  long i;

  if (!xml->fileName || xml->equationInfo) {
    return;
  }

  bin = xml->initFile = (omc_init_bin*) malloc(sizeof(omc_init_bin));
  if (omc_init_bin_load_equations(bin, xml->fileName)) {
    warningStreamPrint(OMC_LOG_STDOUT, 1, "%s", bin->error);
    warningStreamPrint(OMC_LOG_STDOUT, 0, "The simulation continues without the equation information: messages do not name the variables of an equation system and profiling data is not available.");
    messageCloseWarning(OMC_LOG_STDOUT);
  }
  if (bin->error[0] || bin->numEquations == 0) {
    modelInfoDeinit(xml);
    return;
  }

  xml->functionNames = (FUNCTION_INFO*) calloc(xml->nFunctions + 1, sizeof(FUNCTION_INFO));
  for (i = 0; i < xml->nFunctions; i++) {
    xml->functionNames[i].id = i;
    xml->functionNames[i].name = bin->functions[i];
    xml->functionNames[i].info = omc_dummyFileInfo;
  }

  /* Equation 0 is the dummy. With +profiling=all, block 0 belongs to no equation. */
  xml->nProfileBlocks = measure_time_flag & 2 ? 1 : 0;
  xml->equationInfo = (EQUATION_INFO*) calloc(xml->nEquations + 1, sizeof(EQUATION_INFO));
  for (i = 0; i < xml->nEquations; i++) {
    const omc_init_bin_equation *eq = &bin->equations[i];
    EQUATION_INFO *info = &xml->equationInfo[i];
    info->id = i;
    info->section = equationSection(eq);
    info->numVar = eq->numDefines;
    info->vars = eq->defines;
    if (i > 0 && (measure_time_flag & 2 || (measure_time_flag & 1 && isSystem(eq)))) {
      info->profileBlockIndex = xml->nProfileBlocks++;
    }
  }
}

/**
 * @brief Deinitialize memory allocated by modelInfoInit
 *
 * @param xml   Pointer to model info data.
 */
void modelInfoDeinit(MODEL_DATA_XML* xml)
{
  free(xml->functionNames); xml->functionNames = NULL;
  free(xml->equationInfo); xml->equationInfo = NULL;
  if (xml->initFile) {
    omc_init_bin_free(xml->initFile);
    free(xml->initFile); xml->initFile = NULL;
  }
  omc_rc_release((void*) xml->fileName); xml->fileName = NULL;
}

FUNCTION_INFO modelInfoGetFunction(MODEL_DATA_XML* xml, size_t ix)
{
  modelInfoInit(xml);
  return xml->functionNames ? xml->functionNames[ix] : modelInfoGetDummyFunction(xml);
}

FUNCTION_INFO modelInfoGetDummyFunction(MODEL_DATA_XML* xml)
{
  FUNCTION_INFO functionInfo = omc_dummyFunctionInfo;
  return functionInfo;
}

EQUATION_INFO modelInfoGetDummyEquation(MODEL_DATA_XML* xml)
{
  static const char *var = "";
  EQUATION_INFO equationInfo = {-1, EQUATION_SECTION_UNKNOWN, 0, 0, -1, &var}; // omc_dummyEquationInfo is not working in mingw
  return equationInfo;
}

/**
 * @brief Get equation info for equation with index `ix`.
 *
 * Return dummy equation info if the init file has no equations, e.g. for
 * --fmiFilter=blackBox and protected.
 * Return dummy equation info if `ix` is out of range.
 *
 * @param xml             Model info XML.
 * @param ix              Equation index.
 * @return EQUATION_INFO  Equation info for equation `ix`.
 */
EQUATION_INFO modelInfoGetEquation(MODEL_DATA_XML* xml, size_t ix)
{
  modelInfoInit(xml);
  if (!xml->equationInfo) {
    return modelInfoGetDummyEquation(xml);
  }
  if (ix<0 || ix > xml->nEquations) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "modelInfoGetEquation failed to get info for equation %zu, out of range.\n", ix);
    return modelInfoGetDummyEquation(xml);
  }
  return xml->equationInfo[ix];
}

/**
 * @brief Get the name of the `i`-th variable of equation `ix`.
 *
 * Return an empty string if the equation info has no such name, e.g. for the
 * scalar variables of a system of resizable arrays, which lists one name per
 * array.
 *
 * @param xml       Model info XML.
 * @param ix        Equation index.
 * @param i         Variable index.
 * @return          Name of the variable.
 */
const char* modelInfoGetEquationVar(MODEL_DATA_XML* xml, size_t ix, long i)
{
  EQUATION_INFO eq = modelInfoGetEquation(xml, ix);
  return (i >= 0 && i < eq.numVar && eq.vars[i] != NULL) ? eq.vars[i] : "";
}

EQUATION_INFO modelInfoGetEquationIndexByProfileBlock(MODEL_DATA_XML* xml, size_t ix)
{
  int i;
  modelInfoInit(xml);
  if (!xml->equationInfo) {
    return modelInfoGetDummyEquation(xml);
  }
  if(ix > xml->nProfileBlocks)
  {
    raiseStreamPrint(NULL, "Requested equation with profiler index %ld, but we only have %ld such blocks", (long int)ix, xml->nProfileBlocks);
    return modelInfoGetDummyEquation(xml);
  }
  for(i=0; i<xml->nEquations; i++)
  {
    if(xml->equationInfo[i].profileBlockIndex == ix)
    {
      return xml->equationInfo[i];
    }
  }
  raiseStreamPrint(NULL, "Requested equation with profiler index %ld, but could not find it!", (long int)ix);
  return modelInfoGetDummyEquation(xml);
}
