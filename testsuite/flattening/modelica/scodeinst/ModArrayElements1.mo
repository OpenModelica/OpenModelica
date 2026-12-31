// name: ModArrayElements1
// keywords: modifier, array, type
// status: correct
//
// The elements of an array in a modifier can have different types.
//

model A
  Real x[:];
end A;

record R1
  Real a;
end R1;

record R2
  Integer a;
end R2;

model B
  R1 r;
end B;

model ModArrayElements1
  parameter Boolean p = false;
  A a[2](x = {{1, 2}, {time, 3}});
  A c[2](x = {if p then {1, 2} else {1, 2, 3}, {1.0, 2.0, 3.0}});
  B b[2](r = {R1(1), R2(2)});
  R1 r[2] = {R2(1), R1(2)};
end ModArrayElements1;
// Result:
// class ModArrayElements1
//   final parameter Boolean p = false;
//   Real a[1].x[1];
//   Real a[1].x[2];
//   Real a[2].x[1];
//   Real a[2].x[2];
//   Real c[1].x[1];
//   Real c[1].x[2];
//   Real c[1].x[3];
//   Real c[2].x[1];
//   Real c[2].x[2];
//   Real c[2].x[3];
//   Real b[1].r.a = 1.0;
//   Real b[2].r.a = 2.0;
//   Real r[1].a = 1.0;
//   Real r[2].a = 2.0;
// equation
//   a[1].x = {1.0, 2.0};
//   a[2].x = {time, 3.0};
//   c[1].x = {1.0, 2.0, 3.0};
//   c[2].x = {1.0, 2.0, 3.0};
// end ModArrayElements1;
// endResult
