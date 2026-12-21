// name: CevalFuncAlias1
// keywords:
// status: correct
//
// An array assigned to a variable in a function is a copy: assigning to an
// element of the variable does not change the array it was copied from.

package P
  constant Real c[3] = {1, 2, 3};

  function f
    input Real x[:];
    output Real y[size(x, 1)];
  protected
    Real t[size(x, 1)];
  algorithm
    t := x;
    t[1] := -1;
    y := x;
  end f;

  function g
    output Real y[2, 2];
  protected
    Real t[2, 2];
  algorithm
    t := {{1, 2}, {3, 4}};
    y := t;
    t[1, 2] := 0;
  end g;

  function h
    output Real r[3];
  algorithm
    r := c;
    r[2] := 10;
  end h;
end P;

model CevalFuncAlias1
  constant Real x[2] = P.f({5, 6});
  constant Real y[2, 2] = P.g();
  constant Real z[3] = P.h();
  constant Real w[3] = P.c;
end CevalFuncAlias1;

// Result:
// class CevalFuncAlias1
//   constant Real x[1] = 5.0;
//   constant Real x[2] = 6.0;
//   constant Real y[1,1] = 1.0;
//   constant Real y[1,2] = 2.0;
//   constant Real y[2,1] = 3.0;
//   constant Real y[2,2] = 4.0;
//   constant Real z[1] = 1.0;
//   constant Real z[2] = 10.0;
//   constant Real z[3] = 3.0;
//   constant Real w[1] = 1.0;
//   constant Real w[2] = 2.0;
//   constant Real w[3] = 3.0;
// end CevalFuncAlias1;
// endResult
