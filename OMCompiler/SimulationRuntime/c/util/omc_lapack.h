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

/* The BLAS, LAPACK and MINPACK routines that the runtime calls. Declare them
 * only here: in wasm, a call with another signature than the definition traps. */

#ifndef OMC_LAPACK_H
#define OMC_LAPACK_H

#ifdef __cplusplus
extern "C" {
#endif

/* y[incy*i] := x[incx*i] */
extern void dcopy_(const int *n, const double *x, const int *incx, double *y, const int *incy);

/* x := alpha * x */
extern void dscal_(const int *n, const double *alpha, double *x, const int *incx);

/* y := alpha * x + y */
extern void daxpy_(const int *n, const double *alpha, const double *x, const int *incx, double *y, const int *incy);

/* y := alpha * A * x + beta * y */
extern void dgemv_(const char *trans, const int *m, const int *n, const double *alpha, const double *a, const int *lda,
                   const double *x, const int *incx, const double *beta, double *y, const int *incy);

/* C := alpha * A * B + beta * C */
extern void dgemm_(const char *transa, const char *transb, const int *m, const int *n, const int *k,
                   const double *alpha, const double *a, const int *lda, const double *b, const int *ldb,
                   const double *beta, double *c, const int *ldc);

/* Solves A * X = B, X in b */
extern void dgesv_(const int *n, const int *nrhs, double *a, const int *lda, int *ipiv, double *b, const int *ldb,
                   int *info);

/* LU factorization of A */
extern void dgetrf_(const int *m, const int *n, double *a, const int *lda, int *ipiv, int *info);

/* Solves A * X = B with the factors of dgetrf_, X in b */
extern void dgetrs_(const char *trans, const int *n, const int *nrhs, const double *a, const int *lda, const int *ipiv,
                    double *b, const int *ldb, int *info);

/* The inverse of A from the factors of dgetrf_ */
extern void dgetri_(const int *n, double *a, const int *lda, const int *ipiv, double *work, const int *lwork,
                    int *info);

/* Singular value decomposition of A */
extern void dgesvd_(const char *jobu, const char *jobvt, const int *m, const int *n, double *a, const int *lda,
                    double *s, double *u, const int *ldu, double *vt, const int *ldvt, double *work, const int *lwork,
                    int *info);

/* Euclidean norm */
extern double enorm_(const int *n, const double *x);

/* Powell's hybrid method with a Jacobian by the user */
extern void hybrj_(void (*fcn)(const int *n, const double *x, double *fvec, double *fjac, const int *ldfjac, int *iflag,
                               void *user_data),
                   const int *n, double *x, double *fvec, double *fjac, const int *ldfjac, const double *xtol,
                   const int *maxfev, double *diag, const int *mode, const double *factor, const int *nprint, int *info,
                   int *nfev, int *njev, double *r, const int *lr, double *qtf, double *wa1, double *wa2, double *wa3,
                   double *wa4, void *user_data);

#ifdef __cplusplus
}
#endif

#endif
