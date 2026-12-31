// name: ConnectArraysInvalidSubscript2
// keywords:
// status: incorrect
//
// Checks the subscripts of all parts of a connector reference.
//

model ConnectArraysInvalidSubscript2
  connector C
    Real e;
    flow Real f;
  end C;

  model M
    C c;
  end M;

  M m1[2], m2;
  Integer n = integer(time) + 1;
equation
  connect(m1[n].c, m2.c);
end ConnectArraysInvalidSubscript2;

// Result:
// Error processing file: ConnectArraysInvalidSubscript2.mo
// [flattening/modelica/scodeinst/ConnectArraysInvalidSubscript2.mo:21:3-21:25:writable] Error: Connector 'm1[n].c' has non-parameter subscript 'n'.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
