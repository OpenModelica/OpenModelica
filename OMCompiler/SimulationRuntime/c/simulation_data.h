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

/*! \file simulation_data.h
 * Description: This is the C header file to provide all information
 * for simulation
 */

#ifndef SIMULATION_DATA_H
#define SIMULATION_DATA_H

#include "openmodelica.h"
#include "util/doubleEndedList.h"
#include "util/list.h"
#include "util/omc_error.h"
#include "util/omc_init.h"
#include "util/rational.h"
#include "util/ringbuffer.h"
#include "util/rtclock.h"
#include "util/simulation_options.h"
#include "util/context.h"
#include "simulation/eval_dep.h"

#define omc_dummyVarInfo {-1,-1,"","",omc_dummyFileInfo_val}
#define omc_dummyEquationInfo {-1,0,0,-1,NULL}
#define omc_dummyFunctionInfo {-1,"",omc_dummyFileInfo_val}

#define OMC_LINEARIZE_DUMP_LANGUAGE_MODELICA 0
#define OMC_LINEARIZE_DUMP_LANGUAGE_MATLAB 1
#define OMC_LINEARIZE_DUMP_LANGUAGE_JULIA 2
#define OMC_LINEARIZE_DUMP_LANGUAGE_PYTHON 3

#define set_struct(TYPE, x, info) { const TYPE tmp = info; x = tmp; }

/* Forward declarations */
typedef struct DATA DATA;
typedef struct VALUES_LIST VALUES_LIST;
typedef struct JACOBIAN JACOBIAN;

typedef int (*jacobianColumn_func_ptr)(DATA* data, threadData_t* threadData, JACOBIAN* thisJacobian, JACOBIAN* parentJacobian);
typedef int (*initialAnalyticalJacobian_func_ptr)(DATA* data, threadData_t* threadData, JACOBIAN* jacobian);

/* Model info structures */
typedef struct VAR_INFO
{
  int id;               /* -1 if no value reference set */
  int inputIndex;       /* -1 means not an input */
  OMC_W(const char *name);
  OMC_W(const char *comment);
  FILE_INFO info;
} VAR_INFO;

typedef enum
{
  EQUATION_SECTION_UNKNOWN,
  EQUATION_SECTION_INIT_LAMBDA0,
  EQUATION_SECTION_INITIAL,
  EQUATION_SECTION_REGULAR
} EQUATION_SECTION;

typedef struct EQUATION_INFO
{
  int id;
  EQUATION_SECTION section;
  int profileBlockIndex;
  int parent;
  int numVar;                           // number of vars
  OMC_W(const char **vars);                    // vars defined in this equation
} EQUATION_INFO;

typedef struct FUNCTION_INFO
{
  int id;
  OMC_W(const char* name);
  FILE_INFO info;
} FUNCTION_INFO;

typedef struct SAMPLE_INFO
{
  OMC_W(long index);
  double start;
  double interval;
} SAMPLE_INFO;

typedef struct CHATTERING_INFO
{
  int numEventLimit;          /* size of lastTimes */
  OMC_W(double *lastTimes);          /* ring of the last state event times */
  int currentIndex;
  int stateEventsInARow;
  int messageEmitted;
} CHATTERING_INFO;

typedef struct CALL_STATISTICS
{
  OMC_W(long functionODE);
  OMC_W(long updateDiscreteSystem);
  OMC_W(long functionZeroCrossingsEquations);
  OMC_W(long functionZeroCrossings);
  OMC_W(long functionEvalDAE);
  OMC_W(long functionAlgebraics);
} CALL_STATISTICS;

typedef enum
{
  ERROR_AT_TIME,
  NO_PROGRESS_START_POINT,
  NO_PROGRESS_FACTOR,
  IMPROPER_INPUT
} EQUATION_SYSTEM_ERROR;

/**
 * @brief Sparse pattern for Jacobian matrix.
 *
 * Using compressed sparse column (CSC) or compressed sparse row (CSR) format.
 * Includes coloring of columns/rows for efficient numerical Jacobian evaluation.
 * CSC uses column coloring and CSR uses row coloring.
 * leadindex: size nCols+1 (CSC) or nRows+1 (CSR)
 */
typedef enum
{
  OMC_MATRIX_DENSE = 0,       /* the backend chose a dense factorization */
  OMC_MATRIX_SPARSE           /* the backend chose a sparse factorization */
} SOLVER_MATRIX_FORMAT;

typedef struct SPARSE_PATTERN
{
  /* Primary CSC/CSR representation */
  unsigned int nnz;               /* Number of non-zero elements in matrix, length of array index */
  OMC_W(unsigned int* leadindex);        /* Array with column/row indices, size sizeCols+1/nRows+1 */
  OMC_W(unsigned int* index);            /* Array with number of non-zeros indices */
  OMC_W(unsigned int* colorCols);        /* Color coding of columns/rows. First color is `1`, second is `2`, ...
                                   * Length of array is sizeCols/nRows */
  unsigned int maxColors;         /* Number of colors */
  unsigned int sizeCols;          /* Allocated number of columns (= n_leadIndex passed to allocSparsePattern) */
} SPARSE_PATTERN;

/* (column, row) entries of a sparsity pattern in any order, see sparsePatternFromPairs */
typedef struct SPARSE_PAIRS
{
  OMC_W(unsigned int* cols);
  OMC_W(unsigned int* rows);
  OMC_W(size_t size);
  OMC_W(size_t capacity);
} SPARSE_PAIRS;

/* NONLINEAR_PATTERN
 *
 * nonlinear pattern used for initial stability analysis.
 * The rows and columns are represented in a single vector
 * with index vectors pointing to the start of each
 * individual row and column.
 *
 * Use freeNonlinearPattern(NONLINEAR_PATTERN *nlp) for "destruction" (see simulation/jacobian_util.c/h).
 *
 */
typedef struct NONLINEAR_PATTERN
{
  unsigned int numberOfVars;           // number of variables
  unsigned int numberOfEqns;           // number of equations
  unsigned int numberOfNonlinear;      // number of all nonlinear entries
  OMC_W(unsigned int* indexVar);              // size: numberOfVars      - starting index of each column for each variable
  OMC_W(unsigned int* indexEqn);              // size: numberOfEqns      - starting index of each row for each equation
  OMC_W(unsigned int* columns);               // size: numberOfNonlinear - all columns appended in one vector
  OMC_W(unsigned int* rows);                  // size: numberOfNonlinear - all rows appended in one vector
} NONLINEAR_PATTERN;

/* The sparsity and nonlinear patterns that omc computed for a Jacobian */
typedef struct JACOBIAN_SPARSITY
{
  char *name;
  SPARSE_PATTERN *pattern;            /* or NULL */
  NONLINEAR_PATTERN *nonlinearPattern; /* or NULL */
} JACOBIAN_SPARSITY;

/* A nonlinear or linear system from the init file, see omc_init_bin.h. The
 * values: a kind, an array index and an element per iteration variable of a
 * nonlinear system (count of them, if the file has them), or five per run of
 * the iteration variables of a linear system (count runs). */
typedef struct SYSTEM_STATIC_DATA
{
  int equationIndex;
  int position;                       /* in nonlinearSystemData or linearSystemData */
  int size;
  int nnz;
  int matrixFormat;
  int method;
  int jacobianIndex;
  int flags;
  char *jacobian;
  unsigned int numEquations;
  int *equations;
  unsigned int count;
  int *values;
} SYSTEM_STATIC_DATA;

/* What the runtime reads from the init file besides the variables */
typedef struct STATIC_MODEL_DATA
{
  size_t nJacobians;
  JACOBIAN_SPARSITY *jacobians;
  size_t nNonlinearSystems;
  SYSTEM_STATIC_DATA *nonlinearSystems;
  size_t nLinearSystems;
  SYSTEM_STATIC_DATA *linearSystems;
  size_t nZeroCrossings;
  char **zeroCrossingDescriptions;
  int **zeroCrossingEquations;        /* the number of equations, then the equations */
  size_t nRelations;
  char **relationDescriptions;
} STATIC_MODEL_DATA;

/**
 * @brief Analytic jacobian struct
 *
 */
typedef struct JACOBIAN
{
  OMC_W(size_t sizeCols);                      /* Number of columns of Jacobian */
  OMC_W(size_t sizeRows);                      /* Number of rows of Jacobian */
  OMC_W(size_t sizeTmpVars);                   /* Length of vector tmpVars */
  OMC_W(size_t sizeTmpVarsAdj);                /* Length of vector tmpVarsAdj, can contain lambda variables */

  OMC_W(SPARSE_PATTERN* sparsePattern);        /* Contains sparse pattern in CSC format including column coloring */
  OMC_W(SPARSE_PATTERN* sparsePatternT);       /* Contains sparse pattern in CSR format including row coloring */

  OMC_W(modelica_real* seedVars);              /* Seed vector for specifying which columns to evaluate */
  OMC_W(modelica_real* tmpVars);               /* Partial derivatives used to compute resultVars */
  OMC_W(modelica_real* resultVars);            /* Result column for given seed vector */

  // Maybe we don't need these separately, can we re-use the above for row evaluation?
  OMC_W(modelica_real* seedVarsAdj);           /* Seed vector for specifying which rows to evaluate */
  OMC_W(modelica_real* tmpVarsAdj);            /* Partial derivatives used to compute resultVarsAdj */
  OMC_W(modelica_real* resultVarsAdj);         /* Result row for given seed vector */

  modelica_real dae_cj;                 /* Is the scalar in the system Jacobian, proportional to the inverse of the step size. From User Documentation for ida v5.4.0 equation (2.5). */

  OMC_W(EVAL_DAG* dag);                        /* dependency of rows and inner partial derivatives */
  OMC_W(EVAL_SELECTION* evalSelectionCol);     /* selection for evalColumn (don't allocate, only set to other pointer) */
  OMC_W(jacobianColumn_func_ptr evalColumn);   /* symbolic jacobian column based on seed vector */
  OMC_W(jacobianColumn_func_ptr constColEqns); /* Constant column equations independent of seed vector */

  OMC_W(EVAL_DAG* dagT);                       /* dependency of columns and inner partial derivatives, transpose of dag? */
  OMC_W(EVAL_SELECTION* evalSelectionRow);     /* selection for evalRow (don't allocate, only set to other pointer) */
  OMC_W(jacobianColumn_func_ptr evalRow);      /* symbolic jacobian row based on seed vector */
  OMC_W(jacobianColumn_func_ptr constRowEqns); /* Constant row equations independent of seed vector */

  OMC_W(unsigned char* recoverMask);           /* Per-nonzero boolean: 1=extract from this direction, 0=skip. Size nnz. NULL if not bidirectional */
  OMC_W(unsigned int* csrToCscMap);            /* Maps CSR (row oriented) nz positions of an adjoint Jacobian to the
                                           corresponding CSC (column oriented) nz positions of J. Size nnz. */
} JACOBIAN;

/* How a file drives an input. */
typedef enum EXTERNAL_INPUT_KIND
{
  EXTERNAL_INPUT_NONE = 0,  /* no column in the file: the input keeps its start value */
  EXTERNAL_INPUT_REAL,      /* interpolated between the rows */
  EXTERNAL_INPUT_DISCRETE   /* Integer, Boolean or enumeration: changed by events */
} EXTERNAL_INPUT_KIND;

/* EXTERNAL_INPUT
 *
 * extern input for dassl and optimization
 *
 */
typedef struct EXTERNAL_INPUT
{
  modelica_boolean active; // FIXME comments about meaning
  OMC_W(modelica_real** u);
  OMC_W(modelica_real* t);
  modelica_integer N;
  modelica_integer n;
  modelica_integer i;
  OMC_W(int* kind);                   /* the EXTERNAL_INPUT_KIND of each input */
  OMC_W(modelica_real* eventTimes);   /* times at which a discrete input changes */
  modelica_integer nEvents;
  modelica_real nextEventTime;
} EXTERNAL_INPUT;

/**
 * @brief Specifies homotopy method
 *
 */
typedef enum HOMOTOPY_METHOD
{
  LOCAL_EQUIDISTANT_HOMOTOPY = 0,   // 0: local homotopy (equidistant lambda)
  GLOBAL_EQUIDISTANT_HOMOTOPY = 1,  // 1: global homotopy (equidistant lambda)
  GLOBAL_ADAPTIVE_HOMOTOPY = 2,     // 2: new global homotopy approach (adaptive lambda)
  LOCAL_ADAPTIVE_HOMOTOPY = 3,      // 3: new local homotopy approach (adaptive lambda)
  NO_HOMOTOPY = 4                   // 4: no homotopy / else
} HOMOTOPY_METHOD;

enum ALIAS_TYPE {
  ALIAS_TYPE_VARIABLE = 0,  /* Alias of a variable */
  ALIAS_TYPE_PARAMETER = 1, /* Alias of a parameter */
  ALIAS_TYPE_TIME = 2,      /* Alias of time */
};

/* Alias data with various types */
typedef struct DATA_ALIAS
{
  int negate;
  int nameID;                          /* pointer to Alias */
  enum ALIAS_TYPE aliasType;           /* 0 variable, 1 parameter, 2 time */
  VAR_INFO info;
  modelica_boolean filterOutput;       /* true if this variable should be filtered */
  OMC_W(modelica_string unit);                /* an alias declares its own unit, */
  OMC_W(modelica_string displayUnit);         /* displayUnit and relativeQuantity; */
  modelica_boolean relativeQuantity;   /* only Reals have them */
} DATA_ALIAS;

typedef DATA_ALIAS DATA_REAL_ALIAS;
typedef DATA_ALIAS DATA_INTEGER_ALIAS;
typedef DATA_ALIAS DATA_BOOLEAN_ALIAS;
typedef DATA_ALIAS DATA_STRING_ALIAS;

/* Index (i-th variable, j-th index in array variable)*/
typedef struct array_index_t {
  OMC_W(size_t array_idx);   /* Index of scalar/ array variable */
  OMC_W(size_t dim_idx);     /* Index inside array as 1D representation */
} array_index_t;

/* collect all attributes from one variable in one struct */
typedef struct REAL_ATTRIBUTE
{
  OMC_W(modelica_string unit);                /* = "" */
  OMC_W(modelica_string displayUnit);         /* = "" */
  modelica_boolean relativeQuantity;   /* = false; a difference, so a conversion adds no offset */
  real_array min;                      /* = {-Inf} */
  real_array max;                      /* = {+Inf} */
  modelica_boolean fixed;              /* depends on the type */
  modelica_boolean useNominal;         /* = false */
  real_array positiveNominal;          /* = {1.0}; |nominal|, or 1.0 if that is 0, inf or NaN */
  real_array nominalSign;              /* = {1.0}; -1.0 for a negative nominal */
  real_array start;                    /* = {0.0} */
} REAL_ATTRIBUTE;

typedef struct INTEGER_ATTRIBUTE
{
  integer_array min;                   /* = {-Inf} */
  integer_array max;                   /* = {+Inf} */
  modelica_boolean fixed;              /* depends on the type */
  integer_array start;                 /* = {0} */
} INTEGER_ATTRIBUTE;

typedef struct BOOLEAN_ATTRIBUTE
{
  modelica_boolean fixed;              /* depends on the type */
  boolean_array start;                 /* = {false} */
} BOOLEAN_ATTRIBUTE;

typedef struct STRING_ATTRIBUTE
{
  string_array start;                  /* = {""} */
} STRING_ATTRIBUTE;

/* Model dimension structures */
enum DIMENSION_ATTRIBUTE_TYPE {
  DIMENSION_BY_START = 0,               /* dimension defined by start */
  DIMENSION_BY_VALUE_REFERENCE = 1      /* dimension defined by value reference of structural parameter */
};

typedef struct DIMENSION_ATTRIBUTE
{
  /** How the dimension is defined */
  enum DIMENSION_ATTRIBUTE_TYPE type;
  /** If `type` is `DIMENSION_BY_START`: Dimension
    * If `type` is `DIMENSION_BY_VALUE_REFERENCE`: Will be set to start value of referenced variable in function `calculateLength`. */
  modelica_integer start;
  /** If `type` is `DIMENSION_BY_VALUE_REFERENCE`: Value reference of structural parameter specifying dimension. */
  modelica_integer valueReference;
} DIMENSION_ATTRIBUTE;

typedef struct DIMENSION_INFO
{
  OMC_W(size_t numberOfDimensions);            /* Number of dimension tags <dimension>, scalar if equal to 0. */
  OMC_W(DIMENSION_ATTRIBUTE* dimensions);      /* Array of dimension sizes */
  OMC_W(size_t scalar_length);                 /* Length of variable after scalarization to 1-dimensional array */
} DIMENSION_INFO;

typedef struct STATIC_REAL_DATA
{
  DIMENSION_INFO dimension;
  VAR_INFO info;
  REAL_ATTRIBUTE attribute;
  modelica_boolean filterOutput;       /* true if this variable should be filtered */
  modelica_boolean time_unvarying;     /* true if the value is only computed once during initialization */
  modelica_boolean startFromEquation;  /* true if an initial equation gives the start value; -iif keeps it */
} STATIC_REAL_DATA;

/* An enumeration type: value k is literals[k-1]. */
typedef struct ENUMERATION_TYPE
{
  OMC_W(char *name);
  OMC_W(size_t nLiterals);
  OMC_W(char **literals);
} ENUMERATION_TYPE;

typedef struct STATIC_INTEGER_DATA
{
  DIMENSION_INFO dimension;
  VAR_INFO info;
  INTEGER_ATTRIBUTE attribute;
  modelica_boolean filterOutput;       /* true if this variable should be filtered */
  modelica_boolean time_unvarying;     /* true if the value is only computed once during initialization */
  modelica_boolean startFromEquation;  /* true if an initial equation gives the start value; -iif keeps it */
  OMC_W(const ENUMERATION_TYPE *enumeration); /* the declared type of an enumeration variable, NULL otherwise */
} STATIC_INTEGER_DATA;

typedef struct STATIC_BOOLEAN_DATA
{
  DIMENSION_INFO dimension;
  VAR_INFO info;
  BOOLEAN_ATTRIBUTE attribute;
  modelica_boolean filterOutput;       /* true if this variable should be filtered */
  modelica_boolean time_unvarying;     /* true if the value is only computed once during initialization */
  modelica_boolean startFromEquation;  /* true if an initial equation gives the start value; -iif keeps it */
} STATIC_BOOLEAN_DATA;

typedef struct STATIC_STRING_DATA
{
  DIMENSION_INFO dimension;
  VAR_INFO info;
  STRING_ATTRIBUTE attribute;
  modelica_boolean filterOutput;       /* true if this variable should be filtered */
  modelica_boolean time_unvarying;     /* true if the value is only computed once during initialization */
  modelica_boolean startFromEquation;  /* true if an initial equation gives the start value; -iif keeps it */
} STATIC_STRING_DATA;

/**
 * @brief User data provided to residual functions.
 *
 */
typedef struct RESIDUAL_USERDATA {
  OMC_W(DATA* data);
  OMC_W(threadData_t* threadData);
  OMC_W(void* solverData);           /* Optional pointer to ODE solver data.
                               * Used in NLS solving of ODE integrator step. */
} RESIDUAL_USERDATA;

typedef struct NLS_USERDATA NLS_USERDATA;

typedef enum {
  NLS_FAILED = 0,                   /* NLS Solver failed to solve system */
  NLS_SOLVED = 1,                   /* NLS Solver solved system successfully */
  NLS_SOLVED_LESS_ACCURACY = 2      /* NLS Solver found a solution with low accuracy */
} NLS_SOLVER_STATUS;

/* An FMU of a --daeMode model (OMC_FMI_DAE_MODE) solves its residual as a
 * nonlinear system (initDAEModeExplicitNLS), also when the model has none of its own. */
#if !defined(OMC_NUM_NONLINEAR_SYSTEMS) || OMC_NUM_NONLINEAR_SYSTEMS>0 || defined(OMC_FMI_DAE_MODE)
typedef struct NONLINEAR_SYSTEM_DATA
{
  modelica_integer size;
  modelica_integer equationIndex;      /* index for EQUATION_INFO */

  modelica_boolean homotopySupport;    /* true if homotopy is available */
  modelica_boolean initHomotopy;       /* true if the homotopy solver should be used to solve the initial system */
  modelica_boolean mixedSystem;        /* true if the system contains discrete variables */

  /* attributes of iteration variables */
  OMC_W(modelica_real *min);
  OMC_W(modelica_real *max);
  OMC_W(modelica_real *positiveNominal);
  OMC_W(modelica_real *nominalSign);

  /* if analyticalJacobianColumn != NULL analyticalJacobian is available and
   * can be produced with the help of analyticalJacobianColumnn function pointer
   * which is a generic column of the jacobian matrix. (see JACOBIAN)
   *
   * if analyticalJacobianColumn == NULL no analyticalJacobian is available
   */
  OMC_W(jacobianColumn_func_ptr analyticalJacobianColumn);
  OMC_W(initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian);
  modelica_integer jacobianIndex;

  OMC_W(SPARSE_PATTERN *sparsePattern);       /* sparse pattern if no jacobian is available */
  OMC_W(NONLINEAR_PATTERN *nonlinearPattern);
  OMC_W(int *eqn_simcode_indices);
  modelica_integer torn_plus_residual_size;

  OMC_W(void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag));
  OMC_W(int (*residualFuncConstraints)(RESIDUAL_USERDATA* userData, const double*, double*, const int*));
  /* The elements of res that depend on x[*column], after a call of residualFunc
   * with another value of only this element. The variables of the model keep
   * their values. NULL if the generated code does not have it. */
  OMC_W(void (*residualFuncColumn)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* column));
  OMC_W(void (*initializeStaticNLSData)(DATA* data, threadData_t *threadData, struct NONLINEAR_SYSTEM_DATA* nonlinsys, modelica_boolean initSparsePattern, modelica_boolean initNonlinearPattern));
  OMC_W(void (*freeStaticNLSData)(DATA* data, threadData_t *threadData, struct NONLINEAR_SYSTEM_DATA* nonlinsys));
  OMC_W(int (*strictTearingFunctionCall)(DATA* data, threadData_t *threadData));
  OMC_W(void (*getIterationVars)(DATA* data, double* array));
  OMC_W(int (*checkConstraints)(DATA* data, threadData_t *threadData));

  SOLVER_MATRIX_FORMAT matrixFormat;   /* dense or sparse, chosen by the backend */
  NONLINEAR_SOLVER nlsMethod;          /* nonlinear solver */
  OMC_W(void *solverData);
  NLS_LS nlsLinearSolver;              /* nls linear solver */

  OMC_W(modelica_real *nlsx);                 /* x */
  OMC_W(modelica_real *nlsxOld);              /* previous x */
  OMC_W(modelica_real *nlsxExtrapolation);    /* extrapolated values for x from old and old2 - used as initial guess */

  OMC_W(VALUES_LIST *oldValueList);           /* old values organized in a sorted list for extrapolation and interpolate, respectively */
  OMC_W(modelica_real *resValues);            /* memory space for evaluated residual values */

  NLS_SOLVER_STATUS solved;            /* Specifiex if the NLS could be solved (with less accuracy) or failed */
  modelica_real lastTimeSolved;        /* save last successful solved point in time */
  modelica_real latestTimeSolved;      /* latest time of a successful solve */
  OMC_W(modelica_real *latestSolution);       /* the solution at latestTimeSolved, to try again from after a failed solve */

  modelica_boolean logActive;          /* Specifies whether LOG_XXX should print for this system.
                                          false if `-lv_system` is specified but equationIndex is not in the list, else true */

  /* statistics */
  OMC_W(unsigned long numberOfCall);          /* number of solving calls of this system */
  OMC_W(unsigned long numberOfFEval);         /* number of function evaluations of this system */
  OMC_W(unsigned long numberOfFailures);      /* number of times solving calls of this system failed */
  OMC_W(unsigned long numberOfJEval);         /* number of jacobian evaluations of this system */
  OMC_W(unsigned long numberOfIterations);    /* number of iteration of non-linear solvers of this system */
  double totalTime;                    /* save the totalTime */
  OMC_W16(rtclock_t totalTimeClock);            /* time clock for the totalTime */
  double jacobianTime;                 /* save the time to calculate jacobians */
  OMC_W16(rtclock_t jacobianTimeClock);         /* time clock for the jacobianTime */
  OMC_W(void* csvData);                       /* information to save csv data */

  /* resizable arrays: computes the size of the system from the size parameters,
   * called before the system is allocated; NULL if the size is fixed */
  OMC_W(int (*updateSize)(struct DATA*, threadData_t*));
} NONLINEAR_SYSTEM_DATA;

/* The functions of a nonlinear system in the generated code; the runtime takes
 * the other fields from the init file. NULL initializeStaticNLSData and
 * freeStaticNLSData are those of the runtime. */
typedef struct NONLINEAR_SYSTEM_FUNCTIONS
{
  OMC_W(void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag));
  OMC_W(int (*residualFuncConstraints)(RESIDUAL_USERDATA* userData, const double*, double*, const int*));
  OMC_W(void (*residualFuncColumn)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* column));
  OMC_W(jacobianColumn_func_ptr analyticalJacobianColumn);
  OMC_W(initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian);
  OMC_W(void (*initializeStaticNLSData)(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* nonlinsys, modelica_boolean initSparsePattern, modelica_boolean initNonlinearPattern));
  OMC_W(void (*freeStaticNLSData)(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* nonlinsys));
  OMC_W(int (*strictTearingFunctionCall)(DATA* data, threadData_t *threadData));
  OMC_W(void (*getIterationVars)(DATA* data, double* array));
  OMC_W(int (*checkConstraints)(DATA* data, threadData_t *threadData));
  OMC_W(int (*updateSize)(struct DATA*, threadData_t*));
} NONLINEAR_SYSTEM_FUNCTIONS;
#else
typedef void* NONLINEAR_SYSTEM_DATA;
#endif

#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
struct LINEAR_SYSTEM_DATA;
typedef struct LINEAR_SYSTEM_DATA LINEAR_SYSTEM_DATA;
typedef struct LINEAR_SYSTEM_DATA
{
  OMC_W(void (*setA)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData)); /* set matrix A */
  OMC_W(void (*setb)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData)); /* set vector b (rhs) */
  OMC_W(void (*setAElement)(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData));
  OMC_W(void (*setBElement)(int row, double value, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData));

  OMC_W(jacobianColumn_func_ptr analyticalJacobianColumn);
  OMC_W(initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian);

  OMC_W(void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag));
  OMC_W(int (*strictTearingFunctionCall)(DATA* data, threadData_t* threadData));
  OMC_W(int (*checkConstraints)(DATA* data, threadData_t* threadData));
  OMC_W(int (*updateSize)(struct DATA*, threadData_t*)); /* the size for resizable arrays, NULL if fixed */

  /* attributes of iteration variables */
  OMC_W(modelica_real *min);
  OMC_W(modelica_real *max);
  OMC_W(modelica_real *positiveNominal);

  modelica_integer nnz;                /* number of nonzero entries */
  modelica_integer size;
  modelica_integer equationIndex;      /* index for EQUATION_INFO */
  modelica_integer jacobianIndex;

  modelica_integer method;             /* 0: No Jacobain created for linear system
                                        * 1: Symbolic Jacobian available for linear system */
  SOLVER_MATRIX_FORMAT matrixFormat;   /* dense or sparse, chosen by the backend */
  modelica_boolean useSparseSolver;    /* matrixFormat, unless no sparse solver was built in */

  /* working data of the solver */
  OMC_W_ARRAY(2, void *solverData[2]);                 /* [1] is the totalPivot solver
                                          [0] holds other solvers
                                          both are used for the default solver */
  OMC_W(modelica_real *A);                    /* matrix A */
  OMC_W(modelica_real *b);                    /* vector b */
  OMC_W(modelica_real *x);                    /* the iteration variables of a system sized at runtime */
  OMC_W(JACOBIAN* parentJacobian);            /* if != NULL then it's the parent jacobian matrix */
  OMC_W(JACOBIAN* jacobian);                  /* jacobian */

  modelica_boolean solved;             /* true if solved in current step */
  modelica_boolean failed;             /* true if failed while last try with lapack */

  modelica_boolean logActive;          /* Specifies whether LOG_XXX should print for this system.
                                          false if `-lv_system` is specified but equationIndex is not in the list, else true */

  /* statistics */
  OMC_W(unsigned long numberOfCall);          /* number of solving calls of this system */
  OMC_W(unsigned long numberOfFailures);      /* number of times solving calls of this system failed */
  OMC_W(unsigned long numberOfJEval);         /* number of jacobian evaluations of this system */
  double totalTime;                    /* save the totalTime */
  OMC_W16(rtclock_t totalTimeClock);            /* time clock for the totalTime */
  double jacobianTime;                 /* save the time to calculate jacobians */
} LINEAR_SYSTEM_DATA;

/* The functions of a linear system in the generated code; the runtime takes
 * the other fields from the init file. */
typedef struct LINEAR_SYSTEM_FUNCTIONS
{
  OMC_W(void (*setA)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData));
  OMC_W(void (*setb)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData));
  OMC_W(jacobianColumn_func_ptr analyticalJacobianColumn);
  OMC_W(initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian);
  OMC_W(void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag));
  OMC_W(int (*strictTearingFunctionCall)(DATA* data, threadData_t* threadData));
  OMC_W(int (*checkConstraints)(DATA* data, threadData_t* threadData));
  OMC_W(int (*updateSize)(struct DATA*, threadData_t*));
} LINEAR_SYSTEM_FUNCTIONS;
#else
typedef void* LINEAR_SYSTEM_DATA;
#endif

#if !defined(OMC_NUM_MIXED_SYSTEMS) || OMC_NUM_MIXED_SYSTEMS>0
typedef struct MIXED_SYSTEM_DATA
{
  modelica_integer size;
  modelica_integer equationIndex;      /* index for EQUATION_INFO */
  modelica_boolean continuous_solution; /* indicates if the continuous part could be solved */

  /* solveContinuousPart */
  OMC_W(void (*solveContinuousPart)(void* data));

  OMC_W(void (*updateIterationExps)(void* data));

  OMC_W(modelica_boolean** iterationVarsPtr);
  OMC_W(modelica_boolean** iterationPreVarsPtr);
  OMC_W(void *solverData);

  modelica_integer method;             /* not used yet */
  modelica_boolean solved;             /* true if solved in current step */

  modelica_boolean logActive;          /* Specifies whether LOG_XXX should print for this system.
                                          false if `-lv_system` is specified but equationIndex is not in the list, else true */
} MIXED_SYSTEM_DATA;
#else
typedef void* MIXED_SYSTEM_DATA;
#endif

#if !defined(OMC_NO_STATESELECTION)
typedef struct STATE_SET_DATA
{
  modelica_integer nCandidates;
  modelica_integer nStates;
  modelica_integer nDummyStates;       /* nCandidates - nStates */

  OMC_W(VAR_INFO* A);
  OMC_W(modelica_integer* rowPivot);
  OMC_W(modelica_integer* colPivot);
  OMC_W(modelica_real* J);

  OMC_W(VAR_INFO** states);
  OMC_W(VAR_INFO** statescandidates);

  /* if analyticalJacobianColumn != NULL analyticalJacobian is available and
   * can be produced with the help of analyticalJacobianColumnn function pointer
   * which is a generic column of the jacobian matrix. (see JACOBIAN)
   *
   * if analyticalJacobianColumn == NULL no analyticalJacobian is available
   */
  OMC_W(jacobianColumn_func_ptr analyticalJacobianColumn);
  OMC_W(initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian);
  modelica_integer jacobianIndex;
} STATE_SET_DATA;
#else
typedef void* STATE_SET_DATA;
#endif

typedef struct DAEMODE_DATA
{
  OMC_W(long nResidualVars);                  /* number of dae residual variables */
  OMC_W(long nAlgebraicDAEVars);              /* number of algebraic variables */
  OMC_W(long nAuxiliaryVars);                 /* number of algebraic variables */
  OMC_W(modelica_real* residualVars);         /* workspace for the residual variables */
  OMC_W(modelica_real* auxiliaryVars);        /* workspace for the auxiliary variables */
  OMC_W(SPARSE_PATTERN* sparsePattern);       /* daeMode sparse pattern */
  OMC_W(int (*evaluateDAEResiduals)(DATA*, threadData_t*, int)); /* function to evaluate dynamic equations for DAE solver */
  OMC_W(int *algIndexes);                     /* index of the algebraic DAE variable in original order */
  OMC_W(void *solverData);                    /* the DAE solver, for its event update */
} DAEMODE_DATA;

struct omc_init_bin;

typedef struct MODEL_DATA_XML
{
  OMC_W(const char *fileName);                /* the init file */
  OMC_W(struct omc_init_bin *initFile);       /* what functionNames and equationInfo point into */
  OMC_W(long nFunctions);
  OMC_W(long nEquations);
  OMC_W(long nProfileBlocks);
  OMC_W(FUNCTION_INFO *functionNames);        /* lazy loading; read from file if it is NULL when accessed */
  OMC_W(EQUATION_INFO *equationInfo);         /* lazy loading; read from file if it is NULL when accessed */
} MODEL_DATA_XML;

typedef struct MODEL_DATA
{
  OMC_W(STATIC_REAL_DATA* realVarsData);      /* states + derived states + algs + (constrainsVars+FinalconstrainsVars) + discrete */
  OMC_W(STATIC_INTEGER_DATA* integerVarsData);
  OMC_W(STATIC_BOOLEAN_DATA* booleanVarsData);
  OMC_W(STATIC_STRING_DATA* stringVarsData);

  OMC_W(STATIC_REAL_DATA* realParameterData);
  OMC_W(STATIC_INTEGER_DATA* integerParameterData);
  OMC_W(STATIC_BOOLEAN_DATA* booleanParameterData);
  OMC_W(STATIC_STRING_DATA* stringParameterData);

  OMC_W(DATA_REAL_ALIAS* realAlias);
  OMC_W(DATA_INTEGER_ALIAS* integerAlias);
  OMC_W(DATA_BOOLEAN_ALIAS* booleanAlias);
  OMC_W(DATA_STRING_ALIAS* stringAlias);

  OMC_W(STATIC_REAL_DATA* realSensitivityData);

  MODEL_DATA_XML modelDataXml;         /* TODO: Rename me? */

  OMC_W(const char* modelName);
  OMC_W(const char* modelFilePrefix);
  OMC_W(const char* modelFileName);           /* model file name*/
  OMC_W(char* resultFileName);                /* default is <modelFilePrefix>_res.mat, but it can be overriden using -r=<resultFilename> */
  OMC_W(const char* modelDir);
  OMC_W(const char* modelGUID);
  OMC_W(char* resourcesDir);                   /* Resources directory, only set for FMUs */
  modelica_boolean runTestsuite;       /* true if this model was generated during testing */

  int linearizationDumpLanguage;        /* default is 0-modelica, options: 1-matlab, 2-julia, 3-pythong */
  modelica_boolean create_linearmodel;  /* true if model gets linearized */

  OMC_W(long nSamples);                       /* number of different sample-calls */
  OMC_W(SAMPLE_INFO* samplesInfo);            /* array containing each sample-call */

  OMC_W(long nBaseClocks);                    /* total number of base-clocks*/

  /* Number of un-scalrarized variables (arrays count as one variable) */
  OMC_W(long nStatesArray);            /* Number of array + scalar state variables */
  OMC_W(long nVariablesRealArray);     /* Number of array + scalar real variables: states + state derivatives + real algebraic variables */
  OMC_W(long nDiscreteRealArray);      /* Number of array + scalar real discrete variables */
  OMC_W(long nVariablesIntegerArray);  /* Number of array + scalar integer variables */
  OMC_W(long nVariablesBooleanArray);  /* Number of array + scalar boolean variables */
  OMC_W(long nVariablesStringArray);   /* Number of array + scalar string variables */

  OMC_W(long nParametersRealArray);    /* Number of array + scalar real parameters */
  OMC_W(long nParametersIntegerArray); /* Number of array + scalar integer parameters */
  OMC_W(long nParametersBooleanArray); /* Number of array + scalar boolean parameters */
  OMC_W(long nParametersStringArray);  /* Number of array + scalar string parameters */

  OMC_W(long nAliasRealArray);         /* Number of array + scalar real alias variables */
  OMC_W(long nAliasIntegerArray);      /* Number of array + scalar integer alias variables */
  OMC_W(long nAliasBooleanArray);      /* Number of array + scalar boolean alias variables */
  OMC_W(long nAliasStringArray);       /* Number of array + scalar string alias variables */
  // TODO: array handling for input and output vars missing

  /* Number of scalarized variables (arrays are flatten to scalar elements.) */
  OMC_W(long nStates);                 /* Number of state variables*/
  OMC_W(long nVariablesReal);          /* Number of real variables: states + state derivatives + real algebraic variables + real discrete variables */
  OMC_W(long nVariablesInteger);       /* Number of integer variables */
  OMC_W(long nVariablesBoolean);       /* Number of boolean variables */
  OMC_W(long nVariablesString);        /* Number of string variables */

  OMC_W(long nParametersReal);         /* Number of real parameters */
  OMC_W(long nParametersInteger);      /* Number of integer parameters */
  OMC_W(long nParametersBoolean);      /* Number of boolean parameters */
  OMC_W(long nParametersString);       /* Number of string parameters */

  OMC_W(long nInputVars);              /* Number of input variables */
  OMC_W(long nOutputVars);             /* Number of output variables */

  OMC_W(long nAliasReal);              /* Number of real alias variables */
  OMC_W(long nAliasInteger);           /* Number of integer alias variables */
  OMC_W(long nAliasBoolean);           /* Number of boolean alias variables */
  OMC_W(long nAliasString);            /* Number of string alias variables */

  OMC_W(EVAL_DAG* dag);                        /* dependency of functionODE */

  OMC_W(long nZeroCrossings);
  OMC_W(long nRelations);
  OMC_W(long nMathEvents);                    /* number of math triggering functions e.g. cail, floor, integer */
  OMC_W(long nDelayExpressions);
  OMC_W(long nSpatialDistributions);          /* Number of different spatialDistribution-calls. */
  OMC_W(long nExtObjs);
  OMC_W(long nMixedSystems);
  OMC_W(long nLinearSystems);
  OMC_W(long nNonLinearSystems);
  OMC_W(long nStateSets);
  OMC_W(long nInlineVars);                    /* number of additional variables for the inline solver */
  OMC_W(long nOptimizeConstraints);           /* number of additional variables for constraint in dynamic optimization */
  OMC_W(long nOptimizeFinalConstraints);      /* number of additional variables for final constraint in dynamic optimization */

  OMC_W(long nJacobians);

  OMC_W(long nSensitivityVars);
  OMC_W(long nSensitivityParamVars);
  OMC_W(long nSetcVars);
  OMC_W(long ndataReconVars);
  OMC_W(long nSetbVars);
  OMC_W(long nRelatedBoundaryConditions);

  OMC_W(size_t nEnumerationTypes);
  OMC_W(ENUMERATION_TYPE *enumerationTypes);  /* of the enumeration variables, from the init file */
  OMC_W(const long *discreteChangeRanges);    /* what checkForDiscreteChanges compares, see SimCodeCodegenUtil.discreteChangeRanges */
  OMC_W(struct STATIC_MODEL_DATA *staticData); /* from the init file, see readStaticModelData */
} MODEL_DATA;

/**
 * @brief Type of synchronous timer.
 */
typedef enum SYNC_TIMER_TYPE {
  SYNC_BASE_CLOCK,    /**< Base clock */
  SYNC_SUB_CLOCK      /**< Sub-clock */
} SYNC_TIMER_TYPE;

/**
 * @brief Data elements of list data->simulationInfo->intvlTimers.
 * Stores next activation time of synchronous clock idx.
 */
typedef struct SYNC_TIMER {
  int base_idx;               /**< Index of base clock */
  int sub_idx;                /**< Index of sub clock */
  SYNC_TIMER_TYPE type;       /**< Type of clock */
  double activationTime;      /**< Next activation time of clock */
} SYNC_TIMER;

/**
 * @brief Statistics for base- and sub-clocks.
 */
typedef struct CLOCK_STATS {
  modelica_real previousInterval;   /**< Length of previous interval, startInterval at initialization. */
  int count;                        /**< Number of times clock was fired */
  double lastActivationTime;        /**< Last time clock was activated */
} CLOCK_STATS;

/**
 * @brief Information about one sub-clock.
 */
typedef struct SUBCLOCK_DATA {
  RATIONAL shift;                 /**< Shift of clock compared to base-clock.
                                   *  For shiftSample(u, shiftCounter, resolution) this is shiftCounter/resolution,
                                   *  for backSample((u, backCounter, resolution)) this is backCounter/resolution. */
  RATIONAL factor;                /**< Factor on how much slower/faster the sub-clock is compared to base-clock.
                                   *   For subSample(u,factor) this is factor/1,
                                   *   for superSample(u,factor) this is 1/factor. */
  OMC_W(const char* solverMethod);       /**< Integration method to solve differential equations in clocked discretized continuous-time partition */
  modelica_boolean holdEvents;    /**< Trigger event at activation time of clock if true. */

  CLOCK_STATS stats;
} SUBCLOCK_DATA;

/**
 * @brief Base-clock data.
 *
 * Containing its sub-clocks.
 */
typedef struct BASECLOCK_DATA {
  int intervalCounter;
  int resolution;     /* Should be cosntant, defaults to 1 */

  double interval;    // is intervalCounter/resolution

  OMC_W(SUBCLOCK_DATA* subClocks);       /**< Array with sub-clocks */
  int nSubClocks;                 /**< Number of sub-clocks */
  modelica_boolean isEventClock;  /**< true if base-clock is a event clock */

  CLOCK_STATS stats;
  //SolverMethod solverMethod;
} BASECLOCK_DATA;

typedef struct SPATIAL_DISTRIBUTION_DATA {
  unsigned int index;
  modelica_boolean isInitialized;

  modelica_real oldPosX;

  modelica_boolean startPosXSet;  /* true once startPosX has been captured */
  modelica_real startPosX;        /* initial value of x; x is shifted by
                                     this so the operator always starts at x = 0.
                                     Only the change of x (transport distance)
                                     matters, so a nonzero start value of x is fine. */

  OMC_W(DOUBLE_ENDED_LIST* transportedQuantity);
  OMC_W(DOUBLE_ENDED_LIST* storedEvents);
  int lastStoredEventValue;

  OMC_W(unsigned long nWarningsRemovedEvents);
  OMC_W(unsigned long nWarningsOutputEvents);
  modelica_boolean needsHistory;
} SPATIAL_DISTRIBUTION_DATA;

/* The size of a cache line the runtime assumes when it keeps the data of two threads apart. */
#define OMC_CACHE_LINE_SIZE 64

/* The solve flags of one worker thread. A solve writes them, so each has its own cache line. */
typedef struct SOLVE_FLAGS
{
  modelica_boolean solveContinuous;
  modelica_boolean noThrowDivZero;
  char padding[OMC_CACHE_LINE_SIZE - 2 * sizeof(modelica_boolean)];
} SOLVE_FLAGS;

/* Fails to compile if SOLVE_FLAGS is not exactly one cache line (C and C++, no static_assert needed). */
typedef char omc_solve_flags_is_one_cache_line[sizeof(SOLVE_FLAGS) == OMC_CACHE_LINE_SIZE ? 1 : -1];

typedef struct DELAY_EVENT
{
  double time;                         /* of the first event in the buffer that is not due yet, DBL_MAX for none */
  double delayTime;                    /* DBL_MAX if it changes, negative before the first value */
} DELAY_EVENT;

/* What storeDelayedExpression does with a delayed event that is due */
typedef enum DELAY_PHASE
{
  DELAY_CONTINUOUS = 0,                /* keep it until the same value is stored again */
  DELAY_BEFORE_EVENT,                  /* keep it, the solver stopped at the event */
  DELAY_AFTER_EVENT                    /* remove it */
} DELAY_PHASE;

typedef struct SIMULATION_INFO
{
  modelica_real startTime;             /* Start time of the simulation */
  modelica_real stopTime;              /* Stop time of the simulation */
  int useStopTime;
  modelica_integer numSteps;
  modelica_real stepSize;              /* FIXME what is this? The integrator's current step size */
  modelica_real minStepSize;           /* defines the minimal step size */
  modelica_real tolerance;
  OMC_W(const char *solverMethod);
  OMC_W(const char *outputFormat);           /* Output format: "mat", "csv", "plt", "empty" */
  OMC_W(const char *variableFilter);

  double loggingTimeRecord[2];         /* Time interval in which logging is active. Only used if useLoggingTime=1 */
  int useLoggingTime;                  /* 0 if logging is currently disabled, 1 if enabled */
  OMC_W(unsigned long maxWarnDisplays);       /* Maximum number repeating warnings are displayed */

  LINEAR_SOLVER lsMethod;              /* linear solver */
  LINEAR_SPARSE_SOLVER lssMethod;      /* linear sparse solver */
  int mixedMethod;                     /* mixed solver */

  NONLINEAR_SOLVER nlsMethod;          /* nonlinear solver */
  NEWTON_STRATEGY newtonStrategy;      /* newton damping strategy solver */
  int nlsCsvInfomation;                /* = 1 csv files with detailed nonlinear solver process are generated */
  NLS_LS nlsLinearSolver;              /* nls linear solver */

  EVAL_CONTEXT currentContext;         /* Simulation context */
  EVAL_CONTEXT currentContextOld;      /* Previous value of currentContext */
  int jacobianEvals;                   /* number of different columns to evaluate functionODE */
  int currentJacobianEval;             /* current column to evaluate functionODE for Jacobian */

  int homotopySteps;                   /* the number of homotopy lambda steps during initialization, =0 no homotopy was used */
  double lambda;                       /* homotopy parameter E [0, 1.0] */
  int heldSolution;                    /* equation index of a nonlinear system that has no solution with its own relations yet */
  modelica_boolean unsolvedEventReported;
  modelica_boolean skipStartEquations; /* global homotopy after lambda=0: keep the iterated start values */

  /* indicators for simulations state */
  modelica_boolean initial;            /* true during initialization */
  modelica_boolean terminal;           /* true at the end of the simulation */
  modelica_boolean discreteCall;       /* true for a discrete step */
  modelica_boolean needToIterate;      /* true if reinit has been activated, iteration about the system is needed */
  modelica_boolean discreteStateChanged; /* true if the last updateDiscreteSystem moved a discrete variable or a relation */
  modelica_boolean simulationSuccess;  /* =0 the simulation run successful, otherwise an error code is set */ // FIXME why is this a boolean?
  modelica_boolean sampleActivated;    /* true if a sample expresion is going to be actived */
  /* These two belong to the thread that runs the simulation; read and write them with
     omc_solveContinuous() and omc_noThrowDivZero(), a worker of a parallel evaluation has its own. */
  modelica_boolean solveContinuous;    /* true during continuous integration to avoid zero-crossings jumps */
  modelica_boolean noThrowDivZero;     /* true if solving nonlinear system to avoid THROW for division by zero */
  modelica_boolean noThrowAsserts;     /* true if asserts can be ignored, e.g. when searching for an event location */
  modelica_boolean needToReThrow;      /* true if an ignored asserts was found, and may need to be rethrown */

  double solverSteps;                  /* Number of integration steps so far for writing to the result file */ // FIXME why is this not an integer?

  OMC_W(void** extObjs);                      /* External objects */

  double nextSampleEvent;              /* point in time of next sample-call */
  OMC_W(double *nextSampleTimes);             /* array of next sample time */ // TODO ringbuffer
  OMC_W(modelica_boolean *samples);           /* array of the current value for all sample-calls */

  OMC_W(BASECLOCK_DATA *baseClocks);          /* Containing simulation data for clocks. E.g interval and next evaluation time */
  OMC_W(LIST* intvlTimers);                   /* Sorted list with next actiavtion time for each base-clock partition. */

  OMC_W(SPATIAL_DISTRIBUTION_DATA* spatialDistributionData);     /* Array of spatialDistribution data */

  OMC_W(modelica_real* zeroCrossings);
  OMC_W(modelica_real* zeroCrossingsPre);
  OMC_W(modelica_real* zeroCrossingsBackup);  /* used by bisection in event.c */
  OMC_W(modelica_boolean* relations);
  OMC_W(modelica_boolean* relationsPre);
  OMC_W(modelica_boolean* storedRelations);   /* this array contains a copy of relations each time the event iteration starts */
  OMC_W(modelica_boolean* relationsSettled);  /* value of a relation whose operands left the hysteresis band since it last switched; -1 if none, -2 after an exact switch in the current event */
  OMC_W(modelica_boolean* relationsOutside);  /* value on whose side the operands were outside the band at the last marked zero-crossing evaluation, else -1 */
  modelica_boolean markRelationsOutside; /* true while the zero crossings are evaluated at a point that may be accepted */
  OMC_W(modelica_real* mathEventsValuePre);
  OMC_W(long* zeroCrossingIndex);             /* := {0, 1, 2, ..., data->modelData->nZeroCrossings-1}; pointer for a list events at event instants */
  OMC_W(modelica_real* states_left);          /* work array for findRoot in event.c */
  OMC_W(modelica_real* states_right);         /* work array for findRoot in event.c */

  /* Index maps: arr_idx -> start_idx
   * Maps index from modelData-><Type>VarsData (array + scalar variables) to
   * start index in simulationData-><Type>Vars (scalarized version).
   */

  OMC_W(size_t* realVarsIndex);    /**< Maps real array/scalar variables to start indices in scalarized version */
  OMC_W(size_t* integerVarsIndex);
  OMC_W(size_t* booleanVarsIndex);
  OMC_W(size_t* stringVarsIndex);

  /* adaptive eval of functionODE */
  OMC_W(EVAL_SELECTION* evalSelection);        /* selection for functionODE (don't allocate, only point to other selection) */

  OMC_W(size_t* realParamsIndex);
  OMC_W(size_t* integerParamsIndex);
  OMC_W(size_t* booleanParamsIndex);
  OMC_W(size_t* stringParamsIndex);

  OMC_W(size_t* realAliasIndex);
  OMC_W(size_t* integerAliasIndex);
  OMC_W(size_t* booleanAliasIndex);
  OMC_W(size_t* stringAliasIndex);

  /* Reverse index maps: scalar_idx -> array_idx
   * Maps index from simulationData-><Type>Vars (scalarized version) to
   * index in modelData-><Type>VarsData (array + scalar variables).
   */
  OMC_W(array_index_t* realVarsReverseIndex);
  OMC_W(array_index_t* integerVarsReverseIndex);
  OMC_W(array_index_t* booleanVarsReverseIndex);
  OMC_W(array_index_t* stringVarsReverseIndex);

  OMC_W(array_index_t* realParamsReverseIndex);
  OMC_W(array_index_t* integerParamsReverseIndex);
  OMC_W(array_index_t* booleanParamsReverseIndex);
  OMC_W(array_index_t* stringParamsReverseIndex);

  OMC_W(array_index_t* realAliasReverseIndex);
  OMC_W(array_index_t* integerAliasReverseIndex);
  OMC_W(array_index_t* booleanAliasReverseIndex);
  OMC_W(array_index_t* stringAliasReverseIndex);

  /* old vars for event handling */
  modelica_real timeValueOld;
  OMC_W(modelica_real* realVarsOld);
  OMC_W(modelica_integer* integerVarsOld);
  OMC_W(modelica_boolean* booleanVarsOld);
  OMC_W(modelica_string* stringVarsOld);

  OMC_W(modelica_real* realVarsPre);
  OMC_W(modelica_integer* integerVarsPre);
  OMC_W(modelica_boolean* booleanVarsPre);
  OMC_W(modelica_string* stringVarsPre);

  OMC_W(modelica_real* realParameter);
  OMC_W(modelica_integer* integerParameter);
  OMC_W(modelica_boolean* booleanParameter);
  OMC_W(modelica_string* stringParameter);

  OMC_W(modelica_real* inputVars);
  OMC_W(modelica_real* outputVars);
  OMC_W(modelica_real* setcVars);
  OMC_W(modelica_real* datainputVars);
  OMC_W(modelica_real* setbVars);

  EXTERNAL_INPUT external_input;

  OMC_W(modelica_real* sensitivityMatrix);    /* used by integrator for sensitivity mode */
  OMC_W(int* sensitivityParList);             /* used by integrator for sensitivity mode */

  OMC_W(JACOBIAN* analyticJacobians);          // TODO Only store information for Jacobian used by integrator here
  OMC_W(JACOBIAN* odeJacobian);                /* Symbolic ODE Jacobian selected by the integrator (forward A or adjoint ADJ).
                                           Set by initSymbolicOdeJacobian(), NULL before. Not owned. */

  OMC_W(NONLINEAR_SYSTEM_DATA* nonlinearSystemData); /* Array of non-linear systems */

  OMC_W(LINEAR_SYSTEM_DATA* linearSystemData);       /* Array of linear systems */

  OMC_W(MIXED_SYSTEM_DATA* mixedSystemData);

  OMC_W(STATE_SET_DATA* stateSetData);

  OMC_W(DAEMODE_DATA* daeModeData);

  OMC_W(void* backupSolverData);              /* Used for generic Runge-Kutta methods to get access to some solver details inside callbacks */

  /* delay vars */
  OMC_W(RINGBUFFER **delayStructure);         /* Array of ring buffers for delay expressions */
  OMC_W(const char *OPENMODELICAHOME);

  CHATTERING_INFO chatteringInfo;
  CALL_STATISTICS callStatistics;      /* used to store the number of function evaluations */

  OMC_W(SOLVE_FLAGS *workerSolveFlags);       /* one per worker thread of a parallel evaluation, else NULL */

  OMC_W(DELAY_EVENT *delayEvents);            /* one per delay expression */
  DELAY_PHASE delayPhase;
} SIMULATION_INFO;

/* collects all dynamic model data like the variable-values */
typedef struct SIMULATION_DATA
{
  modelica_real timeValue;

  OMC_W(modelica_real* realVars);
  OMC_W(modelica_integer* integerVars);
  OMC_W(modelica_boolean* booleanVars);
  OMC_W(modelica_string* stringVars);

  OMC_W(modelica_real* inlineVars);           /* needed for the inline solver */

} SIMULATION_DATA;

#if !defined(OMC_MINIMAL_RUNTIME)
typedef struct {
  int enabled;
  double scaling;
  double time;
  OMC_W16(rtclock_t clock);
  int64_t maxLate;
} real_time_sync_t;
#endif

/* top-level struct to collect dynamic and static model data */
typedef struct DATA
{
  OMC_W(RINGBUFFER* simulationData);          /* RINGBUFFER of SIMULATION_DATA */
  OMC_W(SIMULATION_DATA **localData);
  OMC_W(MODEL_DATA *modelData);               /* static stuff */
  OMC_W(SIMULATION_INFO *simulationInfo);
  OMC_W(struct OpenModelicaGeneratedFunctionCallbacks *callback);
#if !defined(OMC_MINIMAL_RUNTIME)
  OMC_W(void *embeddedServerState);           /* Variable sent around controlling the state of the embedded server */
  real_time_sync_t real_time_sync;
#endif
} DATA;

/* The solve flags of the calling thread. */
static inline modelica_boolean* omc_solveContinuous(DATA *data, threadData_t *threadData)
{
  SIMULATION_INFO *info = data->simulationInfo;
  return threadData->solveFlagsIndex == 0 ? &info->solveContinuous : &info->workerSolveFlags[threadData->solveFlagsIndex - 1].solveContinuous;
}

static inline modelica_boolean* omc_noThrowDivZero(DATA *data, threadData_t *threadData)
{
  SIMULATION_INFO *info = data->simulationInfo;
  return threadData->solveFlagsIndex == 0 ? &info->noThrowDivZero : &info->workerSolveFlags[threadData->solveFlagsIndex - 1].noThrowDivZero;
}

/* For code that is not passed threadData. */
static inline modelica_boolean omc_solveContinuousOfThread(DATA *data)
{
  SIMULATION_INFO *info = data->simulationInfo;
  threadData_t *threadData;
  if (info->workerSolveFlags == NULL) {
    return info->solveContinuous;
  }
  threadData = (threadData_t*)pthread_getspecific(mmc_thread_data_key);
  return threadData ? *omc_solveContinuous(data, threadData) : info->solveContinuous;
}

#include "openmodelica_func.h"

#endif
