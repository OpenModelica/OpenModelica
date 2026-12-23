model LeastSquares "Uses a LAPACK routine that the FMU runtime does not have"
  parameter Real A[3, 2] = [1, 2; 3, 4; 5, 7];
  Real x[2] = Modelica.Math.Matrices.leastSquares(A, {time, 2, 4});
end LeastSquares;
