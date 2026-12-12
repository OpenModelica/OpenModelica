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
  const char *name;
  const char *comment;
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
  const char **vars;                    // vars defined in this equation
  int numVarUsed;                       // number of varsUsed
  const char **varsUsed;                // vars used in this equation
} EQUATION_INFO;

typedef struct FUNCTION_INFO
{
  int id;
  const char* name;
  FILE_INFO info;
} FUNCTION_INFO;

typedef struct SAMPLE_INFO
{
  long index;
  double start;
  double interval;
} SAMPLE_INFO;

typedef struct CHATTERING_INFO
{
  int numEventLimit;          /* size of lastTimes */
  double *lastTimes;          /* ring of the last state event times */
  int currentIndex;
  int stateEventsInARow;
  int messageEmitted;
} CHATTERING_INFO;

typedef struct CALL_STATISTICS
{
  long functionODE;
  long updateDiscreteSystem;
  long functionZeroCrossingsEquations;
  long functionZeroCrossings;
  long functionEvalDAE;
  long functionAlgebraics;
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
  unsigned int* leadindex;        /* Array with column/row indices, size sizeCols+1/nRows+1 */
  unsigned int* index;            /* Array with number of non-zeros indices */
  unsigned int* colorCols;        /* Color coding of columns/rows. First color is `1`, second is `2`, ...
                                   * Length of array is sizeCols/nRows */
  unsigned int maxColors;         /* Number of colors */
  unsigned int sizeCols;          /* Allocated number of columns (= n_leadIndex passed to allocSparsePattern) */
} SPARSE_PATTERN;

/* (column, row) entries of a sparsity pattern in any order, see sparsePatternFromPairs */
typedef struct SPARSE_PAIRS
{
  unsigned int* cols;
  unsigned int* rows;
  size_t size;
  size_t capacity;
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
  unsigned int* indexVar;              // size: numberOfVars      - starting index of each column for each variable
  unsigned int* indexEqn;              // size: numberOfEqns      - starting index of each row for each equation
  unsigned int* columns;               // size: numberOfNonlinear - all columns appended in one vector
  unsigned int* rows;                  // size: numberOfNonlinear - all rows appended in one vector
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
  size_t sizeCols;                      /* Number of columns of Jacobian */
  size_t sizeRows;                      /* Number of rows of Jacobian */
  size_t sizeTmpVars;                   /* Length of vector tmpVars */
  size_t sizeTmpVarsAdj;                /* Length of vector tmpVarsAdj, can contain lambda variables */

  SPARSE_PATTERN* sparsePattern;        /* Contains sparse pattern in CSC format including column coloring */
  SPARSE_PATTERN* sparsePatternT;       /* Contains sparse pattern in CSR format including row coloring */

  modelica_real* seedVars;              /* Seed vector for specifying which columns to evaluate */
  modelica_real* tmpVars;               /* Partial derivatives used to compute resultVars */
  modelica_real* resultVars;            /* Result column for given seed vector */

  // Maybe we don't need these separately, can we re-use the above for row evaluation?
  modelica_real* seedVarsAdj;           /* Seed vector for specifying which rows to evaluate */
  modelica_real* tmpVarsAdj;            /* Partial derivatives used to compute resultVarsAdj */
  modelica_real* resultVarsAdj;         /* Result row for given seed vector */

  modelica_real dae_cj;                 /* Is the scalar in the system Jacobian, proportional to the inverse of the step size. From User Documentation for ida v5.4.0 equation (2.5). */

  EVAL_DAG* dag;                        /* dependency of rows and inner partial derivatives */
  EVAL_SELECTION* evalSelectionCol;     /* selection for evalColumn (don't allocate, only set to other pointer) */
  jacobianColumn_func_ptr evalColumn;   /* symbolic jacobian column based on seed vector */
  jacobianColumn_func_ptr constColEqns; /* Constant column equations independent of seed vector */

  EVAL_DAG* dagT;                       /* dependency of columns and inner partial derivatives, transpose of dag? */
  EVAL_SELECTION* evalSelectionRow;     /* selection for evalRow (don't allocate, only set to other pointer) */
  jacobianColumn_func_ptr evalRow;      /* symbolic jacobian row based on seed vector */
  jacobianColumn_func_ptr constRowEqns; /* Constant row equations independent of seed vector */

  unsigned char* recoverMask;           /* Per-nonzero boolean: 1=extract from this direction, 0=skip. Size nnz. NULL if not bidirectional */
  unsigned int* csrToCscMap;            /* Maps CSR (row oriented) nz positions of an adjoint Jacobian to the
                                           corresponding CSC (column oriented) nz positions of J. Size nnz. */
} JACOBIAN;

/* EXTERNAL_INPUT
 *
 * extern input for dassl and optimization
 *
 */
typedef struct EXTERNAL_INPUT
{
  modelica_boolean active; // FIXME comments about meaning
  modelica_real** u;
  modelica_real* t;
  modelica_integer N;
  modelica_integer n;
  modelica_integer i;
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
  modelica_string unit;                /* an alias declares its own unit, */
  modelica_string displayUnit;         /* displayUnit and relativeQuantity; */
  modelica_boolean relativeQuantity;   /* only Reals have them */
} DATA_ALIAS;

typedef DATA_ALIAS DATA_REAL_ALIAS;
typedef DATA_ALIAS DATA_INTEGER_ALIAS;
typedef DATA_ALIAS DATA_BOOLEAN_ALIAS;
typedef DATA_ALIAS DATA_STRING_ALIAS;

/* Index (i-th variable, j-th index in array variable)*/
typedef struct array_index_t {
  size_t array_idx;   /* Index of scalar/ array variable */
  size_t dim_idx;     /* Index inside array as 1D representation */
} array_index_t;

/* collect all attributes from one variable in one struct */
typedef struct REAL_ATTRIBUTE
{
  modelica_string unit;                /* = "" */
  modelica_string displayUnit;         /* = "" */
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
  size_t numberOfDimensions;            /* Number of dimension tags <dimension>, scalar if equal to 0. */
  DIMENSION_ATTRIBUTE* dimensions;      /* Array of dimension sizes */
  size_t scalar_length;                 /* Length of variable after scalarization to 1-dimensional array */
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
  char *name;
  size_t nLiterals;
  char **literals;
} ENUMERATION_TYPE;

typedef struct STATIC_INTEGER_DATA
{
  DIMENSION_INFO dimension;
  VAR_INFO info;
  INTEGER_ATTRIBUTE attribute;
  modelica_boolean filterOutput;       /* true if this variable should be filtered */
  modelica_boolean time_unvarying;     /* true if the value is only computed once during initialization */
  modelica_boolean startFromEquation;  /* true if an initial equation gives the start value; -iif keeps it */
  const ENUMERATION_TYPE *enumeration; /* the declared type of an enumeration variable, NULL otherwise */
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
  DATA* data;
  threadData_t* threadData;
  void* solverData;           /* Optional pointer to ODE solver data.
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
  modelica_real *min;
  modelica_real *max;
  modelica_real *positiveNominal;
  modelica_real *nominalSign;

  /* if analyticalJacobianColumn != NULL analyticalJacobian is available and
   * can be produced with the help of analyticalJacobianColumnn function pointer
   * which is a generic column of the jacobian matrix. (see JACOBIAN)
   *
   * if analyticalJacobianColumn == NULL no analyticalJacobian is available
   */
  jacobianColumn_func_ptr analyticalJacobianColumn;
  initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian;
  modelica_integer jacobianIndex;

  SPARSE_PATTERN *sparsePattern;       /* sparse pattern if no jacobian is available */
  NONLINEAR_PATTERN *nonlinearPattern;
  int *eqn_simcode_indices;
  modelica_integer torn_plus_residual_size;

  void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag);
  int (*residualFuncConstraints)(RESIDUAL_USERDATA* userData, const double*, double*, const int*);
  void (*initializeStaticNLSData)(DATA* data, threadData_t *threadData, struct NONLINEAR_SYSTEM_DATA* nonlinsys, modelica_boolean initSparsePattern, modelica_boolean initNonlinearPattern);
  void (*freeStaticNLSData)(DATA* data, threadData_t *threadData, struct NONLINEAR_SYSTEM_DATA* nonlinsys);
  int (*strictTearingFunctionCall)(DATA* data, threadData_t *threadData);
  void (*getIterationVars)(DATA* data, double* array);
  int (*checkConstraints)(DATA* data, threadData_t *threadData);

  SOLVER_MATRIX_FORMAT matrixFormat;   /* dense or sparse, chosen by the backend */
  NONLINEAR_SOLVER nlsMethod;          /* nonlinear solver */
  void *solverData;
  NLS_LS nlsLinearSolver;              /* nls linear solver */

  modelica_real *nlsx;                 /* x */
  modelica_real *nlsxOld;              /* previous x */
  modelica_real *nlsxExtrapolation;    /* extrapolated values for x from old and old2 - used as initial guess */

  VALUES_LIST *oldValueList;           /* old values organized in a sorted list for extrapolation and interpolate, respectively */
  modelica_real *resValues;            /* memory space for evaluated residual values */

  NLS_SOLVER_STATUS solved;            /* Specifiex if the NLS could be solved (with less accuracy) or failed */
  modelica_real lastTimeSolved;        /* save last successful solved point in time */
  modelica_real latestTimeSolved;      /* latest time of a successful solve */
  modelica_real *latestSolution;       /* the solution at latestTimeSolved, to try again from after a failed solve */

  modelica_boolean logActive;          /* Specifies whether LOG_XXX should print for this system.
                                          false if `-lv_system` is specified but equationIndex is not in the list, else true */

  /* statistics */
  unsigned long numberOfCall;          /* number of solving calls of this system */
  unsigned long numberOfFEval;         /* number of function evaluations of this system */
  unsigned long numberOfFailures;      /* number of times solving calls of this system failed */
  unsigned long numberOfJEval;         /* number of jacobian evaluations of this system */
  unsigned long numberOfIterations;    /* number of iteration of non-linear solvers of this system */
  double totalTime;                    /* save the totalTime */
  rtclock_t totalTimeClock;            /* time clock for the totalTime */
  double jacobianTime;                 /* save the time to calculate jacobians */
  rtclock_t jacobianTimeClock;         /* time clock for the jacobianTime */
  void* csvData;                       /* information to save csv data */

  /* resizable arrays: computes the size of the system from the size parameters,
   * called before the system is allocated; NULL if the size is fixed */
  int (*updateSize)(struct DATA*, threadData_t*);
} NONLINEAR_SYSTEM_DATA;

/* The functions of a nonlinear system in the generated code; the runtime takes
 * the other fields from the init file. NULL initializeStaticNLSData and
 * freeStaticNLSData are those of the runtime. */
typedef struct NONLINEAR_SYSTEM_FUNCTIONS
{
  void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag);
  int (*residualFuncConstraints)(RESIDUAL_USERDATA* userData, const double*, double*, const int*);
  jacobianColumn_func_ptr analyticalJacobianColumn;
  initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian;
  void (*initializeStaticNLSData)(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* nonlinsys, modelica_boolean initSparsePattern, modelica_boolean initNonlinearPattern);
  void (*freeStaticNLSData)(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA* nonlinsys);
  int (*strictTearingFunctionCall)(DATA* data, threadData_t *threadData);
  void (*getIterationVars)(DATA* data, double* array);
  int (*checkConstraints)(DATA* data, threadData_t *threadData);
  int (*updateSize)(struct DATA*, threadData_t*);
} NONLINEAR_SYSTEM_FUNCTIONS;
#else
typedef void* NONLINEAR_SYSTEM_DATA;
#endif

#if !defined(OMC_NUM_LINEAR_SYSTEMS) || OMC_NUM_LINEAR_SYSTEMS>0
struct LINEAR_SYSTEM_DATA;
typedef struct LINEAR_SYSTEM_DATA LINEAR_SYSTEM_DATA;
typedef struct LINEAR_SYSTEM_DATA
{
  void (*setA)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData); /* set matrix A */
  void (*setb)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData); /* set vector b (rhs) */
  void (*setAElement)(int row, int col, double value, int nth, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData);
  void (*setBElement)(int row, double value, LINEAR_SYSTEM_DATA* linearSystemData, threadData_t* threadData);

  jacobianColumn_func_ptr analyticalJacobianColumn;
  initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian;

  void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag);
  int (*strictTearingFunctionCall)(DATA* data, threadData_t* threadData);
  int (*checkConstraints)(DATA* data, threadData_t* threadData);

  /* attributes of iteration variables */
  modelica_real *min;
  modelica_real *max;
  modelica_real *positiveNominal;

  modelica_integer nnz;                /* number of nonzero entries */
  modelica_integer size;
  modelica_integer equationIndex;      /* index for EQUATION_INFO */
  modelica_integer jacobianIndex;

  modelica_integer method;             /* 0: No Jacobain created for linear system
                                        * 1: Symbolic Jacobian available for linear system */
  SOLVER_MATRIX_FORMAT matrixFormat;   /* dense or sparse, chosen by the backend */
  modelica_boolean useSparseSolver;    /* matrixFormat, unless no sparse solver was built in */

  /* working data of the solver */
  void *solverData[2];                 /* [1] is the totalPivot solver
                                          [0] holds other solvers
                                          both are used for the default solver */
  modelica_real *A;                    /* matrix A */
  modelica_real *b;                    /* vector b */
  JACOBIAN* parentJacobian;            /* if != NULL then it's the parent jacobian matrix */
  JACOBIAN* jacobian;                  /* jacobian */

  modelica_boolean solved;             /* true if solved in current step */
  modelica_boolean failed;             /* true if failed while last try with lapack */

  modelica_boolean logActive;          /* Specifies whether LOG_XXX should print for this system.
                                          false if `-lv_system` is specified but equationIndex is not in the list, else true */

  /* statistics */
  unsigned long numberOfCall;          /* number of solving calls of this system */
  unsigned long numberOfFailures;      /* number of times solving calls of this system failed */
  unsigned long numberOfJEval;         /* number of jacobian evaluations of this system */
  double totalTime;                    /* save the totalTime */
  rtclock_t totalTimeClock;            /* time clock for the totalTime */
  double jacobianTime;                 /* save the time to calculate jacobians */
} LINEAR_SYSTEM_DATA;

/* The functions of a linear system in the generated code; the runtime takes
 * the other fields from the init file. */
typedef struct LINEAR_SYSTEM_FUNCTIONS
{
  void (*setA)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData);
  void (*setb)(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData);
  jacobianColumn_func_ptr analyticalJacobianColumn;
  initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian;
  void (*residualFunc)(RESIDUAL_USERDATA* userData, const double* x, double* res, const int* flag);
  int (*strictTearingFunctionCall)(DATA* data, threadData_t* threadData);
  int (*checkConstraints)(DATA* data, threadData_t* threadData);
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
  void (*solveContinuousPart)(void* data);

  void (*updateIterationExps)(void* data);

  modelica_boolean** iterationVarsPtr;
  modelica_boolean** iterationPreVarsPtr;
  void *solverData;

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

  VAR_INFO* A;
  modelica_integer* rowPivot;
  modelica_integer* colPivot;
  modelica_real* J;

  VAR_INFO** states;
  VAR_INFO** statescandidates;

  /* if analyticalJacobianColumn != NULL analyticalJacobian is available and
   * can be produced with the help of analyticalJacobianColumnn function pointer
   * which is a generic column of the jacobian matrix. (see JACOBIAN)
   *
   * if analyticalJacobianColumn == NULL no analyticalJacobian is available
   */
  jacobianColumn_func_ptr analyticalJacobianColumn;
  initialAnalyticalJacobian_func_ptr initialAnalyticalJacobian;
  modelica_integer jacobianIndex;
} STATE_SET_DATA;
#else
typedef void* STATE_SET_DATA;
#endif

typedef struct DAEMODE_DATA
{
  long nResidualVars;                  /* number of dae residual variables */
  long nAlgebraicDAEVars;              /* number of algebraic variables */
  long nAuxiliaryVars;                 /* number of algebraic variables */
  modelica_real* residualVars;         /* workspace for the residual variables */
  modelica_real* auxiliaryVars;        /* workspace for the auxiliary variables */
  SPARSE_PATTERN* sparsePattern;       /* daeMode sparse pattern */
  int (*evaluateDAEResiduals)(DATA*, threadData_t*, int); /* function to evaluate dynamic equations for DAE solver */
  int *algIndexes;                     /* index of the algebraic DAE variable in original order */
  void *solverData;                    /* the DAE solver, for its event update */
} DAEMODE_DATA;

typedef struct MODEL_DATA_XML
{
  const char *fileName;
  const char *infoXMLData;
  size_t modelInfoXmlLength;
  long nFunctions;
  long nEquations;
  long nProfileBlocks;
  FUNCTION_INFO *functionNames;        /* lazy loading; read from file if it is NULL when accessed */
  EQUATION_INFO *equationInfo;         /* lazy loading; read from file if it is NULL when accessed */
} MODEL_DATA_XML;

typedef struct MODEL_DATA
{
  STATIC_REAL_DATA* realVarsData;      /* states + derived states + algs + (constrainsVars+FinalconstrainsVars) + discrete */
  STATIC_INTEGER_DATA* integerVarsData;
  STATIC_BOOLEAN_DATA* booleanVarsData;
  STATIC_STRING_DATA* stringVarsData;

  STATIC_REAL_DATA* realParameterData;
  STATIC_INTEGER_DATA* integerParameterData;
  STATIC_BOOLEAN_DATA* booleanParameterData;
  STATIC_STRING_DATA* stringParameterData;

  DATA_REAL_ALIAS* realAlias;
  DATA_INTEGER_ALIAS* integerAlias;
  DATA_BOOLEAN_ALIAS* booleanAlias;
  DATA_STRING_ALIAS* stringAlias;

  STATIC_REAL_DATA* realSensitivityData;

  MODEL_DATA_XML modelDataXml;         /* TODO: Rename me? */

  const char* modelName;
  const char* modelFilePrefix;
  const char* modelFileName;           /* model file name*/
  char* resultFileName;                /* default is <modelFilePrefix>_res.mat, but it can be overriden using -r=<resultFilename> */
  const char* modelDir;
  const char* modelGUID;
  char* resourcesDir;                   /* Resources directory, only set for FMUs */
  modelica_boolean runTestsuite;       /* true if this model was generated during testing */

  int linearizationDumpLanguage;        /* default is 0-modelica, options: 1-matlab, 2-julia, 3-pythong */
  modelica_boolean create_linearmodel;  /* true if model gets linearized */

  long nSamples;                       /* number of different sample-calls */
  SAMPLE_INFO* samplesInfo;            /* array containing each sample-call */

  long nBaseClocks;                    /* total number of base-clocks*/

  /* Number of un-scalrarized variables (arrays count as one variable) */
  long nStatesArray;            /* Number of array + scalar state variables */
  long nVariablesRealArray;     /* Number of array + scalar real variables: states + state derivatives + real algebraic variables */
  long nDiscreteRealArray;      /* Number of array + scalar real discrete variables */
  long nVariablesIntegerArray;  /* Number of array + scalar integer variables */
  long nVariablesBooleanArray;  /* Number of array + scalar boolean variables */
  long nVariablesStringArray;   /* Number of array + scalar string variables */

  long nParametersRealArray;    /* Number of array + scalar real parameters */
  long nParametersIntegerArray; /* Number of array + scalar integer parameters */
  long nParametersBooleanArray; /* Number of array + scalar boolean parameters */
  long nParametersStringArray;  /* Number of array + scalar string parameters */

  long nAliasRealArray;         /* Number of array + scalar real alias variables */
  long nAliasIntegerArray;      /* Number of array + scalar integer alias variables */
  long nAliasBooleanArray;      /* Number of array + scalar boolean alias variables */
  long nAliasStringArray;       /* Number of array + scalar string alias variables */
  // TODO: array handling for input and output vars missing

  /* Number of scalarized variables (arrays are flatten to scalar elements.) */
  long nStates;                 /* Number of state variables*/
  long nVariablesReal;          /* Number of real variables: states + state derivatives + real algebraic variables + real discrete variables */
  long nVariablesInteger;       /* Number of integer variables */
  long nVariablesBoolean;       /* Number of boolean variables */
  long nVariablesString;        /* Number of string variables */

  long nParametersReal;         /* Number of real parameters */
  long nParametersInteger;      /* Number of integer parameters */
  long nParametersBoolean;      /* Number of boolean parameters */
  long nParametersString;       /* Number of string parameters */

  long nInputVars;              /* Number of input variables */
  long nOutputVars;             /* Number of output variables */

  long nAliasReal;              /* Number of real alias variables */
  long nAliasInteger;           /* Number of integer alias variables */
  long nAliasBoolean;           /* Number of boolean alias variables */
  long nAliasString;            /* Number of string alias variables */

  EVAL_DAG* dag;                        /* dependency of functionODE */

  long nZeroCrossings;
  long nRelations;
  long nMathEvents;                    /* number of math triggering functions e.g. cail, floor, integer */
  long nDelayExpressions;
  long nSpatialDistributions;          /* Number of different spatialDistribution-calls. */
  long nExtObjs;
  long nMixedSystems;
  long nLinearSystems;
  long nNonLinearSystems;
  long nStateSets;
  long nInlineVars;                    /* number of additional variables for the inline solver */
  long nOptimizeConstraints;           /* number of additional variables for constraint in dynamic optimization */
  long nOptimizeFinalConstraints;      /* number of additional variables for final constraint in dynamic optimization */

  long nJacobians;

  long nSensitivityVars;
  long nSensitivityParamVars;
  long nSetcVars;
  long ndataReconVars;
  long nSetbVars;
  long nRelatedBoundaryConditions;

  size_t nEnumerationTypes;
  ENUMERATION_TYPE *enumerationTypes;  /* of the enumeration variables, from the init file */
  const long *discreteChangeRanges;    /* what checkForDiscreteChanges compares, see SimCodeCodegenUtil.discreteChangeRanges */
  struct STATIC_MODEL_DATA *staticData; /* from the init file, see readStaticModelData */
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
  const char* solverMethod;       /**< Integration method to solve differential equations in clocked discretized continuous-time partition */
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

  SUBCLOCK_DATA* subClocks;       /**< Array with sub-clocks */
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

  DOUBLE_ENDED_LIST* transportedQuantity;
  DOUBLE_ENDED_LIST* storedEvents;
  int lastStoredEventValue;

  unsigned long nWarningsRemovedEvents;
  unsigned long nWarningsOutputEvents;
  modelica_boolean needsHistory;
} SPATIAL_DISTRIBUTION_DATA;

typedef struct SIMULATION_INFO
{
  modelica_real startTime;             /* Start time of the simulation */
  modelica_real stopTime;              /* Stop time of the simulation */
  int useStopTime;
  modelica_integer numSteps;
  modelica_real stepSize;              /* FIXME what is this? The integrator's current step size */
  modelica_real minStepSize;           /* defines the minimal step size */
  modelica_real tolerance;
  const char *solverMethod;
  const char *outputFormat;           /* Output format: "mat", "csv", "plt", "empty" */
  const char *variableFilter;

  double loggingTimeRecord[2];         /* Time interval in which logging is active. Only used if useLoggingTime=1 */
  int useLoggingTime;                  /* 0 if logging is currently disabled, 1 if enabled */
  unsigned long maxWarnDisplays;       /* Maximum number repeating warnings are displayed */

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
  modelica_boolean skipStartEquations; /* global homotopy after lambda=0: keep the iterated start values */

  /* indicators for simulations state */
  modelica_boolean initial;            /* true during initialization */
  modelica_boolean terminal;           /* true at the end of the simulation */
  modelica_boolean discreteCall;       /* true for a discrete step */
  modelica_boolean needToIterate;      /* true if reinit has been activated, iteration about the system is needed */
  modelica_boolean discreteStateChanged; /* true if the last updateDiscreteSystem moved a discrete variable or a relation */
  modelica_boolean simulationSuccess;  /* =0 the simulation run successful, otherwise an error code is set */ // FIXME why is this a boolean?
  modelica_boolean sampleActivated;    /* true if a sample expresion is going to be actived */
  modelica_boolean solveContinuous;    /* true during continuous integration to avoid zero-crossings jumps */
  modelica_boolean noThrowDivZero;     /* true if solving nonlinear system to avoid THROW for division by zero */
  modelica_boolean noThrowAsserts;     /* true if asserts can be ignored, e.g. when searching for an event location */
  modelica_boolean needToReThrow;      /* true if an ignored asserts was found, and may need to be rethrown */
  modelica_boolean holdWarnings;       /* 1 if warnings wait for the accepted point, 2 if a warning waits */

  double solverSteps;                  /* Number of integration steps so far for writing to the result file */ // FIXME why is this not an integer?

  void** extObjs;                      /* External objects */

  double nextSampleEvent;              /* point in time of next sample-call */
  double *nextSampleTimes;             /* array of next sample time */ // TODO ringbuffer
  modelica_boolean *samples;           /* array of the current value for all sample-calls */

  BASECLOCK_DATA *baseClocks;          /* Containing simulation data for clocks. E.g interval and next evaluation time */
  LIST* intvlTimers;                   /* Sorted list with next actiavtion time for each base-clock partition. */

  SPATIAL_DISTRIBUTION_DATA* spatialDistributionData;     /* Array of spatialDistribution data */

  modelica_real* zeroCrossings;
  modelica_real* zeroCrossingsPre;
  modelica_real* zeroCrossingsBackup;  /* used by bisection in event.c */
  modelica_boolean* relations;
  modelica_boolean* relationsPre;
  modelica_boolean* storedRelations;   /* this array contains a copy of relations each time the event iteration starts */
  modelica_boolean* relationsSettled;  /* value of a relation whose operands left the hysteresis band since it last switched; -1 if none, -2 after an exact switch in the current event */
  modelica_boolean* relationsOutside;  /* value on whose side the operands were outside the band at the last marked zero-crossing evaluation, else -1 */
  modelica_boolean markRelationsOutside; /* true while the zero crossings are evaluated at a point that may be accepted */
  modelica_real* mathEventsValuePre;
  long* zeroCrossingIndex;             /* := {0, 1, 2, ..., data->modelData->nZeroCrossings-1}; pointer for a list events at event instants */
  modelica_real* states_left;          /* work array for findRoot in event.c */
  modelica_real* states_right;         /* work array for findRoot in event.c */

  /* Index maps: arr_idx -> start_idx
   * Maps index from modelData-><Type>VarsData (array + scalar variables) to
   * start index in simulationData-><Type>Vars (scalarized version).
   */

  size_t* realVarsIndex;    /**< Maps real array/scalar variables to start indices in scalarized version */
  size_t* integerVarsIndex;
  size_t* booleanVarsIndex;
  size_t* stringVarsIndex;

  /* adaptive eval of functionODE */
  EVAL_SELECTION* evalSelection;        /* selection for functionODE (don't allocate, only point to other selection) */

  size_t* realParamsIndex;
  size_t* integerParamsIndex;
  size_t* booleanParamsIndex;
  size_t* stringParamsIndex;

  size_t* realAliasIndex;
  size_t* integerAliasIndex;
  size_t* booleanAliasIndex;
  size_t* stringAliasIndex;

  /* Reverse index maps: scalar_idx -> array_idx
   * Maps index from simulationData-><Type>Vars (scalarized version) to
   * index in modelData-><Type>VarsData (array + scalar variables).
   */
  array_index_t* realVarsReverseIndex;
  array_index_t* integerVarsReverseIndex;
  array_index_t* booleanVarsReverseIndex;
  array_index_t* stringVarsReverseIndex;

  array_index_t* realParamsReverseIndex;
  array_index_t* integerParamsReverseIndex;
  array_index_t* booleanParamsReverseIndex;
  array_index_t* stringParamsReverseIndex;

  array_index_t* realAliasReverseIndex;
  array_index_t* integerAliasReverseIndex;
  array_index_t* booleanAliasReverseIndex;
  array_index_t* stringAliasReverseIndex;

  /* old vars for event handling */
  modelica_real timeValueOld;
  modelica_real* realVarsOld;
  modelica_integer* integerVarsOld;
  modelica_boolean* booleanVarsOld;
  modelica_string* stringVarsOld;

  modelica_real* realVarsPre;
  modelica_integer* integerVarsPre;
  modelica_boolean* booleanVarsPre;
  modelica_string* stringVarsPre;

  modelica_real* realParameter;
  modelica_integer* integerParameter;
  modelica_boolean* booleanParameter;
  modelica_string* stringParameter;

  modelica_real* inputVars;
  modelica_real* outputVars;
  modelica_real* setcVars;
  modelica_real* datainputVars;
  modelica_real* setbVars;

  EXTERNAL_INPUT external_input;

  modelica_real* sensitivityMatrix;    /* used by integrator for sensitivity mode */
  int* sensitivityParList;             /* used by integrator for sensitivity mode */

  JACOBIAN* analyticJacobians;          // TODO Only store information for Jacobian used by integrator here
  JACOBIAN* odeJacobian;                /* Symbolic ODE Jacobian selected by the integrator (forward A or adjoint ADJ).
                                           Set by initSymbolicOdeJacobian(), NULL before. Not owned. */

  NONLINEAR_SYSTEM_DATA* nonlinearSystemData; /* Array of non-linear systems */

  LINEAR_SYSTEM_DATA* linearSystemData;       /* Array of linear systems */

  MIXED_SYSTEM_DATA* mixedSystemData;

  STATE_SET_DATA* stateSetData;

  DAEMODE_DATA* daeModeData;

  void* backupSolverData;              /* Used for generic Runge-Kutta methods to get access to some solver details inside callbacks */

  /* delay vars */
  RINGBUFFER **delayStructure;         /* Array of ring buffers for delay expressions */
  const char *OPENMODELICAHOME;

  CHATTERING_INFO chatteringInfo;
  CALL_STATISTICS callStatistics;      /* used to store the number of function evaluations */
} SIMULATION_INFO;

/* collects all dynamic model data like the variable-values */
typedef struct SIMULATION_DATA
{
  modelica_real timeValue;

  modelica_real* realVars;
  modelica_integer* integerVars;
  modelica_boolean* booleanVars;
  modelica_string* stringVars;

  modelica_real* inlineVars;           /* needed for the inline solver */

} SIMULATION_DATA;

#if !defined(OMC_MINIMAL_RUNTIME)
typedef struct {
  int enabled;
  double scaling;
  double time;
  rtclock_t clock;
  int64_t maxLate;
} real_time_sync_t;
#endif

/* top-level struct to collect dynamic and static model data */
typedef struct DATA
{
  RINGBUFFER* simulationData;          /* RINGBUFFER of SIMULATION_DATA */
  SIMULATION_DATA **localData;
  MODEL_DATA *modelData;               /* static stuff */
  SIMULATION_INFO *simulationInfo;
  struct OpenModelicaGeneratedFunctionCallbacks *callback;
#if !defined(OMC_MINIMAL_RUNTIME)
  void *embeddedServerState;           /* Variable sent around controlling the state of the embedded server */
  real_time_sync_t real_time_sync;
#endif
} DATA;

#include "openmodelica_func.h"

#endif
