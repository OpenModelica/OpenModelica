// name: UnboundParameter9
// keywords: structural parameter default value
// status: correct
//
// The implicit start value is also used for structural parameters, but not for
// mp.p.v: it has a value, which cannot be evaluated.
//

model UnboundParameter9
  type E = enumeration(a, b, c);

  record P
    parameter Real v[2];
    parameter Boolean h = v[2] > 0;
  end P;

  model M
    parameter P p;
    Real x;
  equation
    if p.h then
      x = time;
    else
      x = -time;
    end if;
  end M;

  parameter Integer n;
  parameter Integer m(min = 2);
  parameter Integer k[2];
  parameter Boolean b;
  parameter E e(min = E.b);
  Real x[n];
  Real y[m] = fill(time, m);
  Real z[k[1] + 1] = {time};
  Real c1 = time if not b;
  Real c2 = time if b;
  Real c3 = time if e == E.b;
  parameter Real w(fixed = false);
  parameter P q(v = {w, 2*w});
  M mp(p = q);
initial equation
  w = 2;
equation
  for i in 1:n loop
    x[i] = i;
  end for;
  annotation(__OpenModelica_commandLineOptions="--allowNonStandardModelica=implicitParameterStartAttribute");
end UnboundParameter9;

// Result:
// class UnboundParameter9
//   final parameter Integer n = 0;
//   final parameter Integer m(min = 2) = 2;
//   final parameter Integer k[1] = 0;
//   final parameter Integer k[2] = 0;
//   final parameter Boolean b = false;
//   final parameter enumeration(a, b, c) e(min = E.b) = E.b;
//   Real y[1];
//   Real y[2];
//   Real z[1];
//   Real c1 = time;
//   Real c3 = time;
//   parameter Real w(fixed = false);
//   parameter Real q.v[1] = w;
//   parameter Real q.v[2] = 2.0 * w;
//   parameter Boolean q.h = q.v[2] > 0.0;
//   parameter Real mp.p.v[1] = q.v[1];
//   parameter Real mp.p.v[2] = q.v[2];
//   final parameter Boolean mp.p.h = q.h;
//   Real mp.x;
// initial equation
//   w = 2.0;
// equation
//   y = {time, time};
//   z = {time};
//   if mp.p.h then
//     mp.x = time;
//   else
//     mp.x = -time;
//   end if;
// end UnboundParameter9;
// endResult
