// name: InlineRecordField1
// keywords:
// status: correct
//
// A function that assigns only a field of its output can't be inlined.
//

record R
  Real x;
end R;

function f
  input Real u;
  output R r;
algorithm
  r.x := 2*u;
end f;

model InlineRecordField1
  parameter Real p = 3;
  final parameter R r = f(p);
end InlineRecordField1;

// Result:
// class InlineRecordField1
//   parameter Real p = 3.0;
//   final parameter Real r.x = 6.0;
// end InlineRecordField1;
// endResult
