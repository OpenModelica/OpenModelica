// name: FunctionCompOrder6
// keywords:
// status: incorrect
//
// Checks that a cycle through an output gives an error.
//

function f
  input Real x;
  output Real y = z + x;
protected
  Real z = 2 * y;
end f;

model FunctionCompOrder6
  Real x = f(time);
end FunctionCompOrder6;

// Result:
// Error processing file: FunctionCompOrder6.mo
// [flattening/modelica/scodeinst/FunctionCompOrder6.mo:8:1-13:6:writable] Error: Cyclically dependent function components found: {z, y}
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
