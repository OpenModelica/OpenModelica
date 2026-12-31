// name: CevalFuncRecord10
// keywords: function evaluation, record array, assignment
// status: correct
//
// The fields of the elements of a record array are assigned one by one.
//

record S
  Real b[2];
end S;

record R
  Real a;
  S s[2];
end R;

function elements
  input Integer n;
  output R r[n];
algorithm
  for i in 1:n loop
    r[i].a := i;
    for j in 1:2 loop
      r[i].s[j].b[1] := 10*i + j;
      r[i].s[j].b[2] := r[i].a + r[i].s[j].b[1];
    end for;
  end for;
end elements;

function slices
  input Real x[:];
  output R r[size(x, 1)];
algorithm
  r.a := 2*x;
  r[1:2].s[2].b := {{1, 2}, {3, 4}};
  r[:].s[1].b[2] := x;
  r[:].s[1].b[1] := fill(0, size(x, 1));
  r[3:size(x, 1)].s[2] := fill(S({5, 6}), size(x, 1) - 2);
end slices;

function mixed
  input Integer n;
  output Real y;
protected
  R r[n], q;
algorithm
  q := R(1, {S({2, 3}), S({4, 5})});
  for i in 1:n loop
    r[i] := q;
    r[i].a := r[i].a + i;
    q.s[1].b[1] := 7;
  end for;
  y := sum(r.a) + 100*r[1].s[1].b[1] + 1000*r[n].s[1].b[1];
end mixed;

record D
  Real a = 1;
  Real b[2] = {a, 2};
  Real c = 2*a + b[2];
end D;

record E
  Real q = 5;
  D d[2](each a = q);
  Real z = d[2].c;
end E;

function defaults
  output Real y[4];
protected
  D d[2];
  E e[2];
algorithm
  d[1].a := 3;
  y := {d[1].c, d[2].b[1], e[1].d[2].c, e[2].z};
end defaults;

record F
  Real a;
  Real b = 2*a;
  Real c = b + 1;
end F;

function withoutValue
  output Real y[2];
protected
  F f[2];
algorithm
  f[1].a := 3;
  f[2] := F(4);
  y := {f[1].a, f[2].c};
end withoutValue;

model CevalFuncRecord10
  constant R c1[2] = elements(2);
  constant R c2[3] = slices({1, 2, 3});
  constant Real c3 = mixed(2);
  constant Real c4[4] = defaults();
  constant Real c5[2] = withoutValue();
end CevalFuncRecord10;

// Result:
// class CevalFuncRecord10
//   constant Real c1[1].a = 1.0;
//   constant Real c1[1].s[1].b[1] = 11.0;
//   constant Real c1[1].s[1].b[2] = 12.0;
//   constant Real c1[1].s[2].b[1] = 12.0;
//   constant Real c1[1].s[2].b[2] = 13.0;
//   constant Real c1[2].a = 2.0;
//   constant Real c1[2].s[1].b[1] = 21.0;
//   constant Real c1[2].s[1].b[2] = 23.0;
//   constant Real c1[2].s[2].b[1] = 22.0;
//   constant Real c1[2].s[2].b[2] = 24.0;
//   constant Real c2[1].a = 2.0;
//   constant Real c2[1].s[1].b[1] = 0.0;
//   constant Real c2[1].s[1].b[2] = 1.0;
//   constant Real c2[1].s[2].b[1] = 1.0;
//   constant Real c2[1].s[2].b[2] = 2.0;
//   constant Real c2[2].a = 4.0;
//   constant Real c2[2].s[1].b[1] = 0.0;
//   constant Real c2[2].s[1].b[2] = 2.0;
//   constant Real c2[2].s[2].b[1] = 3.0;
//   constant Real c2[2].s[2].b[2] = 4.0;
//   constant Real c2[3].a = 6.0;
//   constant Real c2[3].s[1].b[1] = 0.0;
//   constant Real c2[3].s[1].b[2] = 3.0;
//   constant Real c2[3].s[2].b[1] = 5.0;
//   constant Real c2[3].s[2].b[2] = 6.0;
//   constant Real c3 = 7205.0;
//   constant Real c4[1] = 4.0;
//   constant Real c4[2] = 1.0;
//   constant Real c4[3] = 12.0;
//   constant Real c4[4] = 12.0;
//   constant Real c5[1] = 3.0;
//   constant Real c5[2] = 9.0;
// end CevalFuncRecord10;
// endResult
