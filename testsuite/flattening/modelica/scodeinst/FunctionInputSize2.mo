// name: FunctionInputSize2
// keywords: function, input, array size
// status: incorrect
//
// The size of an input depends on the value of another input.
//

function f
  input Integer n;
  input Real x[n + 1];
  output Real y = sum(x);
end f;

model FunctionInputSize2
  Real z = f(1, {1, 2, time});
end FunctionInputSize2;

// Result:
// Error processing file: FunctionInputSize2.mo
// [flattening/modelica/scodeinst/FunctionInputSize2.mo:15:3-15:30:writable] Error: Type mismatch for positional argument 2 in f(x={1.0, 2.0, time}). The argument has type:
//   Real[3]
// expected type:
//   Real[2]
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
