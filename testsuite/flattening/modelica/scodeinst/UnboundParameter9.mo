// name: UnboundParameter9
// keywords: structural parameter default value
// status: correct
//
// The implicit start value is also used for structural parameters.
//

model UnboundParameter9
  type E = enumeration(a, b, c);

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
// equation
//   y = {time, time};
//   z = {time};
// end UnboundParameter9;
// endResult
