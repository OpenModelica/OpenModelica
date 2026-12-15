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

/*! \file linearSolverLapack.h
 */

#ifndef _LINEARSOLVERLAPACK_H_
#define _LINEARSOLVERLAPACK_H_

#include "../../simulation_data.h"
#include "omc_math.h"

typedef struct DATA_LAPACK
{
  int *ipiv;  /* vector pivot values */
  int nrhs;   /* number of righthand sides*/
  int info;   /* output */
  _omc_vector* work;

  _omc_vector* x;
  _omc_vector* b;
  _omc_matrix* A;

  rtclock_t timeClock;             /* time clock */

} DATA_LAPACK;

int allocateLapackData(int size, void** voiddata);
int freeLapackData(void **data);
int solveLapack(DATA *data, threadData_t *threadData, int sysNumber, double* aux_x);

#ifdef __cplusplus
extern "C" {
#endif

extern int dgesv_(int *n, int *nrhs, double *a, int *lda, int *ipiv, double *b, int *ldb, int *info);
extern int dgetrf_(int *m, int *n, double *a, int *lda, int *ipiv, int *info);
extern int dgetrs_(char *trans, int *n, int *nrhs, double *a, int *lda, int *ipiv, double *b, int *ldb, int *info);

#ifdef __cplusplus
}
#endif

/* dgesv, dgetrf and dgetrs of LAPACK for a square matrix. A system of size 1
   is solved without LAPACK, which costs more than the division and in
   OpenBLAS takes a global lock. The results are those of LAPACK. */

static inline void omc_dgesv(int n, int nrhs, double *a, int lda, int *ipiv, double *b, int ldb, int *info)
{
  int j;
  if (n != 1) {
    dgesv_(&n, &nrhs, a, &lda, ipiv, b, &ldb, info);
    return;
  }
  ipiv[0] = 1;
  *info = (a[0] == 0.0) ? 1 : 0;
  if (*info == 0) {
    for (j = 0; j < nrhs; ++j) {
      b[j*ldb] /= a[0];
    }
  }
}

static inline void omc_dgetrf(int n, double *a, int lda, int *ipiv, int *info)
{
  if (n != 1) {
    dgetrf_(&n, &n, a, &lda, ipiv, info);
    return;
  }
  ipiv[0] = 1;
  *info = (a[0] == 0.0) ? 1 : 0;
}

static inline void omc_dgetrs(char trans, int n, int nrhs, double *a, int lda, int *ipiv, double *b, int ldb, int *info)
{
  int j;
  if (n != 1) {
    dgetrs_(&trans, &n, &nrhs, a, &lda, ipiv, b, &ldb, info);
    return;
  }
  *info = 0;
  for (j = 0; j < nrhs; ++j) {
    b[j*ldb] /= a[0];
  }
}

#endif

