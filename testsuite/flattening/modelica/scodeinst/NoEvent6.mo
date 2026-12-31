// name: NoEvent6
// keywords: noEvent variability
// status: incorrect
//
// A function call with a Boolean argument that is not a discrete-time
// expression is not a discrete-time expression.
//

function negate
  input Boolean b;
  output Boolean y;
algorithm
  y := not b;
end negate;

model NoEvent6
  Boolean b = negate(noEvent(time > 1));
end NoEvent6;

// Result:
// Error processing file: NoEvent6.mo
// [flattening/modelica/scodeinst/NoEvent6.mo:17:3-17:40:writable] Error: Component b of variability discrete has binding 'negate(noEvent(time > 1))' of higher variability continuous.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
