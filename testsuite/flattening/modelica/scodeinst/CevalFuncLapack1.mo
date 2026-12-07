// name: CevalFuncLapack1
// keywords:
// status: correct
//
// Constant evaluation of LAPACK calls where B has more rows than A (#18535).
//

function dgels
  input Real A[:, :];
  input Real b[size(A, 1)];
  output Real x[max(size(A, 1), size(A, 2))] = cat(1, b, zeros(max(size(A, 1), size(A, 2)) - size(A, 1)));
protected
  Integer nrow = size(A, 1);
  Integer ncol = size(A, 2);
  Integer nx = max(nrow, ncol);
  Integer lwork = min(nrow, ncol) + nx;
  Real work[lwork];
  Real Awork[nrow, ncol] = A;
  Integer info;
external "FORTRAN 77" dgels("N", nrow, ncol, 1, Awork, nrow, x, nx, work, lwork, info);
end dgels;

function dgelsy
  input Real A[:, :];
  input Real B[size(A, 1), :];
  output Real X[max(size(A, 1), size(A, 2)), size(B, 2)] = cat(1, B, zeros(max(size(A, 1), size(A, 2)) - size(A, 1), size(B, 2)));
protected
  Integer nrow = size(A, 1);
  Integer ncol = size(A, 2);
  Integer nx = max(nrow, ncol);
  Integer nrhs = size(B, 2);
  Integer lwork = max(min(nrow, ncol) + 3*ncol + 1, 2*min(nrow, ncol) + nrhs);
  Real work[lwork];
  Real Awork[nrow, ncol] = A;
  Integer jpvt[ncol] = zeros(ncol);
  Integer rank;
  Integer info;
external "FORTRAN 77" dgelsy(nrow, ncol, nrhs, Awork, nrow, X, nx, jpvt, 1e-12, rank, work, lwork, info);
end dgelsy;

model CevalFuncLapack1
  constant Real A[2, 3] = {{1, 0, 0}, {0, 1, 0}};
  constant Real x[3] = dgels(A, {1, 2});
  constant Real X[3, 2] = dgelsy(A, {{1, 3}, {2, 4}});
end CevalFuncLapack1;

// Result:
// class CevalFuncLapack1
//   constant Real A[1,1] = 1.0;
//   constant Real A[1,2] = 0.0;
//   constant Real A[1,3] = 0.0;
//   constant Real A[2,1] = 0.0;
//   constant Real A[2,2] = 1.0;
//   constant Real A[2,3] = 0.0;
//   constant Real x[1] = 1.0;
//   constant Real x[2] = 2.0;
//   constant Real x[3] = 0.0;
//   constant Real X[1,1] = 1.0;
//   constant Real X[1,2] = 3.0;
//   constant Real X[2,1] = 2.0;
//   constant Real X[2,2] = 4.0;
//   constant Real X[3,1] = 0.0;
//   constant Real X[3,2] = 0.0;
// end CevalFuncLapack1;
// endResult
