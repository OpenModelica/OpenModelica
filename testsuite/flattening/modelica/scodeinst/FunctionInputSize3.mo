// name: FunctionInputSize3
// keywords: function, input, array size
// status: correct
//
// Valid sizes of inputs that depend on other inputs. The parameter n is not
// evaluated.
//

function f
  input Real a[:];
  input Real b[size(a, 1)];
  input Real c[size(a, 1), size(b, 1) + 1];
  output Real y = a*b + sum(c);
end f;

function g
  input Integer n;
  input Real x[n];
  output Real y = sum(x);
end g;

model FunctionInputSize3
  parameter Integer n = 2;
  Real u[2] = {time, 2};
  Real v[2, 3] = {{1, 2, 3}, {4, 5, time}};
  Real z1 = f({1, 2}, u, v);
  Real z2 = g(2, u);
  Real z3 = g(n, u);
end FunctionInputSize3;

// Result:
// function f
//   input Real[:] a;
//   input Real[size(a, 1)] b;
//   input Real[size(a, 1), size(b, 1) + 1] c;
//   output Real y = a * b + sum(c);
// end f;
//
// function g
//   input Integer n;
//   input Real[n] x;
//   output Real y = sum(x);
// end g;
//
// class FunctionInputSize3
//   parameter Integer n = 2;
//   Real u[1];
//   Real u[2];
//   Real v[1,1];
//   Real v[1,2];
//   Real v[1,3];
//   Real v[2,1];
//   Real v[2,2];
//   Real v[2,3];
//   Real z1 = f({1.0, 2.0}, u, v);
//   Real z2 = g(2, u);
//   Real z3 = g(n, u);
// equation
//   u = {time, 2.0};
//   v = {{1.0, 2.0, 3.0}, {4.0, 5.0, time}};
// end FunctionInputSize3;
// endResult
