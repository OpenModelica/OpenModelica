// name: mod10.mo
// keywords:
// status: correct
//
//

model A
  Real x;
end A;

model B
  A a(x);
end B;

// Result:
// class B
//   Real a.x;
// end B;
// [flattening/modelica/scodeinst/mod10.mo:12:7-12:8:writable] Warning: The modifier x has no value and is ignored.
//
// endResult
