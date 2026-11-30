// name: CevalFuncArraySize2
// keywords:
// status: correct
//
// A call that cannot be evaluated because of arrays of different sizes is
// kept (#18477).
//

function f
  input Real a[:];
  input Real b[:];
  output Real y;
algorithm
  y := (a - b)[2];
end f;

function solve
  input Real A[:, size(A, 1)];
  input Real b[size(A, 1)];
  output Real x[size(A, 1)] = b;
protected
  Real Awork[size(A, 1), size(A, 1)] = A;
  Integer ipiv[size(A, 1)];
  Integer info;
external "FORTRAN 77" dgesv(size(A, 1), 1, Awork, size(A, 1), ipiv, x, size(A, 1), info);
end solve;

model CevalFuncArraySize2
  Real x = f({1, 2}, {1, 2, 3});
  constant Real z[2] = {1, 2} .* solve({{2, 1}, {1, 3}}, {1, 2});
end CevalFuncArraySize2;

// Result:
// function f
//   input Real[:] a;
//   input Real[:] b;
//   output Real y;
// algorithm
//   y := a[2] - b[2];
// end f;
//
// class CevalFuncArraySize2
//   Real x = f({1.0, 2.0}, {1.0, 2.0, 3.0});
//   constant Real z[1] = 0.2;
//   constant Real z[2] = 1.2;
// end CevalFuncArraySize2;
// endResult
