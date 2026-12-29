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

/** \file sundials_util.c
 */

#include "util/omc_error.h"

#include "sundials_util.h"
#include <sunmatrix/sunmatrix_sparse.h>
#include <nvector/nvector_serial.h>


#define UNUSED(x) (void)(x)   /* Surpress compiler warnings for unused function input */

/**
 * @brief Set element of sparse Sundials matrix.
 *
 * Jac(row, column) = val. The column pointers are not touched, set them with
 * setSundialsSparseColPtrs.
 *
 * @param row       Row of matrix element.
 * @param column    Column of matrix element, unused.
 * @param nth       Sparsity pattern lead index.
 * @param value     Value to set in position (i,j).
 * @param Jac       Pointer to double array storing matrix.
 * @param nRows     Number of rows of Jacobian matrix, unused.
 */
void setJacElementSundialsSparse(int row, int column, int nth, double value, void* Jac, int nRows)
{
  UNUSED(column);
  UNUSED(nRows);   /* Disables compiler warning */

  SUNMatrix A = (SUNMatrix) Jac;
  /* TODO: Remove this check for performance reasons? */
  if (SM_SPARSETYPE_S(A) != SUN_CSC_MAT) {
    errorStreamPrint(OMC_LOG_STDOUT, 0,
                     "In function setJacElementSundialsSparse: Wrong sparse format "
                     "of SUNMatrix A.");
  }

  SM_INDEXVALS_S(A)[nth] = row;
  SM_DATA_S(A)[nth] = value;
}

/**
 * @brief Set the column pointers of a CSC Sundials matrix from a sparsity pattern.
 *
 * @param sp        Column oriented (CSC) sparsity pattern of the matrix.
 * @param Jac       Sundials Matrix with the same number of columns as sp.
 */
void setSundialsSparseColPtrs(const SPARSE_PATTERN* sp, SUNMatrix Jac)
{
  sunindextype column;

  for (column = 0; column <= SM_COLUMNS_S(Jac); column++) {
    SM_INDEXPTRS_S(Jac)[column] = sp->leadindex[column];
  }
}

/* sunlinsol_klu.h has no name for this function. */
#if defined(SUNDIALS_INT64_T)
#define sun_klu_rgrowth klu_l_rgrowth
#else
#define sun_klu_rgrowth klu_rgrowth
#endif

/* A singular matrix is a recoverable error: the integrators try another step size. */
static int singularKLU(SUNLinearSolverContent_KLU klu, int flag)
{
  if (flag == SUN_ERR_EXT_FAIL && klu->symbolic && klu->common.status == KLU_SINGULAR) {
    klu->last_flag = flag = SUNLS_PACKAGE_FAIL_REC;
  }
  return flag;
}

/* LU factorization with new pivots. */
static int factorKLU(SUNLinearSolverContent_KLU klu, SUNMatrix A)
{
  if (klu->numeric) {
    sun_klu_free_numeric(&klu->numeric, &klu->common);
  }
  klu->numeric = sun_klu_factor(SM_INDEXPTRS_S(A), SM_INDEXVALS_S(A), SM_DATA_S(A), klu->symbolic, &klu->common);
  klu->last_flag = klu->numeric ? SUN_SUCCESS : SUN_ERR_EXT_FAIL;
  klu->first_factorize = klu->numeric == NULL;
  return singularKLU(klu, klu->last_flag);
}

/* SUNLinSolSetup_KLU, but the first factorization after an initialization uses
 * the symbolic analysis of the one before, and the pivots of an earlier matrix
 * are replaced if one of them is zero or the pivot growth is too large (same
 * limit as in linearSolverKlu.c). */
static int setupKLU(SUNLinearSolver S, SUNMatrix A)
{
  SUNLinearSolverContent_KLU klu = (SUNLinearSolverContent_KLU) S->content;
  const int first = klu->first_factorize;
  int flag;

  if (first && klu->symbolic
      && klu->symbolic->n == SM_COLUMNS_S(A) && klu->symbolic->nz == SM_INDEXPTRS_S(A)[SM_COLUMNS_S(A)])
  {
    return factorKLU(klu, A);
  }

  flag = SUNLinSolSetup_KLU(S, A);
  if (first) {
    return singularKLU(klu, flag);
  }

  if (flag == SUN_SUCCESS) {
    sun_klu_rgrowth(SM_INDEXPTRS_S(A), SM_INDEXVALS_S(A), SM_DATA_S(A), klu->symbolic, klu->numeric, &klu->common);
  }
  if (flag == SUNLS_PACKAGE_FAIL_REC || (flag == SUN_SUCCESS && klu->common.rgrowth < 1e-3)) {
    flag = factorKLU(klu, A);
  }
  return flag;
}

/**
 * @brief SUNLinSol_KLU for a matrix whose sparsity pattern does not change.
 *
 * The integrators initialize the linear solver at each event and KINSOL does it
 * for each solution, and SUNDIALS then repeats the symbolic analysis. After
 * SUNLinSol_KLUReInit the pattern is analyzed again.
 */
SUNLinearSolver _omc_SUNLinSol_KLU(N_Vector y, SUNMatrix A, SUNContext sunctx)
{
  SUNLinearSolver S = SUNLinSol_KLU(y, A, sunctx);
  if (S) {
    S->ops->setup = setupKLU;
  }
  return S;
}

/**
 * @brief Set Sundials sparse pattern from SimRuntime SPARSE_PATTERN
 *
 * @param jacobian  Jacobian whose column oriented (CSC) pattern is used, see
 *                  getJacobianCscPattern().
 * @param Jac       Sundials Matrix
 */
void setSundialsSparsePattern(JACOBIAN* jacobian, SUNMatrix Jac) {
  const SPARSE_PATTERN *sp = getJacobianCscPattern(jacobian);
  long int column, row, nz;

  for (column = 0; column < jacobian->sizeCols; column++) {
    for (nz = sp->leadindex[column]; nz < sp->leadindex[column + 1]; nz++) {
      row = sp->index[nz];
      SM_INDEXVALS_S(Jac)[nz] = row;
    }
  }
  setSundialsSparseColPtrs(sp, Jac);
}

/**
 * @brief             Scaling of a sparse matrix column-wise by a vector
 *
 * Might get fixed in a future version of SUDNIALS: https://github.com/llnl/sundials/issues/590
 *
 * @param A           Sparse matrix in CSC. Will be scaled on return.
 * @param vScale      Vector for scaling.
 * @return            Return `SUN_SUCCESS` on success.
 */
SUNErrCode _omc_SUNSparseMatrixVecScaling(SUNMatrix A, N_Vector vScale)
{

  /* should not be called unless A is a sparse matrix in CSC format;
    otherwise return immediately */
  if (SUNMatGetID(A) != SUNMATRIX_SPARSE || SM_SPARSETYPE_S(A) == SUN_CSR_MAT) {
    return SUN_ERR_ARG_INCOMPATIBLE;
  }

  sunindextype i, j;
  char *matrixtype;
  char *indexname;
  sunrealtype *vScaling = N_VGetArrayPointer(vScale);

  for (j=0; j<SM_NP_S(A); j++) {
    for (i=(SM_INDEXPTRS_S(A))[j]; i<(SM_INDEXPTRS_S(A))[j+1]; i++) {
      (SM_DATA_S(A))[i] = (SM_DATA_S(A))[i]/vScaling[j];
    }
  }

  return SUN_SUCCESS;
}

/**
 * @brief Calculates A+c*I and stores the result in A.
 *
 * SUNDIALS has no A+c*I operation. Its SUNMatScaleAddI computes c*A+I, which
 * scales the matrix and adds an unscaled identity - the other way around. The
 * exact substitute would be SUNMatScaleAdd(1, A, B) with B holding c*I, but
 * SUNMatScaleAdd_Sparse still zeroes an M-sized work array once per column and
 * so runs in O(M*N); see https://github.com/LLNL/sundials/issues/253 and
 * https://github.com/llnl/sundials/issues/590.
 *
 * This implementation is O(NNZ): the diagonal scan runs over the stored entries
 * of each column, and the reallocating path fills its work arrays per column
 * from that column's own entries rather than clearing them over all M rows.
 *
 * TODO: Drop this if SUNDIALS ever grows an A+c*I operation, or if
 *       SUNMatScaleAdd_Sparse becomes linear in the number of nonzeros.
 *
 * @param c Constant to scale identity matrix I.
 * @param A Sparse matrix in CSC or CSR format.
 * @return  Returns SUN_SUCCESS on success
 *          or SUN_ERR_MEM_FAIL if failed to allocate memory.
 */
SUNErrCode _omc_SUNMatScaleIAdd_Sparse(sunrealtype c, SUNMatrix A)
{
  sunindextype j, i, p, nz, newvals, M, N, cend, nw;
  sunbooleantype newmat, found;
  sunindextype *w, *Ap, *Ai, *Cp, *Ci;
  sunrealtype *x, *Ax, *Cx;
  SUNMatrix C;

  /* store shortcuts to matrix dimensions (M is inner dimension, N is outer) */
  if (SM_SPARSETYPE_S(A) == SUN_CSC_MAT) {
    M = SM_ROWS_S(A);
    N = SM_COLUMNS_S(A);
  }
  else {
    M = SM_COLUMNS_S(A);
    N = SM_ROWS_S(A);
  }

  /* access data arrays from A (return if failure) */
  Ap = Ai = NULL;
  Ax = NULL;
  if (SM_INDEXPTRS_S(A))  Ap = SM_INDEXPTRS_S(A);
  else  return (SUN_ERR_MEM_FAIL);
  if (SM_INDEXVALS_S(A))  Ai = SM_INDEXVALS_S(A);
  else  return (SUN_ERR_MEM_FAIL);
  if (SM_DATA_S(A))       Ax = SM_DATA_S(A);
  else  return (SUN_ERR_MEM_FAIL);


  /* determine if A: contains values on the diagonal (so c*I can just be added in);
     if not, then increment counter for extra storage that should be required. */
  newvals = 0;
  for (j = 0; j < (M < N ? M : N); j++) {
    /* scan column (row if CSR) of A, searching for diagonal value */
    found = SUNFALSE;
    for (i = Ap[j]; i < Ap[j+1]; i++) {
      if (Ai[i] == j) {
        found = SUNTRUE;
        break;
      }
    }
    /* if no diagonal found, increment necessary storage counter */
    if (!found)  newvals += 1;
  }

  /* If extra nonzeros required, check whether matrix has sufficient storage space
     for new nonzero entries  (so c*I can be inserted into existing storage) */
  newmat = SUNFALSE;   /* no reallocation needed */
  if (newvals > (SM_NNZ_S(A) - Ap[N]))
    newmat = SUNTRUE;


  /* perform operation based on existing/necessary structure */

  /*   case 1: A already contains the diagonal */
  if (newvals == 0) {

    /* iterate through diagonal, adding c */
    for (j = 0; j < (M < N ? M : N); j++)
      for (i = Ap[j]; i < Ap[j+1]; i++)
        if (Ai[i] == j) {
          Ax[i] += c;
          break;
        }


  /*   case 2: A has sufficient storage, but does not already contain a diagonal */
  } else if (!newmat) {

    /* create work arrays for nonzero row (column) indices and values in a single column (row) */
    w = (sunindextype *) malloc(M * sizeof(sunindextype));
    x = (sunrealtype *) malloc(M * sizeof(sunrealtype));

    /* determine storage location where last column (row) should end */
    nz = Ap[N] + newvals;

    /* store pointer past last column (row) from original A,
       and store updated value in revised A */
    cend = Ap[N];
    Ap[N] = nz;

    /* iterate through columns (rows) backwards */
    for (j = N-1; j >= 0; j--) {

      /* reset diagonal entry, in case it's not in A */
      x[j] = 0.0;

      /* iterate down column (row) of A, collecting nonzeros */
      for (p = Ap[j], i = 0; p < cend; p++, i++) {
        w[i] = Ai[p];          /* collect index */
        x[Ai[p]] = Ax[p];      /* collect value */
      }

      /* store nnz of this column (row) */
      nw = cend - Ap[j];

      /* add identity to this column (row) */
      if (j < M) {
        x[j] += c;     /* update value */
      }

      /* fill entries of A with this column's (row's) data */
      /* fill entries past diagonal */
      for (i = nw-1; i >= 0 && w[i] > j; i--) {
        Ai[--nz] = w[i];
        Ax[nz] = x[w[i]];
      }
      /* fill diagonal if applicable (i < 0 when all entries were above diagonal) */
      if ((i < 0) || (w[i] != j)) {
        Ai[--nz] = j;
        Ax[nz] = x[j];
      }
      /* fill entries before diagonal */
      for (; i >= 0; i--) {
        Ai[--nz] = w[i];
        Ax[nz] = x[w[i]];
      }

      /* store ptr past this col (row) from orig A, update value for new A */
      cend = Ap[j];
      Ap[j] = nz;

    }

    /* clean up */
    free(w);
    free(x);


  /*   case 3: A must be reallocated with sufficient storage */
  } else {

    /* create work array for nonzero values in a single column (row) */
    x = (sunrealtype *) malloc(M * sizeof(sunrealtype));

    /* create new matrix for sum, reusing A's SUNDIALS context */
    C = SUNSparseMatrix(SM_ROWS_S(A), SM_COLUMNS_S(A),
                        Ap[N] + newvals,
                        SM_SPARSETYPE_S(A),
                        A->sunctx);

    /* access data from CSR structures (return if failure) */
    Cp = Ci = NULL;
    Cx = NULL;
    if (SM_INDEXPTRS_S(C))  Cp = SM_INDEXPTRS_S(C);
    else  return (SUN_ERR_MEM_FAIL);
    if (SM_INDEXVALS_S(C))  Ci = SM_INDEXVALS_S(C);
    else  return (SUN_ERR_MEM_FAIL);
    if (SM_DATA_S(C))       Cx = SM_DATA_S(C);
    else  return (SUN_ERR_MEM_FAIL);

    /* initialize total nonzero count */
    nz = 0;

    /* iterate through columns (rows for CSR) */
    for (j = 0; j < N; j++) {

      /* set current column (row) pointer to current # nonzeros */
      Cp[j] = nz;

      /* reset diagonal entry, in case it's not in A */
      x[j] = 0.0;

      /* iterate down column (along row) of A, collecting nonzeros */
      for (p = Ap[j]; p < Ap[j+1]; p++) {
        x[Ai[p]] = Ax[p];      /* collect value */
      }

      /* add identity to this column (row) */
      if (j < M) {
        x[j] += c;     /* update value */
      }

      /* fill entries of C with this column's (row's) data */
      /* fill entries before diagonal */
      for (p = Ap[j]; p < Ap[j+1] && Ai[p] < j; p++) {
        Ci[nz] = Ai[p];
        Cx[nz++] = x[Ai[p]];
      }
      /* fill diagonal if applicable */
      if (Ai[p] != j || Ap[j] == Ap[j+1]) {
        Ci[nz] = j;
        Cx[nz++] = x[j];
      }
      /* fill entries past diagonal */
      for (; p < Ap[j+1]; p++) {
        Ci[nz] = Ai[p];
        Cx[nz++] = x[Ai[p]];
      }
    }

    /* indicate end of data */
    Cp[N] = nz;

    /* update A's structure with C's values; nullify C's pointers */
    SM_NNZ_S(A) = SM_NNZ_S(C);

    if (SM_DATA_S(A))
      free(SM_DATA_S(A));
    SM_DATA_S(A) = SM_DATA_S(C);
    SM_DATA_S(C) = NULL;

    if (SM_INDEXVALS_S(A))
      free(SM_INDEXVALS_S(A));
    SM_INDEXVALS_S(A) = SM_INDEXVALS_S(C);
    SM_INDEXVALS_S(C) = NULL;

    if (SM_INDEXPTRS_S(A))
      free(SM_INDEXPTRS_S(A));
    SM_INDEXPTRS_S(A) = SM_INDEXPTRS_S(C);
    SM_INDEXPTRS_S(C) = NULL;

    /* clean up */
    SUNMatDestroy_Sparse(C);
    free(x);

  }
  return SUN_SUCCESS;

}
