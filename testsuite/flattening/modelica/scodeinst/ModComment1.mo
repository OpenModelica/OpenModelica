// name: ModComment1
// keywords: modifier, description string
// status: correct
//
// The description string of a modifier overrides the one of the element,
// MLS 3.7 section 7.2.
//

model A
  parameter Real p = 1 "old p";
  Real u "old u" annotation(Dialog(tab = "t"));
  Real w "old w";
  Real v "old v";
  R r "old r";
equation
  w = 1;
  v = 2;
end A;

record R
  Real x = 1 "old x";
end R;

model B
  extends A(u = time "B.u", w "B.w", r(x "B.x"));
end B;

model ModComment1
  A a(u = time "a.u", v(start = 1) "a.v");
  B b1;
  B b2(p = 2 "b2.p", w(start = 2) "b2.w", u(start = 3));
  A c[2](each u = time "c.u");
end ModComment1;

// Result:
// class ModComment1
//   parameter Real a.p = 1.0 "old p";
//   Real a.u = time "a.u";
//   Real a.w "old w";
//   Real a.v(start = 1.0) "a.v";
//   Real a.r.x = 1.0 "old x";
//   parameter Real b1.p = 1.0 "old p";
//   Real b1.u = time "B.u";
//   Real b1.w "B.w";
//   Real b1.v "old v";
//   Real b1.r.x = 1.0 "B.x";
//   parameter Real b2.p = 2.0 "b2.p";
//   Real b2.u(start = 3.0) = time "B.u";
//   Real b2.w(start = 2.0) "b2.w";
//   Real b2.v "old v";
//   Real b2.r.x = 1.0 "B.x";
//   parameter Real c[1].p = 1.0 "old p";
//   Real c[1].u = time "c.u";
//   Real c[1].w "old w";
//   Real c[1].v "old v";
//   Real c[1].r.x = 1.0 "old x";
//   parameter Real c[2].p = 1.0 "old p";
//   Real c[2].u = time "c.u";
//   Real c[2].w "old w";
//   Real c[2].v "old v";
//   Real c[2].r.x = 1.0 "old x";
// equation
//   a.w = 1.0;
//   a.v = 2.0;
//   b1.w = 1.0;
//   b1.v = 2.0;
//   b2.w = 1.0;
//   b2.v = 2.0;
//   c[1].w = 1.0;
//   c[1].v = 2.0;
//   c[2].w = 1.0;
//   c[2].v = 2.0;
// end ModComment1;
// endResult
