// name: ModArrayElements2
// keywords: modifier, array, type
// status: incorrect
//
// The variability of all elements of an array in a modifier is checked.
//

model A
  parameter Real p;
end A;

model ModArrayElements2
  A a[2](p = {time, 1});
end ModArrayElements2;
// Result:
// Error processing file: ModArrayElements2.mo
// [flattening/modelica/scodeinst/ModArrayElements2.mo:13:10-13:23:writable] Error: Component p of variability parameter has binding '({time, 1})[<a, a>]' of higher variability continuous.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
