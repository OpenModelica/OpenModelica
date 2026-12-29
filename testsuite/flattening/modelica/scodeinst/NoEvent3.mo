// name: NoEvent3
// keywords: noEvent variability
// status: incorrect
//
// An event generating function inside noEvent is not a discrete-time expression.
//

model NoEvent3
  Integer i = noEvent(integer(time));
end NoEvent3;

// Result:
// Error processing file: NoEvent3.mo
// [flattening/modelica/scodeinst/NoEvent3.mo:9:3-9:37:writable] Error: Component i of variability discrete has binding 'noEvent(integer(time))' of higher variability continuous.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
