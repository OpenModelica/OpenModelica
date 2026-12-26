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

model CevalFuncRecord10
  constant R c1[2] = elements(2);
  constant R c2[3] = slices({1, 2, 3});
  constant Real c3 = mixed(2);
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
// end CevalFuncRecord10;
// endResult
