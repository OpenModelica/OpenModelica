// name: NoEvent5
// keywords: noEvent variability
// status: correct
//
// Legal uses of noEvent in equations of a discrete type and in Boolean
// function arguments.
//

function select
  input Boolean b;
  input Real x[2];
  output Real y;
algorithm
  y := if b then x[1] else x[2];
end select;

model NoEvent5
  parameter Real p = 3.7;
  parameter Integer i = noEvent(integer(p));
  Boolean b1(start = false, fixed = true);
  Boolean b2;
  Real r, s;
  Real x = time, out0, out1;
initial equation
  b2 = noEvent(time < 0.7);
equation
  when time > 0.5 then
    b1 = noEvent(time < 0.7);
  end when;
  when b1 then
    b2 = not pre(b2);
  end when;
  r = if noEvent(time < 0.5) then 1 else 2;
  s = select(noEvent(time < 0.5), {1, 2});
  (out0, out1) = spatialDistribution(0, 0, x, noEvent(time < 0.5), {0, 1}, {0, 0});
end NoEvent5;

// Result:
// function select
//   input Boolean b;
//   input Real[2] x;
//   output Real y;
// algorithm
//   y := if b then x[1] else x[2];
// end select;
//
// class NoEvent5
//   parameter Real p = 3.7;
//   parameter Integer i = noEvent(integer(p));
//   Boolean b1(start = false, fixed = true);
//   Boolean b2;
//   Real r;
//   Real s;
//   Real x = time;
//   Real out0;
//   Real out1;
// initial equation
//   b2 = noEvent(time < 0.7);
// equation
//   when time > 0.5 then
//     b1 = noEvent(time < 0.7);
//   end when;
//   when b1 then
//     b2 = not pre(b2);
//   end when;
//   r = if noEvent(time < 0.5) then 1.0 else 2.0;
//   s = select(noEvent(time < 0.5), {1.0, 2.0});
//   (out0, out1) = spatialDistribution(0.0, 0.0, x, noEvent(time < 0.5), {0.0, 1.0}, {0.0, 0.0});
// end NoEvent5;
// endResult
