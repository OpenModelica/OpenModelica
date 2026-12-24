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

/*! File jacobian_util.c
 */

#include <stdint.h>
#include "jacobian_util.h"
#include "simulation_input.h"

#include <string.h>

#include "options.h"
#include "../util/omc_file.h"
#include "eval_dep.h"
#include "jacobian_colpack.h"


/**
 * @brief Initialize analytic jacobian.
 *
 * Jacobian has to be allocatd already.
 *
 * @param jacobian                  Jacobian to initialized.
 * @param sizeCols                  Number of columns of Jacobian.
 * @param sizeRows                  Number of rows of Jacobian.
 * @param sizeTmpVars               Size of tmp vars array.
 * @param isAdjoint                 Non-zero if Jacobian is adjoint.
 * @param constantEqns              Function pointer for constant equations of Jacobian.
 *                                  NULL if not available.
 * @param sparsePattern             Pointer to sparsity pattern of Jacobian.
 */
void initJacobian(JACOBIAN* jacobian, unsigned int sizeCols, unsigned int sizeRows, unsigned int sizeTmpVars, EVAL_DAG* dag, jacobianColumn_func_ptr evalColumn, jacobianColumn_func_ptr constantEqns, SPARSE_PATTERN* sparsePattern, modelica_boolean isAdjoint)
{
  /* Deterministic baseline for all constructor paths. */
  jacobian->sizeCols = sizeCols;
  jacobian->sizeRows = sizeRows;
  jacobian->sizeTmpVars = 0;
  jacobian->sizeTmpVarsAdj = 0;

  jacobian->sparsePattern = NULL;
  jacobian->sparsePatternT = NULL;

  jacobian->seedVars = NULL;
  jacobian->tmpVars = NULL;
  jacobian->resultVars = NULL;

  jacobian->seedVarsAdj = NULL;
  jacobian->tmpVarsAdj = NULL;
  jacobian->resultVarsAdj = NULL;

  jacobian->dag = NULL;
  jacobian->dagT = NULL;
  jacobian->evalSelectionCol = NULL;
  jacobian->evalSelectionRow = NULL;
  jacobian->evalColumn = NULL;
  jacobian->evalRow = NULL;
  jacobian->constColEqns = NULL;
  jacobian->constRowEqns = NULL;

  jacobian->dae_cj = 0;
  jacobian->recoverMask = NULL;
  jacobian->csrToCscMap = NULL;

  if (isAdjoint) {
    jacobian->seedVarsAdj = (modelica_real*) calloc(sizeRows, sizeof(modelica_real));
    jacobian->resultVarsAdj = (modelica_real*) calloc(sizeCols, sizeof(modelica_real));
    jacobian->sizeTmpVarsAdj = sizeTmpVars;
    jacobian->tmpVarsAdj = (modelica_real*) calloc(sizeTmpVars, sizeof(modelica_real));
    // no dagT is computed yet
    jacobian->evalRow = evalColumn;
    jacobian->constRowEqns = constantEqns;
    jacobian->sparsePatternT = sparsePattern;
  } else {
    jacobian->seedVars = (modelica_real*) calloc(sizeCols, sizeof(modelica_real));
    jacobian->resultVars = (modelica_real*) calloc(sizeRows, sizeof(modelica_real));
    jacobian->sizeTmpVars = sizeTmpVars;
    jacobian->tmpVars = (modelica_real*) calloc(sizeTmpVars, sizeof(modelica_real));
    jacobian->dag = dag;
    jacobian->evalColumn = evalColumn;
    jacobian->constColEqns = constantEqns;
    jacobian->sparsePattern = sparsePattern;
  }
}


/**
 * @brief Copy analytic Jacobian.
 *
 * Sparsity pattern and DAG are not copied, only their pointers.
 *
 * @param source                  Jacobian that should be copied.
 * @return JACOBIAN*              Copy of source.
 */
JACOBIAN* copyJacobian(JACOBIAN* source)
{
  // what if its bidirectional?
  const modelica_boolean isAdjoint = (source->evalColumn == NULL && source->evalRow != NULL);
  JACOBIAN* jacobian = (JACOBIAN*) malloc(sizeof(JACOBIAN));
  initJacobian(jacobian,
    source->sizeCols,
    source->sizeRows,
    isAdjoint ? source->sizeTmpVarsAdj : source->sizeTmpVars,
    source->dag,
    isAdjoint ? source->evalRow : source->evalColumn,
    isAdjoint ? source->constRowEqns : source->constColEqns,
    isAdjoint ? source->sparsePatternT : source->sparsePattern,
    isAdjoint);

  jacobian->recoverMask = source->recoverMask;
  jacobian->csrToCscMap = source->csrToCscMap;
  return jacobian;
}

/**
 * @brief Free memory of analytic Jacobian.
 *
 * Also frees sparse pattern.
 *
 * @param jac   Pointer to Jacobian.
 */
void freeJacobian(JACOBIAN *jac)
{
  if (jac) {
    free(jac->seedVars); jac->seedVars = NULL;
    free(jac->tmpVars); jac->tmpVars = NULL;
    free(jac->resultVars); jac->resultVars = NULL;
    free(jac->seedVarsAdj); jac->seedVarsAdj = NULL;
    free(jac->tmpVarsAdj); jac->tmpVarsAdj = NULL;
    free(jac->resultVarsAdj); jac->resultVarsAdj = NULL;
    freeSparsePattern(jac->sparsePattern); jac->sparsePattern = NULL;
    freeSparsePattern(jac->sparsePatternT); jac->sparsePatternT = NULL;
    freeEvalDAG(jac->dag); jac->dag = NULL;
    freeEvalDAG(jac->dagT); jac->dagT = NULL;
    freeEvalSelection(jac->evalSelectionCol); jac->evalSelectionCol = NULL;
    freeEvalSelection(jac->evalSelectionRow); jac->evalSelectionRow = NULL;
    free(jac->recoverMask); jac->recoverMask = NULL;
    free(jac->csrToCscMap); jac->csrToCscMap = NULL;
  }
}

/**
 * @brief Free memory of analytic Jacobian.
 *
 * Does not free sparsity pattern and DAG.
 * Call this for Jacobians that were copied from another Jacobian.
 *
 * @param jac   Pointer to Jacobian.
 */
void freeJacobianCopy(JACOBIAN *jac)
{
  if (jac) {
    free(jac->seedVars);
    free(jac->tmpVars);
    free(jac->resultVars);
    free(jac->seedVarsAdj);
    free(jac->tmpVarsAdj);
    free(jac->resultVarsAdj);
    freeEvalSelection(jac->evalSelectionCol);
    freeEvalSelection(jac->evalSelectionRow);
    free(jac);
  }
}

static void transferAdjointJacobianToUnifiedStorage(JACOBIAN* forwardJacobian, JACOBIAN* adjointJacobian)
{
  /* Ownership transfer (move semantics): adopt row-side storage in forward,
   * then detach source ownership before freeing source container. */
  assertStreamReturn(NULL, forwardJacobian, , "forwardJacobian is NULL");
  assertStreamReturn(NULL, adjointJacobian, , "adjointJacobian is NULL");
  assertStreamReturn(NULL, forwardJacobian->seedVarsAdj == NULL, , "forwardJacobian->seedVarsAdj is already set");
  assertStreamReturn(NULL, forwardJacobian->tmpVarsAdj == NULL, , "forwardJacobian->tmpVarsAdj is already set");
  assertStreamReturn(NULL, forwardJacobian->resultVarsAdj == NULL, , "forwardJacobian->resultVarsAdj is already set");
  assertStreamReturn(NULL, forwardJacobian->sparsePatternT == NULL, , "forwardJacobian->sparsePatternT is already set");
  assertStreamReturn(NULL, forwardJacobian->dagT == NULL, , "forwardJacobian->dagT is already set");
  assertStreamReturn(NULL, forwardJacobian->evalSelectionRow == NULL, , "forwardJacobian->evalSelectionRow is already set");
  assertStreamReturn(NULL, forwardJacobian->evalRow == NULL, , "forwardJacobian->evalRow is already set");
  assertStreamReturn(NULL, forwardJacobian->constRowEqns == NULL, , "forwardJacobian->constRowEqns is already set");

  forwardJacobian->sizeTmpVarsAdj = adjointJacobian->sizeTmpVarsAdj;
  forwardJacobian->sparsePatternT = adjointJacobian->sparsePatternT;
  forwardJacobian->seedVarsAdj = adjointJacobian->seedVarsAdj;
  forwardJacobian->tmpVarsAdj = adjointJacobian->tmpVarsAdj;
  forwardJacobian->resultVarsAdj = adjointJacobian->resultVarsAdj;
  forwardJacobian->dagT = adjointJacobian->dagT;
  forwardJacobian->evalSelectionRow = adjointJacobian->evalSelectionRow;
  forwardJacobian->evalRow = adjointJacobian->evalRow;
  forwardJacobian->constRowEqns = adjointJacobian->constRowEqns;

  adjointJacobian->sizeTmpVarsAdj = 0;
  adjointJacobian->sparsePatternT = NULL;
  adjointJacobian->sparsePattern = NULL;
  adjointJacobian->seedVarsAdj = NULL;
  adjointJacobian->tmpVarsAdj = NULL;
  adjointJacobian->resultVarsAdj = NULL;
  adjointJacobian->dagT = NULL;
  adjointJacobian->evalSelectionRow = NULL;
  adjointJacobian->evalRow = NULL;
  adjointJacobian->constRowEqns = NULL;
  freeJacobian(adjointJacobian);
}

/**
 * @brief Row-wise Jacobian evaluation.
 *
 * Assumptions:
 *  - jacobian->evalColumn evaluates a row-direction seed (i.e., is a row evaluator)
 *  - sparsePattern is in CSR format:
 *      leadindex: sizeRows + 1 (row pointers)
 *      index:     nnz (column indices)
 *  - colorCols encodes row coloring (1-based color ids)
 *
 * Output:
 *  - If isDense == false: jac is nnz-sized buffer aligned with CSR index order.
 *  - If isDense == true:  jac is dense column-major buffer of size sizeRows*sizeCols
 *                         with J(row, col) stored at jac[col*sizeRows + row].
 */
void evalJacobianRow(DATA* data, threadData_t *threadData,
                     JACOBIAN* jacobian, JACOBIAN* parentJacobian,
                     modelica_real* jac, modelica_boolean isDense)
{
  int color, row, col, nz;
  const SPARSE_PATTERN* sp = jacobian->sparsePatternT;
  const unsigned int nRows = jacobian->sizeRows;
  const unsigned int nCols = jacobian->sizeCols;

  if (!sp || !jacobian->seedVarsAdj || !jacobian->tmpVarsAdj || !jacobian->resultVarsAdj) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "cannot perform row-wise evaluation without fully initialized adjoint storage.\n");
    return;
  }

  if (!jacobian->evalRow) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "cannot perform row-wise evaluation without adjoint derivatives available.\n");
    return;
  }

  /* evaluate constant equations of Jacobian (if any) */
  if (jacobian->constRowEqns) {
    jacobian->constRowEqns(data, threadData, jacobian, parentJacobian);
  }

  /* memset to zero for dense, since solvers might destroy "hard zeros" */
  if (isDense) {
    memset(jac, 0, nRows * nCols * sizeof(modelica_real));
  }

  /* Ensure seeds are zeroed before use (row seeds) */
  memset(jacobian->seedVarsAdj, 0, nRows * sizeof(modelica_real));

  if (!isDense && !getJacobianCscPattern(jacobian)) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "cannot perform sparse row-wise evaluation without a CSC pattern.\n");
    return;
  }

  /* evaluate Jacobian row-wise using row-coloring */
  for (color = 0; color < (int)sp->maxColors; color++) {
    /* activate seed variable(s) for the corresponding color (rows) */
    for (row = 0; row < (int)nRows; row++) {
      if ((int)sp->colorCols[row] - 1 == color) {
        jacobian->seedVarsAdj[row] = 1.0;
      }
    }

    /* evaluate all active rows at once (evalColumn acts as evalRow here) */
    jacobian->evalRow(data, threadData, jacobian, parentJacobian);

    /* scatter results */
    for (row = 0; row < (int)nRows; row++) {
      if ((int)sp->colorCols[row] - 1 == color) {
        for (nz = sp->leadindex[row]; nz < (int)sp->leadindex[row + 1]; nz++) {
          col = sp->index[nz];
          if (!isDense) {
            jac[jacobian->csrToCscMap[nz]] = jacobian->resultVarsAdj[col];
          } else {
            /* dense case */
            jac[col * nRows + row] = jacobian->resultVarsAdj[col];
          }
        }
        /* de-activate seed variable for the corresponding color (row) */
        jacobian->seedVarsAdj[row] = 0.0;
      }
    }

    /* Row evaluators accumulate adjoints; reset between colors. */
    memset(jacobian->resultVarsAdj, 0, nCols * sizeof(modelica_real));
    memset(jacobian->tmpVarsAdj, 0, jacobian->sizeTmpVarsAdj * sizeof(modelica_real));
  }
}

/*! \fn evalJacobian
 *
 *  compute entries of Jacobian in sparse CSC or dense format
 *  uses coloring (sparsePattern non NULL)
 *
 *  \param [ref] [data]
 *  \param [ref] [threadData]
 *  \param [ref] [jacobian]        Pointer to Jacobian
 *  \param [ref] [parentJacobian]  Pointer to parent Jacobian
 *  \param [out] [jac]             Output buffer, size nnz (sparse) or #rows * #cols (dense), non zero-initialized
 *  \param [ref] [isDense]         Flag to set dense / sparse output
 */
void evalJacobian(DATA* data, threadData_t *threadData, JACOBIAN* jacobian, JACOBIAN* parentJacobian, modelica_real* jac, modelica_boolean isDense)
{
  int color, column, row, nz;
  const SPARSE_PATTERN* sp = jacobian->sparsePattern;

  /* Dispatch to bidirectional evaluation if applicable */
  if (jacobian->evalColumn && jacobian->evalRow) {
    evalJacobianBidirectional(data, threadData, jacobian, parentJacobian, jac, isDense);
    return;
  }

  if (jacobian->evalRow) {
    evalJacobianRow(data, threadData, jacobian, parentJacobian, jac, isDense);
    return;
  }

  /* evaluate constant equations of Jacobian */
  if (jacobian->constColEqns) {
    jacobian->constColEqns(data, threadData, jacobian, parentJacobian);
  }

  /* Dense buffer callers use two different conventions:
   *  - NLS/torn-system solvers (nonlinearSolverNewton.c etc.) allocate a square
   *    sizeCols x sizeCols buffer, since sizeRows can exceed sizeCols with
   *    auxiliary residual rows beyond the NLS size that are not part of the
   *    square system to solve.
   *  - Genuinely rectangular Jacobians (e.g. state-selection candidate
   *    matrices in stateset.c, where sizeCols > sizeRows is normal, not an
   *    "auxiliary rows" case) allocate exactly sizeRows * sizeCols.
   * min(sizeRows, sizeCols) as the stride is correct for both: it equals
   * sizeCols in the NLS case (matching its square buffer) and sizeRows in the
   * rectangular case (matching its exact buffer, with every column still
   * written since column is only ever bounded by sizeCols, never clamped). */
  const int denseRows = jacobian->sizeRows < jacobian->sizeCols ? jacobian->sizeRows : jacobian->sizeCols;

  if (isDense) {
    memset(jac, 0, (size_t)denseRows * jacobian->sizeCols * sizeof(modelica_real));
  }

  if (!sp) return; /* no sparsity pattern; Jacobian entries cannot be filled */

  /* no column equations: every derivative in the pattern is zero */
  if (!jacobian->evalColumn) {
    if (!isDense) {
      memset(jac, 0, sp->nnz * sizeof(modelica_real));
    }
    return;
  }

  /* evaluate Jacobian */
  for (color = 0; color < sp->maxColors; color++) {
    /* activate seed variable for the corresponding color */
    for (column = 0; column < jacobian->sizeCols; column++)
      if (sp->colorCols[column]-1 == color)
        jacobian->seedVars[column] = 1.0;

    /* evaluate Jacobian column */
    jacobian->evalColumn(data, threadData, jacobian, parentJacobian);
    // increaseJacContext(data); // should this be added as is done in ida_solver.c?

    for (column = 0; column < jacobian->sizeCols; column++) {
      if (sp->colorCols[column]-1 == color) {
        for (nz = sp->leadindex[column]; nz < sp->leadindex[column+1]; nz++) {
          row = sp->index[nz];
          if (!isDense) {
            /* sparse case */
            jac[nz] = jacobian->resultVars[row]; //* solverData->xScaling[j];
          }
          else if (row < denseRows) {
            /* dense case: column-major, denseRows rows per column.
             * Skip auxiliary rows (row >= denseRows) that lie outside the NLS matrix
             * (only relevant when sizeRows > sizeCols; never true for rectangular
             * Jacobians where denseRows == sizeRows). */
            jac[column * denseRows + row] = jacobian->resultVars[row];
          }
        }
        /* de-activate seed variable for the corresponding color */
        jacobian->seedVars[column] = 0.0;
      }
    }
  }
}

void debugPrintSparsePattern(const SPARSE_PATTERN* sp) {
  if (!sp) {
    printf("SPARSE_PATTERN: (NULL)\n");
    return;
  }

  printf("=== SPARSE_PATTERN ===\n");
  printf("nnz:       %u\n", sp->nnz);
  printf("sizeCols:  %u\n", sp->sizeCols);
  printf("maxColors: %u\n", sp->maxColors);

  /* Print leadindex array (Length: sizeCols + 1) */
  printf("leadindex: ");
  if (sp->leadindex) {
    printf("[");
    for (unsigned int i = 0; i <= sp->sizeCols; i++) {
      printf("%u%s", sp->leadindex[i], (i < sp->sizeCols) ? ", " : "");
    }
    printf("]\n");
} else {
    printf("(NULL)\n");
  }

  /* Print index array (Length: nnz) */
  printf("index:     ");
  if (sp->index) {
    printf("[");
    for (unsigned int i = 0; i < sp->nnz; i++) {
      printf("%u%s", sp->index[i], (i < sp->nnz - 1) ? ", " : "");
    }
    printf("]\n");
  } else {
    printf("(NULL)\n");
  }

  /* Print colorCols array (Length: sizeCols) */
  printf("colorCols: ");
  if (sp->colorCols) {
    printf("[");
    for (unsigned int i = 0; i < sp->sizeCols; i++) {
      printf("%u%s", sp->colorCols[i], (i < sp->sizeCols - 1) ? ", " : "");
    }
    printf("]\n");
  } else {
    printf("(NULL)\n");
  }
  printf("======================\n");
}

/**
 * @brief Distance-two star bicoloring of a sparsity pattern for bidirectional
 *        (forward + adjoint) Jacobian evaluation.
 *
 * Jointly colors columns and rows of the SAME underlying sparsity pattern
 * using ColPack's star bicoloring, so that -- together with the recover
 * masks built in initBidirectionalRecovery() -- every nonzero is guaranteed
 * to be recoverable from either the forward (column) or the adjoint (row)
 * evaluation, typically with fewer total colors than coloring both
 * directions independently.
 *
 * Unlike computeColumnColoring()/computeRowColoring(), this has no naive
 * fallback when ColPack is unavailable: independently coloring each side
 * (e.g. by calling computeColumnColoring() and computeRowColoring()
 * separately) does not guarantee every nonzero is recoverable from either
 * direction, so it would silently produce an incomplete/wrong Jacobian
 * rather than merely a slower one. Callers must treat FALSE as "bidirectional
 * evaluation unavailable" and fall back to a single-direction Jacobian
 * instead -- which is exactly what initSymbolicOdeJacobian() already does
 * when the bidirectional path can't be set up.
 *
 * @param fwdSp   Forward CSC pattern (leadindex, index, colorCols already
 *                allocated); receives the column coloring on success.
 * @param rowSp   Adjoint CSR pattern (leadindex, index, colorCols already
 *                allocated) of the same matrix; receives the row coloring
 *                on success.
 * @param nRows   Number of rows of the Jacobian.
 * @param nCols   Number of columns of the Jacobian.
 * @return modelica_boolean  TRUE if a star bicoloring was computed (fwdSp and
 *                           rowSp updated), FALSE if ColPack is unavailable or
 *                           the algorithm failed (fwdSp and rowSp untouched).
 */
static int computeStarBicoloring(SPARSE_PATTERN* fwdSp, SPARSE_PATTERN* rowSp, unsigned int nRows, unsigned int nCols)
{
  if (!fwdSp || !fwdSp->colorCols || !rowSp || !rowSp->colorCols) return 1;

  if (nRows == 0 || nCols == 0) {
    fwdSp->maxColors = 0;
    rowSp->maxColors = 0;
    return 1;
  }


#if defined(OMC_HAVE_COLPACK)
  /* rowSp is already CSR (leadindex over rows, index = column indices),
   * exactly what computeColPackStarBicoloring expects as rowPtr/colIdx. */
  if (computeColPackStarBicoloring(
          nRows, nCols, rowSp->leadindex, rowSp->index,
          rowSp->colorCols, &rowSp->maxColors,
          fwdSp->colorCols, &fwdSp->maxColors) == 0) {
    return 1;
  }
#endif

  return 0;
}

/* forward declaration */
static void sortUniqueSparsePattern(SPARSE_PATTERN* sp, unsigned int nCols);

/**
 * @brief Initialize bidirectional recovery masks for star bicoloring.
 *
 * For each nonzero in forward (CSC) and adjoint (CSR) patterns, determines
 * whether the entry is recoverable from the respective direction.
 * Also computes CSR-to-CSC index mapping for sparse output.
 *
 * Must be called after both jacobians are fully initialized (patterns + colors)
 * and linked.
 *
 * @param jacobian    Jacobian with CSC pattern + column coloring.
 * @param threadData  Thread data for error reporting.
 * @return int  0 on success, 1 on failure (e.g., star bicoloring failed).
 */
static int initBidirectionalRecovery(JACOBIAN* jacobian, threadData_t *threadData)
{
  SPARSE_PATTERN* fwdsp = jacobian->sparsePattern;
  SPARSE_PATTERN* adjsp = jacobian->sparsePatternT;
  unsigned int nCols = jacobian->sizeCols;
  unsigned int nRows = jacobian->sizeRows;
  const unsigned int nnz = fwdsp->nnz;
  unsigned int j, i, nz, k, j2, i2;

  sortUniqueSparsePattern(fwdsp, nCols);
  sortUniqueSparsePattern(adjsp, nRows);

  if(computeStarBicoloring(fwdsp, adjsp, nRows, nCols) == 1) {
    // handle failure, e.g., print a warning or return
    errorStreamPrint(OMC_LOG_STDOUT, 0, "Failed to compute star bicoloring for bidirectional Jacobian recovery.\n");
    return 1;
  }

  // FIXME why do we need two recoverMasks here? Can we merge them (values 0b00,0b01,0b10,0b11)?
  jacobian->recoverMask = (unsigned char*) calloc(nnz, sizeof(unsigned char));
  jacobian->csrToCscMap = (unsigned int*) calloc(nnz, sizeof(unsigned int));

  /* Forward recoverMask: entry (i,j) is column-recoverable if j is the ONLY
   * column with its column color among all columns having a nonzero in row i. */
  // iterate over all columns
  for (j = 0; j < nCols; j++) {
    unsigned int cj = fwdsp->colorCols[j];
    // iterate over nonzeros (rows with nonzero) in this column via forward CSC pattern
    for (nz = fwdsp->leadindex[j]; nz < fwdsp->leadindex[j+1]; nz++) {
      i = fwdsp->index[nz]; // row index of current nonzero
      int unique = 1; // assume current column is unique for this nonzero until we find otherwise
      // check all other columns with nonzero in the same row i via adjoint CSR pattern
      for (k = adjsp->leadindex[i]; k < adjsp->leadindex[i+1]; k++) {
        j2 = adjsp->index[k]; // column index of nonzero in same row
        // check its a different column and has the same color, if so current column is not unique for this nonzero
        if (j2 != j && fwdsp->colorCols[j2] == cj) {
          unique = 0;
          break;
        }
      }
      // mark as unique (column-recoverable) or not
      // if unique, this nonzero can be recovered from forward evaluation when column j is seeded, otherwise it cannot and must be recovered from adjoint evaluation
      // if not unique, it gives a wrong value when recovered from forward evaluation and thus can not be written into result vector
      jacobian->recoverMask[nz] = (unsigned char)unique;
    }
  }

  /* Adjoint recoverMask: entry (i,j) is row-recoverable if i is the ONLY
   * row with its row color among all rows having a nonzero in column j. */
  // same logic as forward, but now iterate over rows and check uniqueness of row color among rows with nonzero in same column via forward pattern
  for (i = 0; i < nRows; i++) {
    unsigned int ri = adjsp->colorCols[i];
    for (nz = adjsp->leadindex[i]; nz < adjsp->leadindex[i+1]; nz++) {
      j = adjsp->index[nz];
      int unique = 1;
      for (k = fwdsp->leadindex[j]; k < fwdsp->leadindex[j+1]; k++) {
        i2 = fwdsp->index[k];
        if (i2 != i && adjsp->colorCols[i2] == ri) {
          unique = 0;
          break;
        }
      }
      jacobian->recoverMask[nz] |= (unsigned char)unique << 1;
    }
  }

  /* CSR-to-CSC mapping: for each adjoint CSR position (nonzero), find forward CSC position */
  // iterate over all rows
  for (i = 0; i < nRows; i++) {
    // iterate over all nonzeros in this row via adjoint CSR pattern
    for (nz = adjsp->leadindex[i]; nz < adjsp->leadindex[i+1]; nz++) {
      j = adjsp->index[nz]; // get column index of current nonzero
      jacobian->csrToCscMap[nz] = 0;
      // iterate over all nonzeros in this column via forward CSC pattern, so the nonzero rows
      for (k = fwdsp->leadindex[j]; k < fwdsp->leadindex[j+1]; k++) {
        // if row index matches, we found the same nonzero in forward pattern
        // and can record its position k for later indexing into forward result vector when recovering this nonzero from adjoint evaluation
        if (fwdsp->index[k] == i) {
          jacobian->csrToCscMap[nz] = k;
          break;
        }
      }
    }
  }
  return 0;
}

/**
 * @brief Evaluate Jacobian using bidirectional (star bicoloring) approach.
 *
 * Uses both forward (column) and adjoint (row) evaluations to recover all
 * nonzero entries with fewer total colors than unidirectional coloring.
 *
 * Dense output: column-major jac[col * nRows + row].
 * Sparse output: CSC-indexed jac[nz] matching forward sparse pattern.
 *
 * @param data            Runtime data struct.
 * @param threadData      Thread data for error handling.
 * @param jacobian        Jacobian.
 * @param parentJacobian  Parent Jacobian for nested use (can be NULL).
 * @param jac             Output buffer.
 * @param isDense         TRUE for dense, FALSE for sparse CSC.
 */
void evalJacobianBidirectional(DATA* data, threadData_t *threadData,
                               JACOBIAN* jacobian, JACOBIAN* parentJacobian,
                               modelica_real* jac, modelica_boolean isDense)
{
  const SPARSE_PATTERN* sp = jacobian->sparsePattern;
  const SPARSE_PATTERN* spT = jacobian->sparsePatternT;
  const int nRows = (int)jacobian->sizeRows;
  const int nCols = (int)jacobian->sizeCols;
  int color, column, row, nz, j;

  if (jacobian->constColEqns) jacobian->constColEqns(data, threadData, jacobian, parentJacobian);
  if (jacobian->constRowEqns) jacobian->constRowEqns(data, threadData, jacobian, parentJacobian);

  if (isDense) {
    memset(jac, 0, (size_t)nRows * (size_t)nCols * sizeof(modelica_real));
  }

  /* Column phase (forward mode, CSC + column coloring) */
  for (color = 0; color < (int)sp->maxColors; color++) {
    for (column = 0; column < nCols; column++)
      if ((int)sp->colorCols[column] - 1 == color)
        jacobian->seedVars[column] = 1.0;

    jacobian->evalColumn(data, threadData, jacobian, parentJacobian);

    for (column = 0; column < nCols; column++) {
      if ((int)sp->colorCols[column] - 1 == color) {
        for (nz = (int)sp->leadindex[column]; nz < (int)sp->leadindex[column + 1]; nz++) {
          if (jacobian->recoverMask[nz] & 0x01) { // check if forward-recoverable
            row = (int)sp->index[nz];
            if (isDense)
              jac[column * nRows + row] = jacobian->resultVars[row];
            else
              jac[nz] = jacobian->resultVars[row];
          }
        }
        jacobian->seedVars[column] = 0.0;
      }
    }
  }

  /* Row phase (adjoint mode, CSR + row coloring) */
  memset(jacobian->seedVarsAdj, 0, (size_t)nRows * sizeof(modelica_real));
  for (color = 0; color < (int)spT->maxColors; color++) {
    for (row = 0; row < nRows; row++)
      if ((int)spT->colorCols[row] - 1 == color)
        jacobian->seedVarsAdj[row] = 1.0;

    jacobian->evalRow(data, threadData, jacobian, parentJacobian);

    for (row = 0; row < nRows; row++) {
      if ((int)spT->colorCols[row] - 1 == color) {
        for (nz = (int)spT->leadindex[row]; nz < (int)spT->leadindex[row + 1]; nz++) {
          if (jacobian->recoverMask[nz] & 0x02) { // check if adjoint-recoverable
            column = (int)spT->index[nz];
            if (isDense)
              jac[column * nRows + row] = jacobian->resultVarsAdj[column];
            else
              jac[jacobian->csrToCscMap[nz]] = jacobian->resultVarsAdj[column];
          }
        }
        jacobian->seedVarsAdj[row] = 0.0;
      }
    }
    /* Reset adjoint result vars and adjoint tmp vars to zero after reading to prevent accumulation across colors */
    memset(jacobian->resultVarsAdj, 0, (size_t)nCols * sizeof(modelica_real));
    memset(jacobian->tmpVarsAdj, 0, jacobian->sizeTmpVarsAdj * sizeof(modelica_real));
  }
}

/**
 * @brief Compute Jacobian-Vector product y = J * s.
 *
 * @param data            Runtime data struct.
 * @param threadData      Thread data for error handling.
 * @param jacobian        Jacobian object (must have evalColumn and sparsePattern set).
 * @param parentJacobian  Parent Jacobian (if nested), can be NULL.
 * @param seed            Input seed vector s, length = jacobian->sizeCols.
 * @param out             Output vector y, length = jacobian->sizeRows.
 * @param zero_out        If true, zero-initialize out before accumulation.
 */
void jvp(DATA* data, threadData_t *threadData,
         JACOBIAN* jacobian, JACOBIAN* parentJacobian,
         const modelica_real* seed, modelica_real* out,
         modelica_boolean zero_out)
{
  if (!jacobian->evalColumn) {
    /* Error: jvp called on row-evaluation Jacobian */
    errorStreamPrint(OMC_LOG_STDOUT, 0, "cannot perform jvp without column-evaluation\n");
    return;
  }
  const unsigned int nCols = jacobian->sizeCols;
  const unsigned int nRows = jacobian->sizeRows;

  /* Optional: zero output before accumulation */
  if (zero_out) {
    memset(out, 0, nRows * sizeof(modelica_real));
  }

  /* Ensure seeds are zeroed before use */
  memset(jacobian->seedVars, 0, nCols * sizeof(modelica_real));

  /* Evaluate constant equations (if any) */
  if (jacobian->constColEqns) {
    jacobian->constColEqns(data, threadData, jacobian, parentJacobian);
  }

  /* Set all seeds */
  for (unsigned int col = 0; col < nCols; col++) {
    jacobian->seedVars[col] = seed[col];
  }

  /* Evaluate J * s into resultVars */
  jacobian->evalColumn(data, threadData, jacobian, parentJacobian);

  /* Accumulate results into out */
  for (unsigned int row = 0; row < nRows; row++) {
    out[row] += jacobian->resultVars[row];
  }
}


/**
 * @brief Compute Vector-Jacobian product y = J^T * s.
 *
 * @param data            Runtime data struct.
 * @param threadData      Thread data for error handling.
 * @param jacobian        Jacobian object (must have evalColumn and sparsePattern set).
 * @param parentJacobian  Parent Jacobian (if nested), can be NULL.
 * @param seed            Input seed vector s, length = jacobian->sizeRows.
 * @param out             Output vector y, length = jacobian->sizeCols.
 * @param zero_out        If true, zero-initialize out before accumulation.
 */
void vjp(DATA* data, threadData_t *threadData,
         JACOBIAN* jacobian, JACOBIAN* parentJacobian,
         const modelica_real* seed, modelica_real* out,
         modelica_boolean zero_out)
{
  if (!jacobian->evalRow) {
    /* Error: vjp called on column-evaluation Jacobian */
    errorStreamPrint(OMC_LOG_STDOUT, 0, "cannot perform vjp without row-evaluation\n");
    return;
  }
  const unsigned int nCols = jacobian->sizeCols;
  const unsigned int nRows = jacobian->sizeRows;

  /* Optional: zero output before accumulation */
  if (zero_out) {
    memset(out, 0, nCols * sizeof(modelica_real));
  }

  /* Ensure seeds are zeroed before use */
  memset(jacobian->seedVarsAdj, 0, nRows * sizeof(modelica_real));

  /* Evaluate constant equations (if any) */
  if (jacobian->constRowEqns) {
    jacobian->constRowEqns(data, threadData, jacobian, parentJacobian);
  }

  /* Set all seeds */
  for (unsigned int row = 0; row < nRows; row++) {
      jacobian->seedVarsAdj[row] = seed[row];
  }

  /* Evaluate J * s into resultVars */
  // this is actually evalRow
  jacobian->evalRow(data, threadData, jacobian, parentJacobian);

  /* Accumulate results into out */
  for (unsigned int col = 0; col < nCols; col++) {
    out[col] += jacobian->resultVarsAdj[col];
  }
}

/**
 * @brief Allocate memory for sparsity pattern.
 *
 * @param n_leadIndex         Number of rows or columns of Matrix.
 *                            Depending on compression type CSR (-->rows) or CSC (-->columns).
 * @param nnz                 Number of non-zero elements in Matrix.
 * @param maxColors           Maximum number of colors of Matrix.
 * @return SPARSE_PATTERN*    Pointer to allocated sparsity pattern of Matrix.
 */
SPARSE_PATTERN* allocSparsePattern(unsigned int n_leadIndex, unsigned int nnz, unsigned int maxColors)
{
  SPARSE_PATTERN* sparsePattern = (SPARSE_PATTERN*) malloc(sizeof(SPARSE_PATTERN));
  sparsePattern->nnz = nnz;
  sparsePattern->leadindex = (unsigned int*) malloc((n_leadIndex+1)*sizeof(unsigned int));
  sparsePattern->index = (unsigned int*) malloc(nnz*sizeof(unsigned int));
  sparsePattern->colorCols = (unsigned int*) malloc(n_leadIndex*sizeof(unsigned int));
  sparsePattern->maxColors = maxColors;
  sparsePattern->sizeCols = n_leadIndex;

  return sparsePattern;
}


/**
 * @brief Transpose a compressed sparse pattern.
 *
 * Works in both directions, since CSC of A is CSR of A^T:
 *   - CSC -> CSR: transposeSparsePattern(csc, nRows)
 *   - CSR -> CSC: transposeSparsePattern(csr, nCols)
 *
 * Input (A):
 *   - Ap = in->leadindex (size in->sizeCols+1), lead pointers
 *   - Ai = in->index     (size nnz),       secondary indices in [0, nLeadOut)
 *
 * Output (B):
 *   - Bp = out->leadindex (size nLeadOut+1)
 *   - Bj = out->index     (size nnz), sorted ascending within each lead slot
 *
 * @param in        Input pattern.
 * @param nLeadOut  Number of lead slots of the result (== range of in->index). For CSC its nRows, for CSR its nCols
 * The input lead dimension is stored in in->sizeCols (columns for CSC, rows for CSR).
 * @return SPARSE_PATTERN*  Transposed pattern without coloring, or NULL on error.
 *
 * Complexity: O(nnz + in->sizeCols + nLeadOut)
 */
SPARSE_PATTERN* transposeSparsePattern(const SPARSE_PATTERN* in,
                                       unsigned int nLeadOut)
{
  if (!in) return NULL;

  const unsigned int nnz = in->nnz;

  /* Allocate result pattern: leadindex size = nLeadOut+1, index size = nnz */
  SPARSE_PATTERN* out = allocSparsePattern(nLeadOut, nnz, /*maxColors*/ 0);
  if (!out) return NULL;

  /* Aliases for conciseness */
  const unsigned int* Ap = in->leadindex;
  const unsigned int* Ai = in->index;
  unsigned int* Bp = out->leadindex;
  unsigned int* Bj = out->index;

  /* 1) Count nnz per output lead slot */
  memset(Bp, 0, (nLeadOut+1) * sizeof(unsigned int));
  for (unsigned int k = 0; k < nnz; k++) {
    if (Ai[k] >= nLeadOut) {
      /* Out of bounds. Clean up and abort. */
      freeSparsePattern(out);
      return NULL;
    }
    Bp[Ai[k]]++;
  }

  /* 2) Exclusive prefix sum over Bp to get lead pointers; set Bp[nLeadOut] = nnz */
  {
    unsigned int presum = 0;
    for (unsigned int r = 0; r < nLeadOut; r++) {
      const unsigned int tmp = Bp[r];
      Bp[r] = presum;
      presum += tmp;
    }
    Bp[nLeadOut] = nnz;
  }

  /* 3) Fill result indices using running heads in Bp.
   *    Iterating the input lead slots in ascending order yields ascending
   *    secondary indices in the result, which KLU and printSparseStructure require. */
  for (unsigned int lead = 0; lead < in->sizeCols; lead++) {
    const unsigned int start = Ap[lead];
    const unsigned int stop  = Ap[lead + 1];
    if (stop < start || stop > nnz) {
      /* Corrupt pointers. Clean up and abort. */
      freeSparsePattern(out);
      return NULL;
    }
    for (unsigned int jj = start; jj < stop; jj++) {
      const unsigned int dest = Bp[Ai[jj]]; /* next free slot */
      Bj[dest] = lead;
      Bp[Ai[jj]]++; /* advance head */
    }
  }

  /* 4) Restore Bp to lead pointers by shifting heads back */
  {
    unsigned int last = 0;
    for (unsigned int r = 0; r <= nLeadOut; r++) {
      const unsigned int tmp = Bp[r];
      Bp[r] = last;
      last = tmp;
    }
  }

  /* We don't have a coloring for the transposed pattern; keep defaults. */
  out->maxColors = 0;
  memset(out->colorCols, 0, nLeadOut * sizeof(unsigned int));

  return out;
}

/**
 * @brief Convert a CSC-format sparsity pattern to CSR-format.
 *
 * @param csc     Pattern with column pointers and row indices.
 * @param nRows   Number of rows of the matrix.
 * @return SPARSE_PATTERN*   CSR pattern with row pointers and column indices.
 */
SPARSE_PATTERN* cscToCsr(const SPARSE_PATTERN* csc, unsigned int nRows)
{
  return transposeSparsePattern(csc, nRows);
}

/**
 * @brief Append one (column, row) entry to a pair buffer.
 *
 * @param pairs   Buffer, zero initialized before the first call.
 * @param col     Column index.
 * @param row     Row index.
 */
void addSparsePair(SPARSE_PAIRS* pairs, unsigned int col, unsigned int row)
{
  if (pairs->size == pairs->capacity) {
    pairs->capacity = pairs->capacity ? 2 * pairs->capacity : 64;
    pairs->cols = (unsigned int*) realloc(pairs->cols, pairs->capacity * sizeof(unsigned int));
    pairs->rows = (unsigned int*) realloc(pairs->rows, pairs->capacity * sizeof(unsigned int));
    assertStreamReturn(NULL, pairs->cols && pairs->rows, , "addSparsePair: out of memory");
  }
  pairs->cols[pairs->size] = col;
  pairs->rows[pairs->size] = row;
  pairs->size++;
}

/**
 * @brief Mark the virtual columns of a pair buffer with an algebraic loop and empty it.
 *
 * @param pairs   Entries of the elements of the loop.
 * @param vbase   First virtual index.
 * @param nVirt   Number of virtual indices.
 * @param vloop   Loop of each virtual index, see resolveLoopPairs.
 * @param loop    Index of the loop.
 */
void markLoopPairs(SPARSE_PAIRS* pairs, unsigned int vbase, unsigned int nVirt, int* vloop, int loop)
{
  size_t i;
  for (i = 0; i < pairs->size; i++) {
    const unsigned int col = pairs->cols[i];
    if (col >= vbase && col - vbase < nVirt) vloop[col - vbase] = loop;
  }
  pairs->size = 0;
}

typedef struct LOOP_INPUTS
{
  unsigned int* cols;
  unsigned int size;
  int state; /* 0: not resolved, 1: in progress, 2: resolved */
} LOOP_INPUTS;

static unsigned int loopFind(unsigned int* parent, unsigned int i)
{
  while (parent[i] != i) {
    parent[i] = parent[parent[i]];
    i = parent[i];
  }
  return i;
}

static int compareUint64(const void* a, const void* b)
{
  const uint64_t x = *(const uint64_t*) a, y = *(const uint64_t*) b;
  return (x > y) - (x < y);
}

static size_t sortUniqueUint64(uint64_t* keys, size_t n)
{
  size_t i, m = 0;
  qsort(keys, n, sizeof(uint64_t), compareUint64);
  for (i = 0; i < n; i++) {
    if (m == 0 || keys[i] != keys[m - 1]) keys[m++] = keys[i];
  }
  return m;
}

/* The columns of the inputs of the block with the given root: its own columns and
 * the inputs of the blocks of other loops it uses. */
static void resolveLoopInputs(unsigned int root, const uint64_t* direct, const size_t* start, unsigned int nCols,
                              unsigned int* parent, LOOP_INPUTS* inputs)
{
  size_t i, n = 0, cap = 16;
  uint64_t* cols;
  LOOP_INPUTS* in = &inputs[root];

  if (in->state != 0) return;
  in->state = 1;
  cols = (uint64_t*) malloc(cap * sizeof(uint64_t));
  for (i = start[root]; i < start[root + 1]; i++) {
    const unsigned int enc = (unsigned int) (direct[i] & 0xFFFFFFFFu);
    const unsigned int* add = &enc;
    unsigned int k, nAdd = 1;
    if (enc >= nCols) {
      const unsigned int other = loopFind(parent, enc - nCols);
      resolveLoopInputs(other, direct, start, nCols, parent, inputs);
      add = inputs[other].cols;
      nAdd = inputs[other].size;
    }
    for (k = 0; k < nAdd; k++) {
      if (n == cap) {
        cap *= 2;
        cols = (uint64_t*) realloc(cols, cap * sizeof(uint64_t));
      }
      cols[n++] = add[k];
    }
  }
  n = sortUniqueUint64(cols, n);
  in->cols = (unsigned int*) malloc((n ? n : 1) * sizeof(unsigned int));
  for (i = 0; i < n; i++) in->cols[i] = (unsigned int) cols[i];
  in->size = (unsigned int) n;
  in->state = 2;
  free(cols);
}

/**
 * @brief Replace the variables of algebraic loops in a pair buffer by the inputs of their blocks.
 *
 * Columns and rows from vbase on are virtual: vbase + i is variable i of the loops. A
 * row vbase + i holds the dependencies of an equation of the loop of variable i. The
 * variables connected by the equations of the same loop form a block; an entry
 * (vbase + i, row) of a real row becomes an entry for every input of the block of i.
 * The result is sorted by column and row and has no duplicates.
 *
 * @param pairs   Entries, rewritten in place.
 * @param nCols   Number of real columns.
 * @param nRows   Number of real rows.
 * @param vbase   First virtual index, at least nCols and nRows.
 * @param nVirt   Number of virtual indices.
 * @param vloop   Loop of each virtual index, negative if it belongs to no loop.
 */
void resolveLoopPairs(SPARSE_PAIRS* pairs, unsigned int nCols, unsigned int nRows, unsigned int vbase, unsigned int nVirt, const int* vloop)
{
  size_t i, nDirect = 0, nOut = 0, capOut;
  unsigned int v;
  unsigned int* parent = (unsigned int*) malloc((nVirt ? nVirt : 1) * sizeof(unsigned int));
  size_t* start = (size_t*) calloc(nVirt + 1, sizeof(size_t));
  uint64_t* direct = (uint64_t*) malloc((pairs->size ? pairs->size : 1) * sizeof(uint64_t));
  LOOP_INPUTS* inputs = (LOOP_INPUTS*) calloc(nVirt ? nVirt : 1, sizeof(LOOP_INPUTS));
  uint64_t* out;

  for (v = 0; v < nVirt; v++) parent[v] = v;

  /* blocks: the variables of a loop connected by its equations */
  for (i = 0; i < pairs->size; i++) {
    const unsigned int row = pairs->rows[i], col = pairs->cols[i];
    if (row >= vbase && row - vbase < nVirt && col >= vbase && col - vbase < nVirt) {
      const unsigned int r = row - vbase, c = col - vbase;
      if (vloop[r] >= 0 && vloop[r] == vloop[c]) {
        const unsigned int a = loopFind(parent, r), b = loopFind(parent, c);
        if (a != b) parent[a] = b;
      }
    }
  }

  /* direct inputs of the blocks: real columns, or nCols + variable of another loop */
  for (i = 0; i < pairs->size; i++) {
    const unsigned int row = pairs->rows[i], col = pairs->cols[i];
    unsigned int enc;
    if (row < vbase || row - vbase >= nVirt || vloop[row - vbase] < 0) continue;
    if (col < nCols) {
      enc = col;
    } else if (col >= vbase && col - vbase < nVirt && vloop[col - vbase] >= 0 && vloop[col - vbase] != vloop[row - vbase]) {
      enc = nCols + (col - vbase);
    } else {
      continue;
    }
    direct[nDirect++] = ((uint64_t) loopFind(parent, row - vbase) << 32) | enc;
  }
  nDirect = sortUniqueUint64(direct, nDirect);
  for (i = 0; i < nDirect; i++) start[(direct[i] >> 32) + 1]++;
  for (v = 0; v < nVirt; v++) start[v + 1] += start[v];

  /* the real entries, with the variables of loops replaced by the inputs of their blocks */
  capOut = pairs->size;
  out = (uint64_t*) malloc((capOut ? capOut : 1) * sizeof(uint64_t));
  for (i = 0; i < pairs->size; i++) {
    const unsigned int row = pairs->rows[i], col = pairs->cols[i];
    const unsigned int* add = &col;
    unsigned int k, nAdd = 1;
    if (row >= nRows) continue;
    if (col >= nCols) {
      unsigned int root;
      if (col < vbase || col - vbase >= nVirt || vloop[col - vbase] < 0) continue;
      root = loopFind(parent, col - vbase);
      resolveLoopInputs(root, direct, start, nCols, parent, inputs);
      add = inputs[root].cols;
      nAdd = inputs[root].size;
    }
    for (k = 0; k < nAdd; k++) {
      if (nOut == capOut) {
        capOut *= 2;
        out = (uint64_t*) realloc(out, capOut * sizeof(uint64_t));
      }
      out[nOut++] = ((uint64_t) add[k] << 32) | row;
    }
  }
  nOut = sortUniqueUint64(out, nOut);

  pairs->size = 0;
  for (i = 0; i < nOut; i++) {
    addSparsePair(pairs, (unsigned int) (out[i] >> 32), (unsigned int) (out[i] & 0xFFFFFFFFu));
  }

  for (v = 0; v < nVirt; v++) free(inputs[v].cols);
  free(inputs);
  free(out);
  free(direct);
  free(start);
  free(parent);
}

/**
 * @brief Build a CSC pattern from (column, row) entries and free the entries.
 *
 * Row indices keep the order in which they were added to their column.
 *
 * @param pairs   Entries, all columns < nCols. Empty afterwards.
 * @param nCols   Number of columns.
 * @return SPARSE_PATTERN*   CSC pattern without coloring.
 */
SPARSE_PATTERN* sparsePatternFromPairs(SPARSE_PAIRS* pairs, unsigned int nCols)
{
  size_t i;
  unsigned int col;
  SPARSE_PATTERN* sp = allocSparsePattern(nCols, (unsigned int) pairs->size, 0);
  unsigned int* next = (unsigned int*) calloc(nCols + 1, sizeof(unsigned int));

  for (i = 0; i < pairs->size; i++) {
    next[pairs->cols[i] + 1]++;
  }
  for (col = 0; col < nCols; col++) {
    next[col + 1] += next[col];
  }
  memcpy(sp->leadindex, next, (nCols + 1) * sizeof(unsigned int));
  for (i = 0; i < pairs->size; i++) {
    sp->index[next[pairs->cols[i]]++] = pairs->rows[i];
  }

  free(next);
  free(pairs->cols);
  free(pairs->rows);
  memset(pairs, 0, sizeof(SPARSE_PAIRS));
  return sp;
}

/**
 * @brief Get the column oriented (CSC of J) sparsity pattern of a Jacobian.
 *
 * Forward Jacobians already store their pattern in CSC. Row evaluated (adjoint)
 * Jacobians store CSR of J; their CSC pattern is built only if missing. The
 * CSR->CSC nonzero mapping is cached separately, including when resizable adjoint
 * initialization already supplied the CSC pattern, so that
 * evalJacobian() can emit sparse values directly in the CSC order expected by the
 * solvers (KLU / SUNDIALS / GBODE).
 *
 * @param jac   Jacobian with an initialized sparsity pattern.
 * @return SPARSE_PATTERN*   Column oriented pattern (not owned by the caller).
 */
SPARSE_PATTERN* getJacobianCscPattern(JACOBIAN* jac)
{
  if (jac == NULL) {
    return NULL;
  }
  if (!jac->sparsePattern && jac->sparsePatternT) {
    jac->sparsePattern = transposeSparsePattern(jac->sparsePatternT, jac->sizeCols);
  }
  if (!jac->sparsePattern) {
    return NULL;
  }

  /* Bidirectional initialization builds its own recovery map. Only standalone
   * row evaluation needs one here. */
  if (jac->evalRow && !jac->evalColumn && !jac->csrToCscMap) {
    const SPARSE_PATTERN* csr = jac->sparsePatternT;
    const SPARSE_PATTERN* csc = jac->sparsePattern;
    if (!csr || csr->sizeCols != jac->sizeRows || csc->sizeCols != jac->sizeCols || csr->nnz != csc->nnz) return NULL;

    unsigned int* map = (unsigned int*) malloc((csr->nnz ? csr->nnz : 1) * sizeof(unsigned int));
    unsigned int* next = (unsigned int*) malloc((csc->sizeCols ? csc->sizeCols : 1) * sizeof(unsigned int));
    if (!map || !next) {
      free(map);
      free(next);
      return NULL;
    }
    memcpy(next, csc->leadindex, csc->sizeCols * sizeof(unsigned int));
    for (unsigned int row = 0; row < csr->sizeCols; row++) {
      for (unsigned int nz = csr->leadindex[row]; nz < csr->leadindex[row + 1]; nz++) {
        unsigned int col = csr->index[nz];
        if (col >= csc->sizeCols || next[col] >= csc->leadindex[col + 1] || csc->index[next[col]] != row) {
          free(map);
          free(next);
          return NULL;
        }
        map[nz] = next[col]++;
      }
    }
    free(next);
    jac->csrToCscMap = map;
  }
  return jac->sparsePattern;
}


/**
 * @brief Free sparsity pattern
 *
 * @param spp   Pointer to sparsity pattern
 */
void freeSparsePattern(SPARSE_PATTERN *spp)
{
  if (spp) {
    free(spp->index);
    free(spp->colorCols);
    free(spp->leadindex);
    free(spp);
  }
}

COLOR_COLUMNS* allocColorColumns(const SPARSE_PATTERN *sp)
{
  const unsigned int nColors = sp->maxColors;
  COLOR_COLUMNS *cc = (COLOR_COLUMNS*) malloc(sizeof(COLOR_COLUMNS));
  unsigned int *next = (unsigned int*) calloc(nColors + 2, sizeof(unsigned int));
  unsigned int c, column;

  cc->columns = (unsigned int*) malloc(sp->sizeCols * sizeof(unsigned int));
  for (column = 0; column < sp->sizeCols; column++) {
    if (sp->colorCols[column] <= nColors) next[sp->colorCols[column] + 1]++;
  }
  next[1] = 0;  /* a column without a color */
  for (c = 1; c <= nColors; c++) next[c + 1] += next[c];
  /* next[c] is the start of the 1-based color c, and after the loop its end */
  for (column = 0; column < sp->sizeCols; column++) {
    c = sp->colorCols[column];
    if (c > 0 && c <= nColors) cc->columns[next[c]++] = column;
  }
  next[0] = 0;
  cc->start = next;

  return cc;
}

void freeColorColumns(COLOR_COLUMNS *cc)
{
  if (cc) {
    free(cc->start);
    free(cc->columns);
    free(cc);
  }
}

/**
 * @brief Prepare the evaluation of functionODE for the colors of the numerical Jacobian.
 *
 * @param nColors     Number of colors.
 * @param cc          States of each color.
 * @return            NULL if all equations are evaluated for each color.
 */
ODE_COLORS* allocOdeColors(DATA *data, threadData_t *threadData, unsigned int nColors, const COLOR_COLUMNS *cc)
{
  const MODEL_DATA *mData = data->modelData;
  const double copyCost = 0.3 * mData->nVariablesReal + 0.1 * (mData->nVariablesInteger + mData->nVariablesBoolean);

  if (!mData->dag) data->callback->getDAG_ODE(data, threadData);
  EVAL_SELECTION *selections = allocStateSelections(mData->dag, nColors, cc->start, cc->columns, copyCost);
  if (!selections) return NULL;

  ODE_COLORS *oc = (ODE_COLORS*) malloc(sizeof(ODE_COLORS));
  oc->nColors = nColors;
  oc->selections = selections;
  oc->realVars = (modelica_real*) malloc(mData->nVariablesReal * sizeof(modelica_real));
  oc->integerVars = (modelica_integer*) malloc(mData->nVariablesInteger * sizeof(modelica_integer));
  oc->booleanVars = (modelica_boolean*) malloc(mData->nVariablesBoolean * sizeof(modelica_boolean));
  return oc;
}

void freeOdeColors(ODE_COLORS *oc)
{
  if (oc) {
    freeStateSelections(oc->selections, oc->nColors);
    free(oc->realVars);
    free(oc->integerVars);
    free(oc->booleanVars);
    free(oc);
  }
}

static void restoreOdeVariables(DATA *data, const ODE_COLORS *oc)
{
  const MODEL_DATA *mData = data->modelData;
  SIMULATION_DATA *sData = data->localData[0];

  memcpy(sData->realVars, oc->realVars, mData->nVariablesReal * sizeof(modelica_real));
  memcpy(sData->integerVars, oc->integerVars, mData->nVariablesInteger * sizeof(modelica_integer));
  memcpy(sData->booleanVars, oc->booleanVars, mData->nVariablesBoolean * sizeof(modelica_boolean));
}

/**
 * @brief Save the variables at the point of the Jacobian.
 *
 * @param oc        NULL if all equations are evaluated for each color.
 * @param time      Time of the Jacobian.
 * @param states    States of the Jacobian.
 * @return          oc, or NULL if the solver did not evaluate functionODE there last.
 */
ODE_COLORS* startOdeColors(DATA *data, ODE_COLORS *oc, double time, const double *states)
{
  const MODEL_DATA *mData = data->modelData;
  const SIMULATION_DATA *sData = data->localData[0];

  if (!oc || sData->timeValue != time || memcmp(sData->realVars, states, mData->nStates * sizeof(modelica_real))) {
    return NULL;
  }
  memcpy(oc->realVars, sData->realVars, mData->nVariablesReal * sizeof(modelica_real));
  memcpy(oc->integerVars, sData->integerVars, mData->nVariablesInteger * sizeof(modelica_integer));
  memcpy(oc->booleanVars, sData->booleanVars, mData->nVariablesBoolean * sizeof(modelica_boolean));
  return oc;
}

/**
 * @brief Select the equations for a color.
 *
 * Call this before the states of the color change: the state vector of the
 * solver can be a part of the variables.
 */
void selectOdeColor(DATA *data, const ODE_COLORS *oc, unsigned int color)
{
  if (!oc) return;
  if (color > 0) restoreOdeVariables(data, oc);
  data->simulationInfo->evalSelection = &oc->selections[color];
}

void endOdeColors(DATA *data, const ODE_COLORS *oc)
{
  if (!oc) return;
  restoreOdeVariables(data, oc);
  data->simulationInfo->evalSelection = NULL;
}

static int compareUnsigned(const void* a, const void* b)
{
  const unsigned int x = *(const unsigned int*) a, y = *(const unsigned int*) b;
  return (x > y) - (x < y);
}

/**
 * @brief Sorts the rows of every column and removes duplicates in place.
 *
 * Runtime built patterns can contain the same entry twice, e.g. an array seed
 * over a whole dimension and one of its elements in the same row.
 */
static void sortUniqueSparsePattern(SPARSE_PATTERN* sp, unsigned int nCols)
{
  unsigned int col, nz, start, end, out = 0;
  for (col = 0; col < nCols; col++) {
    start = sp->leadindex[col];
    end = sp->leadindex[col + 1];
    qsort(sp->index + start, end - start, sizeof(unsigned int), compareUnsigned);
    sp->leadindex[col] = out;
    for (nz = start; nz < end; nz++) {
      if (nz == start || sp->index[nz] != sp->index[nz - 1]) {
        sp->index[out++] = sp->index[nz];
      }
    }
  }
  sp->leadindex[nCols] = out;
  sp->nnz = out;
}

/**
 * @brief Distance-1 column coloring of a CSC sparse pattern.
 *
 * Two columns may share a color only if they have no non-zero row in common.
 * The rows of every column are sorted and made unique first.
 * Uses ColPack's partial distance-two column coloring when available, with
 * a greedy C-only fallback.
 * The fallback uses the existing cscToCsr helper to build the row→columns map, then
 * assigns the smallest available color to each column in order.
 *
 * Needed for the resizable analytic Jacobian path: the C sparsity pattern
 * is built at runtime from WHOLEDIM loops that over-approximate array
 * equations as dense blocks, so the compile-time coloring (derived from the
 * exact symbolic sparsity) is invalid for the runtime pattern.  Recomputing
 * it here guarantees correctness.
 *
 * @param sp     CSC sparse pattern (leadindex, index, colorCols already allocated).
 * @param nRows  Number of rows in the Jacobian.
 * @param nCols  Number of columns (== size of sp->colorCols).
 */
void computeColumnColoring(SPARSE_PATTERN* sp, unsigned int nRows, unsigned int nCols)
{
  if (!sp || !sp->colorCols) return;
  if (nCols == 0) {
    sp->maxColors = 0;
    return;
  }
  sortUniqueSparsePattern(sp, nCols);

#if defined(OMC_HAVE_COLPACK)
  if (computeColPackColumnColoring(
          nRows, nCols, sp->leadindex, sp->index, sp->nnz, sp->colorCols, &sp->maxColors) == 0) {
    return;
  }
#endif

  SPARSE_PATTERN* csr = cscToCsr(sp, nRows);
  if (!csr) {
    /* Fallback: trivial one-column-per-color coloring. */
    for (unsigned int c = 0; c < nCols; c++) sp->colorCols[c] = c + 1;
    sp->maxColors = nCols;
    return;
  }

  /* forbidden[k] == 1 if color k is already used by an adjacent column.
   * Index 0 unused; colors are 1-based, max is nCols. */
  unsigned char* forbidden = (unsigned char*) calloc(nCols + 2, sizeof(unsigned char));
  /* Track which forbidden slots were set so we can reset without a full memset. */
  unsigned int* setColors  = (unsigned int*)  malloc(nCols * sizeof(unsigned int));

  if (!forbidden || !setColors) {
    free(forbidden); free(setColors);
    freeSparsePattern(csr);
    for (unsigned int c = 0; c < nCols; c++) sp->colorCols[c] = c + 1;
    sp->maxColors = nCols;
    return;
  }

  unsigned int maxColor = 0;

  for (unsigned int c = 0; c < nCols; c++) {
    unsigned int nSet = 0;

    /* Mark colors of already-colored columns that share a row with c. */
    for (unsigned int nz = sp->leadindex[c]; nz < sp->leadindex[c + 1]; nz++) {
      const unsigned int row = sp->index[nz];
      if (row >= nRows) continue;
      for (unsigned int nz2 = csr->leadindex[row]; nz2 < csr->leadindex[row + 1]; nz2++) {
        const unsigned int c2 = csr->index[nz2];
        if (c2 < c) {
          const unsigned int used = sp->colorCols[c2];
          if (used > 0 && used <= nCols && !forbidden[used]) {
            forbidden[used] = 1;
            setColors[nSet++] = used;
          }
        }
      }
    }

    /* Smallest color not forbidden. */
    unsigned int color = 1;
    while (color <= nCols && forbidden[color]) color++;
    sp->colorCols[c] = color;
    if (color > maxColor) maxColor = color;

    /* Reset forbidden markers for next iteration. */
    for (unsigned int k = 0; k < nSet; k++) forbidden[setColors[k]] = 0;
  }

  sp->maxColors = maxColor;

  free(setColors);
  free(forbidden);
  freeSparsePattern(csr);
}

/**
 * @brief Distance-1 row coloring of a CSR sparse pattern.
 *
 * Two rows may share a color only if they have no non-zero column in common.
 * Uses ColPack's partial distance-two row coloring.
 *
 * @param sp     CSR sparse pattern (leadindex, index, colorCols already allocated).
 * @param nRows  Number of rows in the Jacobian (== size of sp->colorCols).
 * @param nCols  Number of columns.
 */
static void computeRowColoring(SPARSE_PATTERN* sp, unsigned int nRows, unsigned int nCols)
{
  if (!sp || !sp->colorCols) return;
  if (nCols == 0) {
    sp->maxColors = 0;
    return;
  }

#if defined(OMC_HAVE_COLPACK)
  if (computeColPackRowColoring(
          nRows, nCols, sp->leadindex, sp->index, sp->nnz, sp->colorCols, &sp->maxColors) == 0) {
    return;
  }
#endif
}


/**
 * @brief Sort row indices within each column of a CSC sparse pattern.
 *
 * KLU and printSparseStructure both require that row indices within each
 * column are in strictly ascending order.  The NBackend-generated
 * initialResizableAnalyticJacobianA fills entries in equation order which
 * may not be sorted (e.g. column 0 gets row 10 from one equation and row 0
 * from another).  Call this function once after the pattern is built and
 * before it is handed to KLU or the print helpers.
 *
 * @param sp    CSC sparse pattern (leadindex and index already filled).
 * @param nCols Number of columns (== size of sp->leadindex - 1).
 */
void sortSparseColumns(SPARSE_PATTERN* sp, unsigned int nCols)
{
  if (!sp) return;
  for (unsigned int c = 0; c < nCols; c++) {
    unsigned int start = sp->leadindex[c];
    unsigned int end   = sp->leadindex[c + 1];
    if (end <= start + 1) continue;
    /* Insertion sort — columns typically have very few entries. */
    for (unsigned int i = start + 1; i < end; i++) {
      unsigned int key = sp->index[i];
      unsigned int j   = i;
      while (j > start && sp->index[j - 1] > key) {
        sp->index[j] = sp->index[j - 1];
        j--;
      }
      sp->index[j] = key;
    }
  }
}

/**
 * @brief A copy of the sparsity pattern and coloring of a Jacobian.
 *
 * @param data        Runtime data struct.
 * @param threadData  Thread data for error handling.
 * @param name        The name of the Jacobian matrix.
 * @return            The pattern, to free with freeSparsePattern.
 */
SPARSE_PATTERN* omc_jacobian_sparsity(DATA* data, threadData_t *threadData, const char* name)
{
  const JACOBIAN_SPARSITY *j = findJacobianSparsity(data->modelData, name);
  const SPARSE_PATTERN *p = j ? j->pattern : NULL;
  SPARSE_PATTERN *copy;
  if (!p) {
    raiseStreamPrint(threadData, "The init file has no sparsity pattern of the Jacobian %s.", name);
    return NULL;
  }
  copy = allocSparsePattern(p->sizeCols, p->nnz, p->maxColors);
  memcpy(copy->leadindex, p->leadindex, (p->sizeCols + 1) * sizeof(unsigned int));
  memcpy(copy->index, p->index, p->nnz * sizeof(unsigned int));
  memcpy(copy->colorCols, p->colorCols, p->sizeCols * sizeof(unsigned int));
  return copy;
}

NONLINEAR_PATTERN* copyNonlinearPattern(const NONLINEAR_PATTERN *p)
{
  NONLINEAR_PATTERN *copy;
  if (!p) {
    return NULL;
  }
  copy = allocNonlinearPattern(p->numberOfVars, p->numberOfEqns, p->numberOfNonlinear);
  memcpy(copy->indexVar, p->indexVar, (p->numberOfVars + 1) * sizeof(unsigned int));
  memcpy(copy->indexEqn, p->indexEqn, (p->numberOfEqns + 1) * sizeof(unsigned int));
  memcpy(copy->columns, p->columns, p->numberOfNonlinear * sizeof(unsigned int));
  memcpy(copy->rows, p->rows, p->numberOfNonlinear * sizeof(unsigned int));
  return copy;
}

/**
 * @brief A nonlinear pattern of the given sizes, as generateStaticNonlinearData allocates it.
 */
NONLINEAR_PATTERN* allocNonlinearPattern(unsigned int numberOfVars, unsigned int numberOfEqns,
                                         unsigned int numberOfNonlinear)
{
  NONLINEAR_PATTERN *p = (NONLINEAR_PATTERN*) malloc(sizeof(NONLINEAR_PATTERN));
  p->numberOfVars = numberOfVars;
  p->numberOfEqns = numberOfEqns;
  p->numberOfNonlinear = numberOfNonlinear;
  p->indexVar = (unsigned int*) malloc((numberOfVars + 1) * sizeof(unsigned int));
  p->indexEqn = (unsigned int*) malloc((numberOfEqns + 1) * sizeof(unsigned int));
  p->columns = (unsigned int*) malloc(numberOfNonlinear * sizeof(unsigned int));
  p->rows = (unsigned int*) malloc(numberOfNonlinear * sizeof(unsigned int));
  return p;
}

/**
 * @brief Read the Jacobian method requested by the user via flag `-jacobian`.
 *
 * Performs no availability check, this is done in checkJacobianMethod().
 *
 * @param threadData          Used for error handling.
 * @return JACOBIAN_METHOD    Requested method or JAC_UNKNOWN if the flag is not set.
 */
JACOBIAN_METHOD getRequestedJacobianMethod(threadData_t* threadData)
{
  JACOBIAN_METHOD jacobianMethod = JAC_UNKNOWN;
  // Check if the user requested a specific Jacobian method via the `-jacobian` flag
  // if not the colored numerical Jacobian is used by default
  if (!omc_flag[FLAG_JACOBIAN]) {
    return JAC_UNKNOWN;
  }
  // Set the requested method if it is known
  for (int method=1; method < JAC_MAX; method++) {
    if (!strcmp(omc_flagValue[FLAG_JACOBIAN], JACOBIAN_METHOD_NAME[method])) {
      jacobianMethod = (JACOBIAN_METHOD) method;
      break;
    }
  }
  // Error case if the user requested a method that is not known
  if (jacobianMethod == JAC_UNKNOWN) {
    errorStreamPrint(OMC_LOG_STDOUT, 0, "Unknown value `%s` for flag `-jacobian`", omc_flagValue[FLAG_JACOBIAN]);
    infoStreamPrint(OMC_LOG_STDOUT, 1, "Available options are");
    for (int method=1; method < JAC_MAX; method++) {
      infoStreamPrint(OMC_LOG_STDOUT, 0, "%s", JACOBIAN_METHOD_NAME[method]);
    }
    messageClose(OMC_LOG_STDOUT);
    OMC_ERROR_RAISE();
  }
  return jacobianMethod;
}

/**
 * @brief Pick the best available Jacobian method for the current generated data.
 *
 * The method ordering intentionally mirrors the previous explicit fallback chains
 * in checkJacobianMethod() so the runtime behavior stays unchanged.
 */
static JACOBIAN_METHOD getFallbackJacobianMethod(threadData_t* threadData, JACOBIAN_METHOD jacobianMethod, modelica_boolean hasColumn,
                                                modelica_boolean hasRow, modelica_boolean hasSparse, modelica_boolean hasSparseT)
{
  switch (jacobianMethod)
  {
  case JAC_UNKNOWN:
    if (hasColumn && hasSparse) {
      return COLOREDSYMJAC;
    } else if (hasColumn) {
      return SYMJAC;
    } else if (hasRow && hasSparseT) {
      return COLOREDSYMJACADJ;
    } else if (hasSparse) {
      return COLOREDNUMJAC;
    }
    return INTERNALNUMJAC;
  case BICOLOREDSYMJAC:
    if (hasColumn && hasRow &&
        hasSparse && hasSparseT) {
      return BICOLOREDSYMJAC;
    }
    if (hasColumn && hasSparse) {
      return COLOREDSYMJAC;
    } else if (hasRow && hasSparseT) {
      return COLOREDSYMJACADJ;
    } else if (hasColumn) {
      return SYMJAC;
    } else if (hasSparse) {
      return COLOREDNUMJAC;
    }
    return INTERNALNUMJAC;
  case COLOREDSYMJACADJ:
    if (hasRow && hasSparseT) {
      return COLOREDSYMJACADJ;
    }
    if (hasColumn && hasSparse) {
      return COLOREDSYMJAC;
    } else if (hasColumn) {
      return SYMJAC;
    } else if (hasSparse) {
      return COLOREDNUMJAC;
    }
    return INTERNALNUMJAC;
  case COLOREDSYMJAC:
    if (hasColumn && hasSparse) {
      return COLOREDSYMJAC;
    }
    if (hasRow && hasSparseT) {
      return COLOREDSYMJACADJ;
    } else if (hasColumn) {
      return SYMJAC;
    } else if (hasSparse) {
      return COLOREDNUMJAC;
    }
    return INTERNALNUMJAC;
  case COLOREDNUMJAC:
    if (hasSparse) {
      return COLOREDNUMJAC;
    }
    return NUMJAC;
  case SYMJAC:
    if (hasColumn) {
      return SYMJAC;
    }
    return NUMJAC;
  case NUMJAC:
  case INTERNALNUMJAC:
    return jacobianMethod;
  default:
    raiseStreamPrint(threadData, "Unhandled case in setJacobianMethod");
    return JAC_UNKNOWN;
  }
}

/**
 * @brief Check that the requested Jacobian method can be used and log it.
 *
 * @param threadData              Used for error handling.
 * @param jacobian                The symbolic Jacobian.
 * @param jacobianMethod          Requested method, JAC_UNKNOWN selects the best available.
 * @return JACOBIAN_METHOD        Jacobian method that will be used.
 */
JACOBIAN_METHOD checkJacobianMethod(threadData_t* threadData, JACOBIAN* jacobian, JACOBIAN_METHOD jacobianMethod)
{
  assertStreamReturn(threadData, jacobian, JAC_UNKNOWN, "No Jacobian given.");
  const JACOBIAN_METHOD requestedJacobianMethod = jacobianMethod;
  const modelica_boolean hasColumn = jacobian->evalColumn != NULL;
  const modelica_boolean hasRow = jacobian->evalRow != NULL;
  /* hasSparse (CSC, sparsePattern) gates column/forward evaluation; hasSparseT
   * (CSR, sparsePatternT) gates row/adjoint evaluation. A pure adjoint Jacobian
   * has sparsePattern == NULL by construction (see initJacobian), so row-related
   * checks below must use hasSparseT, not hasSparse. */
  const modelica_boolean hasSparse = jacobian->sparsePattern != NULL;
  const modelica_boolean hasSparseT = jacobian->sparsePatternT != NULL;

  jacobianMethod = getFallbackJacobianMethod(threadData, jacobianMethod, hasColumn, hasRow, hasSparse, hasSparseT);
  assertStreamReturn(threadData, jacobianMethod > JAC_UNKNOWN && jacobianMethod < JAC_MAX, JAC_UNKNOWN, "Unhandled case in setJacobianMethod");

  if (requestedJacobianMethod != jacobianMethod && requestedJacobianMethod != JAC_UNKNOWN) {
    warningStreamPrint(OMC_LOG_STDOUT, 0, "Jacobian method %s is not available for this generated Jacobian, switching to %s.",
                       JACOBIAN_METHOD_NAME[requestedJacobianMethod], JACOBIAN_METHOD_NAME[jacobianMethod]);
  }

  /* Log Jacobian method */
  infoStreamPrint(OMC_LOG_JAC, 0, "Using Jacobian method: %s.", JACOBIAN_METHOD_NAME[jacobianMethod]);

  return jacobianMethod;
}

/**
 * @brief Set Jacobian method from user flag and available Jacobian.
 *
 * @param threadData              Used for error handling.
 * @param jacobian                The symbolic Jacobian.
 * @return JACOBIAN_METHOD        Returns jacobian method that is availble.
 */
JACOBIAN_METHOD setJacobianMethod(threadData_t* threadData, JACOBIAN* jacobian)
{
  return checkJacobianMethod(threadData, jacobian, getRequestedJacobianMethod(threadData));
}

/**
 * @brief Select and initialize the symbolic ODE Jacobian matching the requested method.
 *
 * This is the single place where the mapping
 *
 *   COLOREDSYMJAC / other  -> forward Jacobian A       (column evaluation, CSC)
 *   COLOREDSYMJACADJ       -> adjoint Jacobian ADJ     (row evaluation, CSR)
 *   BICOLOREDSYMJAC        -> forward Jacobian A       (bidirectional, forward + linked adjoint)
 *
 * is implemented, so that DASSL, IDA and GBODE cannot diverge. Methods that are not
 * backed by the generated code fall back to a method that is, with a warning.
 *
 * The forward Jacobian A is only initialized if it is actually going to be used. The
 * adjoint Jacobian is self contained, so for COLOREDSYMJACADJ the sparsity pattern,
 * coloring and evaluation DAG of A are not built at all. Solvers that
 * need A regardless of the selected evaluation direction, because they use its
 * evaluation DAG or its column function, pass `requireForwardJacobian = TRUE` (GBODE).
 *
 * The selected Jacobian is stored in `data->simulationInfo->odeJacobian` and can later
 * be retrieved with getSymbolicOdeJacobian().
 *
 * @param data                    Runtime data struct.
 * @param threadData              Used for error handling.
 * @param jacobianMethod          In: requested method (JAC_UNKNOWN for default).
 *                                Out: method that will actually be used.
 * @param requireForwardJacobian  Initialize the forward Jacobian A even if it is not the
 *                                Jacobian that gets evaluated.
 * @return JACOBIAN*              Jacobian the solver has to evaluate with evalJacobian().
 */
JACOBIAN* initSymbolicOdeJacobian(DATA* data, threadData_t* threadData, JACOBIAN_METHOD* jacobianMethod, modelica_boolean requireForwardJacobian)
{
  JACOBIAN* forwardJacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_A]);
  JACOBIAN* adjointJacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_ADJ]);
  JACOBIAN* jacobian = forwardJacobian;
  const modelica_boolean wantAdjoint = (*jacobianMethod == COLOREDSYMJACADJ);
  const modelica_boolean wantBidirectional = (*jacobianMethod == BICOLOREDSYMJAC);
  const modelica_boolean needForwardJacobian = requireForwardJacobian || !wantAdjoint;
  int forwardStatus = 1;
  int adjointStatus = 1;

  if (needForwardJacobian) {
    forwardStatus = data->callback->initialAnalyticJacobianA(data, threadData, forwardJacobian);
  }

  if (wantAdjoint || wantBidirectional) {
    adjointStatus = data->callback->initialAnalyticJacobianADJ(data, threadData, adjointJacobian);
    computeRowColoring(adjointJacobian->sparsePatternT, (unsigned int) adjointJacobian->sizeRows, (unsigned int) adjointJacobian->sizeCols);
  }

  if (wantBidirectional) {
    const modelica_boolean bidirectionalJacobianAvailable =
        forwardStatus == 0 && adjointStatus == 0 && forwardJacobian->evalColumn && adjointJacobian->evalRow;

    if (!bidirectionalJacobianAvailable) {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "No bidirectional symbolic Jacobian was generated "
                                            "(compile with --generateDynamicJacobian=bidirectional). "
                                            "Switching to the forward symbolic Jacobian.");
      *jacobianMethod = COLOREDSYMJAC;
      jacobian = forwardJacobian;
    } else {
      transferAdjointJacobianToUnifiedStorage(forwardJacobian, adjointJacobian);
      const int ret = initBidirectionalRecovery(forwardJacobian, threadData);
      if (ret != 0) {
        errorStreamPrint(OMC_LOG_STDOUT, 0, "Failed to initialize bidirectional Jacobian. "
                                              "Switching to the forward symbolic Jacobian.");
        *jacobianMethod = COLOREDSYMJAC;
      } else {
        *jacobianMethod = BICOLOREDSYMJAC;
      }
      jacobian = forwardJacobian;
    }
  } else if (wantAdjoint) {
    const modelica_boolean adjointJacobianAvailable =
        adjointStatus == 0 && adjointJacobian->evalRow && adjointJacobian->sparsePatternT &&
        adjointJacobian->seedVarsAdj && adjointJacobian->tmpVarsAdj && adjointJacobian->resultVarsAdj;

    if (adjointJacobianAvailable) {
      jacobian = adjointJacobian;
    } else {
      warningStreamPrint(OMC_LOG_STDOUT, 0, "No adjoint symbolic Jacobian was generated "
                                            "(compile with --generateDynamicJacobian=symbolicAdjoint or =bidirectional). "
                                            "Switching to the forward symbolic Jacobian.");
      if (!needForwardJacobian) {
        forwardStatus = data->callback->initialAnalyticJacobianA(data, threadData, forwardJacobian);
      }
      *jacobianMethod = COLOREDSYMJAC;
      jacobian = forwardJacobian;
    }
  }

  if (jacobian->sparsePattern != NULL) {
    /* KLU and the sparse pattern printers require ascending secondary indices. */
    sortSparseColumns(jacobian->sparsePattern, (unsigned int) jacobian->sizeCols);
  }

  // Check that the requested Jacobian method can be used and log it.
  *jacobianMethod = checkJacobianMethod(threadData, jacobian, *jacobianMethod);

  if (jacobian->sparsePattern != NULL) {
    infoStreamPrint(OMC_LOG_SIMULATION, 1, "Initialized Jacobian:");
    infoStreamPrint(OMC_LOG_SIMULATION, 0, "columns: %zu rows: %zu", jacobian->sizeCols, jacobian->sizeRows);
    if (*jacobianMethod == BICOLOREDSYMJAC) {
      infoStreamPrint(OMC_LOG_SIMULATION, 0, "forward Jacobian: %u colors: %u", jacobian->sparsePattern->nnz, jacobian->sparsePattern->maxColors);
      infoStreamPrint(OMC_LOG_SIMULATION, 0, "adjoint Jacobian: %u colors: %u", jacobian->sparsePatternT->nnz, jacobian->sparsePatternT->maxColors);
    } else {
      infoStreamPrint(OMC_LOG_SIMULATION, 0, "NNZ: %u colors: %u", jacobian->sparsePattern->nnz, jacobian->sparsePattern->maxColors);
    }
    messageClose(OMC_LOG_SIMULATION);
  }

  // Store the selected Jacobian in the simulation info for later retrieval.
  data->simulationInfo->odeJacobian = jacobian;
  return jacobian;
}

/**
 * @brief Get the symbolic ODE Jacobian selected by the integrator.
 *
 * Falls back to the forward Jacobian A if no selection was made yet.
 *
 * @param data          Runtime data struct.
 * @return JACOBIAN*    Selected ODE Jacobian.
 */
JACOBIAN* getSymbolicOdeJacobian(DATA* data)
{
  if (data->simulationInfo->odeJacobian != NULL) {
    return data->simulationInfo->odeJacobian;
  }
  return &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_A]);
}

/**
 * @brief Free the Jacobians initialized by initSymbolicOdeJacobian().
 *
 * @param data          Runtime data struct.
 */
void freeSymbolicOdeJacobian(DATA* data)
{
  JACOBIAN* forwardJacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_A]);
  JACOBIAN* adjointJacobian = &(data->simulationInfo->analyticJacobians[data->callback->INDEX_JAC_ADJ]);

  freeJacobian(adjointJacobian);
  freeJacobian(forwardJacobian);

  data->simulationInfo->odeJacobian = NULL;
}

void freeNonlinearPattern(NONLINEAR_PATTERN *nlp)
{
  if (nlp != NULL) {
    free(nlp->indexVar);
    free(nlp->indexEqn);
    free(nlp->columns);
    free(nlp->rows);
    free(nlp);
  }
}

unsigned int* getNonlinearPatternCol(NONLINEAR_PATTERN *nlp, int var_idx)
{
  unsigned int idx_start = nlp->indexVar[var_idx];
  unsigned int idx_stop;
  if (var_idx == nlp->numberOfVars) {
    idx_stop = nlp->numberOfNonlinear;
  } else {
    idx_stop = nlp->indexVar[var_idx + 1];
  }

  unsigned int* col = (unsigned int*) malloc((idx_stop - idx_start + 1)*sizeof(unsigned int));

  int index = 0;
  for (int i = idx_start; i < idx_stop + 1; i++) {
    col[index] = nlp->columns[i];
    index++;
  }

  //for(int j = 0; j < nlp->numberOfNonlinear; j++)
  //  printf("nlp->columns[%d] = %d\n", j, nlp->columns[j]);
  //for(int j = 0; j < nlp->numberOfVars+1; j++)
  //  printf("nlp->indexVar[%d] = %d\n", j, nlp->indexVar[j]);

  return col;
}

unsigned int* getNonlinearPatternRow(NONLINEAR_PATTERN *nlp, int eqn_idx)
{
  unsigned int idx_start = nlp->indexEqn[eqn_idx];
  unsigned int idx_stop;
  if (eqn_idx == nlp->numberOfEqns) {
    idx_stop = nlp->numberOfNonlinear;
  } else {
    idx_stop = nlp->indexEqn[eqn_idx + 1];
  }
  //printf("   eqn_idx   = %d\n", eqn_idx);
  //printf("   idx_start = %d\n", idx_start);
  //printf("   idx_stop  = %d\n", idx_stop);
  unsigned int* row = (unsigned int*) malloc((idx_stop - idx_start + 1)*sizeof(unsigned int));

  int index = 0;
  for (int i = idx_start; i < idx_stop + 1; i++) {
    row[index] = nlp->rows[i];
    //printf("      row[index] = row[%d] = %d\n", index, row[index]);
    index++;
  }

  //for(int j = 0; j < nlp->numberOfNonlinear; j++)
  //  printf("nlp->rows[%d] = %d\n", j, nlp->rows[j]);
  //for(int j = 0; j < nlp->numberOfEqns; j++)
  //  printf("nlp->indexEqn[%d] = %d\n", j, nlp->indexEqn[j]);

  return row;
}

