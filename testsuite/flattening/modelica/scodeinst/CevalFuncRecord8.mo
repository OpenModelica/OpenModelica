// name: CevalFuncRecord8
// keywords:
// status: correct
//
// Assigns the fields of record variables that have a declaration equation.
//

record R
  Real x;
  Real y[2];
end R;

record N
  R r;
  Integer k;
end N;

function f
  input Real u;
  output N n = N(R(1, {2, 3}), 4);
protected
  R q = R(5, {6, 7});
algorithm
  q.y[2] := u;
  n.r := q;
  n.r.x := 2*u;
  n.k := 8;
end f;

model CevalFuncRecord8
  constant N n = f(10);
end CevalFuncRecord8;

// Result:
// class CevalFuncRecord8
//   constant Real n.r.x = 20.0;
//   constant Real n.r.y[1] = 6.0;
//   constant Real n.r.y[2] = 10.0;
//   constant Integer n.k = 8;
// end CevalFuncRecord8;
// endResult
