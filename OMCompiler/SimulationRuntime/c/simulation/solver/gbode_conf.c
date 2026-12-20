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

/*! \file gbode_conf.c
 */

#include <string.h>

#include "../../util/omc_error.h"
#include "../../simulation/options.h"

#include "gbode_conf.h"

/**
 * @brief Dump available flag options to stdout.
 *
 * @param flagName    Name of flag
 * @param flagValue   Given value of flag.
 * @param argsArr     Pointer to flag argument names.
 * @param maxArgs     Size of maxArgs.
 */
static void dumpOptions(const char* flagName, const char* flagValue, const char** argsArr, unsigned int maxArgs)
{
  errorStreamPrint(OMC_LOG_STDOUT, 0, "Unknown flag value \"%s\" for flag %s.", flagValue, flagName);
  infoStreamPrint(OMC_LOG_STDOUT, 1, "Valid arguments are:");
  for (int i=0; i<maxArgs; i++) {
    infoStreamPrint(OMC_LOG_STDOUT, 0, "%s", argsArr[i]);
  }
  messageClose(OMC_LOG_STDOUT);
}

/**
 * @brief Get Runge-Kutta method from simulation flag FLAG_SR or FLAG_MR.
 *
 * Defaults to method RK_ESDIRK4 for single-rate.
 *
 * Defaults to method RK_ESDIRK4 for multi-rate method, if single-rate method is implicit.
 * Otherwise us same method as single-rate method.
 *
 * Returns GB_UNKNOWN if flag is not known.
 *
 * @param flag                          FLAG_SR for single-rate method.
 *                                      FLAG_MR for multi-rate method.
 * @return enum GB_METHOD    Runge-Kutta method.
 */
enum GB_METHOD getGB_method(enum _FLAG flag)
{
  enum GB_METHOD method;
  const char* flag_value;
  assertStreamReturn(NULL, flag==FLAG_SR || flag==FLAG_MR, GB_UNKNOWN, "Illegal input to getGB_method. Expected FLAG_SR or FLAG_MR ");

  // Get method from flag
  if (omc_flag[flag]) {
    flag_value = omc_flagValue[flag];
    for (method=GB_UNKNOWN; method<RK_MAX; method++) {
      if (strcmp(flag_value, GB_METHOD_NAME[method]) == 0) {
        infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode method: %s", GB_METHOD_NAME[method]);
        return method;
      }
    }
    dumpOptions(FLAG_NAME[flag], flag_value, GB_METHOD_NAME, RK_MAX);
    return GB_UNKNOWN;
  }

  // Default value for multi-rate method
  if (flag == FLAG_MR) {
    enum GB_METHOD singleRateMethod = getGB_method(FLAG_SR);

    if (getGB_NLS_method(FLAG_MR_NLS) == GB_NLS_INTERNAL)
    {
      // if internal + multirate integrator not set -> use single rate integrator
      return singleRateMethod;
    }

    switch (singleRateMethod)
    {
      case RK_GAUSS2:
      case RK_GAUSS3:
      case RK_GAUSS4:
      case RK_GAUSS5:
      case RK_GAUSS6:
      case RK_SIRK3_2_3L2SA:
      case RK_SIRK3_2_4L3SA:
      case RK_SIRK3_2_5L3SA:
      case RK_SIRK4_3_LAGUERRE:
      case RK_SIRK4_3_5L3SA:
      case RK_SIRK5_4_5L3SA:
      case RK_SIRK4_3_6L4SA:
      case RK_SIRK5_4_6L4SA:
      case RK_SIRK5_4_7L4SA:
      case RK_SIRK6_5_7L4SA:
      case RK_SIRK6_5_8L4SA:
      case RK_SIRK5_4_7L5SA:
      case RK_FIRK7_6TS_5L4SA:
      case RK_RADAU_IA_2:
      case RK_RADAU_IA_3:
      case RK_RADAU_IA_4:
      case RK_RADAU_IIA_2:
      case RK_RADAU_IIA_3:
      case RK_RADAU_IIA_4:
      case RK_RADAU_IIA_5:
      case RK_RADAU_IIA_6:
      case RK_RADAU_IIA_7:
      case RK_LOBA_IIIA_3:
      case RK_LOBA_IIIA_4:
      case RK_LOBA_IIIB_3:
      case RK_LOBA_IIIB_4:
      case RK_LOBA_IIIC_3:
      case RK_LOBA_IIIC_4:
        // if not internal + multirate integrator not set -> use default singlerate integrator
        // as fully implicit is not implemented for standard multirate
        return RK_ESDIRK4;
      default:
        // use implemented singlerate integrator
        return singleRateMethod;
    }
  }

  // Default value for single-rate method
  infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode method: esdirk4 [default]");
  return RK_ESDIRK4;
}

/**
 * @brief Get non-linear solver method for Runge-Kutta from flag FLAG_SR_NLS.
 *
 * Defaults to GB_NLS_INTERNAL for single-rate.
 * Defaults to nls method of single-rate for multi-rate.
 * Returns GB_UNKNOWN if flag is not known.
 *
 * @param flag        FLAG_SR_NLS for single-rate method.
 *                    FLAG_MR_NLS for multi-rate method.
 * @return enum GB_NLS_METHOD   NLS method.
 */
enum GB_NLS_METHOD getGB_NLS_method(enum _FLAG flag)
{
  enum GB_NLS_METHOD method;
  const char* flag_value;
  assertStreamReturn(NULL, flag==FLAG_SR_NLS || flag==FLAG_MR_NLS, GB_NLS_UNKNOWN, "Illegal input to getGB_NLS_method. Expected FLAG_SR_NLS or FLAG_MR_NLS ");

  // Get method from flag
  if (omc_flag[flag]) {
    flag_value = omc_flagValue[flag];
    for (method = GB_NLS_UNKNOWN; method < GB_NLS_MAX; method++) {
      if (strcmp(flag_value, GB_NLS_METHOD_NAME[method]) == 0) {
        infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode NLS method: %s", GB_NLS_METHOD_NAME[method]);
        return method;
      }
    }
    dumpOptions(FLAG_NAME[flag], flag_value, GB_NLS_METHOD_NAME, GB_NLS_MAX);
    return GB_NLS_UNKNOWN;
  }

  // Default value
  if (flag == FLAG_MR_NLS) {
    return getGB_NLS_method(FLAG_SR_NLS);
  } else {
    infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode NLS method: internal [default]");
    return GB_NLS_INTERNAL;
  }
}

/**
 * @brief Get step size controller from simulation flag.
 *
 * Reads value from from FLAG_SR_CTRL or FLAG_MR_CTRL.
 * Defaults to IController (GB_CTRL_I) if flag is not set.
 *
 * @param flag                    FLAG_SR_CTRL for single-rate method.
 *                                FLAG_MR_CTRL for multi-rate method.
 * @return enum GB_CTRL_METHOD    Step size control method.
 */
enum GB_CTRL_METHOD getControllerMethod(enum _FLAG flag)
{
  enum GB_CTRL_METHOD method;
  const char *flag_value;
  assertStreamReturn(NULL, flag==FLAG_SR_CTRL || flag==FLAG_MR_CTRL, GB_CTRL_UNKNOWN, "Illegal input to getControllerMethod. Expected FLAG_SR_CTRL or FLAG_MR_CTRL ");

  if (omc_flag[flag]) {
    flag_value = omc_flagValue[flag];
    for (method = GB_CTRL_UNKNOWN; method < GB_CTRL_MAX; method++) {
      if (strcmp(flag_value, GB_CTRL_METHOD_NAME[method]) == 0) {
        infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode step size control: %s", GB_CTRL_METHOD_NAME[method]);
        return method;
      }
    }
    dumpOptions(FLAG_NAME[flag], flag_value, GB_CTRL_METHOD_NAME, GB_CTRL_MAX);
    return GB_CTRL_UNKNOWN;
  } else {
    // Default value
    if (flag == FLAG_MR_CTRL) {
      return getControllerMethod(FLAG_SR_CTRL);
    } else {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode step size control: pid_h312 [default]");
      return GB_CTRL_PID_H312; // Default for single-rate method
    }
  }
}

/**
 * @brief Get interpolation method from simulation flag.
 *
 * Reads value from from FLAG_SR_INT or FLAG_MR_INT.
 * Defaults to interpolatiom (GB_INTERPOL_HERMITE) if flag is not set.
 *
 * @param flag                        FLAG_SR_INT for single-rate method.
 *                                    FLAG_MR_INT for multi-rate method.
 * @return enum GB_INTERPOL_METHOD    Interpolation method for emitting
 *                                    results and slow states interpolation.
 */
enum GB_INTERPOL_METHOD getInterpolationMethod(enum _FLAG flag)
{
  enum GB_INTERPOL_METHOD method;
  const char *flag_value;
  assertStreamReturn(NULL, flag==FLAG_SR_INT || flag==FLAG_MR_INT, GB_INTERPOL_UNKNOWN, "Illegal input to getInterpolationMethod. Expected FLAG_SR_INT or FLAG_MR_INT ");

  if (omc_flag[flag]) {
    flag_value = omc_flagValue[flag];
    for (method = GB_INTERPOL_UNKNOWN; method < GB_INTERPOL_MAX; method++) {
      if (strcmp(flag_value, GB_INTERPOL_METHOD_NAME[method]) == 0) {
        if (flag == FLAG_MR_INT && (method == GB_INTERPOL_HERMITE_ERRCTRL || method == GB_DENSE_OUTPUT_ERRCTRL)) {
          warningStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode interpolation method %s not supported for fast state integration", GB_INTERPOL_METHOD_NAME[method]);
          method = GB_DENSE_OUTPUT;
        }
        infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode interpolation method: %s", GB_INTERPOL_METHOD_NAME[method]);
        return method;
      }
    }
    dumpOptions(FLAG_NAME[flag], flag_value, GB_INTERPOL_METHOD_NAME, GB_INTERPOL_MAX);
    return GB_INTERPOL_UNKNOWN;
  } else {
    // Default value
    if (flag == FLAG_MR_INT) {
      method = getInterpolationMethod(FLAG_SR_INT);
      if (method == GB_INTERPOL_HERMITE_ERRCTRL || method == GB_DENSE_OUTPUT_ERRCTRL) {
        warningStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode interpolation method %s not supported for fast state integration", GB_INTERPOL_METHOD_NAME[method]);
        infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode interpolation method: dense_output [default]");
        method = GB_DENSE_OUTPUT;
      }
      return method;
    } else {
      infoStreamPrint(OMC_LOG_SOLVER, 0, "Chosen gbode interpolation method: dense_output_errctrl [default]");
      return GB_DENSE_OUTPUT_ERRCTRL;
    }
  }
}

/**
 * @brief Use filter technic for step size control
 *
 * Read flag FLAG_SR_CTRL_FILTER to get filter value.
 * Defaults to 1.
 * gbctrl_filter = 0 -> constant step size,
 * gbctrl_filter = 1 -> full adaptation without smoothing.
 *
 * @return double   Percentage of fast states selection.
 */
double getGBCtrlFilterValue(void)
{
  double filter = 1.0;

  if (omc_flag[FLAG_SR_CTRL_FILTER]) {
    filter = atof(omc_flagValue[FLAG_SR_CTRL_FILTER]);
    if (filter < 0 || filter > 1) {
      raiseStreamPrint(NULL, "Flag -gbctrl_filter has to be between 0.0 and 1.0, but %s was given.", omc_flagValue[FLAG_SR_CTRL_FILTER]);
      return NAN;
    }
  }

  return filter;
}


/**
 * @brief Get percentage of states for the fast states selection.
 *
 * Read flag FLAG_MR_PAR to get percentage.
 * Defaults to 0.
 *
 * @return double   Percentage of fast states selection.
 */
double getGBRatio(void)
{
  double percentage = 0.0;

  if (omc_flag[FLAG_MR_PAR]) {
    percentage = atof(omc_flagValue[FLAG_MR_PAR]);
    if (percentage < 0 || percentage > 1) {
      raiseStreamPrint(NULL, "Flag -gbratio has to be between 0.0 and 1.0, but %s was given.", omc_flagValue[FLAG_MR_PAR]);
      return NAN;
    }
  }

  return percentage;
}

/**
 * @brief Get error method from user flag.
 *
 * Reads flag FLAG_SR_ERR, FLAG_MR_ERR.
 * Defaults to GB_ERROR_DEFAULT.
 *
 * @param flag                      Flag specifying error estimation.
 *                                  Allowed values: FLAG_SR_ERR, FLAG_MR_ERR
 * @return enum GB_ERROR_METHOD  Error method.
 */
enum GB_ERROR_METHOD getGBErr(enum _FLAG flag)
{
  enum GB_ERROR_METHOD method;
  const char *flag_value;
  assertStreamReturn(NULL, flag == FLAG_SR_ERR || flag == FLAG_MR_ERR, GB_ERROR_UNKNOWN, "Illegal input to getGBErr. Expected FLAG_SR_ERR or FLAG_MR_ERR ");

  if (omc_flag[flag]) {
    flag_value = omc_flagValue[flag];
    for (method = GB_ERROR_DEFAULT; method < GB_ERROR_MAX; method++) {
      if (strcmp(flag_value, GB_ERROR_METHOD_NAME[method]) == 0) {
        return method;
      }
    }
    dumpOptions(FLAG_NAME[flag], flag_value, GB_ERROR_METHOD_NAME + GB_ERROR_DEFAULT, GB_ERROR_MAX - GB_ERROR_DEFAULT);
    return GB_ERROR_UNKNOWN;
  }

  return GB_ERROR_DEFAULT;
}
