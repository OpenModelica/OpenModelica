// name: Cardinality5
// keywords: cardinality
// status: correct
// cflags: -d=-nfScalarize
//
// Tests cardinality of the elements of an array connector in a connect of
// arrays, which is not split without scalarization.
//

connector C
  Real e;
  flow Real f;
end C;

model A
  C inPort;
equation
  assert(cardinality(inPort) == 1, "not one");
  inPort.e = 1;
end A;

model B
  C outPort[3];
equation
  outPort.f = zeros(3);
end B;

model Cardinality5
  A a[2];
  B b[2];
equation
  connect(b.outPort[2], a.inPort);
end Cardinality5;

// Result:
// class Cardinality5
//   Real[2] a.inPort.e;
//   Real[2] a.inPort.f;
//   Real[2, 3] b.outPort.e;
//   Real[2, 3] b.outPort.f;
// equation
//   b.outPort[2].e = a.inPort.e;
//   for $i3 in 1:2 loop
//     b[$i3].outPort[2].f + a[$i3].inPort.f = 0.0;
//   end for;
//   b[1].outPort[1].f = 0.0;
//   b[1].outPort[3].f = 0.0;
//   b[2].outPort[1].f = 0.0;
//   b[2].outPort[3].f = 0.0;
//   for $i0 in 1:2 loop
//     a[$i0].inPort.e = 1.0;
//   end for;
//   for $i2 in 1:2 loop
//     b[$i2].outPort.f = fill(0.0, 3);
//   end for;
// end Cardinality5;
// endResult
