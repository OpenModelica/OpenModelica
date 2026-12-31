// name: Inline6
// keywords: inline default output
// status: correct
//
// An inlined function uses the default value of an output that it reads.

model Inline6
  function f
    input Real u;
    output Real y = 1;
  algorithm
    y := y + u;
    annotation(__OpenModelica_EarlyInline = true);
  end f;

  function g
    input Real u;
    output Real y;
  algorithm
    y := if u > 0 then u else y;
    annotation(__OpenModelica_EarlyInline = true);
  end g;

  Real y = 10;
  Real a = f(time);
  Real b = g(time);
end Inline6;

// Result:
// class Inline6
//   Real y = 10.0;
//   Real a = 1.0 + time;
//   Real b = Inline6.g(time);
// end Inline6;
// [flattening/modelica/scodeinst/Inline6.mo:20:5-20:32:writable] Warning: 'y' is used uninitialized and may cause unexpected behaviour. This is deprecated and will become an error in future releases.
//
// endResult
