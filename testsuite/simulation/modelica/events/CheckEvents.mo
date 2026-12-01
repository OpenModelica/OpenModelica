model CheckSqrt
 Real x(start=1);
 Real y(start=1);
 Real u = 1 - time;
 parameter Real c = 1;
equation
 // u > 0 switches at time = 1, so sqrt(u) is not used for u < 0 after the event
 der(x) = if (u>0) then -c*sqrt(u) else 0;
 // this should be ok
 der(y) = if (noEvent(u>0)) then -c*sqrt(u) else 0;
end CheckSqrt;

model CheckSqrtAlways
 Real x(start=1);
 Real u = 1 - time;
equation
 // this equation causes a model error sqrt(u) for u < 0 after time = 1
 der(x) = -sqrt(u);
end CheckSqrtAlways;

