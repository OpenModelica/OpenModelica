// name: RedeclareElementComp6
// keywords: redeclare lookup
// status: correct
//
// A reference to a redeclared component from outside of the class.
//

record R1
  Real x = 1.0;
end R1;

record R2
  Real x = 2.0;
  Real y = 3.0;
end R2;

model Base
  Real before = 4.0;
  replaceable R1 r;
  replaceable Real s = 5.0;
end Base;

model Derived
  extends Base;
  redeclare R2 r;
  redeclare Real s = 6.0;
  Real after = 7.0;
  Real last = 8.0;
end Derived;

model Derived2
  extends Derived;
  Real own = 9.0;
end Derived2;

model RedeclareElementComp6
  Derived d;
  Derived2 d2;
  Real x = d.r.x;
  Real y = d.r.y;
  Real s = d.s;
  Real b = d.before;
  Real a = d.after;
  Real l = d.last;
  Real y2 = d2.r.y;
  Real s2 = d2.s;
  Real o2 = d2.own;
end RedeclareElementComp6;

// Result:
// class RedeclareElementComp6
//   Real d.before = 4.0;
//   Real d.r.x = 2.0;
//   Real d.r.y = 3.0;
//   Real d.s = 6.0;
//   Real d.after = 7.0;
//   Real d.last = 8.0;
//   Real d2.before = 4.0;
//   Real d2.r.x = 2.0;
//   Real d2.r.y = 3.0;
//   Real d2.s = 6.0;
//   Real d2.after = 7.0;
//   Real d2.last = 8.0;
//   Real d2.own = 9.0;
//   Real x = d.r.x;
//   Real y = d.r.y;
//   Real s = d.s;
//   Real b = d.before;
//   Real a = d.after;
//   Real l = d.last;
//   Real y2 = d2.r.y;
//   Real s2 = d2.s;
//   Real o2 = d2.own;
// end RedeclareElementComp6;
// endResult
