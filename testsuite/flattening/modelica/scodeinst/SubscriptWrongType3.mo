// name: SubscriptWrongType3
// keywords:
// status: incorrect
//
// Checks that a record is not accepted as subscript of an array with unknown size.
//

record R
  Integer m = 7;
end R;

function f
  input R r[:];
algorithm
  for i in r loop
    assert(r[i].m == 7, "m not 7");
  end for;
end f;

model SubscriptWrongType3
  R r[2];
algorithm
  f(r);
end SubscriptWrongType3;

// Result:
// Error processing file: SubscriptWrongType3.mo
// [flattening/modelica/scodeinst/SubscriptWrongType3.mo:16:5-16:35:writable] Error: Subscript 'i' has type R, expected type Integer, Boolean or enumeration.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
