// name: ImpureRecordConstructor
// keywords: record, constructor, impure
// status: correct
//
// The constructor of a record can not be declared as impure, so there is no
// warning for it.
//

impure function f
  output Real x;
external "C" x = rand();
end f;

record R
  parameter Real x = f();
end R;

function g
  output Real x = f();
end g;

model ImpureRecordConstructor
  R r;
  parameter Real y(fixed = false);
initial equation
  y = g();
end ImpureRecordConstructor;

// Result:
// impure function f
//   output Real x;
//
//   external "C" x = rand();
// end f;
//
// impure function g
//   output Real x = f();
// end g;
//
// class ImpureRecordConstructor
//   parameter Real r.x = f();
//   parameter Real y(fixed = false);
// initial equation
//   y = g();
// end ImpureRecordConstructor;
// [flattening/modelica/scodeinst/ImpureRecordConstructor.mo:18:1-20:6:writable] Warning: Pure function 'g' contains a call to impure function 'f'.
//
// endResult
