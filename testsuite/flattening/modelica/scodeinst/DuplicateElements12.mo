// name: DuplicateElements12
// keywords:
// status: correct
//
// The modifiers of the second component are ignored, #16684.
//

model M
  parameter Real p = 1;
  parameter Real q = p;
end M;

partial model A
  Real x;
  M m;
end A;

model DuplicateElements12
  extends A;
  Real x(min = 0);
  M m(p = 2);
equation
  x = m.q;
end DuplicateElements12;

// Result:
// class DuplicateElements12
//   Real x;
//   parameter Real m.p = 1.0;
//   parameter Real m.q = m.p;
// equation
//   x = m.q;
// end DuplicateElements12;
// [flattening/modelica/scodeinst/DuplicateElements12.mo:15:3-15:6:writable] Notification: From here:
// [flattening/modelica/scodeinst/DuplicateElements12.mo:21:3-21:13:writable] Warning: Duplicate elements (due to inherited elements) must be identical. Only the first one is used:
//   first element is:  M m
//   second element is: M m(p = 2)
//
// endResult
