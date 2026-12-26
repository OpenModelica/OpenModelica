// name: RedeclareMod15
// keywords: redeclare modifier merge class
// status: correct
//
// The modifiers of a replaceable class are kept when a derived class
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
  replaceable model M = A(typ = 1, k = 1);
  M m;
end Base;

model Mid
  extends Base(M(typ = 2));
end Mid;

model RedeclareMod15
  extends Mid(redeclare model M = B(T = 4));
end RedeclareMod15;

// Result:
// class RedeclareMod15
//   parameter Integer m.typ = 2;
//   parameter Real m.k = 1.0;
//   parameter Real m.T = 4.0;
// end RedeclareMod15;
// endResult
