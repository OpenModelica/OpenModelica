// name: ConnectDimensions2
// keywords:
// status: incorrect
//
// Connected arrays must have the same dimensions, also if the number of
// elements is the same.
//

connector C
  parameter Integer n;
  parameter Integer m;
  Real p[n, m];
  flow Real f[n, m];
end C;

model ConnectDimensions2
  C c1(n = 2, m = 3);
  C c2(n = 3, m = 2);
equation
  connect(c1, c2);
end ConnectDimensions2;

// Result:
// Error processing file: ConnectDimensions2.mo
// [flattening/modelica/scodeinst/ConnectDimensions2.mo:20:3-20:18:writable] Error: Unmatched dimension in equation connect(c1.p, c2.p), [2, 3] != [3, 2].
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
