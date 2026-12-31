// name: FuncRecordModifier
// keywords: function, record, array, modifier
// status: correct
//
// Modifiers of arrays of records and of nested records in functions.
//

model FuncRecordModifier
  record R
    Real a = 1;
    Real b[2] = {a, 1};
    Real c = 2*a;
    String s = "x";
  end R;

  record N
    Real q = 5;
    R r[2](each a = q, s = {"y", "z"});
    Real d = r[2].c;
  end N;

  record S
    R r;
    Real z = 3;
  end S;

  function arrayModifier
    input Real v[2];
    output Real y[4];
  protected
    R r[2](a = v + v, b = {{1.0, 2.0}, v}, s = {"p", "q"});
  algorithm
    y := {r[2].a, r[2].c, r[1].b[2], if r[1].s + r[2].s == "pq" then r[2].b[1] else 0};
  end arrayModifier;

  function eachModifier
    input Real v[2];
    output R r[2](each a = v[2]);
  algorithm
    r[1].b[2] := r[2].c;
  end eachModifier;

  function matrixModifier
    input Real m[2,2];
    input Integer n;
    output Real y[2];
  protected
    R r[n,2](a = m);
  algorithm
    y := {r[2,1].a, r[1,2].c};
  end matrixModifier;

  function nestedModifier
    input Real x;
    output Real y[4];
  protected
    S s(r(a = x), z = 4);
    N n;
    N m[2](q = {7, x}, r(each b = {8, 9}));
  algorithm
    y := {s.r.c + s.z, n.r[1].a + n.d, m[2].r[1].a, m[1].d + m[1].r[2].b[2]};
  end nestedModifier;

  function dependent
    input Real x;
    output Real y;
  protected
    R r[2](a = {x, 3*x});
    Real k = r[2].a + 1;
    R t(a = k);
    Real u = t.c;
  algorithm
    y := u;
  end dependent;

  constant Real y1[4] = arrayModifier({2, 4});
  constant Real y2[4] = {r2[2].a, r2[1].c, r2[1].b[1], r2[1].b[2]};
  constant R r2[2] = eachModifier({0, 2});
  constant Real y3[2] = matrixModifier([2, 4; 6, 8], 2);
  constant Real y4[4] = nestedModifier(2);
  constant Real y5 = dependent(2);
end FuncRecordModifier;
// Result:
// class FuncRecordModifier
//   constant Real y1[1] = 8.0;
//   constant Real y1[2] = 16.0;
//   constant Real y1[3] = 2.0;
//   constant Real y1[4] = 2.0;
//   constant Real y2[1] = 2.0;
//   constant Real y2[2] = 4.0;
//   constant Real y2[3] = 2.0;
//   constant Real y2[4] = 4.0;
//   constant Real r2[1].a = 2.0;
//   constant Real r2[1].b[1] = 2.0;
//   constant Real r2[1].b[2] = 4.0;
//   constant Real r2[1].c = 4.0;
//   constant String r2[1].s = "x";
//   constant Real r2[2].a = 2.0;
//   constant Real r2[2].b[1] = 2.0;
//   constant Real r2[2].b[2] = 1.0;
//   constant Real r2[2].c = 4.0;
//   constant String r2[2].s = "x";
//   constant Real y3[1] = 6.0;
//   constant Real y3[2] = 8.0;
//   constant Real y4[1] = 8.0;
//   constant Real y4[2] = 15.0;
//   constant Real y4[3] = 2.0;
//   constant Real y4[4] = 23.0;
//   constant Real y5 = 14.0;
// end FuncRecordModifier;
// endResult
