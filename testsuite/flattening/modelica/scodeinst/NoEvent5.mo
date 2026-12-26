// name: NoEvent5
// keywords: noEvent variability
// status: correct
//
// Legal uses of noEvent in equations of a discrete type.
//

model NoEvent5
  parameter Real p = 3.7;
  parameter Integer i = noEvent(integer(p));
  Boolean b1(start = false, fixed = true);
  Boolean b2;
  Real r;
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
end NoEvent5;

// Result:
// class NoEvent5
//   parameter Real p = 3.7;
//   parameter Integer i = noEvent(integer(p));
//   Boolean b1(start = false, fixed = true);
//   Boolean b2;
//   Real r;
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
// end NoEvent5;
// endResult
