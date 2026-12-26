// name: NoEvent4
// keywords: noEvent variability
// status: incorrect
//
// Both sides of a discrete-valued equation must be discrete-time expressions.
//

model NoEvent4
  Boolean b;
equation
  b = noEvent(time < 0.5);
end NoEvent4;

// Result:
// Error processing file: NoEvent4.mo
// [flattening/modelica/scodeinst/NoEvent4.mo:11:3-11:26:writable] Error: Equation b = noEvent(time < 0.5) is not of type Real, but 'noEvent(time < 0.5)' is not a discrete-time expression.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
