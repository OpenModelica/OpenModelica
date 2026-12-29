// name: ExtendsKind2
// keywords:
// status: incorrect
// cflags: --strict
//
// A base class of a wrong kind is an error with --strict.
//

model ExtendsKind2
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
end ExtendsKind2;

// Result:
// Error processing file: ExtendsKind2.mo
// [flattening/modelica/scodeinst/ExtendsKind2.mo:34:5-34:14:writable] Error: The kind of the base class is not allowed: block B2 extends model M.
//
// # Error encountered! Exiting...
// # Please check the error message and the flags.
//
// Execution failed!
// endResult
