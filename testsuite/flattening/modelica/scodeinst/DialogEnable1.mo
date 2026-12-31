// name: DialogEnable1
// keywords: parameter start Dialog enable
// status: correct
//
// No warning for a parameter that uses its start value if the input field is
// disabled (MLS 3.7, section 8.6).
//

block B
  parameter Boolean useA = true;
  parameter Integer kind = 2;
  parameter Real a(start = 1) annotation(Dialog(group = "Use", enable = useA));
  parameter Real b(start = 2) annotation(Dialog(enable = not useA));
  parameter Real c(start = 3) annotation(Dialog(enable = kind == 1));
  parameter Real d(start = 4) annotation(Dialog(enable = false));
  parameter Real e(start = 5) annotation(Dialog(group = "Other"));
  parameter Real f(start = 6);
end B;

model DialogEnable1
  B b1;
  B b2(useA = false, kind = 1, f = 7);
end DialogEnable1;

// Result:
// class DialogEnable1
//   parameter Boolean b1.useA = true;
//   parameter Integer b1.kind = 2;
//   parameter Real b1.a(start = 1.0) = 1.0;
//   parameter Real b1.b(start = 2.0) = 2.0;
//   parameter Real b1.c(start = 3.0) = 3.0;
//   parameter Real b1.d(start = 4.0) = 4.0;
//   parameter Real b1.e(start = 5.0) = 5.0;
//   parameter Real b1.f(start = 6.0) = 6.0;
//   parameter Boolean b2.useA = false;
//   parameter Integer b2.kind = 1;
//   parameter Real b2.a(start = 1.0) = 1.0;
//   parameter Real b2.b(start = 2.0) = 2.0;
//   parameter Real b2.c(start = 3.0) = 3.0;
//   parameter Real b2.d(start = 4.0) = 4.0;
//   parameter Real b2.e(start = 5.0) = 5.0;
//   parameter Real b2.f(start = 6.0) = 7.0;
// end DialogEnable1;
// [flattening/modelica/scodeinst/DialogEnable1.mo:16:3-16:66:writable] Warning: Parameter b1.e has no value, and is fixed during initialization (fixed=true), using available start value (start=5) as default value.
// [flattening/modelica/scodeinst/DialogEnable1.mo:17:3-17:30:writable] Warning: Parameter b1.f has no value, and is fixed during initialization (fixed=true), using available start value (start=6) as default value.
// [flattening/modelica/scodeinst/DialogEnable1.mo:16:3-16:66:writable] Warning: Parameter b2.e has no value, and is fixed during initialization (fixed=true), using available start value (start=5) as default value.
// [flattening/modelica/scodeinst/DialogEnable1.mo:12:3-12:79:writable] Warning: Parameter b1.a has no value, and is fixed during initialization (fixed=true), using available start value (start=1.0) as default value.
// [flattening/modelica/scodeinst/DialogEnable1.mo:13:3-13:68:writable] Warning: Parameter b2.b has no value, and is fixed during initialization (fixed=true), using available start value (start=2.0) as default value.
// [flattening/modelica/scodeinst/DialogEnable1.mo:14:3-14:69:writable] Warning: Parameter b2.c has no value, and is fixed during initialization (fixed=true), using available start value (start=3.0) as default value.
//
// endResult
