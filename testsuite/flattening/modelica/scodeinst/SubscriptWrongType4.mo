// name: SubscriptWrongType4
// keywords:
// status: incorrect
//
// Checks that a Real is not accepted as subscript of an array with unknown size.
//

function f
  input Real x[:];
  input Real i;
  output Real y = x[i];
end f;

model SubscriptWrongType4
  Real y = f({1, 2, 3}, 1.7);
end SubscriptWrongType4;

// Result:
// Error processing file: SubscriptWrongType4.mo
// [flattening/modelica/scodeinst/SubscriptWrongType4.mo:11:3-11:23:writable] Error: Subscript 'i' has type Real, expected type Integer, Boolean or enumeration.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
