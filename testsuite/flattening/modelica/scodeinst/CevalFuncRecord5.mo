// name: CevalFuncRecord5
// keywords:
// status: correct
//
//

record R
  parameter Real x;
  parameter Real y(fixed = false);
end R;

function f
  input R inR;
  output R outR;
algorithm
  outR.x := inR.x;
end f;

model CevalFuncRecord5
  parameter R r1(x = 2.0);
  parameter R r2 = f(r1) annotation(Evaluate=true);
end CevalFuncRecord5;

// Result:
// function R "Automatically generated record constructor for R"
//   input Real x;
//   input Real y;
//   output R res;
// end R;
//
// function f
//   input R inR;
//   output R outR;
// algorithm
//   outR.x := inR.x;
// end f;
//
// class CevalFuncRecord5
//   parameter Real r1.x = 2.0;
//   parameter Real r1.y(fixed = false);
//   parameter Real r2.x(fixed = false);
//   parameter Real r2.y(fixed = false);
// initial equation
//   r2 = f(r1);
// end CevalFuncRecord5;
// endResult
