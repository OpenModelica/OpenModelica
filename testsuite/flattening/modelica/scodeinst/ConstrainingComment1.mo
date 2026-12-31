// name: ConstrainingComment1
// keywords: constrainedby comment annotation
// status: correct
//
// The description and the annotation after a constraining clause apply to the
// entire declaration.
//

model ConstrainingComment1
  replaceable parameter Integer n1 = 3 "first" annotation(Evaluate = true);
  replaceable parameter Integer n2 = 4 constrainedby Integer "second" annotation(Evaluate = true);
  replaceable parameter Integer n3 = 5 constrainedby Integer "third";
end ConstrainingComment1;

// Result:
// class ConstrainingComment1
//   final parameter Integer n1 = 3 "first";
//   final parameter Integer n2 = 4 "second";
//   parameter Integer n3 = 5 "third";
// end ConstrainingComment1;
// endResult
