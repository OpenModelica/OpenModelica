function inv
  input Real[:, size(A, 1)] A;
  output Real[size(A, 1), size(A, 2)] invA;
protected
  Integer info;
  Integer[size(A, 1)] pivots;
  Real[size(A, 1), size(A, 2)] LU;
algorithm
  (LU, pivots, info) := LAPACK.dgetrf(A);
  assert(info == 0, "Calculating an inverse matrix with function
  \"Matrices.inv\" is not possible, since matrix A is singular.");
  invA := LAPACK.dgetri(LU, pivots);
end inv;

package LAPACK
  pure function dgetrf
    input Real[:, :] A;
    output Real[size(A, 1), size(A, 2)] LU = A;
    output Integer[min(size(A, 1), size(A, 2))] pivots;
    output Integer info;
  protected
    Integer lda = max(1, size(A, 1));
    external "FORTRAN 77" dgetrf(size(A, 1), size(A, 2), LU, lda, pivots, info) annotation(Library = "lapack");
  end dgetrf;

  pure function dgetri
    input Real[:, size(LU, 1)] LU;
    input Integer[size(LU, 1)] pivots;
    output Real[size(LU, 1), size(LU, 2)] inv = LU;
    output Integer info;
  protected
    Integer lda = max(1, size(LU, 1));
    Integer lwork = max(1, min(10, size(LU, 1)) * size(LU, 1));
    Real[max(1, min(10, size(LU, 1)) * size(LU, 1))] work;
    external "FORTRAN 77" dgetri(size(LU, 1), inv, lda, pivots, work, lwork, info) annotation(Library = "lapack");
  end dgetri;

  pure function dgesvx
    input Real[:, size(A, 1)] A;
    input Real[size(A, 1), :] B;
    output Real[size(A, 1), size(B, 2)] X;
    output Integer info;
    output Real rcond;
  protected
    Integer n = size(A, 1);
    Integer nrhs = size(B, 2);
    Real[size(A, 1), size(A, 2)] Awork = A;
    Real[size(B, 1), size(B, 2)] Bwork = B;
    Real[size(A, 1), size(A, 2)] AF;
    Real[size(A, 1)] R;
    Real[size(A, 1)] C;
    Real[size(B, 2)] ferr;
    Real[size(B, 2)] berr;
    Integer lda = max(1, size(A, 1));
    Real[4 * size(A, 1)] work;
    Integer[size(A, 1)] ipiv;
    Integer[size(A, 1)] iwork;
    String equed = " ";
    external "FORTRAN 77" dgesvx("N", "N", n, nrhs, Awork, lda, AF, lda, ipiv, equed, R, C, Bwork, lda, X, lda, rcond, ferr, berr, work, iwork, info) annotation(Library = "lapack");
  end dgesvx;
end LAPACK;

model LapackInverse
  parameter Integer N = 3;
  Real[N, N] A = identity(N);
  Real[N, N] B = identity(N);
  Real[N, N] C;
  Real[N, N] D;
equation
  C = inv(A) * B;
  D = LAPACK.dgesvx(A, B);
end LapackInverse;
