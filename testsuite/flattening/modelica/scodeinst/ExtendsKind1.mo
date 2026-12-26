// name: ExtendsKind1
// keywords:
// status: correct
//
// Checks which kinds of base classes MLS 3.7 section 7.1.3 allows.
//

model ExtendsKind1
  partial model Icon
  end Icon;

  class C
  end C;

  record R
    extends C;
    Real x = 1;
  end R;

  block B
    extends R;
  end B;

  model M
    extends B;
  end M;

  connector Con
    extends R;
  end Con;

  block B2
    extends M;
  end B2;

  package P
    extends Icon;
    constant Real c = 1;
  end P;

  M m;
  B2 b;
  Real y = P.c;
end ExtendsKind1;

// Result:
// class ExtendsKind1
//   Real m.x = 1.0;
//   Real b.x = 1.0;
//   Real y = 1.0;
// end ExtendsKind1;
// [flattening/modelica/scodeinst/ExtendsKind1.mo:33:5-33:14:writable] Warning: The kind of the base class is not allowed: block B2 extends model M.
// [flattening/modelica/scodeinst/ExtendsKind1.mo:37:5-37:17:writable] Warning: The kind of the base class is not allowed: package P extends model Icon.
//
// endResult
