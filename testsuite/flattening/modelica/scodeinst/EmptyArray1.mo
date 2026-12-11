// name: EmptyArray1
// keywords:
// status: correct
//
// Equations of size zero are removed, but the calls in them that may have
// side effects are kept.
//

function f
  input Real x;
  output Real y[0];
algorithm
  assert(x < 2, "x is too big");
end f;

function g
  input Real x;
  output Real y[0] = f(x);
end g;

function h
  input Real x;
  output Real y[0];
end h;

function k
  input Real x;
  output Real y[0];
algorithm
  assert(x < 3, "x is too big for k");
end k;

function m1
  input Real x;
  input Integer n;
  output Real y[0];
algorithm
  if n > 0 then
    y := m2(x, n - 1);
  end if;
  y := k(x);
end m1;

function m2
  input Real x;
  input Integer n;
  output Real y[0] = m1(x, n);
end m2;

function r
  input Integer n;
  output Real y[0];
algorithm
  if n > 0 then
    y := r(n - 1);
  end if;
end r;

model EmptyArray1
  Real x[0];
  Real y[0];
equation
  x = ones(size(x, 1));
  h(time) = g(time);
  zeros(0) = if time > 0.5 then f(time) else h(time);
  zeros(0) = m1(time, 2);
  zeros(0) = m2(time, 2);
  zeros(0) = r(3);
algorithm
  y := g(time) + h(time);
end EmptyArray1;

// Result:
// function f
//   input Real x;
//   output Real[0] y;
// algorithm
//   assert(x < 2.0, "x is too big");
// end f;
//
// function g
//   input Real x;
//   output Real[0] y = f(x);
// end g;
//
// function k
//   input Real x;
//   output Real[0] y;
// algorithm
//   assert(x < 3.0, "x is too big for k");
// end k;
//
// function m1
//   input Real x;
//   input Integer n;
//   output Real[0] y;
// algorithm
//   if n > 0 then
//     m2(x, n - 1);
//   end if;
//   k(x);
// end m1;
//
// function m2
//   input Real x;
//   input Integer n;
//   output Real[0] y = m1(x, n);
// end m2;
//
// class EmptyArray1
// equation
//   g(time);
//   if time > 0.5 then
//     f(time);
//   end if;
//   m1(time, 2);
//   m2(time, 2);
// algorithm
//   g(time);
// end EmptyArray1;
// endResult
