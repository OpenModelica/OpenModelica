// name: ModArrayElements3
// keywords: modifier, array, type
// status: incorrect
//
// The type of all elements of an array in a modifier is checked.
//

model A
  Integer n;
end A;

model ModArrayElements3
  A a[2](n = {1.5, 2});
end ModArrayElements3;
// Result:
// Error processing file: ModArrayElements3.mo
// [flattening/modelica/scodeinst/ModArrayElements3.mo:13:10-13:22:writable] Notification: From here:
// [flattening/modelica/scodeinst/ModArrayElements3.mo:9:3-9:12:writable] Error: Type mismatch in binding n = {1.5, 2.0}, expected subtype of Integer[2], got type Real[2].
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
