// name: RecordBinding22
// keywords:
// status: correct
//
// The initial equation for r also determines the fields of nested records.
//

record Sub
  Real x;
end Sub;

record Inner
  parameter Real k = 2.0;
  parameter Sub s;
end Inner;

record Outer
  parameter Real a = 1.0;
  parameter Sub m;
  parameter Inner nested(s = m);
end Outer;

function f
  input Real p;
  output Outer r;
algorithm
  r := Outer(p, Sub(p + 1.0), Inner(p + 2.0, Sub(p + 3.0)));
end f;

model RecordBinding22
  parameter Real p = 1.0 annotation(Evaluate = false);
  final parameter Outer r = f(p);
end RecordBinding22;

// Result:
// function Inner "Automatically generated record constructor for Inner"
//   input Real k = 2.0;
//   input Sub s;
//   output Inner res;
// end Inner;
//
// function Outer "Automatically generated record constructor for Outer"
//   input Real a = 1.0;
//   input Sub m;
//   input Inner nested;
//   output Outer res;
// end Outer;
//
// function Sub "Automatically generated record constructor for Sub"
//   input Real x;
//   output Sub res;
// end Sub;
//
// function f
//   input Real p;
//   output Outer r;
// algorithm
//   r := Outer(p, Sub(p + 1.0), Inner(p + 2.0, Sub(p + 3.0)));
// end f;
//
// class RecordBinding22
//   parameter Real p = 1.0;
//   final parameter Real r.a(fixed = false);
//   final parameter Real r.m.x(fixed = false);
//   final parameter Real r.nested.k(fixed = false);
//   final parameter Real r.nested.s.x(fixed = false);
// initial equation
//   r = f(p);
// end RecordBinding22;
// endResult
