// name: ConnectDimensions1
// keywords:
// status: incorrect
//
// Connected arrays must have the same sizes.
//

connector C
  parameter Integer n;
  Real p[n];
  flow Real f[n];
end C;

model ConnectDimensions1
  C c1(n = 2);
  C c2(n = 3);
equation
  connect(c1, c2);
end ConnectDimensions1;

// Result:
// Error processing file: ConnectDimensions1.mo
// [flattening/modelica/scodeinst/ConnectDimensions1.mo:18:3-18:18:writable] Error: Unmatched dimension in equation connect(c1.p, c2.p), [2] != [3].
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
