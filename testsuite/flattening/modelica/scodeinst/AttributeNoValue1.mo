// name: AttributeNoValue1
// keywords: attribute modifier
// status: correct
//
// A modifier of an attribute without a value has no effect. In m2 it is a
// typing error, and var = 1 is a binding.
//

model M
  Real var;
end M;

model AttributeNoValue1
  M m1(var(start = 2));
  M m2(var(start) = 1);
  Real x(final start);
end AttributeNoValue1;

// Result:
// class AttributeNoValue1
//   Real m1.var(start = 2.0);
//   Real m2.var = 1.0;
//   Real x;
// end AttributeNoValue1;
// [flattening/modelica/scodeinst/AttributeNoValue1.mo:15:12-15:17:writable] Warning: The modifier start has no value and is ignored.
//
// endResult
