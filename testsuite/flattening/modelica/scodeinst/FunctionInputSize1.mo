// name: FunctionInputSize1
// keywords: function, input, array size
// status: incorrect
//
// The size of an input depends on another dimension of the same input.
//

function f
  input Real x[:, size(x, 1)];
  output Real y = sum(x);
end f;

model FunctionInputSize1
  Real u[2, 3] = {{1, 2, 3}, {3, 4, time}};
  Real z = f(u);
end FunctionInputSize1;

// Result:
// Error processing file: FunctionInputSize1.mo
// [flattening/modelica/scodeinst/FunctionInputSize1.mo:15:3-15:16:writable] Error: Type mismatch for positional argument 1 in f(x=u). The argument has type:
//   Real[2, 3]
// expected type:
//   Real[:, 2]
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
