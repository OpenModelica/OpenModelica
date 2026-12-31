// name: EmptyArraySlice1
// keywords: array, zero size, slice, function evaluation
// status: correct
//
// A slice of a matrix without rows is a vector without elements.
//

function f
  input Real x[:, 2];
  output Real y[size(x, 1), 2];
algorithm
  y := [2*x[:, 1], 3*x[:, 2]];
end f;

model EmptyArraySlice1
  constant Real a[:, 2] = f(fill(0, 0, 2));
  constant Real b[:, 2] = f([1, 2; 3, 4]);
  Real x[size(a, 1)] = a[:, 2]*time;
  Real y[size(b, 1)] = b[:, 2]*time;
end EmptyArraySlice1;

// Result:
// class EmptyArraySlice1
//   constant Real b[1,1] = 2.0;
//   constant Real b[1,2] = 6.0;
//   constant Real b[2,1] = 6.0;
//   constant Real b[2,2] = 12.0;
//   Real y[1];
//   Real y[2];
// equation
//   y = {6.0 * time, 12.0 * time};
// end EmptyArraySlice1;
// endResult
