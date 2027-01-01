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

/** \file sundials_error.c
 */

#include "sundials_error.h"
#include <kinsol/kinsol.h>
#include <sunmatrix/sunmatrix_sparse.h>
#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_CO_SIMULATION)
#include <cvode/cvode.h>
#endif
#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_HAVE_IDA)
#include <idas/idas.h>
#endif

#define UNUSED(x) (void)(x)   /* Surpress compiler warnings for unused function input */

/* Internal function prototypes */
#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_CO_SIMULATION)
static int checkReturnFlag_CV(int flag, const char *flagName, const char *functionName);
static int checkReturnFlag_CVLS(int flag, const char *flagName, const char *functionName);
#endif
static int checkReturnFlag_KIN(int flag, const char *flagName, const char *functionName);
static int checkReturnFlag_KINLS(int flag, const char *functionName);
#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_HAVE_IDA)
static int checkReturnFlag_IDA(int flag, const char *functionName);
static int checkReturnFlag_IDALS(int flag, const char *functionName);
#endif
static int checkReturnFlag_SUNLS(SUNErrCode flag, const char *functionName);
static int checkReturnFlag_SUNMatrix(SUNErrCode flag, const char *functionName);

/**
 * @brief Checks given flag and reports potential error.
 *
 * Checks sundialsFlagType type to decide what kind given flag is.
 * Possible kinds are: SUNDIALS_KIN_FLAG, SUNDIALS_KINLS_FLAG,
 * SUNDIALS_SUNLS_FLAG or SUNDIALS_UNKNOWN_FLAG.
 *
 * @param flag          Return value of Sundials routine.
 * @param type          Type of Sundials flag returned by routine specified by
 *                      functionName.
 * @param functionName  Name of Sundials function that returned the flag.
 * @return int          0, or -1 after an error was raised.
 */
int checkReturnFlag_SUNDIALS(int flag, sundialsFlagType type,
                              const char *functionName) {
  char *flagName;
  int ret;

  switch (type) {
  case SUNDIALS_UNKNOWN_FLAG:
    if (flag < 0) {
      raiseStreamPrint(NULL, "##SUNDIALS##: Some error with value %i occurred in function %s.", flag, functionName);
      return -1;
    }
    return 0;
#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_CO_SIMULATION)
  case SUNDIALS_CV_FLAG:
    flagName = CVodeGetReturnFlagName(flag);
    ret = checkReturnFlag_CV(flag, flagName, functionName);
    free(flagName);
    return ret;
  case SUNDIALS_CVLS_FLAG:
    flagName = CVodeGetLinReturnFlagName(flag);
    ret = checkReturnFlag_CVLS(flag, flagName, functionName);
    free(flagName);
    return ret;
#endif
#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_HAVE_IDA)
  case SUNDIALS_IDA_FLAG:
    return checkReturnFlag_IDA(flag, functionName);
  case SUNDIALS_IDALS_FLAG:
    return checkReturnFlag_IDALS(flag, functionName);
#endif
  case SUNDIALS_KIN_FLAG:
    flagName = KINGetReturnFlagName(flag);
    ret = checkReturnFlag_KIN(flag, flagName, functionName);
    free(flagName);
    return ret;
  case SUNDIALS_KINLS_FLAG:
    return checkReturnFlag_KINLS(flag, functionName);
  case SUNDIALS_SUNLS_FLAG:
    return checkReturnFlag_SUNLS(flag, functionName);
  case SUNDIALS_MATRIX_FLAG:
    return checkReturnFlag_SUNMatrix(flag, functionName);
  default:
    raiseStreamPrint(NULL, "In function checkReturnFlag_SUNDIALS: Invalid sundialsFlagType %u.", type);
    return -1;
  }
}

#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_CO_SIMULATION)
/**
 * @brief Checks given CVODE flag and reports potential error.
 *
 * @param flag          Return value of CVODE routine.
 * @param flagName      Name of the flag.
 * @param functionName  Name of CVODE function that returned the flag.
 */
static int checkReturnFlag_CV(int flag, const char *flagName, const char *functionName) {

  switch (flag) {
    case CV_SUCCESS:
    case CV_TSTOP_RETURN:
    case CV_ROOT_RETURN:
      break;
    case CV_WARNING:
      warningStreamPrint(OMC_LOG_STDOUT, 0, "##CVODE## %s In function %s: Got some warning.", flagName, functionName);
      break;
    case CV_TOO_MUCH_WORK:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The solver took maximum number of internal steps but could not reach tout.", flagName, functionName);
      return -1;
    case CV_TOO_MUCH_ACC:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The solver could not satisfy the accuracy demanded by the user for some internal step.", flagName, functionName);
      return -1;
    case CV_ERR_FAILURE:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: Error test failures occurred too many times during one internal time step or minimum step size was reached.", flagName, functionName);
      return -1;
    case CV_CONV_FAILURE:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: Convergence test failures occurred too many times during one internal time step or minimum step size was reached.", flagName, functionName);
      return -1;
    case CV_LINIT_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The linear solver’s initialization function failed.", flagName, functionName);
      return -1;
    case CV_LSETUP_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The linear solver’s setup function failed in an unrecoverable manner.", flagName, functionName);
      return -1;
    case CV_LSOLVE_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The linear solver’s solve function failed in an unrecoverable manner.", flagName, functionName);
      return -1;
    case CV_RHSFUNC_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The right-hand side function failed in an unrecoverable manner.", flagName, functionName);
      return -1;
    case CV_FIRST_RHSFUNC_ERR:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The right-hand side function failed at the first call.", flagName, functionName);
      return -1;
    case CV_REPTD_RHSFUNC_ERR:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The right-hand side function had repeated recoverable errors.", flagName, functionName);
      return -1;
    case CV_UNREC_RHSFUNC_ERR:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The right-hand side function had a recoverable error, but no recovery is possible.", flagName, functionName);
      return -1;
    case CV_RTFUNC_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The rootfinding function failed in an unrecoverable manner.", flagName, functionName);
      return -1;
    case CV_NLS_INIT_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The nonlinear solver’s init routine failed.", flagName, functionName);
      return -1;
    case CV_NLS_SETUP_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The nonlinear solver’s setup routine failed.", flagName, functionName);
      return -1;
    case CV_CONSTR_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The inequality constraints were violated and the solver was unable to recover.", flagName, functionName);
      return -1;
    case CV_NLS_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The nonlinear solver failed in an unrecoverable manner.", flagName, functionName);
      return -1;
    case CV_MEM_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: A memory allocation failed.", flagName, functionName);
      return -1;
    case CV_MEM_NULL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The cvode mem argument was NULL.", flagName, functionName);
      return -1;
    case CV_ILL_INPUT:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: One of the function inputs is illegal.", flagName, functionName);
      return -1;
    case CV_NO_MALLOC:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The cvode memory block was not allocated by a call to CVodeMalloc.", flagName, functionName);
      return -1;
    case CV_BAD_K:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The derivative order k is larger than the order used.", flagName, functionName);
      return -1;
    case CV_BAD_T:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The time t is outside the last step taken.", flagName, functionName);
      return -1;
    case CV_BAD_DKY:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The output derivative vector is NULL.", flagName, functionName);
      return -1;
    case CV_TOO_CLOSE:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The output and initial times are too close to each other.", flagName, functionName);
      return -1;
    case CV_VECTOROP_ERR:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: A vector operation failed.", flagName, functionName);
      return -1;
    case CV_PROJ_MEM_NULL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s:  The projection memory was NULL.", flagName, functionName);
      return -1;
    case CV_PROJFUNC_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The projection function failed in an unrecoverable manner.", flagName, functionName);
      return -1;
    case CV_REPTD_PROJFUNC_ERR:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The projection function had repeated recoverable errors.", flagName, functionName);
      return -1;
    case CV_UNRECOGNIZED_ERR:
    default:
      raiseStreamPrint(NULL,"##CVODE## In function %s: Error with flag %i.", functionName, flag);
      return -1;
  }
  return 0;
}

/**
 * @brief Checks given CVODE linear solver flag and reports potential error.
 *
 * @param flag          Return value of Cvode linear solver routine.
 * @param flagName      Name of the flag.
 * @param functionName  Name of CVODE function that returned the flag.
 */
static int checkReturnFlag_CVLS(int flag, const char *flagName, const char *functionName) {

  switch (flag) {
    case CVLS_SUCCESS:
      break;
    case CVLS_MEM_NULL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The cvode mem argument was NULL.", flagName, functionName);
      return -1;
    case CVLS_LMEM_NULL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The cvls linear solver has not been initialized.", flagName, functionName);
      return -1;
    case CVLS_ILL_INPUT:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The cvls solver is not compatible with the current nvector module.", flagName, functionName);
      return -1;
    case CVLS_MEM_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: A memory allocation request failed.", flagName, functionName);
      return -1;
    case CVLS_PMEM_NULL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The preconditioner module has not been initialized.", flagName, functionName);
      return -1;
    case CVLS_JACFUNC_UNRECVR:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The Jacobian function failed in an unrecoverable manner.", flagName, functionName);
      return -1;
    case CVLS_JACFUNC_RECVR:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: The Jacobian function had a recoverable error.", flagName, functionName);
      return -1;
    case CVLS_SUNMAT_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: An error occurred with the current sunmatrix module", flagName, functionName);
      return -1;
    case CVLS_SUNLS_FAIL:
      raiseStreamPrint(NULL, "##CVODE## %s In function %s: An error occurred with the current sunlinsol module", flagName, functionName);
      return -1;
    default:
      raiseStreamPrint(NULL,"##CVODE## In function %s: Error with flag %i.", functionName, flag);
      return -1;
  }
  return 0;
}

#endif

/**
 * @brief Mute SUNDIALS' own output for a context.
 *
 * Use the OMC log streams instead.
 *
 * @param sunctx  SUNDIALS context whose logger should be muted.
 */
void sundialsSilenceLogger(SUNContext sunctx) {
  SUNLogger logger = NULL;

  if (SUNContext_GetLogger(sunctx, &logger) != SUN_SUCCESS || logger == NULL) {
    return;
  }
  /* An empty filename disables the stream */
  SUNLogger_SetErrorFilename(logger, "");
  SUNLogger_SetWarningFilename(logger, "");
  SUNLogger_SetInfoFilename(logger, "");
  SUNLogger_SetDebugFilename(logger, "");
}

/**
 * @brief Error handler function for the integrators, CVODE and IDA.
 *
 * Registered on the SUNContext with SUNContext_PushErrHandler.
 *
 * @param line           Line in the SUNDIALS source where the error was raised.
 * @param func           Name of the SUNDIALS function in which the error occurred.
 * @param file           SUNDIALS source file where the error was raised.
 * @param msg            Error message.
 * @param err_code       SUNDIALS error code.
 * @param err_user_data  Pointer to user data given with SUNContext_PushErrHandler.
 * @param sunctx         SUNDIALS context, unused.
 */
void sundialsErrorHandlerFunction(int line, const char *func, const char *file,
                                  const char *msg, SUNErrCode err_code,
                                  void *err_user_data, SUNContext sunctx)
{
  UNUSED(sunctx);   /* Disables compiler warning */

  if (err_user_data != NULL && OMC_ACTIVE_STREAM(OMC_LOG_SOLVER)) {
    infoStreamPrint(OMC_LOG_SOLVER, 1, "#### SUNDIALS error message #####");
    infoStreamPrint(OMC_LOG_SOLVER, 0, " -> error code %d\n -> function %s\n -> at %s:%d", err_code, func, file, line);
    /* Package level codes (CV_ and IDA_ ones) are not SUNErrCodes, so
     * SUNGetErrMsg() only makes sense when SUNDIALS did not supply a message. */
    infoStreamPrint(OMC_LOG_SOLVER, 0, " Message: %s", msg ? msg : SUNGetErrMsg(err_code));
    messageClose(OMC_LOG_SOLVER);
  }
}

/**
 * @brief Checks given KINSOL flag and reports potential error.
 *
 * @param flag          Return value of Kinsol routine.
 * @param flagName      Name of the flag.
 * @param functionName  Name of Kinsol function that returned the flag.
 */
static int checkReturnFlag_KIN(int flag, const char *flagName, const char *functionName) {

  switch (flag) {
  case KIN_SUCCESS:
  case KIN_INITIAL_GUESS_OK:
  case KIN_STEP_LT_STPTOL:
    break;
  case KIN_WARNING:
    warningStreamPrint(OMC_LOG_STDOUT, 0,
                       "##KINSOL## %s In function %s: Got some warning.", flagName, functionName);
    break;
  case KIN_MEM_NULL:
    raiseStreamPrint(NULL, "##KINSOL## %s In function %s: Out of memory.", flagName, functionName);
    return -1;
  case KIN_ILL_INPUT:
    raiseStreamPrint(NULL, "##KINSOL## %s In function %s: An input argument has an illegal value.", flagName, functionName);
    return -1;
  case KIN_NO_MALLOC:
    raiseStreamPrint(NULL, "##KINSOL## %s In function %s: Kinsol memory was not allocated by a call to KINCreate.", flagName, functionName);
    return -1;
  case KIN_MEM_FAIL:
    raiseStreamPrint(NULL, "##KINSOL## %s In function %s: A memory allocation request has failed.", flagName, functionName);
    return -1;
  case KIN_LINESEARCH_NONCONV:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: The line search algorithm was "
                     "unable to find an iterate sufficiently distinct from the "
                     "current iterate, or could not find an iterate satisfying "
                     "the sufficient decrease condition.", flagName,
                     functionName);
    return -1;
  case KIN_MAXITER_REACHED:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: The maximum number of "
                     "nonlinear iterations has been reached.", flagName,
                     functionName);
    return -1;
  case KIN_MXNEWT_5X_EXCEEDED:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_MXNEWT_5X_EXCEEDED.", flagName,
                     functionName);
    return -1;
  case KIN_LINESEARCH_BCFAIL:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_LINESEARCH_BCFAIL.", flagName,
                     functionName);
    return -1;
  case KIN_LINSOLV_NO_RECOVERY:
    raiseStreamPrint(
        NULL,
        "##KINSOL## %s In function %s: Error KIN_LINSOLV_NO_RECOVERY.", flagName,
        functionName);
    return -1;
  case KIN_LINIT_FAIL:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_LINIT_FAIL.", flagName,
                     functionName);
    return -1;
  case KIN_LSETUP_FAIL:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_LSETUP_FAIL.", flagName,
                     functionName);
    return -1;
  case KIN_LSOLVE_FAIL:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_LSOLVE_FAIL.", flagName,
                     functionName);
    return -1;
  case KIN_SYSFUNC_FAIL:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_SYSFUNC_FAIL.", flagName,
                     functionName);
    return -1;
  case KIN_FIRST_SYSFUNC_ERR:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_FIRST_SYSFUNC_ERR.", flagName,
                     functionName);
    return -1;
  case KIN_REPTD_SYSFUNC_ERR:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_REPTD_SYSFUNC_ERR.", flagName,
                     functionName);
    return -1;
  case KIN_VECTOROP_ERR:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error KIN_VECTOROP_ERR.", flagName,
                     functionName);
    return -1;
  default:
    raiseStreamPrint(NULL,
                     "##KINSOL## %s In function %s: Error with flag %i.", flagName,
                     functionName, flag);
    return -1;
  }
  return 0;
}

/**
 * @brief Checks given KINLS flag and reports potential error.
 *
 * @param flag          Return value of Kinsol routine.
 * @param functionName  Name of Kinsol function that returned the flag.
 */
static int checkReturnFlag_KINLS(int flag, const char *functionName) {
  switch (flag) {
  case KINLS_SUCCESS:
    break;
  case KINLS_MEM_NULL:
    raiseStreamPrint(NULL,
                     "##KINLS## In function %s: The kin_mem pointer is NULL.",
                     functionName);
    return -1;
  case KINLS_ILL_INPUT:
    raiseStreamPrint(NULL,
                     "##KINLS## In function %s: An input argument has an "
                     "illegal value or is incompatible.",
                     functionName);
    return -1;
  case KINLS_MEM_FAIL:
    raiseStreamPrint(
        NULL,
        "##KINLS## In function %s: A memory allocation request failed.",
        functionName);
    return -1;
  case KINLS_PMEM_NULL:
    raiseStreamPrint(NULL,
                     "##KINLS## In function %s: TODO: ADD ERROR MESSAGE.",
                     functionName);
    return -1;
  case KINLS_JACFUNC_ERR:
    raiseStreamPrint(NULL,
                     "##KINLS## In function %s: TODO: ADD ERROR MESSAGE.",
                     functionName);
    return -1;
  case KINLS_SUNMAT_FAIL:
    raiseStreamPrint(NULL,
                     "##KINLS## In function %s: TODO: ADD ERROR MESSAGE.",
                     functionName);
    return -1;
  case KINLS_SUNLS_FAIL:
    raiseStreamPrint(
        NULL,
        "##KINLS## In function %s: A call to the LS object failed.",
        functionName);
    return -1;
  default:
    raiseStreamPrint(NULL,
                     "##KINLS## In function %s: Error with flag %i.",
                     functionName, flag);
    return -1;
  }
  return 0;
}

#if !defined(OMC_FMI_RUNTIME) || defined(OMC_FMI_HAVE_IDA)
/**
 * @brief Checks given IDA/IDAS flag and reports potential error.
 *
 * Throws on errors.
 *
 * TODO: Make it optionla to throw error and only report error instead.
 *
 * @param flag          Return value of IDA routine.
 * @param functionName  Name of IDA function that returned the flag.
 */
static int checkReturnFlag_IDA(int flag, const char *functionName) {
  switch (flag) {
  case IDA_SUCCESS:       /* Successful function return. */
  case IDA_TSTOP_RETURN:  /* IDASolve succeeded by reaching the specified stopping point. */
  case IDA_ROOT_RETURN:   /* IDASolve succeeded and found one or more roots. */
    break;
  case IDA_WARNING:
    warningStreamPrint(OMC_LOG_STDOUT, 0,
                       "##IDA## In function %s: Got some warning.",
                       functionName);
    break;
  case IDA_TOO_MUCH_WORK:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The solver took mxstep internal "
                     "steps but could not reach tout.",
                     functionName);
    return -1;
  case IDA_TOO_MUCH_ACC:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The solver could not satisfy the "
                     "accuracy demanded by the user for some internal step.",
                     functionName);
    return -1;
  case IDA_ERR_FAIL:
    raiseStreamPrint(
        NULL,
        "##IDA## In function %s: Error test failures occurred too many times "
        "during one internal time step or minimum step size was reached.",
        functionName);
    return -1;
  case IDA_CONV_FAIL:
    raiseStreamPrint(
        NULL,
        "##IDA## In function %s: Convergence test failures occurred too many "
        "times during one internal time step or minimum step size was reached.",
        functionName);
    return -1;
  case IDA_LINIT_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The linear solver's "
                     "initialization function failed.",
                     functionName);
    return -1;
  case IDA_LSETUP_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The linear solver's setup "
                     "function failed in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDA_LSOLVE_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The linear solver's solve "
                     "function failed in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDA_RES_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided residual "
                     "function failed in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDA_REP_RES_ERR:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided residual "
                     "function repeatedly returned a recoverable error flag, "
                     "but the solver was unable to recover.",
                     functionName);
    return -1;
  case IDA_RTFUNC_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The rootfinding function failed "
                     "in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDA_CONSTR_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The inequality constraints were "
                     "violated and the solver was unable to recover.",
                     functionName);
    return -1;
  case IDA_FIRST_RES_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided residual "
                     "function failed recoverably on the first call.",
                     functionName);
    return -1;
  case IDA_LINESEARCH_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The line search failed.",
                     functionName);
    return -1;
  case IDA_NO_RECOVERY:
    raiseStreamPrint(
        NULL,
        "##IDA## In function %s: The residual function, linear solver setup "
        "function, or linear solver solve function had a recoverable failure, "
        "but IDACalcIC could not recover.",
        functionName);
    return -1;
  case IDA_NLS_INIT_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The nonlinear solver's init routine failed.",
                     functionName);
    return -1;
  case IDA_NLS_SETUP_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The nonlinear solver's setup routine failed.",
                     functionName);
    return -1;
  case IDA_NLS_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: IDA_NLS_FAIL.",
                     functionName);
    return -1;
  case IDA_MEM_NULL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The ida_mem argument was NULL.",
                     functionName);
    return -1;
  case IDA_MEM_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: A memory allocation failed.",
                     functionName);
    return -1;
  case IDA_ILL_INPUT:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: One of the function inputs is illegal.",
                     functionName);
    return -1;
  case IDA_NO_MALLOC:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The ida memory was not allocated by a call to IDAInit.",
                     functionName);
    return -1;
  case IDA_BAD_EWT:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: Zero value of some error weight component.",
                     functionName);
    return -1;
  case IDA_BAD_K:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The k-th derivative is not available.",
                     functionName);
    return -1;
  case IDA_BAD_T:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The time t is outside the last step taken.",
                     functionName);
    return -1;
  case IDA_BAD_DKY:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The vector argument where derivative should be stored is NULL.",
                     functionName);
    return -1;
  case IDA_NO_QUAD:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: Quadratures were not initialized.",
                     functionName);
    return -1;
  case IDA_QRHS_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided right-hand side function for quadratures "
                     "failed in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDA_FIRST_QRHS_ERR:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided right-hand side function for quadratures "
                     "failed in an unrecoverable manner on the first call.",
                     functionName);
    return -1;
  case IDA_REP_QRHS_ERR:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided right-hand side repeatedly returned "
                     "a recoverable error flag, but the solver was unable to recover.",
                     functionName);
    return -1;
  case IDA_NO_SENS:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: Sensitivities were not initialized.",
                     functionName);
    return -1;
  case IDA_SRES_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided sensitivity residual function failed "
                     "in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDA_REP_SRES_ERR:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided sensitivity residual function repeatedly "
                     "returned a recoverable error flag, but the solver was unable to recover.",
                     functionName);
    return -1;
  case IDA_BAD_IS:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The sensitivity identifier is not valid.",
                     functionName);
    return -1;
  case IDA_NO_QUADSENS:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: Sensitivity-dependent quadratures were not initialized.",
                     functionName);
    return -1;
  case IDA_QSRHS_FAIL:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided sensitivity-dependent quadrature "
                     "righthand side function failed in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDA_FIRST_QSRHS_ERR:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided sensitivity-dependent quadrature "
                     "righthand side function failed in an unrecoverable manner on the first call.",
                     functionName);
    return -1;
  case IDA_REP_QSRHS_ERR:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: The user-provided sensitivity-dependent quadrature "
                     "righthand side repeatedly returned a recoverable error flag, but the solver "
                     "was unable to recover.",
                     functionName);
    return -1;
  default:
    raiseStreamPrint(NULL,
                     "##IDA## In function %s: Error with flag %i.",
                     functionName, flag);
    return -1;
  }
  return 0;
}

/**
 * @brief Checks given IDALS flag and reports potential error.
 *
 * @param flag          Return value of Kinsol routine.
 * @param functionName  Name of IDALS function that returned the flag.
 */
static int checkReturnFlag_IDALS(int flag, const char *functionName) {
  switch (flag) {
  case IDALS_SUCCESS:
    break;
  case IDALS_MEM_NULL:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: The ida_mem argument was NULL.",
                     functionName);
    return -1;
  case IDALS_LMEM_NULL:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: The IDALS linear solver has "
                     "not been initialized.",
                     functionName);
    return -1;
  case IDALS_ILL_INPUT:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: The IDALS solver is not "
                     "compatible with the current NVECTOR module.",
                     functionName);
    return -1;
  case IDALS_MEM_FAIL:
    raiseStreamPrint(
        NULL, "##IDALS## In function %s: A memory allocation request failed.",
        functionName);
    return -1;
  case IDALS_PMEM_NULL:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: The preconditioner module has "
                     "not been initialized.",
                     functionName);
    return -1;
  case IDALS_JACFUNC_UNRECVR:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: The Jacobian function failed "
                     "in an unrecoverable manner.",
                     functionName);
    return -1;
  case IDALS_JACFUNC_RECVR:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: The Jacobian function had a "
                     "recoverable error.",
                     functionName);
    return -1;
  case IDALS_SUNMAT_FAIL:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: An error occurred with the "
                     "current SUNMATRIX module.",
                     functionName);
    return -1;
  case IDALS_SUNLS_FAIL:
    raiseStreamPrint(NULL,
                     "##IDALS## In function %s: An error occurred with the "
                     "current SUNLINSOL module.",
                     functionName);
    return -1;
  default:
    raiseStreamPrint(NULL, "##IDALS## In function %s: Error with flag %i.",
                     functionName, flag);
    return -1;
  }
  return 0;
}
#endif

/**
 * @brief Checks given SUNLS flag and reports potential error.
 *
 * @param flag          Return value of SUNLS routine.
 * @param functionName  Name of SUNLS function that returned the flag.
 */
static int checkReturnFlag_SUNLS(SUNErrCode flag, const char *functionName) {
  if (flag == SUN_SUCCESS) {
    return 0;
  }
  raiseStreamPrint(NULL, "##SUNLS## In function %s: %s (SUNErrCode %i).",
                   functionName, SUNGetErrMsg(flag), flag);
  return -1;
}

/**
 * @brief Checks given SUNMatrix flag and reports potential error.
 *
 * SUNMatrix operations return a generic SUNErrCode, so let SUNDIALS spell the error out for us.
 *
 * @param flag          Return value of SUNMatrix routine.
 * @param functionName  Name of SUNMatrix function that returned the flag.
 */
static int checkReturnFlag_SUNMatrix(SUNErrCode flag, const char *functionName) {
  if (flag == SUN_SUCCESS) {
    return 0;
  }
  raiseStreamPrint(NULL, "##SUNMatrix## In function %s: %s (SUNErrCode %i).",
                   functionName, SUNGetErrMsg(flag), flag);
  return -1;
}

/**
 * @brief Debug print function for CSC SunMatrix
 *
 * @param A           CSC SUNMatrix
 * @param name        Name of matrix A
 * @param logLevel    Stream to print output to
 */
void sundialsPrintSparseMatrix(SUNMatrix A, const char* name, const int logLevel) {

  int i;
  long int columns, rows, nnz, np;
  int lengthData, lengthIndexptrs;

  double* data;
  sunindextype* indexvals;
  sunindextype* indexptrs;

  assertStreamReturn(NULL, NULL != SM_DATA_S(A), , "matrix data is NULL pointer");

  if (SM_SPARSETYPE_S(A) != SUN_CSC_MAT) {
    errorStreamPrint(OMC_LOG_STDOUT, 0,
                     "In function sundialsPrintSparseMatrix: Wrong sparse format "
                     "of SUNMatrix A%s.", name);
  }

  if (OMC_ACTIVE_STREAM(logLevel)) {
    nnz = SUNSparseMatrix_NNZ(A);
    np = SM_NP_S(A);
    columns = SUNSparseMatrix_Columns(A);
    rows = SUNSparseMatrix_Rows(A);

    data = SM_DATA_S(A);
    indexvals = SM_INDEXVALS_S(A);
    indexptrs = SM_INDEXPTRS_S(A);

    infoStreamPrint(logLevel, 1, "##SUNDIALS## Sparse Matrix %s", name);
    infoStreamPrint(logLevel, 0, "Columns: N=%li, Rows: M=%li, CSC matrix, NNZ: %li, NP: %li", columns, rows, nnz, np);

    /* Print data array */
    lengthData = indexptrs[SUNSparseMatrix_NP(A)];

    const int tmpBuffSize = 20;
    const int bufferSize = fmax(1,lengthData)*fmax(1,columns);
    char *buffer = (char*)malloc(sizeof(char)*bufferSize*tmpBuffSize);
    char *tmpBuffer = (char*)malloc(sizeof(char)*tmpBuffSize);
    buffer[0] = 0;
    for (i=0; i<lengthData-1; i++) {
      snprintf(tmpBuffer, tmpBuffSize, "%10g, ", data[i]);
      strncat(buffer, tmpBuffer, tmpBuffSize);
    }
    snprintf(tmpBuffer, tmpBuffSize, "%10g", data[lengthData-1]);
    strncat(buffer, tmpBuffer, tmpBuffSize);
    infoStreamPrint(logLevel, 0, "data = {%s}", buffer);

    /* Print indexvals array */
    buffer[0] = 0;
    for (i=0; i<lengthData-1; i++) {
      snprintf(tmpBuffer, tmpBuffSize, "%lld, ", (long long) indexvals[i]);
      strncat(buffer, tmpBuffer, tmpBuffSize);
    }
    snprintf(tmpBuffer, tmpBuffSize, "%lld", (long long) indexvals[lengthData-1]);
    strncat(buffer, tmpBuffer, tmpBuffSize);
    infoStreamPrint(logLevel, 0, "indexvals = {%s}", buffer);

    /* Print indexptrs array */
    buffer[0] = 0;
    for (i=0; i<SUNSparseMatrix_NP(A); i++) {
      snprintf(tmpBuffer, tmpBuffSize, "%lld, ", (long long) indexptrs[i]);
      strncat(buffer, tmpBuffer, tmpBuffSize);
    }
    snprintf(tmpBuffer, tmpBuffSize, "%lld", (long long) indexptrs[SUNSparseMatrix_NP(A)]);
    strncat(buffer, tmpBuffer, tmpBuffSize);
    infoStreamPrint(logLevel, 0, "indexptrs = {%s}", buffer);

    messageClose(logLevel);
    free(buffer);
    free(tmpBuffer);
  }
}
