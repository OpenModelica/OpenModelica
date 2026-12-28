// name: Reinit2
// keywords:
// status: correct
//

model Reinit2
  Real x[3];
equation
  when time > 1 then
    reinit(x, {1, 2, 3});
  end when;
end Reinit2;

// Result:
// class Reinit2
//   Real x[1];
//   Real x[2];
//   Real x[3];
// equation
//   when time > 1.0 then
//     reinit(x[1], 1.0);
//     reinit(x[2], 2.0);
//     reinit(x[3], 3.0);
//   end when;
// end Reinit2;
// endResult
