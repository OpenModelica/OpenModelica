// name: TupleInvalid5
// keywords:
// status: incorrect
//
// Checks that the elements after a converted element are also checked.
//

function f
  output Integer i = 1;
  output Integer j = 2;
end f;

model TupleInvalid5
  Real x;
  Boolean b;
equation
  (x, b) = f();
end TupleInvalid5;

// Result:
// Error processing file: TupleInvalid5.mo
// [flattening/modelica/scodeinst/TupleInvalid5.mo:17:3-17:15:writable] Error: Type mismatch in equation (x, b) = f() of type (Real, Boolean) = (Integer, Integer).
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
