// name: FunctionCompOrder5
// keywords:
// status: incorrect
//
// Checks that an output that depends on itself gives an error.
//

function f
  output Real y = y;
end f;

model FunctionCompOrder5
  Real x = f();
end FunctionCompOrder5;

// Result:
// Error processing file: FunctionCompOrder5.mo
// [flattening/modelica/scodeinst/FunctionCompOrder5.mo:8:1-10:6:writable] Error: Cyclically dependent function components found: {y}
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
