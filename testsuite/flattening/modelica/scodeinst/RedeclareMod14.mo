// name: RedeclareMod14
// keywords: redeclare modifier merge
// status: correct
//
// The modifiers of a replaceable component are kept when a derived class
// redeclares it.
//

model A
  parameter Integer typ = 0;
  parameter Real k = 0;
end A;

model B
  extends A;
  parameter Real T = 0;
end B;

model Base
  replaceable A a(typ = 1, k = 1);
  replaceable Real x(start = 1, min = 0) = 5;
end Base;

model Mid
  extends Base(a(typ = 2), x(start = 2, max = 8) = 6);
end Mid;

model Mid2
  extends Mid(redeclare replaceable B a(T = 9));
end Mid2;

model RedeclareMod14
  Mid m1(redeclare B a(k = 3, T = 4), redeclare Real x(nominal = 3));
  Mid2 m2(redeclare B a(k = 3));
end RedeclareMod14;

// Result:
// class RedeclareMod14
//   parameter Integer m1.a.typ = 2;
//   parameter Real m1.a.k = 3.0;
//   parameter Real m1.a.T = 4.0;
//   Real m1.x(min = 0.0, max = 8.0, start = 2.0, nominal = 3.0) = 6.0;
//   parameter Integer m2.a.typ = 2;
//   parameter Real m2.a.k = 3.0;
//   parameter Real m2.a.T = 0.0;
//   Real m2.x(min = 0.0, max = 8.0, start = 2.0) = 6.0;
// end RedeclareMod14;
// endResult
