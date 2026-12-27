// name: BuiltinAttribute20
// keywords:
// status: correct
//

model BuiltinAttribute20
  Real x[3](each start);
end BuiltinAttribute20;

// Result:
// class BuiltinAttribute20
//   Real x[1];
//   Real x[2];
//   Real x[3];
// end BuiltinAttribute20;
// [flattening/modelica/scodeinst/BuiltinAttribute20.mo:7:18-7:23:writable] Warning: The modifier start has no value and is ignored.
//
// endResult
