// name: CevalFuncRecord9
// keywords:
// status: correct
//
// The size of the array s.v comes from the function call.
//

record S
  parameter Integer n;
  Real v[n];
end S;

function f
  input Integer n;
  output S s(n = n);
algorithm
  s.v := fill(3, n);
end f;

model CevalFuncRecord9
  parameter Integer n = 2;
  parameter S s = f(n);
end CevalFuncRecord9;

// Result:
// class CevalFuncRecord9
//   parameter Integer n = 2;
//   final parameter Integer s.n = 2;
//   parameter Real s.v[1] = 3.0;
//   parameter Real s.v[2] = 3.0;
// end CevalFuncRecord9;
// endResult
