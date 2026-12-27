// name: DuplicateElements13
// keywords:
// status: correct
//
// The second component differs in a nested modifier or in a redeclaration, #11752.
//

model A
  Real x;
end A;

model B
  extends A;
  Real y;
end B;

model C
  replaceable A a;
end C;

model D
  extends C(redeclare B a(y = 2));
end D;

model E
  C c;
end E;

model DuplicateElements13
  model F
    extends D;
    extends C(redeclare B a(y = 3));
  end F;

  model G
    extends E(c(a(x = 1)));
    extends E;
  end G;

  model Identical
    extends D;
    extends C(redeclare B a(y = 2));
  end Identical;

  F f(a(x = 4));
  G g;
  Identical i(a(x = 5));
end DuplicateElements13;

// Result:
// class DuplicateElements13
//   Real f.a.x = 4.0;
//   Real f.a.y = 2.0;
//   Real g.c.a.x = 1.0;
//   Real i.a.x = 5.0;
//   Real i.a.y = 2.0;
// end DuplicateElements13;
// [flattening/modelica/scodeinst/DuplicateElements13.mo:22:13-22:33:writable] Notification: From here:
// [flattening/modelica/scodeinst/DuplicateElements13.mo:32:15-32:35:writable] Warning: Duplicate elements (due to inherited elements) must be identical. Only the first one is used:
//   first element is:  Real a.y = 2
//   second element is: Real a.y = 3
// [flattening/modelica/scodeinst/DuplicateElements13.mo:26:3-26:6:writable] Warning: Duplicate elements (due to inherited elements) must be identical. Only the first one is used:
//   first element is:  Real c.a.x = 1
//   second element is: Real c.a.x
//
// endResult
