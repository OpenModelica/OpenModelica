// name: FuncRecordModifierSize
// keywords: function, record, array, modifier, size
// status: incorrect
//
// The size of a variable can't depend on a modifier that is assigned in the
// algorithm section.
//

record R
  Integer n = 1;
end R;

function f
  input Real x;
  output Real y;
protected
  R r[2](n = {2, 3});
  Integer m = r[2].n;
  Real v1[size(r, 1)];
  Real v2[m];
algorithm
  v1 := {x, x};
  v2 := fill(x, m);
  y := sum(v1) + sum(v2);
end f;

model FuncRecordModifierSize
  Real y = f(time);
end FuncRecordModifierSize;
// Result:
// Error processing file: FuncRecordModifierSize.mo
// [flattening/modelica/scodeinst/FuncRecordModifierSize.mo:20:3-20:13:writable] Error: The language feature "size of v2 that depends on a modifier of a record" is not supported. Suggested workaround: Use a size that does not depend on m
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
