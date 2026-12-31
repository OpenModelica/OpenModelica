// name: FunctionCompOrder7
// keywords:
// status: correct
//
// Checks that the fields of a record may depend on each other, and that an
// output may depend on a local variable.
//

record R
  Real a;
  Real b;
end R;

function f
  input Real x;
  output R r(a = z, b = 2 * r.a);
protected
  Real z = x + 1;
algorithm
end f;

model FunctionCompOrder7
  R r = f(time);
end FunctionCompOrder7;

// Result:
// function R "Automatically generated record constructor for R"
//   input Real a;
//   input Real b;
//   output R res;
// end R;
//
// function f
//   input Real x;
//   output R r;
//   protected Real z = x + 1.0;
// algorithm
// end f;
//
// class FunctionCompOrder7
//   Real r.a;
//   Real r.b;
// equation
//   r = f(time);
// end FunctionCompOrder7;
// endResult
