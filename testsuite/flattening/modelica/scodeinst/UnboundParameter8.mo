// name: UnboundParameter8
// keywords: parameter, zero size array
// status: correct
//
// An empty array has no element without a value.
//

model UnboundParameter8
  parameter Integer n = 0;
  parameter Integer p[n];
  parameter Real q[2, 0];
  Real x = time + sum(p) + sum(q);
end UnboundParameter8;

// Result:
// class UnboundParameter8
//   final parameter Integer n = 0;
//   Real x = time;
// end UnboundParameter8;
// endResult
