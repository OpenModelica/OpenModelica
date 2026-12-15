// name: FuncBuiltinDiv2
// keywords: div simplify
// status: correct
//
// Tests the simplification of div with the divisor 1 or -1, e.g. in the size
// max(div(1 - n, -1) + 1, 0) of the range n:-1:1.
//

model FuncBuiltinDiv2
  parameter Integer n = 3;
  Integer i1 = div(n + 1, 1);
  Integer i2 = div(n - 1, -1);
  Integer i3 = max(div(1 - n, -1) + 1, 0);
  Real r1 = div(time, 1);
end FuncBuiltinDiv2;

// Result:
// class FuncBuiltinDiv2
//   parameter Integer n = 3;
//   Integer i1 = n + 1;
//   Integer i2 = -(n - 1);
//   Integer i3 = max(n, 0);
//   Real r1 = div(time, 1.0);
// end FuncBuiltinDiv2;
// endResult
